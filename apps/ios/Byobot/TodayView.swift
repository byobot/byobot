// Where the app opens: the session you're in, or the next one up, with Start pinned at the bottom.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct TodayView: View {
    @EnvironmentObject var model: AppModel
    @State private var path: [String] = []

    var body: some View {
        let next = model.book.activeSession == nil ? model.book.upNext(today: LocalDate.today()) : nil
        NavigationStack(path: $path) {
            Screen {
                ScreenHeader(eyebrow: Date.now.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day()),
                             title: "Today", subtitle: WeekProgress(model.book).line, turtle: true)
            } content: {
                if let active = model.book.activeSession {
                    current(active)
                } else if let next {
                    SessionCard(planned: next, seeFirst: { path.append(next.id) })
                } else {
                    Card {
                        DozeNote(text: "Nothing planned this week.", identifier: .todayEmpty)
                        if !model.demo && model.book.sessions.isEmpty {
                            Button("Look around with sample data") { model.startDemo() }
                                .buttonStyle(.secondary)
                                .identifier(.todaySample)
                        }
                    }
                }
                if model.book.activeSession == nil {
                    NavigationLink {
                        SessionView(plannedId: nil)
                    } label: {
                        Label("Log something unplanned", systemImage: "plus")
                    }
                    .buttonStyle(.secondary)
                    .identifier(.todayUnplanned)
                }
            }
            .safeAreaInset(edge: .bottom) {
                if let next {
                    BottomAction {
                        Button {
                            model.start(next)
                            path.append(next.id)
                        } label: {
                            Label("Start \(next.name)", systemImage: "play.fill").lineLimit(1)
                        }
                        .buttonStyle(.primary)
                        .identifier(.todayStart)
                    }
                }
            }
            .navigationDestination(for: String.self) { WorkoutView(plannedId: $0) }
        }
    }

    @ViewBuilder
    private func current(_ active: PerformedSession) -> some View {
        if let planned = model.book.plannedSession(active.plannedSessionId) {
            let workout = model.book.workout(planned)
            Card {
                CardLabel(text: "In progress")
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: Space.xs) {
                        Text(planned.name).font(.cardTitle).foregroundStyle(Style.text)
                            .identifier(.todaySessionName)
                        Text("\(workout.done) of \(workout.total) sets done").font(.subheadline.monospacedDigit())
                            .foregroundStyle(Style.secondary)
                            .identifier(.todayProgress)
                        if let next = workout.next {
                            Text("Next: \(workout.name(next.activityId))").font(.subheadline)
                                .foregroundStyle(Style.secondary)
                                .identifier(.todayNext)
                        }
                    }
                    Spacer()
                    Loop(frames: Mascot.squat)
                }
                .padding(.top, 6)
                Button("Continue") { path.append(planned.id) }
                    .buttonStyle(.primary)
                    .padding(.top, Space.l)
                    .identifier(.todayContinue)
            }
        } else {
            NavigationLink {
                SessionView(plannedId: active.plannedSessionId)
            } label: {
                Label("Continue \(active.name ?? "session")", systemImage: "play.fill")
            }
            .buttonStyle(.primary)
            .identifier(.todayContinueUnplanned)
        }
    }
}

/// The next planned session: when, its name, how big it is, and each exercise with supersets grouped.
private struct SessionCard: View {
    @EnvironmentObject var model: AppModel
    let planned: PlannedSession
    let seeFirst: () -> Void

    var body: some View {
        let workout = model.book.workout(planned)
        let exercises = workout.exercises
        Card(padding: 18) {
            HStack {
                Text(Format.day(planned.day)).label().foregroundStyle(Style.tertiary)
                Spacer()
                Button("See it first", action: seeFirst)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Style.accent)
                    .identifier(.todaySeeFirst)
            }
            Text(planned.name).font(.cardTitle).foregroundStyle(Style.text)
                .padding(.top, 6)
                .identifier(.todaySessionName)
            Text(summary(exercises, total: workout.total)).font(.subheadline.monospacedDigit())
                .foregroundStyle(Style.secondary)
                .padding(.top, 2)
            RowDivider().padding(.top, Space.m)
            ForEach(Array(runs(exercises).enumerated()), id: \.offset) { _, run in
                if run.count > 1 {
                    SupersetGroup {
                        ForEach(run) { row(workout, $0.exercise, $0.number, grouped: true) }
                    }
                } else if let only = run.first {
                    row(workout, only.exercise, only.number, grouped: false)
                }
            }
        }
    }

    private func row(_ workout: Workout, _ exercise: Exercise, _ number: Int, grouped: Bool) -> some View {
        let line = Format.setsAndLoad(exercise)
        return ExerciseRow(number: number, name: workout.name(exercise.activityId), sets: line.sets, load: line.load,
                           grouped: grouped)
            .identifier(AccessibilityId.child(.todayPlanLine, exercise.activityId))
    }

    private func summary(_ exercises: [Exercise], total: Int) -> String {
        let count = exercises.count
        return "\(count) exercise\(count == 1 ? "" : "s") · \(total) set\(total == 1 ? "" : "s")"
    }

    /// Exercises numbered from 1, in runs that share a block: a run of two or more is a superset.
    private func runs(_ exercises: [Exercise]) -> [[Numbered]] {
        var out: [[Numbered]] = []
        for (index, exercise) in exercises.enumerated() {
            let item = Numbered(exercise: exercise, number: index + 1)
            if let last = out.last?.last, last.exercise.block.id == exercise.block.id, exercise.block.efforts.count > 1 {
                out[out.count - 1].append(item)
            } else {
                out.append([item])
            }
        }
        return out
    }
}

private struct Numbered: Identifiable {
    let exercise: Exercise
    let number: Int
    var id: String { exercise.id }
}

/// Where this week stands, from Monday.
struct WeekProgress {
    let sessionsPlanned: Int
    let sessionsDone: Int
    let setsPlanned: Int
    let setsDone: Int

    init(_ book: Book) {
        let finished = Set(book.finishedSessions.compactMap(\.plannedSessionId))
        sessionsPlanned = book.plannedSessions.count
        sessionsDone = book.plannedSessions.filter { finished.contains($0.id) }.count
        setsPlanned = book.plannedSessions.reduce(0) { $0 + $1.plannedCount }
        setsDone = book.plannedSessions.reduce(0) { sum, session in
            sum + min(session.plannedCount, book.logged(for: session).values.reduce(0) { $0 + $1.count })
        }
    }

    /// `2 of 4 sessions done this week`, or nil with nothing planned.
    var line: String? {
        sessionsPlanned == 0 ? nil : "\(sessionsDone) of \(sessionsPlanned) sessions done this week"
    }
}
