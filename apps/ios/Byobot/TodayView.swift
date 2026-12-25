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
                             title: "Today", subtitle: WeekProgress(model.book, days: LocalDate.week()).line, turtle: true)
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
                    BottomAction(aboveTabBar: true) {
                        Button {
                            let planned = next
                            let started = model.start(planned)
                            Task {
                                await started.value
                                path.append(planned.id)
                            }
                        } label: {
                            Label("Start \(next.name)", systemImage: "play.fill")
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
                        Text(workout.progress).font(.subheadline.monospacedDigit())
                            .foregroundStyle(Style.secondary)
                            .identifier(.todayProgress)
                        if let next = workout.nextName {
                            Text("Next: \(next)").font(.subheadline)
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

/// The next planned session: when, its name, how big it is, and each exercise with supersets grouped, or part of the
/// cardio.
private struct SessionCard: View {
    @EnvironmentObject var model: AppModel
    let planned: PlannedSession
    let seeFirst: () -> Void

    var body: some View {
        let workout = model.book.workout(planned)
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
            Text(workout.size).font(.subheadline.monospacedDigit())
                .foregroundStyle(Style.secondary)
                .padding(.top, 2)
            RowDivider().padding(.top, Space.m)
            ForEach(Array(numbered(workout.groups, workout.cardio.flatMap(\.parts)).enumerated()), id: \.offset) { _, run in
                if let only = run.first, let part = only.part {
                    PlanRow(number: only.number, name: part.title, sets: part.amount,
                            load: part.steps[0].targets.first?.value ?? "", grouped: false)
                        .identifier(AccessibilityId.child(.todayPlanLine, part.id))
                } else if run.count > 1 {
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
        PlanRow(number: number, name: workout.name(exercise.activityId), sets: exercise.sets,
                load: exercise.load ?? "", grouped: grouped)
            .identifier(AccessibilityId.child(.todayPlanLine, exercise.activityId))
    }

    /// The groups with each exercise, and each of the cardio's `parts`, numbered from 1 in order.
    private func numbered(_ groups: [[Exercise]], _ parts: [CardioPart]) -> [[Numbered]] {
        var next = 0
        return groups.map { group in
            if let first = group.first, let part = parts.first(where: { $0.id == first.block.id }) {
                next += 1
                return [Numbered(exercise: first, number: next, part: part)]
            }
            return group.map { exercise in
                next += 1
                return Numbered(exercise: exercise, number: next)
            }
        }
    }
}

private struct Numbered: Identifiable {
    let exercise: Exercise
    let number: Int
    var part: CardioPart?
    var id: String { exercise.id }
}

extension WeekProgress {
    /// `2 of 4 sessions done this week`, or nil with nothing planned.
    var line: String? {
        sessionsPlanned == 0 ? nil : "\(sessionsDone) of \(sessionsPlanned) sessions done this week"
    }
}
