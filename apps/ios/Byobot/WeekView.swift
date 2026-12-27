// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// This week from Monday: how far along you are, then each day with what's planned and what's done.
struct WeekView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.navigate) private var navigate

    var body: some View {
        let days = LocalDate.week()
        let progress = WeekProgress(model.book, days: days)
        Screen {
            ScreenHeader(eyebrow: LocalDate.range(days[0], days[6]), title: "This Week")
        } content: {
            HStack(spacing: Space.m) {
                StatTile(label: "Workouts", value: "\(progress.sessionsDone)", of: "\(progress.sessionsPlanned)")
                StatTile(label: "Sets", value: "\(progress.setsDone)", of: "\(progress.setsPlanned)")
            }
            if let active = model.book.activeSession, let id = active.plannedSessionId {
                NavigationLink(value: Route.workout(id)) {
                    Label("Continue \(active.name ?? "workout")", systemImage: "play.fill")
                }
                .buttonStyle(.primary)
                .identifier(.weekContinue)
            }
            Card(padding: 6) {
                if model.book.plannedSessions(on: days).isEmpty {
                    Text("Nothing planned this week.").font(.subheadline).foregroundStyle(Style.secondary)
                        .padding(Space.m)
                        .identifier(.weekEmpty)
                }
                ForEach(days, id: \.self) { day in
                    DayRow(date: day, sessions: model.book.plannedSessions(on: [day])) { session in
                        let write = model.start(session)
                        Task {
                            await write.value
                            navigate.into(session.id)
                        }
                    }
                }
            }
            if model.book.activeSession == nil {
                NavigationLink(value: Route.choose) {
                    Label("Start something else", systemImage: "plus")
                }
                .buttonStyle(.secondary)
                .identifier(.weekElse)
            }
        }
        .undoToast()
    }
}

/// One day: its name and date, its sessions, and whether they're done, today or still to come.
private struct DayRow: View {
    @EnvironmentObject var model: AppModel
    let date: String
    let sessions: [PlannedSession]
    let start: (PlannedSession) -> Void

    var body: some View {
        let today = date == LocalDate.today()
        if sessions.isEmpty {
            row(today: today) {
                Text("Rest").font(.body).foregroundStyle(Style.tertiary)
            }
        } else {
            ForEach(sessions) { session in
                NavigationLink(value: Route.workout(session.id)) {
                    row(today: today) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(session.name).font(.body.weight(.semibold))
                                .foregroundStyle(session.isOn ? Style.text : Style.tertiary)
                            Text(detail(session)).font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary)
                        }
                        Spacer(minLength: Space.s)
                        if session.isOn { mark(session, today: today) }
                    }
                }
                .buttonStyle(.plain)
                .contextMenu { if canChange(session) { menu(session) } }
                .identifier(AccessibilityId.child(.weekSession, session.name))
            }
        }
    }

    private func row(today: Bool, @ViewBuilder _ content: () -> some View) -> some View {
        HStack(spacing: Space.m) {
            VStack(spacing: 1) {
                Text(Self.weekday(date)).font(.caption2.weight(.semibold)).textCase(.uppercase)
                    .foregroundStyle(today ? Style.accent : Style.tertiary)
                Text(dayNumber).font(.headline.monospacedDigit()).foregroundStyle(today ? Style.accent : Style.text)
            }
            .frame(width: 34)
            content()
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Space.m)
        .frame(minHeight: 54)
        .background {
            if today { RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Style.raised) }
        }
        .contentShape(Rectangle())
    }

    /// `15 sets`, `6 × 800 m · from Thu` once it moved, or `Skipped`.
    private func detail(_ session: PlannedSession) -> String {
        guard session.isOn else { return "Skipped" }
        let workout = model.book.workout(session)
        let from = model.book.planDays[session.id]?.movedFrom.map { "from \(Self.weekday($0))" }
        return [workout.done == 0 ? workout.size : workout.progress, from].compactMap { $0 }.joined(separator: " · ")
    }

    /// Nothing done in it yet.
    private func canChange(_ session: PlannedSession) -> Bool {
        !model.book.isDone(session) && model.book.activeSession?.plannedSessionId != session.id
    }

    @ViewBuilder
    private func menu(_ session: PlannedSession) -> some View {
        if model.book.activeSession == nil {
            Button("Start now", systemImage: "play") { start(session) }.identifier(.weekStartNow)
        }
        Menu("Move", systemImage: "arrow.right") {
            ForEach((0..<7).map { LocalDate.adding(days: $0) }.filter { $0 != session.day }, id: \.self) { day in
                Button(Format.day(day)) { model.move(session, to: day) }
                    .identifier(AccessibilityId.child(.weekMove, day))
            }
        }
        .identifier(.weekMove)
        if session.isOn {
            Button("Skip this week", systemImage: "minus") { model.skip(session) }.identifier(.weekSkip)
        }
        if let day = model.book.planDays[session.id], day.place != nil, day.changed || day.movedFrom != nil {
            Button("Back to plan", systemImage: "arrow.uturn.backward") { model.restore(session) }.identifier(.weekRestore)
        }
    }

    @ViewBuilder
    private func mark(_ session: PlannedSession, today: Bool) -> some View {
        let finished = model.book.finishedSessions.contains { $0.plannedSessionId == session.id }
        if finished {
            Image(systemName: "checkmark")
                .font(.footnote.weight(.bold))
                .foregroundStyle(Style.success)
                .frame(width: 26, height: 26)
                .background(Style.success.opacity(0.16), in: Circle())
                .accessibilityLabel("Done")
        } else if today {
            Text("Today").label().foregroundStyle(.white)
                .padding(.horizontal, 7).padding(.vertical, 4)
                .background(Style.accentFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
        } else {
            Circle().strokeBorder(Style.tertiary, style: StrokeStyle(lineWidth: 1.5, dash: [3, 3]))
                .frame(width: 26, height: 26)
                .accessibilityLabel("To do")
        }
    }

    private static func weekday(_ date: String) -> String {
        LocalDate.date(date)?.formatted(.dateTime.weekday(.abbreviated)) ?? ""
    }

    private var dayNumber: String {
        LocalDate.date(date)?.formatted(.dateTime.day()) ?? ""
    }
}
