// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// How far back Progress looks, in days.
public enum Lookback: Int, CaseIterable, Identifiable, Sendable {
    case month = 28, quarter = 91, half = 182, year = 364

    public var id: Int { rawValue }

    /// `3 months`.
    public var title: String {
        switch self {
        case .month: "4 weeks"
        case .quarter: "3 months"
        case .half: "6 months"
        case .year: "1 year"
        }
    }

    /// `Last 3 months`.
    public var line: String { self == .year ? "Last year" : "Last \(title)" }

    /// Where a chart that ends on `end` names the time: each Monday over four weeks, else the first of each month,
    /// every other one over a year.
    public func marks(to end: Date, calendar: Calendar = .contract) -> [Date] {
        guard let start = calendar.date(byAdding: .day, value: 1 - rawValue, to: end) else { return [] }
        let first = self == .month ? DateComponents(hour: 0, weekday: 2) : DateComponents(day: 1, hour: 0)
        var out: [Date] = []
        calendar.enumerateDates(startingAfter: start, matching: first, matchingPolicy: .nextTime) { date, _, stop in
            guard let date, date <= end else { return stop = true }
            out.append(date)
        }
        return self == .year ? stride(from: 0, to: out.count, by: 2).map { out[$0] } : out
    }
}

/// How something moved, such as `10 lb up`.
public struct Trend: Equatable, Sendable {
    public var text: String
    public var better: Bool

    init(_ text: String, better: Bool = false) {
        self.text = text
        self.better = better
    }

    /// Nothing to compare: it's new, or you haven't done it lately.
    static func none(new: Bool, current: Bool, last: String) -> Trend? {
        new ? Trend("New") : current ? nil : Trend("Last done \(PastDay.short(last))")
    }
}

/// How a day gone by reads.
public enum PastDay {
    /// `Today`, `Yesterday`, else `Tue, Dec 22`.
    public static func text(_ day: String, today: String = LocalDate.today()) -> String {
        if day == today { return "Today" }
        guard let date = LocalDate.date(day), let now = LocalDate.date(today) else { return day }
        if day == LocalDate.adding(days: -1, to: now) { return "Yesterday" }
        return date.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
    }

    /// `Nov 20`, with the year once that's more than eleven months ago.
    public static func short(_ day: String, today: String = LocalDate.today()) -> String {
        guard let date = LocalDate.date(day), let now = LocalDate.date(today) else { return day }
        let style = Date.FormatStyle.dateTime.month(.abbreviated).day()
        return date.formatted(day < LocalDate.adding(days: -335, to: now) ? style.year() : style)
    }
}

/// A chart's values: the range it covers and up to three to name.
public struct ChartAxis: Equatable, Sendable {
    public var range: ClosedRange<Double>
    public var marks: [Double]

    static let weights = [1.0, 2, 5, 10, 20, 50, 100, 200, 500, 1000]
    static let seconds = [1.0, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1200, 1800, 3600, 7200, 14_400, 36_000]

    /// Room for `values`, named at multiples of the smallest of `steps` that needs no more than three.
    init(_ values: [Double], steps: [Double]) {
        let low = values.min() ?? 0, high = values.max() ?? 1
        range = low...high
        marks = []
        for step in steps + [Swift.max(high - low, 1)] {
            let room = Swift.max((high - low) * 0.15, step / 2)
            range = (low - room)...(high + room)
            let multiples = (range.lowerBound / step).rounded(.up)...(range.upperBound / step).rounded(.down)
            guard multiples.upperBound - multiples.lowerBound < 3 else { continue }
            marks = Array(stride(from: multiples.lowerBound, through: multiples.upperBound, by: 1)).map { $0 * step }
            return
        }
    }

    /// From nothing up to `highest`.
    init(upTo highest: Double, steps: [Double]) {
        let top = Swift.max(highest, 60) * 1.05
        range = 0...top
        let step = steps.first { top / $0 < 4 } ?? top
        marks = Array(stride(from: step, through: top, by: step))
    }
}
