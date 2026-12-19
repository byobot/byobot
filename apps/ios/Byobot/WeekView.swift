// This week from Monday: how far along you are, then each day with what's planned and what's done.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct WeekView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        let progress = WeekProgress(model.book)
        let days = Self.days()
        Screen {
            ScreenHeader(eyebrow: Self.range(days), title: "This Week")
        } content: {
            HStack(spacing: Space.m) {
                StatTile(label: "Sessions", value: "\(progress.sessionsDone)", of: "\(progress.sessionsPlanned)")
                StatTile(label: "Sets", value: "\(progress.setsDone)", of: "\(progress.setsPlanned)")
            }
            if let active = model.book.activeSession {
                NavigationLink {
                    if let id = active.plannedSessionId {
                        WorkoutView(plannedId: id)
                    } else {
                        SessionView(plannedId: nil)
                    }
                } label: {
                    Label("Continue \(active.name ?? "session")", systemImage: "play.fill")
                }
                .buttonStyle(.primary)
                .identifier(.weekContinue)
            }
            Card(padding: 6) {
                if model.book.plannedSessions.isEmpty {
                    Text("Nothing planned this week.").font(.subheadline).foregroundStyle(Style.secondary)
                        .padding(Space.m)
                        .identifier(.weekEmpty)
                }
                ForEach(days, id: \.self) { day in
                    DayRow(date: day, sessions: model.book.plannedSessions.filter { $0.day == day })
                }
            }
            if model.book.activeSession == nil {
                NavigationLink {
                    SessionView(plannedId: nil)
                } label: {
                    Label("Log something unplanned", systemImage: "plus")
                }
                .buttonStyle(.secondary)
                .identifier(.weekUnplanned)
            }
        }
    }

    /// Monday to Sunday of this week, as `YYYY-MM-DD`.
    static func days(calendar: Calendar = .contract) -> [String] {
        let weekday = calendar.component(.weekday, from: Date())
        let sinceMonday = (weekday + 5) % 7
        return (0..<7).map { LocalDate.adding(days: $0 - sinceMonday, calendar: calendar) }
    }

    /// `Dec 14 – 20`, or `Dec 28 – Jan 3`.
    private static func range(_ days: [String]) -> String {
        guard let first = days.first.flatMap({ LocalDate.date($0) }), let last = days.last.flatMap({ LocalDate.date($0) }) else { return "" }
        let start = first.formatted(.dateTime.month(.abbreviated).day())
        let sameMonth = Calendar.contract.component(.month, from: first) == Calendar.contract.component(.month, from: last)
        let end = sameMonth ? last.formatted(.dateTime.day()) : last.formatted(.dateTime.month(.abbreviated).day())
        return "\(start) – \(end)"
    }
}

/// One day: its name and date, its sessions, and whether they're done, today or still to come.
private struct DayRow: View {
    @EnvironmentObject var model: AppModel
    let date: String
    let sessions: [PlannedSession]

    var body: some View {
        let today = date == LocalDate.today()
        if sessions.isEmpty {
            row(today: today) {
                Text("Rest").font(.body).foregroundStyle(Style.tertiary)
            }
        } else {
            ForEach(sessions) { session in
                NavigationLink {
                    WorkoutView(plannedId: session.id)
                } label: {
                    row(today: today) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(session.name).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                            Text(detail(session)).font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary)
                        }
                        Spacer(minLength: Space.s)
                        mark(session, today: today)
                    }
                }
                .buttonStyle(.plain)
                .identifier(AccessibilityId.child(.weekSession, session.name))
            }
        }
    }

    private func row(today: Bool, @ViewBuilder _ content: () -> some View) -> some View {
        HStack(spacing: Space.m) {
            VStack(spacing: 1) {
                Text(weekday).font(.caption2.weight(.semibold)).textCase(.uppercase)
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

    private func detail(_ session: PlannedSession) -> String {
        let total = session.plannedCount
        let done = model.book.logged(for: session).values.reduce(0) { $0 + $1.count }
        return done == 0 ? "\(total) set\(total == 1 ? "" : "s")" : "\(min(done, total)) of \(total) sets done"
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

    private var weekday: String {
        LocalDate.date(date)?.formatted(.dateTime.weekday(.abbreviated)) ?? ""
    }

    private var dayNumber: String {
        LocalDate.date(date)?.formatted(.dateTime.day()) ?? ""
    }
}
