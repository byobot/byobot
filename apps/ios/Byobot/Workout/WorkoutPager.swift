// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The workout one page at a time: swipe up for the next exercise or run, down for the one before, the overview a tap
/// away at the top, and the next page's name at the bottom. A page is as tall as the space between those two, which never
/// changes, so it always comes to rest filling it. Opening a later page waits until that space has a height, then lands
/// on it. Bars that come and go, like the rest's, are part of their page.
struct WorkoutPager: View {
    static let finishPage = "finish"

    @EnvironmentObject var model: AppModel
    let workout: Workout
    @Binding var page: String?
    let now: Date
    @Binding var warmUpSkipped: Bool
    let overview: () -> Void
    let swap: (Swapping) -> Void
    let finish: () -> Void
    @State private var scrolled: String?

    /// Every page's id in order. Cardio finishes on its own page, so a workout of nothing else has no finish page.
    static func pages(_ workout: Workout) -> [String] {
        let stations = workout.stations
        return stations.map(\.id) + (stations.contains { $0.kind != .cardio } ? [finishPage] : [])
    }

    var body: some View {
        let stations = workout.stations
        let ids = Self.pages(workout)
        let current = page.flatMap { id in ids.firstIndex(of: id) } ?? 0
        VStack(spacing: 0) {
            topBar(current: current, count: ids.count)
            GeometryReader { box in
                if box.size.height > 1 {
                    ScrollViewReader { proxy in
                        ScrollView(.vertical) {
                            VStack(spacing: 0) {
                                ForEach(Array(stations.enumerated()), id: \.element.id) { index, station in
                                    filling(box.size.height, station.id) {
                                        stationPage(station, after: Array(stations.dropFirst(index + 1)))
                                    }
                                }
                                if ids.last == Self.finishPage {
                                    filling(box.size.height, Self.finishPage) {
                                        FinishPage(workout: workout, now: now, finish: finish)
                                    }
                                }
                            }
                            .scrollTargetLayout()
                        }
                        .scrollTargetBehavior(.paging)
                        .scrollPosition(id: $scrolled, anchor: .top)
                        .scrollIndicators(.hidden)
                        .onAppear { land(proxy, ids: ids) }
                        .onChange(of: page) { if scrolled != page { land(proxy, ids: ids) } }
                        .onChange(of: box.size.height) { land(proxy, ids: ids) }
                        .onChange(of: scrolled) {
                            if let scrolled, page != scrolled { page = scrolled }
                        }
                    }
                }
            }
            if ids.count > 1 { nextButton(ids: ids, current: current) }
        }
        .overlay(alignment: .trailing) { if ids.count > 1 { rail(ids: ids, current: current) } }
        .overlay(alignment: .bottom) { UndoToast().padding(.bottom, 120) }
        .finishCheck(on: model.finishes)
        .background(Style.background)
        .onAppear {
            if page == nil || !ids.contains(page ?? "") { page = ids.first }
            model.arrive()
        }
        .onChange(of: page) { model.arrive() }
        .onChange(of: stations.map(\.done)) { before, after in
            guard let page, let i = stations.firstIndex(where: { $0.id == page }), stations[i].kind != .cardio,
                  i < before.count, i < after.count, !before[i], after[i] else { return }
            Task {
                try? await Task.sleep(for: .milliseconds(650))
                if self.page == page { go(after: page) }
            }
        }
    }

    /// Put the chosen page at the top of the pager once the pages have a height.
    private func land(_ proxy: ScrollViewProxy, ids: [String]) {
        let target = page.flatMap { ids.contains($0) ? $0 : nil } ?? ids.first
        if page != target { page = target }
        scrolled = target
        if let target { proxy.scrollTo(target, anchor: .top) }
    }

    /// The page `id` with its bars under it, `height` tall whichever of them show.
    private func filling<Page: View>(_ height: CGFloat, _ id: String, @ViewBuilder page: () -> Page) -> some View {
        VStack(spacing: 0) {
            page()
            bars(on: id)
        }
        .frame(height: height)
        .id(id)
    }

    @ViewBuilder
    private func stationPage(_ station: Station, after: [Station]) -> some View {
        if let plan = CardioPlan(station, in: workout) {
            CardioPage(workout: workout, plan: plan, now: now, resting: restPage == station.id,
                       after: after.filter { !$0.done }, next: { go(after: station.id) }, finish: finish)
        } else {
            StationPage(workout: workout, station: station, now: now, resting: restPage == station.id,
                        warmUpSkipped: $warmUpSkipped, swap: swap, skip: { go(after: station.id) })
        }
    }

    /// The page the rest is on: the one it follows while that has a set left, else the one with the next set to do.
    private var restPage: String? {
        guard let rest = model.rest else { return nil }
        if let last = rest.after.flatMap(workout.station(of:)), last.next != nil { return last.id }
        return workout.next.flatMap { workout.station(of: $0.id)?.id }
    }

    private func go(after id: String) {
        let ids = Self.pages(workout)
        guard let i = ids.firstIndex(of: id), i + 1 < ids.count else { return }
        withAnimation(Motion.change) { page = ids[i + 1] }
    }

    @ViewBuilder
    private func topBar(current: Int, count: Int) -> some View {
        HStack(spacing: 10) {
            Button(action: overview) {
                Label(count > 1 ? "\(current + 1)/\(count)" : "Overview", systemImage: "square.grid.2x2")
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
            HeartRateChip().frame(width: count > 1 ? 72 : 116, height: 40, alignment: .trailing)
        }
        .padding(.horizontal, Space.page)
        .padding(.bottom, Space.s)
    }

    /// Time since the first working set, else since the start, as in a workout that starts with cardio.
    private var elapsed: TimeInterval {
        guard let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) else { return 0 }
        if workout.stations.first?.kind == .cardio { return now.timeIntervalSince(start) }
        let first = workout.slots.filter { !$0.isWarmUp }.compactMap { $0.logged?.performedAt }
            .compactMap(Timestamp.date).min()
        return now.timeIntervalSince(first ?? start)
    }

    /// At the foot of the page `id`: the cardio under way on another, and its rest's buttons.
    private func bars(on id: String) -> some View {
        VStack(spacing: 0) {
            if let (plan, step) = model.cardioStep, plan.station.id != id {
                CardioBar(plan: plan, step: step, now: now) {
                    withAnimation(Motion.change) { page = plan.station.id }
                }
                .padding(.top, Space.s)
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if restPage == id {
                RestBar(onAdd: { model.addRest() }, onSkip: { withAnimation(Motion.change) { model.endRest() } })
                    .padding(.top, 12)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(.horizontal, Space.page)
        .animation(Motion.change, value: model.rest != nil)
    }

    /// The next page's name, to tap; the last page keeps its space.
    @ViewBuilder
    private func nextButton(ids: [String], current: Int) -> some View {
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
                    .frame(maxWidth: .infinity, minHeight: 56, maxHeight: 56)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.horizontal, Space.page)
            .identifier(.workoutNext)
        } else {
            Color.clear.frame(height: 56)
        }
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

/// The cardio under way, on every other page: its step's clock or its rest's, and a tap back to it.
private struct CardioBar: View {
    @EnvironmentObject var model: AppModel
    let plan: CardioPlan
    let step: CardioStep
    let now: Date
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: Space.m) {
                Circle().fill(Style.accent).frame(width: 8, height: 8)
                Text(plan.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                Spacer(minLength: 0)
                Text(time).font(.subheadline.weight(.semibold).monospacedDigit())
                Image(systemName: "chevron.up").font(.footnote.weight(.semibold)).foregroundStyle(Style.secondary)
            }
            .foregroundStyle(Style.text)
            .padding(.horizontal, Space.l)
            .frame(height: 48)
            .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .identifier(.cardioBar)
    }

    private var time: String {
        guard let clock = model.cardioClock else { return "" }
        if let rest = model.rest, rest.endsAt == clock.startedAt {
            return "Rest " + CardioFormat.clock(rest.remaining(at: now).rounded(.up))
        }
        return clock.isPaused ? "Paused" : step.reading(after: clock.elapsed(at: now))
    }
}

/// The last page: the workout's time and sets, and Finish.
private struct FinishPage: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let now: Date
    let finish: () -> Void

    var body: some View {
        let allDone = workout.stations.allSatisfy { $0.kind == .warmUp || $0.working.allSatisfy { $0.logged != nil } }
        let working = workout.stations.filter { $0.kind != .warmUp && $0.kind != .cardio }.flatMap(\.working)
        let done = working.filter { $0.logged != nil }
        let volume = done.compactMap { slot -> Double? in
            guard let metrics = slot.logged?.payload.metrics, let reps = metrics["reps"]?.value?.number,
                  let load = metrics["load"]?.value?.number else { return nil }
            return reps * load
        }.reduce(0, +)
        VStack(alignment: .leading, spacing: Space.l) {
            Spacer().frame(height: 40)
            Text(allDone ? "All done" : "Finish").label()
                .foregroundStyle(allDone ? Style.success : Style.tertiary)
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
