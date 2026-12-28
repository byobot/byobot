// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// What a workout came to: its weight or distance in things you can picture, their story, and each exercise beside the
/// last time.
struct RecapView: View {
    @EnvironmentObject var model: AppModel
    let name: String
    let recap: Recap
    /// The workout's place among yours, which picks what it's compared with.
    let turn: Int
    let seconds: TimeInterval
    /// Nothing is left to do, or the workout is over and what's left was skipped.
    let finished: Bool
    var playing = true
    /// What you wrote about it.
    var notes: String?
    /// The workout is the one you're in, so it ends with everything you've ever lifted.
    var current = true
    @State private var all: Double?

    var body: some View {
        let comparison = recap.comparison(turn: turn, after: seconds)
        let left = finished ? [] : recap.unfinished
        let done = finished ? recap.items : recap.items.filter { $0.left == nil }
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(name).label().foregroundStyle(Style.tertiary)
                    EdgeText(comparison.map { finished ? $0.finished : $0.soFar } ?? "Nothing logged yet.", .points(32))
                        .minimumScaleFactor(0.8)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                        .identifier(.recapHeadline)
                    Text(recap.totals(after: seconds)).font(.body.monospacedDigit()).foregroundStyle(Style.secondary)
                        .identifier(.recapTotals)
                }
                if let comparison {
                    SceneCard(name: comparison.scene, playing: playing)
                } else {
                    Card { Loop(frames: Mascot.doze, cell: 3).frame(maxWidth: .infinity).padding(.vertical, Space.xl) }
                }
                if let notes { Card { Text(notes).foregroundStyle(Style.text).identifier(.progressNotes) } }
                card(left)
                card(done)
                if !recap.asides.isEmpty { asides }
                if current, let all, all > 0, recap.kilograms > 0 { AllTimeCard(kilograms: all, weight: recap.weight(all)) }
            }
            .padding(.horizontal, Space.page)
            .padding(.top, Space.l)
            .padding(.bottom, Space.xl)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .task(id: model.book.generation) { if current { all = await model.liftedInAll() } }
    }

    @ViewBuilder
    private func card(_ items: [Recap.Item]) -> some View {
        if !items.isEmpty {
            VStack(spacing: 0) {
                ForEach(items) { item in
                    if item.id != items.first?.id { RowDivider() }
                    RecapRow(item: item, skipped: finished && item.done == nil)
                }
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 3)
            .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
        }
    }

    private var asides: some View {
        VStack(spacing: 0) {
            ForEach(recap.asides) { aside in
                if aside.id != recap.asides.first?.id { RowDivider() }
                HStack {
                    Text(aside.title).foregroundStyle(Style.secondary)
                    Spacer()
                    Text(aside.value).fontWeight(.semibold).monospacedDigit().foregroundStyle(Style.text)
                }
                .font(.callout)
                .padding(.vertical, 13)
                .accessibilityElement(children: .combine)
            }
        }
        .padding(.horizontal, 18)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
    }
}

/// An exercise or a run: what you did, the last time, and what changed.
private struct RecapRow: View {
    let item: Recap.Item
    let skipped: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: Space.m) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(item.name).font(.headline).foregroundStyle(skipped ? Style.tertiary : Style.text)
                    ForEach([item.done, skipped ? "Skipped" : item.left].compactMap { $0 }, id: \.self) { line in
                        Text(line).font(.callout.weight(.medium).monospacedDigit())
                            .foregroundStyle(skipped ? Style.tertiary : Style.text)
                    }
                    if let around = item.around {
                        Text(around).font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary)
                    }
                    if let last = item.last {
                        Text(last).font(.footnote.monospacedDigit()).foregroundStyle(Style.tertiary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if let change = item.change { ChangeLabel(change: change).padding(.top, 2) }
            }
            if item.intervals.count > 1 { IntervalChart(intervals: item.intervals, target: item.target) }
            if let onTarget = item.onTarget {
                Label(onTarget, systemImage: item.allOnTarget ? "checkmark" : "target")
                    .font(.callout.weight(.semibold).monospacedDigit())
                    .foregroundStyle(item.allOnTarget ? Style.success : Style.secondary)
            }
        }
        .padding(.vertical, 13)
        .accessibilityElement(children: .combine)
        .identifier(AccessibilityId.child(.recapItem, item.id))
    }
}

/// `↑ 5 kg` in pink; what went down stays quiet.
private struct ChangeLabel: View {
    let change: Recap.Change

    var body: some View {
        Group {
            switch change {
            case .new:
                Text("New").foregroundStyle(Style.secondary)
            case .up(let amount):
                HStack(spacing: 3) {
                    Image(systemName: "arrow.up").font(.footnote.weight(.bold))
                    Text(amount)
                }
                .foregroundStyle(Style.accent)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Up \(amount)")
            case .down(let amount):
                Text("−\(amount)").foregroundStyle(Style.secondary)
            }
        }
        .font(.subheadline.weight(.bold).monospacedDigit())
        .lineLimit(1)
        .fixedSize()
    }
}

/// Each interval's time, faster being higher, over the band to hit.
private struct IntervalChart: View {
    let intervals: [Recap.Interval]
    let target: ClosedRange<TimeInterval>?

    private static let height: CGFloat = 66
    private static let inset: CGFloat = 11

    var body: some View {
        VStack(spacing: Space.s) {
            GeometryReader { box in
                let points = intervals.enumerated().map { i, interval in
                    CGPoint(x: box.size.width * (CGFloat(i) + 0.5) / CGFloat(intervals.count), y: height(of: interval.seconds))
                }
                ZStack(alignment: .topLeading) {
                    if let target {
                        let top = height(of: target.lowerBound) - Self.inset, bottom = height(of: target.upperBound) + Self.inset
                        RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
                            .fill(Style.success.opacity(0.13))
                            .frame(height: bottom - top)
                            .offset(y: top)
                    }
                    Path { $0.addLines(points) }.stroke(Style.tertiary, lineWidth: 2)
                    ForEach(Array(zip(intervals, points)), id: \.0.id) { interval, point in
                        Circle().fill(interval.result == .onTarget ? Style.success : Style.accent)
                            .frame(width: 9, height: 9)
                            .padding(2)
                            .background(Style.surface, in: Circle())
                            .position(point)
                    }
                }
            }
            .frame(height: Self.height)
            if intervals.count <= 8 {
                HStack(spacing: 0) {
                    ForEach(intervals) { interval in
                        Text(CardioFormat.clock(interval.seconds)).font(.footnote.weight(.semibold).monospacedDigit())
                            .foregroundStyle(Style.text)
                            .lineLimit(1)
                            .minimumScaleFactor(0.7)
                            .frame(maxWidth: .infinity)
                    }
                }
            }
        }
    }

    private func height(of seconds: TimeInterval) -> CGFloat {
        let all = intervals.map(\.seconds) + (target.map { [$0.lowerBound, $0.upperBound] } ?? [])
        let fast = all.min() ?? 0, slow = all.max() ?? 0
        guard slow > fast else { return Self.height / 2 }
        return Self.inset + (Self.height - 2 * Self.inset) * CGFloat((seconds - fast) / (slow - fast))
    }
}
