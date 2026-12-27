// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Which workout page is showing. Held as a class so a swipe can change it without rebuilding the overview behind.
/// `id` is the page chrome names; it changes once that page has come to rest.
final class PagerSelection: ObservableObject {
    @Published var id: String?
    /// The page a tap or an automatic move asked for, until that page rests.
    var movingTo: String?
    /// The page filling the pager, or nil between two.
    var resting: String?
    /// The pages as they were laid out when it last landed on one.
    var pages: [String] = []

    /// Ask the pager to show `id`, as a tap on the next name or the rail does.
    func show(_ id: String?) {
        movingTo = id == resting ? nil : id
        self.id = id
    }
}

/// The workout one page at a time: swipe up for the next exercise or run, down for the one before, the overview a tap
/// away at the top, and the next page's name at the bottom. A page is as tall as the space between those two, which never
/// changes, so it always comes to rest filling it. Opening a later page waits until that space has a height. Bars that come and go, like the rest's, are part of their page.
struct WorkoutPager: View {
    static let finishPage = "finish"

    @EnvironmentObject var model: AppModel
    let workout: Workout
    let selection: PagerSelection
    @Binding var warmupSkipped: Bool
    let overview: () -> Void
    let swap: (Swapping) -> Void
    let finish: () -> Void

    /// Every page's id in order. Cardio finishes on its own page, so a workout of nothing else has no finish page.
    static func pages(_ workout: Workout) -> [String] {
        let stations = workout.stations
        return stations.map(\.id) + (stations.contains { $0.kind != .cardio } ? [finishPage] : [])
    }

    var body: some View {
        let stations = workout.stations
        let ids = Self.pages(workout)
        VStack(spacing: 0) {
            PagerTopBar(workout: workout, selection: selection, overview: overview)
            GeometryReader { box in
                if box.size.height > 1 {
                    WorkoutPageStack(workout: workout, selection: selection, height: box.size.height,
                                     warmupSkipped: $warmupSkipped, swap: swap, finish: finish,
                                     go: { go(after: $0) })
                }
            }
            if ids.count > 1 { PagerNextButton(workout: workout, selection: selection) }
        }
        .overlay(alignment: .trailing) { if ids.count > 1 { PagerRail(workout: workout, selection: selection) } }
        .overlay(alignment: .bottom) { UndoToast().padding(.bottom, 120) }
        .finishCheck(on: model.finishes)
        .background(Style.background)
        .onAppear { model.arrive() }
        .onChange(of: stations.filter { $0.done && $0.kind != .cardio }.map(\.id)) { before, after in
            guard let page = selection.id, !before.contains(page), after.contains(page) else { return }
            Task {
                try? await Task.sleep(for: .milliseconds(650))
                if selection.id == page { go(after: page) }
            }
        }
    }

    private func go(after id: String) {
        let ids = Self.pages(workout)
        guard let i = ids.firstIndex(of: id), i + 1 < ids.count else { return }
        withAnimation(Motion.change) { selection.show(ids[i + 1]) }
    }
}

/// The count, the clock and the heart rate, redrawn when the page changes.
private struct PagerTopBar: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    @ObservedObject var selection: PagerSelection
    let overview: () -> Void

    var body: some View {
        let ids = WorkoutPager.pages(workout)
        let current = selection.id.flatMap { id in ids.firstIndex(of: id) } ?? 0
        HStack(spacing: 10) {
            Button(action: overview) {
                Label(ids.count > 1 ? "\(current + 1)/\(ids.count)" : "Overview", systemImage: "square.grid.2x2")
                    .font(.subheadline.weight(.medium).monospacedDigit())
                    .foregroundStyle(Style.text)
                    .padding(.horizontal, 14)
                    .frame(height: 40)
                    .background(Style.surface, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("All exercises")
            .identifier(.workoutOverview)
            Spacer(minLength: 0)
            HeartRateChip()
            TimelineView(.periodic(from: .now, by: 1)) { context in
                Text(Format.clock(elapsed(at: context.date))).font(.headline.monospacedDigit()).foregroundStyle(Style.text)
                    .identifier(.workoutElapsed)
            }
        }
        .padding(.horizontal, Space.page)
        .padding(.bottom, Space.s)
        .onChange(of: selection.id) { model.arrive() }
    }

    /// Time since the first working set or cardio step, else since the start, as in a workout of only cardio.
    private func elapsed(at now: Date) -> TimeInterval {
        guard let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) else { return 0 }
        if workout.onlyCardio { return now.timeIntervalSince(start) }
        return now.timeIntervalSince(workout.workBegan(clock: model.cardioClock) ?? start)
    }
}

/// The next page's name, to tap; the last page keeps its space.
private struct PagerNextButton: View {
    let workout: Workout
    @ObservedObject var selection: PagerSelection

    var body: some View {
        let ids = WorkoutPager.pages(workout)
        let current = selection.id.flatMap { id in ids.firstIndex(of: id) } ?? 0
        if current + 1 < ids.count {
            let next = ids[current + 1]
            Button {
                withAnimation(Motion.change) { selection.show(next) }
            } label: {
                Label(pagerName(next, in: workout), systemImage: "arrow.up")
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
}

private struct PagerRail: View {
    let workout: Workout
    @ObservedObject var selection: PagerSelection

    var body: some View {
        let ids = WorkoutPager.pages(workout)
        let current = selection.id.flatMap { id in ids.firstIndex(of: id) } ?? 0
        let stations = workout.stations
        VStack(spacing: 6) {
            ForEach(Array(ids.enumerated()), id: \.element) { index, id in
                let on = index == current
                let done = stations.first { $0.id == id }?.done ?? false
                Button {
                    withAnimation(Motion.change) { selection.show(id) }
                } label: {
                    RoundedRectangle(cornerRadius: 3)
                        .fill(on ? Style.accent : (done ? Style.success : Style.raised))
                        .frame(width: on ? 6 : 4, height: on ? 18 : 10)
                        .frame(width: 16, height: 22)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Go to \(pagerName(id, in: workout))")
            }
        }
        .padding(.trailing, 4)
    }
}

private func pagerName(_ id: String, in workout: Workout) -> String {
    guard let station = workout.stations.first(where: { $0.id == id }) else { return "Finish" }
    return WorkoutNames.title(station, in: workout)
}

/// The paging scroll itself. Scroll position stays local so a swipe does not rewrite the chrome until the page rests.
private struct WorkoutPageStack: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    @ObservedObject var selection: PagerSelection
    let height: CGFloat
    @Binding var warmupSkipped: Bool
    let swap: (Swapping) -> Void
    let finish: () -> Void
    let go: (String) -> Void
    @State private var scrollID: String?

    var body: some View {
        let stations = workout.stations
        let ids = WorkoutPager.pages(workout)
        ScrollViewReader { proxy in
            ScrollView(.vertical) {
                VStack(spacing: 0) {
                    ForEach(Array(stations.enumerated()), id: \.element.id) { index, station in
                        filling(station.id) {
                            stationPage(station, after: Array(stations.dropFirst(index + 1)))
                        }
                    }
                    if ids.last == WorkoutPager.finishPage {
                        filling(WorkoutPager.finishPage) {
                            FinishPage(workout: workout, finish: finish)
                        }
                    }
                }
                .scrollTargetLayout()
            }
            .coordinateSpace(name: "workoutPager")
            .scrollTargetBehavior(.paging)
            .scrollPosition(id: $scrollID, anchor: .top)
            .scrollIndicators(.hidden)
            .onAppear { land(proxy, ids: ids) }
            .onChange(of: height) { land(proxy, ids: ids) }
            .onPreferenceChange(PageTops.self) { tops in
                selection.resting = tops.first { abs($0.value) < 1.5 }?.key
                let pages = tops.sorted { $0.value < $1.value }.map(\.key)
                guard pages == selection.pages || pages.isEmpty else {
                    selection.pages = pages
                    selection.movingTo = selection.id
                    scrollID = nil
                    Task { @MainActor in land(proxy, ids: pages) }
                    return
                }
                guard let id = selection.resting else { return }
                if let movingTo = selection.movingTo {
                    if id == movingTo { selection.movingTo = nil }
                    return
                }
                if selection.id != id { selection.id = id }
            }
        }
        .onChange(of: selection.id) {
            guard let id = selection.id, scrollID != id else { return }
            withAnimation(Motion.change) { scrollID = id }
        }
    }

    /// Put the chosen page, else the first, at the top of the pager at once.
    private func land(_ proxy: ScrollViewProxy, ids: [String]) {
        selection.pages = ids
        selection.show(selection.id.flatMap { ids.contains($0) ? $0 : nil } ?? ids.first)
        scrollID = selection.id
        if let id = selection.id { proxy.scrollTo(id, anchor: .top) }
    }

    /// The page `id` with its bars under it, `height` tall whichever of them show.
    private func filling<Page: View>(_ id: String, @ViewBuilder page: () -> Page) -> some View {
        VStack(spacing: 0) {
            page()
            bars(on: id)
        }
        .frame(height: height)
        .background {
            GeometryReader { box in
                Color.clear.preference(key: PageTops.self,
                                       value: [id: box.frame(in: .named("workoutPager")).minY])
            }
        }
        .id(id)
    }

    @ViewBuilder
    private func stationPage(_ station: Station, after: [Station]) -> some View {
        if let plan = CardioPlan(station, in: workout) {
            CardioPage(workout: workout, plan: plan, resting: restPage == station.id,
                       after: after.filter { !$0.done }, next: { go(station.id) }, finish: finish)
        } else {
            StationPage(workout: workout, station: station, resting: restPage == station.id,
                        warmupSkipped: $warmupSkipped, swap: swap, skip: { go(station.id) })
        }
    }

    /// The page the rest is on: the one it follows while that has a set left, else the one with the next set to do.
    private var restPage: String? {
        guard let rest = model.rest else { return nil }
        if let last = rest.after.flatMap(workout.station(of:)), last.next != nil { return last.id }
        return workout.next.flatMap { workout.station(of: $0.id)?.id }
    }

    /// A lift's page has the rest's buttons in its own footer.
    private func restsInBars(on id: String) -> Bool {
        guard restPage == id, let station = workout.stations.first(where: { $0.id == id }) else { return false }
        return station.kind == .cardio || station.kind == .warmup
    }

    /// At the foot of the page `id`: the cardio under way on another, and its rest's buttons.
    private func bars(on id: String) -> some View {
        VStack(spacing: 0) {
            if let (plan, step) = model.cardioStep, plan.station.id != id {
                CardioBar(plan: plan, step: step) {
                    withAnimation(Motion.change) { selection.show(plan.station.id) }
                }
                .padding(.top, Space.s)
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if restsInBars(on: id) {
                RestBar(onAdd: { model.addRest() }, onSkip: { withAnimation(Motion.change) { model.endRest() } })
                    .padding(.top, 12)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(.horizontal, Space.page)
        .animation(Motion.change, value: model.rest != nil)
    }
}

/// Where each page's top sits in the pager, so chrome can wait until one of them fills it.
private struct PageTops: PreferenceKey {
    static var defaultValue: [String: CGFloat] = [:]
    static func reduce(value: inout [String: CGFloat], nextValue: () -> [String: CGFloat]) {
        value.merge(nextValue(), uniquingKeysWith: { $1 })
    }
}

/// The cardio under way, on every other page: its step's clock or its rest's, and a tap back to it.
private struct CardioBar: View {
    @EnvironmentObject var model: AppModel
    let plan: CardioPlan
    let step: CardioStep
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            TimelineView(.periodic(from: .now, by: 0.25)) { context in
                HStack(spacing: Space.m) {
                    Circle().fill(Style.accent).frame(width: 8, height: 8)
                    Text(plan.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                    Spacer(minLength: 0)
                    Text(time(at: context.date)).font(.subheadline.weight(.semibold).monospacedDigit())
                    Image(systemName: "chevron.up").font(.footnote.weight(.semibold)).foregroundStyle(Style.secondary)
                }
                .foregroundStyle(Style.text)
                .padding(.horizontal, Space.l)
                .frame(height: 48)
                .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
                .contentShape(Rectangle())
            }
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .identifier(.cardioBar)
    }

    private func time(at now: Date) -> String {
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
    let finish: () -> Void

    var body: some View {
        let allDone = workout.stations.allSatisfy { $0.kind == .warmup || $0.working.allSatisfy { $0.logged != nil } }
        let working = workout.stations.filter { $0.kind != .warmup && $0.kind != .cardio }.flatMap(\.working)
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
                StatTile(label: "Sets", value: "\(working.setsDone)", of: "\(working.sets.count)")
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    StatTile(label: "Time", value: Format.clock(elapsed(at: context.date)))
                }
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

    private func elapsed(at now: Date) -> TimeInterval {
        guard let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) else { return 0 }
        return now.timeIntervalSince(start)
    }

    /// `12.4k`, or `850`.
    private static func compact(_ n: Double) -> String {
        n >= 10_000 ? String(format: "%.1fk", n / 1000) : String(Int(n.rounded()))
    }
}
