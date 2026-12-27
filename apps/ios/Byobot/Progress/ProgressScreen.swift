// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Progress for strength and cardio over the lookback you picked.
struct ProgressScreen: View {
    @EnvironmentObject var model: AppModel
    @AppStorage(Lookback.key) private var lookback = Lookback.quarter
    @State private var side = Side.strength
    @State private var strength: StrengthProgress?
    @State private var cardio: CardioProgress?

    enum Side: Hashable { case strength, cardio }

    var body: some View {
        Screen {
            HeaderRows {
                LookbackMenu()
                Spacer(minLength: Space.s)
            } title: {
                HStack(alignment: .center, spacing: Space.s) {
                    ScreenTitle("Progress").lineLimit(1).minimumScaleFactor(0.6)
                    Spacer(minLength: 0)
                    Switcher(options: [(Side.strength, "Strength"), (Side.cardio, "Cardio")], selection: $side)
                        .identifier(.progressMode)
                }
            }
        } content: {
            switch side {
            case .strength: if let strength { StrengthCards(progress: strength) }
            case .cardio: if let cardio { CardioCards(progress: cardio, span: ChartSpan(lookback)) }
            }
        }
        .task(id: ProgressKey(model, lookback)) {
            let (strength, cardio) = (await model.strength(over: lookback), await model.cardio(over: lookback))
            guard !Task.isCancelled else { return }
            (self.strength, self.cardio) = (strength, cardio)
        }
    }
}

/// What a page's numbers were read from: when it differs, they're read again.
struct ProgressKey: Hashable {
    let generation: UInt64
    let demo: Bool
    let day: String
    let lookback: Lookback

    @MainActor
    init(_ model: AppModel, _ lookback: Lookback) {
        (generation, demo, day) = (model.book.generation, model.demo, LocalDate.today())
        self.lookback = lookback
    }
}

extension Lookback {
    static let key = "lookback"
}

/// The lookback in a header's pink line, and the choices it opens.
struct LookbackMenu: View {
    @AppStorage(Lookback.key) private var lookback = Lookback.quarter

    var body: some View {
        Menu {
            Picker("Lookback", selection: $lookback) {
                ForEach(Lookback.allCases) { Text($0.title).tag($0) }
            }
        } label: {
            HStack(spacing: 5) {
                Text(lookback.line).label()
                Image(systemName: "chevron.down").font(.system(size: 9, weight: .bold))
            }
            .foregroundStyle(Style.accent)
            .frame(minHeight: 40)
            .contentShape(Rectangle())
        }
        .accessibilityLabel(lookback.line)
        .identifier(.progressLookback)
    }
}

/// A page Progress opens for one exercise or one kind of cardio.
struct ProgressPage<Content: View>: View {
    let title: String
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.m) {
                VStack(alignment: .leading, spacing: 0) {
                    LookbackMenu()
                    Text(title).font(.title.bold()).foregroundStyle(Style.text)
                        .accessibilityAddTraits(.isHeader)
                        .identifier(.progressTitle)
                }
                content
            }
            .padding(.horizontal, Space.page)
            .padding(.bottom, Space.xl)
        }
        .background(Style.background)
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// `230` large with `lb × 5` after it, and how it moved.
struct HeadlineNumber: View {
    let number: String
    let rest: String
    var trend: Trend?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.xs) {
            Text(number).font(.title.bold().monospacedDigit()).foregroundStyle(Style.text)
            Text(rest).font(.subheadline.weight(.semibold)).foregroundStyle(Style.secondary)
            Spacer(minLength: Space.s)
            if let trend { TrendText(trend: trend).font(.subheadline.weight(.semibold)) }
        }
        .accessibilityElement(children: .combine)
    }
}

/// How something moved: green when it's better.
struct TrendText: View {
    let trend: Trend

    var body: some View {
        Text(trend.text).foregroundStyle(trend.better ? Style.success : Style.tertiary)
            .monospacedDigit()
            .lineLimit(1)
    }
}

/// A row of two lines at each end: a name and its day, what it came to and more.
struct TwoLineRow: View {
    let title: String
    let detail: String?
    let value: String
    let more: String?

    var body: some View {
        HStack(spacing: Space.m) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                if let detail { Text(detail).font(.footnote).foregroundStyle(Style.secondary) }
            }
            Spacer(minLength: Space.s)
            VStack(alignment: .trailing, spacing: 2) {
                Text(value).font(.subheadline.weight(.semibold).monospacedDigit()).foregroundStyle(Style.text)
                if let more { Text(more).font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary) }
            }
        }
        .progressRow()
        .accessibilityElement(children: .combine)
    }
}

/// An exercise or a kind of cardio: its name, where it stands and how it moved.
struct StandingRow: View {
    let name: String
    let value: String
    let trend: Trend?

    var body: some View {
        HStack(spacing: Space.m) {
            Text(name).font(.body.weight(.semibold)).foregroundStyle(Style.text).multilineTextAlignment(.leading)
            Spacer(minLength: Space.s)
            VStack(alignment: .trailing, spacing: 2) {
                Text(value).font(.subheadline.weight(.semibold).monospacedDigit()).foregroundStyle(Style.text)
                if let trend { TrendText(trend: trend).font(.caption.weight(trend.better ? .semibold : .regular)) }
            }
            Chevron()
        }
        .progressRow()
        .accessibilityElement(children: .combine)
    }
}

/// The last row of a card, which opens all there is.
struct AllRow<Destination: View>: View {
    let title: String
    let count: Int
    let id: AccessibilityId
    @ViewBuilder var destination: Destination

    var body: some View {
        RowDivider().padding(.horizontal, Space.m)
        NavigationLink {
            destination
        } label: {
            HStack(spacing: Space.m) {
                Text(title).font(.body.weight(.semibold)).foregroundStyle(Style.accent)
                Spacer()
                Text("\(count)").font(.subheadline.monospacedDigit()).foregroundStyle(Style.tertiary)
                Chevron()
            }
            .progressRow(minHeight: 48)
        }
        .buttonStyle(.plain)
        .identifier(id)
    }
}

extension View {
    func progressRow(minHeight: CGFloat = 56) -> some View {
        padding(.horizontal, Space.m)
            .padding(.vertical, Space.xs)
            .frame(maxWidth: .infinity, minHeight: minHeight, alignment: .leading)
            .contentShape(Rectangle())
    }
}

/// Opens the session `id`, where there is one.
struct SessionLink<Label: View>: View {
    @EnvironmentObject var model: AppModel
    let id: String?
    let name: String
    @ViewBuilder var label: Label

    var body: some View {
        if let session = model.book.sessions.first(where: { $0.id == id }) {
            NavigationLink { PastWorkoutView(session: session) } label: { label }
                .buttonStyle(.plain)
                .identifier(AccessibilityId.child(.progressSession, name))
        } else {
            label.identifier(AccessibilityId.child(.progressSession, name))
        }
    }
}
