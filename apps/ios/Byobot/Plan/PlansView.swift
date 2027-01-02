// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// All your plans.
struct PlansView: View {
    let open: (String) -> Void

    var body: some View {
        TitledPage(title: "Plans") { PlansList(open: open) }.undoToast()
    }
}

/// The plan you follow, the one after it and the rest, and one to make.
struct PlansList: View {
    @Environment(AppModel.self) var model
    let open: (String) -> Void

    var body: some View {
        let today = LocalDate.today()
        let following = model.book.following(on: today), next = model.book.next(after: today)
        let others = model.book.plans.filter { $0.id != following?.plan.id && $0.id != next?.plan.id }
        if let following {
            SectionLabel("Following")
            Card(padding: 0) { row(following.plan, following.period()) }
        }
        if let next, next.plan.id != following?.plan.id {
            SectionLabel("Next")
            Card(padding: 0) { row(next.plan, next.period()) }
        }
        if !others.isEmpty {
            if following != nil { SectionLabel("Your plans") }
            Card(padding: 0) {
                ForEach(others) { plan in
                    if plan.id != others[0].id { RowDivider().padding(.horizontal, 18) }
                    row(plan, model.book.lastFollowed(plan.id)?.period())
                }
            }
        }
        Button { model.makePlan() } label: { Label("New plan", systemImage: "plus") }
            .buttonStyle(.secondary)
            .identifier(.plansNew)
    }

    private func row(_ plan: Plan, _ period: String?) -> some View {
        let days = Set(plan.workouts.flatMap(\.days)).count
        let detail = [days == 1 ? "1 day" : "\(days) days", period].compactMap { $0 }.joined(separator: " · ")
        return Button { open(plan.id) } label: {
            HStack(spacing: Space.m) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(plan.payload.name).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                        .multilineTextAlignment(.leading)
                    Text(detail).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
                }
                Spacer(minLength: 0)
                Chevron()
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 14)
            .contentShape(Rectangle())
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.plain)
        .identifier(AccessibilityId.child(.plansPlan, plan.payload.name))
    }
}

/// One plan: its week, what you can do with it, and starting it.
struct PlanView: View {
    @Environment(AppModel.self) var model
    @Environment(\.dismiss) private var dismiss
    let id: String
    /// It was just made, and isn't among your plans on screen yet.
    var maker: PlanMaker?
    let open: (PlanPlace) -> Void
    @State private var renaming = false
    @State private var starting = false

    var body: some View {
        if let plan = model.book.plan(id) {
            let last = model.book.lastFollowed(id)
            ScrollView {
                VStack(alignment: .leading, spacing: Space.m) {
                    VStack(alignment: .leading, spacing: 0) {
                        if let over = maker?.author.map({ "From \($0)" }) ?? last?.period() {
                            Text(over).label().foregroundStyle(Style.accent)
                        }
                        NamedTitle(name: plan.payload.name, id: .planName) { renaming = true }
                        PlanSize(plan: plan)
                    }
                    PlanWeek(plan: plan, open: open)
                }
                .padding(.horizontal, Space.page)
                .padding(.bottom, Space.xl)
            }
            .background(Style.background)
            .undoToast()
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { menu(plan) }
            .safeAreaInset(edge: .bottom) {
                if !followed(last) {
                    BottomAction(aboveTabBar: maker == nil) {
                        Button("Start this plan") { start(plan) }.buttonStyle(.primary).identifier(.planStart)
                    }
                } else if let maker {
                    BottomAction { Button("Go to Today") { maker.leave(to: .today) }.buttonStyle(.primary).identifier(.planStart) }
                }
            }
            .nameAlert("Rename plan", isPresented: $renaming, name: plan.payload.name, action: "Save") { name in
                model.change(plan) { $0.name = name }
            }
            .sheet(isPresented: $starting) {
                StartSheet(plan: plan) { today in maker?.leave(to: today ? .today : nil) }
            }
        } else {
            ContentUnavailableView("Not one of your plans any more", systemImage: "list.bullet.rectangle")
                .background(Style.background)
        }
    }

    /// You follow it now, and nothing comes after.
    private func followed(_ last: Following?) -> Bool {
        guard let last else { return false }
        return last.from <= LocalDate.today() && last.until == nil
    }

    /// With no other plan to end there's nothing to ask.
    private func start(_ plan: Plan) {
        let today = LocalDate.today()
        guard model.book.following(on: today) == nil else {
            starting = true
            return
        }
        model.follow(plan, from: today)
        maker?.leave(to: .today)
    }

    private func menu(_ plan: Plan) -> some View {
        Menu {
            if maker == nil {
                Button("Duplicate", systemImage: "plus.square.on.square") {
                    Task { await model.duplicate(plan, name: "\(plan.payload.name) copy") }
                    dismiss()
                }
                .identifier(.planDuplicate)
            }
            Toggle("Raise weights", systemImage: "arrow.up", isOn: Binding {
                plan.raisesWeights
            } set: { raise in
                model.change(plan) { $0.weights = raise ? nil : .repeat }
            })
            .identifier(.planRaise)
            Button("Delete plan", systemImage: "trash", role: .destructive) {
                model.remove(plan)
                dismiss()
            }
            .identifier(.planDelete)
        } label: {
            Label("More", systemImage: "ellipsis")
        }
        .tint(Style.text)
        .identifier(.planMore)
    }
}

/// When a plan starts, in place of the one you follow: today, next Monday, or for next week alone.
private struct StartSheet: View {
    private enum Start: Hashable { case today, monday, week }

    @Environment(AppModel.self) var model
    @Environment(\.dismiss) private var dismiss
    let plan: Plan
    /// Told whether it starts today.
    let started: (Bool) -> Void
    @State private var start = Start.monday

    var body: some View {
        let next = LocalDate.week(containing: LocalDate.date(LocalDate.adding(days: 7)) ?? Date())
        VStack(alignment: .leading, spacing: Space.m) {
            Text("When does it start?").font(.title3.bold()).foregroundStyle(Style.text)
                .padding(.bottom, Space.xs)
            choice(.today, "Today", "", .followToday)
            choice(.monday, "Monday", PastDay.short(next[0]), .followMonday)
            choice(.week, "Just next week", LocalDate.range(next[0], next[6]), .followWeek)
            if let other = model.book.following(on: LocalDate.today())?.plan, other.id != plan.id {
                Text(whatHappens(to: other.payload.name, next)).font(.subheadline).foregroundStyle(Style.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Button("Start this plan") {
                model.follow(plan, from: start == .today ? LocalDate.today() : next[0], until: start == .week ? next[6] : nil)
                dismiss()
                started(start == .today)
            }
            .buttonStyle(.primary)
            .padding(.top, Space.s)
            .identifier(.followConfirm)
        }
        .padding(.horizontal, Space.page)
        .fittedSheet()
        .byobotStyle()
    }

    private func whatHappens(to other: String, _ next: [String]) -> String {
        switch start {
        case .today: return "\(other) stays in your plans."
        case .monday: return "\(other) runs until Sunday and stays in your plans."
        case .week:
            let after = LocalDate.adding(days: 1, to: LocalDate.date(next[6]) ?? Date())
            return "\(other) comes back \(PastDay.short(after))."
        }
    }

    private func choice(_ value: Start, _ title: String, _ dates: String, _ id: AccessibilityId) -> some View {
        let on = start == value
        return Button { start = value } label: {
            HStack(spacing: Space.s) {
                Text(title).font(.body.weight(.medium)).foregroundStyle(Style.text)
                Text(dates).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
                Spacer(minLength: 0)
                Image(systemName: on ? "checkmark.circle.fill" : "circle")
                    .font(.title2)
                    .foregroundStyle(on ? Style.accentFill : Style.tertiary)
            }
            .padding(.horizontal, Space.l)
            .frame(minHeight: 56)
            .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
        .identifier(id)
    }
}
