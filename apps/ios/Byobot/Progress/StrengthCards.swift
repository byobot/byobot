// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Charts
import SwiftUI

/// Strength on the Progress tab: the body, the exercises you do most, and your last workouts.
struct StrengthCards: View {
    let progress: StrengthProgress

    private static let few = 5

    var body: some View {
        Card {
            VStack(spacing: Space.m) {
                CardLabel(text: "Sets per week")
                BodyMap(sets: progress.setsPerWeek, steps: .week).identifier(.progressBodyMap)
            }
        }
        if progress.exercises.isEmpty {
            Card { DozeNote(text: "Exercises you log show up here.", identifier: .progressEmpty) }
        } else {
            SectionLabel("Exercises")
            RowCard(items: Array(progress.exercises.prefix(Self.few))) {
                LiftRow(lift: $0)
            } last: {
                if progress.exercises.count > Self.few {
                    AllRow(title: "All exercises", count: progress.exercises.count, id: .progressAllExercises) {
                        AllExercises()
                    }
                }
            }
        }
        if !progress.workouts.isEmpty {
            SectionLabel("Workouts")
            RowCard(items: Array(progress.workouts.prefix(Self.few))) {
                StrengthWorkoutRow(workout: $0)
            } last: {
                if progress.workouts.count > Self.few {
                    AllRow(title: "All workouts", count: progress.workouts.count, id: .progressAllWorkouts) {
                        AllWorkouts { RowCard(progress.workouts) { StrengthWorkoutRow(workout: $0) } }
                    }
                }
            }
        }
    }
}

/// Every workout of the lookback.
struct AllWorkouts<Rows: View>: View {
    @ViewBuilder var rows: Rows

    var body: some View {
        ScrollView {
            rows.padding(.horizontal, Space.page).padding(.vertical, Space.m)
        }
        .background(Style.background)
        .navigationTitle("Workouts")
        .navigationBarTitleDisplayMode(.large)
    }
}

private struct StrengthWorkoutRow: View {
    let workout: StrengthProgress.Workout

    var body: some View {
        SessionLink(id: workout.id, name: workout.name ?? "session") {
            TwoLineRow(title: workout.name ?? "Workout", detail: PastDay.text(String(workout.startedAt.prefix(10))),
                       value: workout.sets == 1 ? "1 set" : "\(workout.sets) sets",
                       more: workout.duration.map(CardioFormat.duration))
        }
    }
}

private struct LiftRow: View {
    @EnvironmentObject var model: AppModel
    let lift: LiftProgress

    var body: some View {
        NavigationLink {
            LiftPage(id: lift.id)
        } label: {
            StandingRow(name: model.book.name(of: lift.id), value: lift.text.line, trend: lift.trend)
        }
        .buttonStyle(.plain)
        .identifier(AccessibilityId.child(.progressExercise, lift.id))
    }
}

/// Every exercise you've done: what you still do, then what you've left.
private struct AllExercises: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(Lookback.key) private var lookback = Lookback.quarter
    @State private var exercises: [LiftProgress] = []
    @State private var query = ""

    var body: some View {
        let found = exercises.filter { query.isEmpty || model.book.name(of: $0.id).localizedStandardContains(query) }
        let current = found.filter(\.current), left = found.filter { !$0.current }
        ScrollView {
            VStack(alignment: .leading, spacing: Space.m) {
                if !current.isEmpty { RowCard(current) { LiftRow(lift: $0) } }
                if !left.isEmpty {
                    SectionLabel("Not lately")
                    RowCard(left) { LiftRow(lift: $0) }
                }
            }
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.m)
        }
        .background(Style.background)
        .navigationTitle("Exercises")
        .navigationBarTitleDisplayMode(.large)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always))
        .task(id: ProgressKey(model, lookback)) {
            guard let read = await model.strength(over: lookback), !Task.isCancelled else { return }
            exercises = read.exercises
        }
    }
}

/// One exercise: where it stands, its best set each workout, and those workouts.
private struct LiftPage: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(Lookback.key) private var lookback = Lookback.quarter
    let id: String
    @State private var history: LiftHistory?

    var body: some View {
        ProgressPage(title: model.book.name(of: id)) {
            if let history, let lift = history.exercise {
                Card {
                    VStack(spacing: Space.m) {
                        HeadlineNumber(number: lift.text.number, rest: lift.text.rest, trend: lift.trend)
                            .identifier(.progressBest)
                        if let chart = history.chart { LiftChart(chart: chart, span: ChartSpan(lookback)) }
                    }
                }
                if !history.times.isEmpty {
                    SectionLabel("Workouts")
                    RowCard(history.times.reversed()) { time in
                        TwoLineRow(title: PastDay.text(time.on), detail: model.book.location(time.locationId)?.name,
                                   value: time.text.line, more: time.sets == 1 ? "1 set" : "\(time.sets) sets")
                    }
                }
            }
        }
        .task(id: ProgressKey(model, lookback)) {
            let read = await model.strength(of: id, over: lookback)
            if !Task.isCancelled { history = read }
        }
    }
}

/// The best set of each workout, and in pink the best around that time.
private struct LiftChart: View {
    let chart: LiftHistory.Chart
    let span: ChartSpan

    var body: some View {
        Chart {
            ForEach(chart.points) { point in
                PointMark(x: .value("Day", point.date), y: .value("Best set", point.value))
                    .symbolSize(28)
                    .foregroundStyle(Style.past)
            }
            ForEach(chart.points) { point in
                LineMark(x: .value("Day", point.date), y: .value("Best", point.best))
                    .lineStyle(StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                    .foregroundStyle(Style.accent)
            }
            LatestMark(date: chart.top.date, value: chart.top.value)
        }
        .progressAxes(chart.axis, over: span, label: chart.label)
        .frame(height: 210)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Best set of \(chart.points.count) workouts, from \(chart.label(chart.points[0].value)) to \(chart.label(chart.top.value))")
        .identifier(.progressChart)
    }
}
