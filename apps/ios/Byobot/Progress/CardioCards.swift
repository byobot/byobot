// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Charts
import SwiftUI

/// Cardio on the Progress tab: the three kinds you do most, a chart of the one you pick, your time a week and your
/// last workouts.
struct CardioCards: View {
    @EnvironmentObject var model: AppModel
    let progress: CardioProgress
    let span: ChartSpan
    @State private var picked: String?

    private static let few = 5
    private static let tiles = 3

    var body: some View {
        let kinds = Array(progress.kinds.prefix(Self.tiles))
        if let shown = kinds.first(where: { $0.id == picked }) ?? kinds.first {
            HStack(spacing: Space.s) {
                ForEach(kinds) { kind in
                    CardioTile(kind: kind, title: kind.title(among: progress.kinds, in: model.book),
                               selected: kind.id == shown.id) {
                        withAnimation(Motion.change) { picked = kind.id }
                    }
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            let charted = !shown.times.isEmpty, more = progress.kinds.count > Self.tiles
            if charted || more {
                Card(padding: 0) {
                    if charted { CardioKindChart(kind: shown, span: span).padding(18) }
                    if more {
                        AllRow(title: "All cardio", count: progress.kinds.count, id: .progressAllCardio) { AllCardio() }
                            .padding(.horizontal, 6)
                    }
                }
            }
            WeeklyTime(progress: progress)
            if !progress.workouts.isEmpty {
                SectionLabel("Workouts")
                RowCard(items: Array(progress.workouts.prefix(Self.few))) {
                    CardioWorkoutRow(workout: $0)
                } last: {
                    if progress.workouts.count > Self.few {
                        AllRow(title: "All workouts", count: progress.workouts.count, id: .progressAllWorkouts) {
                            AllWorkouts { RowCard(progress.workouts) { CardioWorkoutRow(workout: $0) } }
                        }
                    }
                }
            }
        } else {
            Card { DozeNote(text: "Cardio you log or record shows up here.", identifier: .progressEmpty) }
        }
    }
}

/// A kind of cardio: where it stands and how it moved. Pick it to chart it.
private struct CardioTile: View {
    let kind: CardioKind
    let title: String
    let selected: Bool
    let pick: () -> Void

    var body: some View {
        let value = kind.value(in: .current)
        Button(action: pick) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.caption.weight(.medium)).foregroundStyle(Style.secondary)
                HStack(alignment: .firstTextBaseline, spacing: 3) {
                    Text(value.number).font(.headline.bold().monospacedDigit()).foregroundStyle(Style.text)
                    if !value.unit.isEmpty {
                        Text(value.unit).font(.caption2.weight(.semibold)).foregroundStyle(Style.secondary)
                    }
                }
                if let trend = kind.trend(in: .current) { TrendText(trend: trend).font(.caption.weight(.semibold)) }
                Spacer(minLength: 0)
            }
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .padding(11)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
            .overlay {
                if selected {
                    RoundedRectangle(cornerRadius: Radius.tile, style: .continuous).strokeBorder(Style.accent, lineWidth: 1.5)
                }
            }
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .identifier(AccessibilityId.child(.progressKind, kind.id))
    }
}

/// Every kind of cardio you've done: what you still do, then what you've left.
private struct AllCardio: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(Lookback.key) private var lookback = Lookback.quarter
    @State private var progress: CardioProgress?

    var body: some View {
        let kinds = progress?.kinds ?? []
        let current = kinds.filter(\.current), left = kinds.filter { !$0.current }
        ScrollView {
            VStack(alignment: .leading, spacing: Space.m) {
                if !current.isEmpty { RowCard(current) { row($0, among: kinds) } }
                if !left.isEmpty {
                    SectionLabel("Not lately")
                    RowCard(left) { row($0, among: kinds) }
                }
            }
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.m)
        }
        .background(Style.background)
        .navigationTitle("Cardio")
        .navigationBarTitleDisplayMode(.large)
        .task(id: ProgressKey(model, lookback)) {
            guard let read = await model.cardio(over: lookback), !Task.isCancelled else { return }
            progress = read
        }
    }

    private func row(_ kind: CardioKind, among kinds: [CardioKind]) -> some View {
        let title = kind.title(among: kinds, in: model.book), value = kind.value(in: .current)
        return NavigationLink {
            CardioKindPage(id: kind.id, title: title)
        } label: {
            StandingRow(name: title, value: value.unit.isEmpty ? value.number : "\(value.number) \(value.unit)",
                        trend: kind.trend(in: .current))
        }
        .buttonStyle(.plain)
        .identifier(AccessibilityId.child(.progressKind, kind.id))
    }
}

/// One kind of cardio: where it stands, its chart and the workouts with it.
private struct CardioKindPage: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(Lookback.key) private var lookback = Lookback.quarter
    let id: String
    let title: String
    @State private var progress: CardioProgress?

    var body: some View {
        ProgressPage(title: title) {
            if let progress, let kind = progress.kinds.first(where: { $0.id == id }) {
                let value = kind.value(in: .current), its = Set(kind.times.map(\.workoutId))
                Card {
                    VStack(alignment: .leading, spacing: Space.m) {
                        HeadlineNumber(number: value.number, rest: value.unit, trend: kind.trend(in: .current))
                            .identifier(.progressBest)
                        CardioKindChart(kind: kind, span: ChartSpan(lookback))
                    }
                }
                if !its.isEmpty {
                    SectionLabel("Workouts")
                    RowCard(progress.workouts.filter { its.contains($0.id) }) { CardioWorkoutRow(workout: $0) }
                }
            }
        }
        .task(id: ProgressKey(model, lookback)) {
            guard let read = await model.cardio(over: lookback), !Task.isCancelled else { return }
            progress = read
        }
    }
}

/// The latest time in words over every time, with heart rate under them where it was measured.
private struct CardioKindChart: View {
    let kind: CardioKind
    let span: ChartSpan

    var body: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            HStack(spacing: Space.s) {
                Text(kind.latest(in: .current) ?? "").foregroundStyle(Style.secondary)
                Spacer(minLength: 0)
                if let onTarget = kind.onTarget { TrendText(trend: onTarget).fontWeight(.semibold) }
            }
            .font(.footnote.monospacedDigit())
            .accessibilityElement(children: .combine)
            .identifier(.progressLatest)
            if let chart = CardioChart(kind, in: .current) {
                if let each = chart.single {
                    IntervalMarks(chart: chart, each: each)
                } else {
                    TimeMarks(chart: chart, span: span)
                }
                if let axis = chart.heartRate {
                    Text("Heart rate").label().foregroundStyle(Style.tertiary).padding(.top, Space.xs)
                    HeartRateMarks(chart: chart, axis: axis, span: span)
                }
            }
        }
    }
}

/// Each time against its target: its average, and for intervals the line from the slowest to the fastest.
private struct TimeMarks: View {
    let chart: CardioChart
    let span: ChartSpan

    var body: some View {
        Chart {
            ForEach(chart.bands) { band in
                RectangleMark(xStart: .value("From", max(band.dates.lowerBound, span.dates.lowerBound)),
                              xEnd: .value("To", min(band.dates.upperBound, span.dates.upperBound)),
                              yStart: .value("Slowest", band.values.lowerBound),
                              yEnd: .value("Fastest", band.values.upperBound))
                    .foregroundStyle(Style.band)
                    .cornerRadius(4)
            }
            ForEach(chart.points) { point in
                if let spread = point.spread {
                    RuleMark(x: .value("Day", point.date), yStart: .value("Slowest", spread.lowerBound),
                             yEnd: .value("Fastest", spread.upperBound))
                        .lineStyle(StrokeStyle(lineWidth: 3, lineCap: .round))
                        .foregroundStyle(Style.past.opacity(0.7))
                }
                PointMark(x: .value("Day", point.date), y: .value("Time", point.value))
                    .symbolSize(38)
                    .foregroundStyle(point.spread == nil ? Style.past : Style.secondary)
            }
            if let last = chart.points.last { LatestMark(date: last.date, value: last.value) }
        }
        .progressAxes(chart.axis, over: span, label: chart.label)
        .frame(height: 150)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(chart.points.count) workouts, the latest \(chart.points.last.map { chart.label($0.value) } ?? "")")
        .identifier(.progressChart)
    }
}

/// The only workout's intervals in order, each with its time.
private struct IntervalMarks: View {
    let chart: CardioChart
    let each: [Double]

    private static let named = 8

    var body: some View {
        Chart {
            ForEach(chart.bands) { band in
                RectangleMark(xStart: .value("First", 0.5), xEnd: .value("Last", Double(each.count) + 0.5),
                              yStart: .value("Slowest", band.values.lowerBound),
                              yEnd: .value("Fastest", band.values.upperBound))
                    .foregroundStyle(Style.band)
                    .cornerRadius(4)
            }
            ForEach(each.indices, id: \.self) { index in
                PointMark(x: .value("Interval", Double(index + 1)), y: .value("Time", each[index]))
                    .symbolSize(60)
                    .foregroundStyle(Style.accent)
                    .annotation(position: .top, spacing: 4) {
                        if each.count <= Self.named { Text(chart.label(each[index])).axisText() }
                    }
            }
        }
        .chartXScale(domain: 0.5...(Double(each.count) + 0.5))
        .chartXAxis {
            AxisMarks(values: each.indices.map { Double($0 + 1) }) { mark in
                AxisValueLabel {
                    if let number = mark.as(Double.self) { Text("\(Int(number))").axisText() }
                }
            }
        }
        .valueAxis(chart.axis, label: chart.label)
        .frame(height: 150)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Intervals: " + each.map(chart.label).joined(separator: ", "))
        .identifier(.progressChart)
    }
}

/// Average heart rate each time.
private struct HeartRateMarks: View {
    let chart: CardioChart
    let axis: ChartAxis
    let span: ChartSpan

    var body: some View {
        let read = chart.points.filter { $0.heartRate != nil }
        Chart {
            ForEach(read) { point in
                PointMark(x: .value("Day", point.date), y: .value("Heart rate", point.heartRate ?? 0))
                    .symbolSize(38)
                    .foregroundStyle(Style.past)
            }
            if let last = read.last, let bpm = last.heartRate { LatestMark(date: last.date, value: bpm) }
        }
        .progressAxes(axis, over: span) { "\(Int($0))" }
        .frame(height: 100)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Heart rate, the latest \(Int(read.last?.heartRate ?? 0))")
    }
}

/// Your cardio a week on average, and each week of the lookback with this one in pink.
private struct WeeklyTime: View {
    @AppStorage(Lookback.key) private var lookback = Lookback.quarter
    let progress: CardioProgress

    var body: some View {
        Card {
            VStack(alignment: .leading, spacing: Space.s) {
                CardLabel(text: "Time per week")
                HStack(alignment: .firstTextBaseline) {
                    time.accessibilityLabel(CardioFormat.duration(progress.perWeek.duration)).identifier(.progressWeekly)
                    Spacer()
                    if progress.perWeek.distance > 0 {
                        Text(DistanceUnit.current.text(progress.perWeek.distance))
                            .font(.footnote.weight(.medium).monospacedDigit()).foregroundStyle(Style.secondary)
                    }
                }
                WeekBars(weeks: progress.weeks, axis: progress.weekAxis, lookback: lookback)
            }
        }
    }

    /// `2 h 13 min`, its numbers large.
    private var time: some View {
        let words = CardioFormat.duration(progress.perWeek.duration).split(separator: " ").map(String.init)
        return HStack(alignment: .firstTextBaseline, spacing: Space.xs) {
            ForEach(words.indices, id: \.self) { index in
                let number = index % 2 == 0
                Text(words[index]).font(number ? .title2.bold().monospacedDigit() : .subheadline.weight(.semibold))
                    .foregroundStyle(number ? Style.text : Style.secondary)
            }
        }
        .accessibilityElement(children: .ignore)
    }
}

private struct WeekBars: View {
    let weeks: [CardioProgress.Week]
    let axis: ChartAxis
    let lookback: Lookback

    var body: some View {
        if let first = weeks.first, let last = weeks.last {
            Chart {
                ForEach(weeks) { week in
                    let bar = Self.days(of: week)
                    RectangleMark(xStart: .value("From", bar.lowerBound), xEnd: .value("To", bar.upperBound),
                                  yStart: .value("Time", 0), yEnd: .value("Time", week.duration))
                        .foregroundStyle(week.id == last.id ? Style.accent : Style.past)
                        .clipShape(UnevenRoundedRectangle(topLeadingRadius: radius, topTrailingRadius: radius))
                }
            }
            .progressAxes(axis, over: ChartSpan(dates: Self.start(of: first)...Self.start(of: last, plus: 7), lookback)) {
                CardioFormat.duration($0).replacingOccurrences(of: " 0 min", with: "")
            }
            .frame(height: 100)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(CardioFormat.duration(last.duration)) this week")
            .identifier(.progressWeeks)
        }
    }

    private var radius: CGFloat { weeks.count > 30 ? 1.5 : weeks.count > 14 ? 3 : 5 }

    /// The week, less a gap at each end.
    private static func days(of week: CardioProgress.Week) -> ClosedRange<Date> {
        start(of: week).addingTimeInterval(0.5 * 86_400)...start(of: week, plus: 7).addingTimeInterval(-0.5 * 86_400)
    }

    private static func start(of week: CardioProgress.Week, plus days: Int = 0) -> Date {
        let day = Calendar.contract.startOfDay(for: week.start)
        return Calendar.contract.date(byAdding: .day, value: days, to: day) ?? day
    }
}

/// A workout with cardio in it. One logged with no distance takes it here.
private struct CardioWorkoutRow: View {
    @EnvironmentObject var model: AppModel
    let workout: CardioWorkout
    @State private var adding = false

    var body: some View {
        let title = workout.title(in: model.book), size = workout.size(in: .current)
        if let effort = workout.lacksDistance {
            let unit = workout.typedUnit(.current)
            HStack(spacing: 0) {
                SessionLink(id: workout.sessionId, name: title) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                        Text("\(workout.day) · \(size.main)").font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary)
                    }
                    .progressRow()
                }
                Button("Add distance") { adding = true }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Style.accent)
                    .buttonStyle(.plain)
                    .padding(.trailing, Space.m)
                    .identifier(.progressAddDistance)
            }
            .sheet(isPresented: $adding) {
                NumberPad(title: "Distance", start: "0", unit: unit.label) { distance in
                    if distance > 0 { model.setDistance(distance, unit: unit.code, of: effort) }
                }
            }
        } else {
            SessionLink(id: workout.sessionId, name: title) {
                TwoLineRow(title: title, detail: workout.day, value: size.main, more: size.more)
            }
        }
    }
}
