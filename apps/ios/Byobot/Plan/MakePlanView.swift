// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Making a plan, under the turtle's band: with your AI, or a workout for each day. Then the plan to start.
struct MakePlanView: View {
    @Environment(AppModel.self) var model
    @Environment(\.openURL) private var openURL
    @Environment(\.scenePhase) private var phase
    @Bindable var maker: PlanMaker
    @State private var copied = false
    @State private var connecting = false
    private static let stands = Take([Trail.arrived]), waits = Take([Trail.waiting])

    var body: some View {
        NavigationStack(path: $maker.path) {
            TrailPage(take: maker.page == .sent ? Self.waits : Self.stands) { content } buttons: { buttons }
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    BarItem(placement: .topBarLeading) {
                        Button { maker.back() } label: { Image(systemName: maker.isRoot ? "xmark" : "chevron.backward") }
                            .accessibilityLabel(maker.isRoot ? "Close" : "Back")
                            .identifier(.makeBack)
                    }
                }
                .navigationDestination(for: PlanMaker.Step.self, destination: page)
        }
        .sheet(isPresented: $connecting) {
            ConnectAISheet(app: model.assistant?.app).byobotStyle().onDisappear { Task { await model.readAssistant() } }
        }
        .task { await maker.load() }
        .task(id: waiting) {
            if waiting { await model.followAgent() }
        }
        .onChange(of: model.book.generation) { maker.look() }
        .onChange(of: maker.path) { before, _ in maker.leftPages(before) }
    }

    /// With a workout under way, its own loop does this.
    private var waiting: Bool {
        phase == .active && maker.page == .sent && maker.path.isEmpty && model.book.activeSession == nil
    }

    @ViewBuilder
    private func page(_ step: PlanMaker.Step) -> some View {
        switch step {
        case .plan(let id):
            PlanView(id: id, maker: maker) { maker.path.append(.workout($0)) }
                .navigationBarBackButtonHidden(maker.author != nil)
                .toolbar {
                    if maker.author != nil {
                        BarItem(placement: .topBarLeading) {
                            Button { maker.close() } label: { Image(systemName: "xmark") }
                                .accessibilityLabel("Close")
                                .identifier(.makeBack)
                        }
                    }
                }
        case .workout(let place):
            PlanWorkoutView(place: place) { maker.path[maker.path.count - 1] = .workout($0) }
        case .build(let place):
            PlanWorkoutView(place: place, show: { maker.path[maker.path.count - 1] = .build($0) }, done: maker.goOn)
        }
    }

    @ViewBuilder private var content: some View {
        let name = model.assistant?.name ?? "your AI"
        switch maker.page {
        case .ask:
            Question("Make \(maker.isFirst ? "your" : "a") plan with \(name)?", id: .makeQuestion)
            Card {
                if model.assistant?.writes == false {
                    Text("\(name) can only read your logbook. Connect it again and keep **Also let it make changes** ticked.")
                        .foregroundStyle(Style.text)
                } else {
                    HStack(alignment: .top, spacing: Space.s) {
                        Text(PlanMaker.message).foregroundStyle(Style.text).lineSpacing(3)
                        Spacer(minLength: 0)
                        CopyButton(label: "Copy message", copied: copied) {
                            UIPasteboard.general.string = PlanMaker.message
                            copied = true
                        }
                        .padding([.top, .trailing], -Space.m)
                        .identifier(.makeCopy)
                    }
                }
            }
            .padding(.top, Space.l)
        case .days:
            Question("Which days do you train?", id: .makeQuestion)
            DayStrip(look: { maker.days.contains($0) ? .on : .off }, tap: maker.toggle)
                .padding(.top, Space.l)
        case .workouts:
            Question("What’s on \(maker.day.name)?", id: .makeQuestion)
            DayStrip(look: { $0 == maker.day ? .on : maker.days.contains($0) ? .chosen : .off },
                     workout: { maker.workout(on: $0).map { model.book.workout($0) } }, tap: maker.turn)
                .padding(.vertical, Space.l)
            workouts
        case .sent:
            Question(model.assistant?.app?.takesMessage == true ? "Send it in \(name)" : "Paste it in \(name)", id: .makeQuestion)
            Text("Your plan shows up here.").foregroundStyle(Style.secondary).padding(.top, Space.s)
        }
    }

    private var workouts: some View {
        Card(padding: 0) {
            ForEach(maker.rows) { row in
                Button { maker.pick(row) } label: { ChoiceRow(workout: model.book.workout(row), days: row.days) }
                    .buttonStyle(.plain)
                    .identifier(AccessibilityId.child(.makeWorkout, row.name))
                RowDivider().padding(.leading, ChoiceRow.textEdge).padding(.trailing, Space.l)
            }
            AddRow(title: "Build your own", action: maker.build)
                .padding(.horizontal, Space.m)
                .identifier(.makeBuild)
        }
        .sensoryFeedback(.selection, trigger: maker.day)
    }

    @ViewBuilder private var buttons: some View {
        switch maker.page {
        case .ask:
            if model.assistant?.writes == false {
                Button("Connect \(model.assistant?.name ?? "") again") { connecting = true }.buttonStyle(.primary).identifier(.makeConnect)
            } else {
                Button(askTitle) { maker.ask { openURL($0) } }.buttonStyle(.primary).identifier(.makeWithAi)
            }
            Button("Make it myself") { maker.makeItMyself() }.buttonStyle(.quiet).identifier(.makeMyself)
        case .days:
            Button("Continue") { maker.pickWorkouts() }
                .buttonStyle(.primary)
                .opacity(maker.days.isEmpty ? 0.5 : 1)
                .disabled(maker.days.isEmpty)
                .identifier(.makeContinue)
            reminder
        case .workouts:
            if maker.workout(on: maker.day) != nil {
                Button("Continue") { maker.goOn() }.buttonStyle(.primary).identifier(.makeContinue)
            }
            reminder
        case .sent:
            if let app = model.assistant?.app {
                Button("Open \(app.rawValue)") { openURL(app.home) }.buttonStyle(.primary).identifier(.makeOpenAi)
            }
            Button("Make it myself") { maker.makeItMyself() }.buttonStyle(.quiet).identifier(.makeMyself)
        }
    }

    /// `Make it with Claude`, or what it takes in an app byobot can't hand the message.
    private var askTitle: String {
        guard let assistant = model.assistant, let app = assistant.app else { return "Copy message" }
        return app.takesMessage ? "Make it with \(assistant.name)" : "Copy and open \(assistant.name)"
    }

    @ViewBuilder private var reminder: some View {
        if let assistant = model.assistant {
            Button("Make it with \(assistant.name) instead") { maker.ask { openURL($0) } }.buttonStyle(.quiet).identifier(.makeWithAi)
        } else if model.canConnectAssistant {
            Button("Connect your AI") { connecting = true }.buttonStyle(.quiet).identifier(.makeConnect)
        }
    }
}

/// Monday to Sunday as seven cards.
private struct DayStrip: View {
    enum Look {
        case off
        /// Among the days you train.
        case chosen
        case on
    }

    let look: (Weekday) -> Look
    /// What's on the day so far. With this, only the days you train can be tapped.
    var workout: ((Weekday) -> Workout?)?
    let tap: (Weekday) -> Void
    /// Half the space between two cards, which a press counts for too.
    private let margin: CGFloat = 3.5

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Weekday.allCases, id: \.self) { day in
                let look = look(day), there = workout?(day)
                Button { tap(day) } label: {
                    VStack(spacing: 5) {
                        Text(day.name.prefix(1)).font(there == nil ? .body.weight(.semibold) : .footnote.weight(.semibold))
                        if let there { Image(systemName: there.symbol).font(.system(size: 13, weight: .semibold)) }
                    }
                    .foregroundStyle(look == .on ? .white : look == .chosen ? Style.accent : Style.secondary)
                    .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                    .frame(maxWidth: .infinity, minHeight: 56, maxHeight: 56)
                    .background(look == .on ? Style.accentFill : look == .chosen ? Style.tint : Style.surface,
                                in: RoundedRectangle(cornerRadius: 15, style: .continuous))
                    .padding(.horizontal, margin)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(workout != nil && look == .off)
                .accessibilityLabel(day.name)
                .accessibilityValue(there?.session.name ?? "")
                .accessibilityAddTraits(look == .on ? .isSelected : [])
                .identifier(AccessibilityId.child(.daysDay, day.rawValue))
            }
        }
        .padding(.horizontal, -margin)
    }
}

/// A workout a day can have: what's in it, and how much it is or the days it's already on.
private struct ChoiceRow: View {
    static let textEdge = Space.l + icon + Space.m
    private static let icon: CGFloat = 24
    let workout: Workout
    let days: [Weekday]

    var body: some View {
        HStack(spacing: Space.m) {
            Image(systemName: workout.symbol).font(.system(size: 16, weight: .semibold)).foregroundStyle(Style.accent)
                .frame(width: Self.icon)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(workout.session.name).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                Text(workout.contents).font(.subheadline).foregroundStyle(Style.secondary)
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            Text(days.isEmpty ? workout.amount : days.short).font(.footnote.monospacedDigit()).foregroundStyle(Style.tertiary)
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, 10)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

private extension Workout {
    var symbol: String { onlyCardio ? "figure.run" : "dumbbell.fill" }
}

/// On Today until there's a plan.
struct MakePlanRow: View {
    @Environment(AppModel.self) var model

    var body: some View {
        Button { model.makePlan() } label: {
            HStack(spacing: Space.m) {
                Image(systemName: "calendar").font(.system(size: 17, weight: .semibold)).foregroundStyle(Style.accent)
                Text("Make your plan").font(.body.weight(.semibold)).foregroundStyle(Style.text)
                Spacer(minLength: 0)
                Chevron()
            }
            .padding(.horizontal, 18)
            .frame(minHeight: 56)
            .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .identifier(.todayMakePlan)
    }
}
