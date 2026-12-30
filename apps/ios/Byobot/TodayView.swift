// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The session you're in, or the next one up, or with nothing planned the workouts you can start. Start is pinned at the
/// bottom.
struct TodayView: View {
    @Environment(AppModel.self) var model
    @Environment(\.navigate) private var navigate
    @State private var deck = Deck()

    var body: some View {
        let active = model.book.activeSession
        let next = active == nil ? model.book.upNext(today: LocalDate.today()) : nil
        let unplanned = active == nil && next == nil
        Screen {
            header
        } content: {
            if let active {
                current(active)
            } else if let next {
                WorkoutCard(workout: model.book.workout(next), title: (Format.day(next.day), next.name)) {
                    navigate.to(.workout(next.id))
                }
                StartElse(.todayElse)
            } else if deck.front != nil {
                if model.book.plans.isEmpty { MakePlanRow() }
                DeckCards(deck: deck)
                StartElse(.todayElse)
                if !model.demo && model.book.sessions.isEmpty {
                    Button("Look around with sample data") { model.startDemo() }
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(Style.secondary)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .identifier(.todaySample)
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            if let next {
                BottomAction(aboveTabBar: true) {
                    StartButton(session: next).identifier(.todayStart)
                }
            } else if unplanned {
                DeckStart(deck: deck)
            }
        }
        .onAppear { deck.dropOthers(model) }
        .task(id: unplanned ? model.book.generation : nil) {
            if unplanned { await deck.load(model) }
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
        }
    }
}

extension WeekProgress {
    /// `2 of 4 workouts done this week`, or nil with nothing planned.
    var line: String? {
        sessionsPlanned == 0 ? nil : "\(sessionsDone) of \(sessionsPlanned) workouts done this week"
    }
}
