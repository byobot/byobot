// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The session you're in, or the next one up with Start pinned at the bottom, or everything you can start when nothing is
/// planned.
struct TodayView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.navigate) private var navigate
    @AppStorage(StrengthOrCardio.key) private var cardio = false

    var body: some View {
        let next = model.book.activeSession == nil ? model.book.upNext(today: LocalDate.today()) : nil
        if next == nil && model.book.activeSession == nil {
            Chooser(aboveTabBar: true) {
                header
                StrengthOrCardio(cardio: $cardio)
            }
            .toolbar(.hidden, for: .navigationBar)
        } else {
            Screen {
                header
            } content: {
                if let active = model.book.activeSession {
                    current(active)
                } else if let next {
                    WorkoutCard(workout: model.book.workout(next), title: (Format.day(next.day), next.name)) {
                        navigate.to(.workout(next.id))
                    }
                    Button { navigate.to(.choose) } label: { Label("Start something else", systemImage: "plus") }
                        .buttonStyle(.secondary)
                        .identifier(.todayElse)
                }
            }
            .safeAreaInset(edge: .bottom) {
                if let next {
                    BottomAction(aboveTabBar: true) {
                        Button {
                            let started = model.start(next)
                            Task {
                                await started.value
                                navigate.into(next.id)
                            }
                        } label: {
                            Label("Start \(next.name)", systemImage: "play.fill")
                        }
                        .buttonStyle(.primary)
                        .identifier(.todayStart)
                    }
                }
            }
        }
    }

    private var header: some View {
        ScreenHeader(eyebrow: Date.now.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day()),
                     title: "Today", subtitle: WeekProgress(model.book, days: LocalDate.week()).line, turtle: true)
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
                Button("Continue") { navigate.to(.workout(planned.id)) }
                    .buttonStyle(.primary)
                    .padding(.top, Space.l)
                    .identifier(.todayContinue)
            }
        } else {
            Card {
                CardLabel(text: "In progress")
                Text(active.name ?? "Workout").font(.cardTitle).foregroundStyle(Style.text).padding(.top, 6)
                Button("Finish") { Task { await model.finish() } }
                    .buttonStyle(.primary)
                    .padding(.top, Space.l)
                    .identifier(.todayFinish)
            }
        }
    }
}

extension WeekProgress {
    /// `2 of 4 sessions done this week`, or nil with nothing planned.
    var line: String? {
        sessionsPlanned == 0 ? nil : "\(sessionsDone) of \(sessionsPlanned) sessions done this week"
    }
}
