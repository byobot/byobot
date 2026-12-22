// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The workout one page at a time: swipe up for the next exercise, down for the one before, the overview a tap away
/// at the top, and the rest's buttons and the next page's name at the bottom.
struct WorkoutPager: View {
    static let finishPage = "finish"

    @EnvironmentObject var model: AppModel
    let workout: Workout
    @Binding var page: String?
    let now: Date
    @Binding var warmUpSkipped: Bool
    let overview: () -> Void
    let swap: (Swapping) -> Void
    let add: (Adding) -> Void
    let finish: () -> Void

    var body: some View {
        let stations = workout.stations
        let ids = stations.map(\.id) + [Self.finishPage]
        let current = page.flatMap { id in ids.firstIndex(of: id) } ?? 0
        GeometryReader { box in
            ScrollView(.vertical) {
                LazyVStack(spacing: 0) {
                    ForEach(stations) { station in
                        StationPage(workout: workout, station: station, now: now, resting: restPage == station.id,
                                    warmUpSkipped: $warmUpSkipped, swap: swap, skip: { go(after: station.id) })
                            .frame(height: box.size.height)
                            .id(station.id)
                    }
                    FinishPage(workout: workout, now: now, finish: finish)
                        .frame(height: box.size.height)
                        .id(Self.finishPage)
                }
                .scrollTargetLayout()
            }
            .scrollTargetBehavior(.paging)
            .scrollPosition(id: $page)
            .scrollIndicators(.hidden)
        }
        .safeAreaInset(edge: .top, spacing: 0) { topBar(current: current, count: ids.count) }
        .safeAreaInset(edge: .bottom, spacing: 0) { bottomBar(ids: ids, current: current) }
        .overlay(alignment: .trailing) { rail(ids: ids, current: current) }
        .overlay(alignment: .bottom) { UndoToast().padding(.bottom, 120) }
        .finishCheck(on: model.finishes)
        .background(Style.background)
        .onAppear {
            if page == nil || !ids.contains(page ?? "") { page = ids.first }
            model.arrive()
        }
        .onChange(of: page) { model.arrive() }
        .onChange(of: stations.map(\.done)) { before, after in
            guard let page, let i = stations.firstIndex(where: { $0.id == page }), i < before.count, i < after.count,
                  !before[i], after[i] else { return }
            Task {
                try? await Task.sleep(for: .milliseconds(650))
                if self.page == page { go(after: page) }
            }
        }
    }

    /// The page the rest is on: the one with the next set to do.
    private var restPage: String? {
        guard model.rest != nil, let next = workout.next else { return nil }
        return workout.station(of: next.id)?.id
    }

    private func go(after id: String) {
        let ids = workout.stations.map(\.id) + [Self.finishPage]
        guard let i = ids.firstIndex(of: id), i + 1 < ids.count else { return }
        withAnimation(Motion.change) { page = ids[i + 1] }
    }

    @ViewBuilder
    private func topBar(current: Int, count: Int) -> some View {
        HStack(spacing: 10) {
            Button(action: overview) {
                Label("\(current + 1)/\(count)", systemImage: "square.grid.2x2")
                    .font(.subheadline.weight(.medium).monospacedDigit())
                    .foregroundStyle(Style.text)
                    .padding(.horizontal, 14)
                    .frame(height: 40)
                    .background(Style.surface, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("All exercises")
            .identifier(.workoutOverview)
            Spacer()
            Text(Format.clock(elapsed)).font(.headline.monospacedDigit()).foregroundStyle(Style.text)
                .identifier(.workoutElapsed)
            Spacer()
            Color.clear.frame(width: 72, height: 40)
        }
        .padding(.horizontal, Space.page)
        .padding(.bottom, Space.s)
        .background(Style.background)
    }

    /// Time since the first working set, else since the start.
    private var elapsed: TimeInterval {
        guard let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) else { return 0 }
        let first = workout.slots.filter { !$0.isWarmUp }.compactMap { $0.logged?.performedAt }
            .compactMap(Timestamp.date).min()
        return now.timeIntervalSince(first ?? start)
    }

    @ViewBuilder
    private func bottomBar(ids: [String], current: Int) -> some View {
        VStack(spacing: 0) {
            if model.rest != nil, restPage == page {
                RestBar(onAdd: { model.addRest() }, onSkip: { withAnimation(Motion.change) { model.endRest() } })
                    .padding(.top, 12)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if current + 1 < ids.count {
                let next = ids[current + 1]
                Button {
                    withAnimation(Motion.change) { page = next }
                } label: {
                    Label(nextName(next), systemImage: "arrow.up")
                        .font(.subheadline)
                        .foregroundStyle(Style.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .frame(maxWidth: .infinity, minHeight: 56)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .identifier(.workoutNext)
            } else {
                Color.clear.frame(height: 56)
            }
        }
        .padding(.horizontal, Space.page)
        .background(Style.background)
        .animation(Motion.change, value: model.rest != nil)
    }

    private func nextName(_ id: String) -> String {
        guard let station = workout.stations.first(where: { $0.id == id }) else { return "Finish" }
        return WorkoutNames.title(station, in: workout)
    }

    @ViewBuilder
    private func rail(ids: [String], current: Int) -> some View {
        let stations = workout.stations
        VStack(spacing: 6) {
            ForEach(Array(ids.enumerated()), id: \.element) { index, id in
                let on = index == current
                let done = stations.first { $0.id == id }?.done ?? false
                Button {
                    withAnimation(Motion.change) { page = id }
                } label: {
                    RoundedRectangle(cornerRadius: 3)
                        .fill(on ? Style.accent : (done ? Style.success : Style.raised))
                        .frame(width: on ? 6 : 4, height: on ? 18 : 10)
                        .frame(width: 16, height: 22)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Go to \(nextName(id))")
            }
        }
        .padding(.trailing, 4)
    }
}

/// The last page: the workout's time and sets, and Finish.
private struct FinishPage: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let now: Date
    let finish: () -> Void

    var body: some View {
        let working = workout.stations.filter { $0.kind != .warmUp }.flatMap(\.working)
        let done = working.filter { $0.logged != nil }
        let volume = done.compactMap { slot -> Double? in
            guard let metrics = slot.logged?.payload.metrics, let reps = metrics["reps"]?.value?.number,
                  let load = metrics["load"]?.value?.number else { return nil }
            return reps * load
        }.reduce(0, +)
        VStack(alignment: .leading, spacing: Space.l) {
            Spacer().frame(height: 40)
            Text(done.count == working.count ? "All done" : "Finish").label()
                .foregroundStyle(done.count == working.count ? Style.success : Style.tertiary)
            Text(workout.session.name)
                .font(.system(size: 30, weight: .bold))
                .foregroundStyle(Style.text)
            HStack(spacing: 10) {
                StatTile(label: "Sets", value: "\(done.count)", of: "\(working.count)")
                StatTile(label: "Time", value: Format.clock(elapsed))
                StatTile(label: "Volume", value: volume > 0 ? Self.compact(volume) : "–")
            }
            Button(action: finish) {
                Label("Finish workout", systemImage: "checkmark")
            }
            .buttonStyle(BarButtonStyle(prominent: true))
            .padding(.top, Space.l)
            .identifier(.workoutFinish)
            Spacer()
        }
        .padding(.horizontal, Space.page)
    }

    private var elapsed: TimeInterval {
        guard let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) else { return 0 }
        return now.timeIntervalSince(start)
    }

    /// `12.4k`, or `850`.
    private static func compact(_ n: Double) -> String {
        n >= 10_000 ? String(format: "%.1fk", n / 1000) : String(Int(n.rounded()))
    }
}
