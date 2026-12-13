// Where the app opens: the session you're in, or the next one up with one tap to start.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct TodayView: View {
    @EnvironmentObject var model: AppModel
    @State private var path: [String] = []

    var body: some View {
        NavigationStack(path: $path) {
            List {
                if let active = model.book.activeSession {
                    Section("In progress") { current(active) }
                } else if let next = model.book.upNext(today: LocalDate.today()) {
                    Section(Format.day(next.scheduledOn)) { upNext(next) }
                } else {
                    Section {
                        DozeNote(text: "Nothing planned this week.", identifier: .todayEmpty)
                        if !model.demo && model.book.sessions.isEmpty {
                            Button("Look around with sample data") { model.startDemo() }
                                .frame(maxWidth: .infinity)
                                .identifier(.todaySample)
                        }
                    }
                }
                if model.book.activeSession == nil {
                    Section {
                        NavigationLink {
                            SessionView(plannedId: nil)
                        } label: {
                            Label("Something unplanned", systemImage: "plus.circle")
                        }
                        .identifier(.todayUnplanned)
                    }
                }
            }
            .navigationTitle("today")
            .navigationDestination(for: String.self) { WorkoutView(plannedId: $0) }
        }
    }

    @ViewBuilder
    private func current(_ active: PerformedSession) -> some View {
        if let planned = model.book.plannedSession(active.plannedSessionId) {
            let workout = model.book.workout(planned)
            Button {
                path.append(planned.id)
            } label: {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(alignment: .top) {
                        VStack(alignment: .leading, spacing: 6) {
                            Text(planned.name).font(.title2.bold()).foregroundStyle(.primary)
                                .identifier(.todaySessionName)
                            Text("\(workout.done) of \(workout.total) sets done").foregroundStyle(.secondary)
                                .identifier(.todayProgress)
                            if let next = workout.next {
                                Text("Next: \(workout.name(next.activityId))").foregroundStyle(.secondary)
                                    .identifier(.todayNext)
                            }
                        }
                        Spacer()
                        Loop(frames: Mascot.squat)
                    }
                    Text("Continue").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 10)
                        .background(Style.accentFill, in: Rectangle())
                        .foregroundStyle(.white)
                }
            }
            .identifier(.todayContinue)
        } else {
            NavigationLink {
                SessionView(plannedId: active.plannedSessionId)
            } label: {
                Label("Continue \(active.name ?? "session")", systemImage: "play.circle.fill")
            }
            .identifier(.todayContinueUnplanned)
        }
    }

    @ViewBuilder
    private func upNext(_ planned: PlannedSession) -> some View {
        let workout = model.book.workout(planned)
        VStack(alignment: .leading, spacing: 8) {
            Text(planned.name).font(.title2.bold()).identifier(.todaySessionName)
            ForEach(workout.exercises.prefix(5)) { exercise in
                Text(workout.name(exercise.activityId)
                     + (exercise.total > 1 ? ", \(exercise.total) sets" : ""))
                    .foregroundStyle(.secondary)
                    .identifier(AccessibilityId.child(.todayPlanLine, exercise.activityId))
            }
            if workout.exercises.count > 5 {
                Text("and \(workout.exercises.count - 5) more").foregroundStyle(.secondary).identifier(.todayMore)
            }
            Button {
                model.start(planned)
                path.append(planned.id)
            } label: {
                Text("Start").font(.headline).frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(Style.accentFill)
            .controlSize(.large)
            .identifier(.todayStart)
            Button("See it first") { path.append(planned.id) }
                .buttonStyle(.borderless)
                .frame(maxWidth: .infinity)
                .identifier(.todaySeeFirst)
        }
        .padding(.vertical, 4)
    }
}
