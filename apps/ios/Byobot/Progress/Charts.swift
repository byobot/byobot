// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Charts
import SwiftUI

/// The days a chart covers, and the ones its axis names.
struct ChartSpan {
    let dates: ClosedRange<Date>
    let marks: [Date]
    /// Names months, or days over four weeks.
    let byDay: Bool

    init(_ lookback: Lookback, now: Date = Date()) {
        let calendar = Calendar.contract
        let end = calendar.date(byAdding: .day, value: 1, to: calendar.startOfDay(for: now)) ?? now
        let start = calendar.date(byAdding: .day, value: -lookback.rawValue, to: end) ?? now
        self.init(dates: start...end, lookback, now: now)
    }

    init(dates: ClosedRange<Date>, _ lookback: Lookback, now: Date = Date()) {
        self.dates = dates
        marks = lookback.marks(to: now).filter(dates.contains)
        byDay = lookback == .month
    }
}

extension View {
    /// `axis` named at the right, and the span's days along the bottom.
    func progressAxes(_ axis: ChartAxis, over span: ChartSpan, label: @escaping (Double) -> String) -> some View {
        chartXScale(domain: span.dates, range: .plotDimension(startPadding: 5, endPadding: 7))
            .chartXAxis {
                AxisMarks(values: span.marks) { mark in
                    AxisValueLabel {
                        if let date = mark.as(Date.self) {
                            Text(span.byDay ? date.formatted(.dateTime.month(.abbreviated).day())
                                 : date.formatted(.dateTime.month(.abbreviated)))
                                .axisText()
                        }
                    }
                }
            }
            .valueAxis(axis, label: label)
    }

    /// `axis` named at the right.
    func valueAxis(_ axis: ChartAxis, label: @escaping (Double) -> String) -> some View {
        chartYScale(domain: axis.range)
            .chartYAxis {
                AxisMarks(position: .trailing, values: axis.marks) { mark in
                    AxisGridLine().foregroundStyle(Style.line)
                    AxisValueLabel {
                        if let value = mark.as(Double.self) { Text(label(value)).axisText() }
                    }
                }
            }
    }
}

extension Text {
    func axisText() -> some View {
        font(.caption2.monospacedDigit()).foregroundStyle(Style.tertiary)
    }
}

/// The latest time, or the best now: a pink dot ringed in the card's color.
struct LatestMark: ChartContent {
    let date: Date
    let value: Double

    var body: some ChartContent {
        PointMark(x: .value("Day", date), y: .value("Latest", value))
            .symbolSize(150)
            .foregroundStyle(Style.surface)
        PointMark(x: .value("Day", date), y: .value("Latest", value))
            .symbolSize(90)
            .foregroundStyle(Style.accent)
    }
}
