// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Progress for strength and cardio. Strength shows the last four weeks, the sets each muscle got a week, and every
/// session you finished; cardio fills in as runs, rides and swims come in.
struct ProgressScreen: View {
    @EnvironmentObject var model: AppModel
    @State private var mode = Mode.strength
    @State private var side = BodySide.front
    @AppStorage(Figure.key) private var figure = Figure.man

    enum Mode: Hashable { case strength, cardio }

    var body: some View {
        Screen {
            ScreenHeader(eyebrow: "Last 4 weeks", title: "Progress")
        } content: {
            Switcher(options: [(Mode.strength, "Strength"), (Mode.cardio, "Cardio")], selection: $mode)
                .identifier(.progressMode)
            switch mode {
            case .strength: strength
            case .cardio: cardio
            }
        }
    }

    @ViewBuilder
    private var strength: some View {
        let since = Date().addingTimeInterval(-28 * 86_400)
        let recent = model.book.finishedSessions.filter { (Timestamp.date($0.startedAt) ?? .distantPast) >= since }
        let sets = recent.reduce(0) { $0 + model.book.efforts(inSession: $1.id).filter(\.isWorkingSet).count }
        HStack(spacing: Space.m) {
            StatTile(label: "Sessions", value: "\(recent.count)", note: "\(Self.perWeek(recent.count)) a week")
            StatTile(label: "Sets", value: "\(sets)", note: "\(Self.perWeek(sets)) a week")
        }
        Card {
            VStack(spacing: Space.m) {
                CardLabel(text: "Sets per week")
                Switcher(options: BodySide.allCases.map { (value: $0, title: $0.title) }, selection: $side)
                    .identifier(.progressSide)
                BodyMap(figure: figure, side: side,
                        setsPerWeek: model.book.setsPerMuscle(since: since).mapValues { $0 / 4 })
                    .frame(height: 380)
                    .identifier(.progressBodyMap)
                HeatLegend()
            }
        }
        Text("All sessions").label().foregroundStyle(Style.tertiary).padding(.top, Space.s)
        Card(padding: 6) {
            if model.book.finishedSessions.isEmpty {
                DozeNote(text: "Sessions you finish show up here.", identifier: .progressEmpty)
            }
            ForEach(Array(model.book.finishedSessions.enumerated()), id: \.element.id) { index, session in
                if index > 0 { RowDivider().padding(.horizontal, Space.m) }
                NavigationLink {
                    SessionDetail(session: session)
                } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(session.name ?? "Session").font(.body.weight(.semibold)).foregroundStyle(Style.text)
                            Text(Self.line(session)).font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary)
                        }
                        Spacer()
                        Image(systemName: "chevron.right").font(.footnote.weight(.semibold))
                            .foregroundStyle(Style.tertiary)
                    }
                    .padding(.horizontal, Space.m)
                    .frame(minHeight: 56)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .identifier(AccessibilityId.child(.progressSession, session.name ?? "session"))
            }
        }
    }

    private var cardio: some View {
        Card {
            VStack(spacing: Space.m) {
                Loop(frames: Mascot.doze, cell: 3)
                Text("Runs, rides and swims from Apple Health or WHOOP show up here, with time in each zone, pace and distance.")
                    .font(.subheadline)
                    .foregroundStyle(Style.secondary)
                    .multilineTextAlignment(.center)
                    .identifier(.progressCardioEmpty)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, Space.s)
        }
    }

    /// Four weeks' count as a weekly average, to one decimal under ten.
    private static func perWeek(_ count: Int) -> String {
        let value = Double(count) / 4
        return value < 10 ? value.formatted(.number.precision(.fractionLength(0...1))) : "\(Int(value.rounded()))"
    }

    /// `Sat 19 Dec · 52 min`.
    private static func line(_ session: PerformedSession) -> String {
        var parts: [String] = []
        if let start = Timestamp.date(session.startedAt) {
            parts.append(start.formatted(.dateTime.weekday(.abbreviated).day().month(.abbreviated)))
            if let duration = session.duration {
                parts.append(CardioFormat.duration(duration))
            }
        }
        return parts.joined(separator: " · ")
    }
}

/// What you did in one session.
private struct SessionDetail: View {
    @EnvironmentObject var model: AppModel
    let session: PerformedSession
    @State private var efforts: [PerformedEffort] = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.m) {
                if let notes = session.notes {
                    Card { Text(notes).foregroundStyle(Style.text).identifier(.progressNotes) }
                }
                Card(padding: 6) {
                    ForEach(Array(efforts.enumerated()), id: \.element.id) { index, effort in
                        if index > 0 { RowDivider().padding(.horizontal, Space.m) }
                        VStack(alignment: .leading, spacing: 2) {
                            Text(model.book.name(of: effort.activityId)).font(.body.weight(.medium))
                                .foregroundStyle(Style.text)
                            Text(Format.metrics(effort.metrics)).font(.footnote.monospacedDigit())
                                .foregroundStyle(Style.secondary)
                            if let notes = effort.notes {
                                Text(notes).font(.caption).foregroundStyle(Style.tertiary)
                            }
                        }
                        .padding(Space.m)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .identifier(AccessibilityId.child(.progressEffort, effort.id))
                    }
                }
            }
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.m)
        }
        .background(Style.background)
        .navigationTitle(session.name ?? "Session")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: model.book.generation) { efforts = await model.efforts(in: session) }
    }
}
