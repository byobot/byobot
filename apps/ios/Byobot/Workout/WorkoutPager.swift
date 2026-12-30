// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Which workout page is showing, or being scrolled to. A swipe changes it once the page has come to rest. Held as a
/// class so a swipe redraws only what names the page.
@MainActor
final class PagerSelection: ObservableObject {
    @Published var id: String?
    /// The pages to scroll, while they are on screen.
    weak var pages: PageScrollController?

    /// Go to the page `id`, as a tap on the next name or the rail does.
    func show(_ id: String?) {
        guard let id, let pages else { return self.id = id }
        if pages.move(to: id) { withAnimation(Motion.change) { self.id = id } }
    }
}

/// The workout one page at a time: swipe up for the next exercise or run, down for the one before, the overview a tap
/// away at the top, and the next page's name at the bottom. A page is as tall as the space between those two, which never
/// changes. Bars that come and go, like the rest's, are part of their page.
struct WorkoutPager: View {
    static let finishPage = "finish"

    @Environment(AppModel.self) var model
    let workout: Workout
    let selection: PagerSelection
    @Binding var warmupSkipped: Bool
    let overview: () -> Void
    let swap: (Swapping) -> Void
    let finish: () -> Void

    /// Every page's id in order.
    static func pages(_ workout: Workout) -> [String] { workout.stations.map(\.id) + [finishPage] }

    var body: some View {
        let stations = workout.stations
        let ids = Self.pages(workout)
        VStack(spacing: 0) {
            PagerTopBar(workout: workout, selection: selection, overview: overview)
            PageScroll(ids: ids, marked: PagerRail.marks(workout), selection: selection) { id in
                WorkoutPage(id: id, model: model, workout: workout, selection: selection, warmupSkipped: $warmupSkipped,
                            swap: swap, next: { go(after: id) })
            }
            .overlay(alignment: .trailing) { PagerRail(workout: workout, selection: selection) }
            PagerFoot(workout: workout, selection: selection, finish: finish)
        }
        .overlay(alignment: .bottom) { UndoToast().padding(.bottom, 120) }
        .finishCheck(on: model.finishes)
        .background(Style.background)
        .onAppear { model.arrive() }
        .onChange(of: ids, initial: true) {
            if !ids.contains(where: { $0 == selection.id }) { selection.show(ids.first) }
        }
        .onChange(of: stations.filter { $0.done && ($0.kind != .cardio || $0.id == stations.last?.id) }.map(\.id)) { before, after in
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
        selection.show(ids[i + 1])
    }
}

/// The count, the clock and the heart rate, redrawn when the page changes. The last page has a picture to share instead.
private struct PagerTopBar: View {
    @Environment(AppModel.self) var model
    let workout: Workout
    @ObservedObject var selection: PagerSelection
    let overview: () -> Void

    var body: some View {
        let stations = workout.stations
        let count = stations.first { $0.id == selection.id ?? stations.first?.id }.flatMap(workout.count)
        HStack(spacing: 10) {
            Button(action: overview) {
                Label(count ?? "Overview", systemImage: "square.grid.2x2")
                    .font(.subheadline.weight(.medium).monospacedDigit())
                    .foregroundStyle(Style.text)
                    .padding(.horizontal, 14)
                    .frame(height: 40)
                    .background(Style.surface, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("All exercises")
            .accessibilityValue(count ?? "")
            .identifier(.workoutOverview)
            Spacer(minLength: 0)
            if selection.id == WorkoutPager.finishPage {
                share
            } else {
                HeartRateChip()
                if let start {
                    TimelineView(.periodic(from: .now, by: 1)) { context in
                        Text(Format.clock(context.date.timeIntervalSince(start))).font(.headline.monospacedDigit())
                            .foregroundStyle(Style.text)
                            .identifier(.workoutElapsed)
                    }
                }
            }
        }
        .padding(.horizontal, Space.page)
        .padding(.bottom, Space.s)
        .onChange(of: selection.id) { model.arrive() }
    }

    @ViewBuilder
    private var share: some View {
        if let session = model.book.activeSession, let start {
            ShareRecap(recap: model.book.recap(workout), name: workout.session.name, turn: model.book.place(of: session),
                       seconds: Date.now.timeIntervalSince(start)) {
                Image(systemName: "square.and.arrow.up")
                    .font(.system(size: 17, weight: .medium))
                    .foregroundStyle(Style.text)
                    .frame(width: 40, height: 40)
                    .background(Style.surface, in: Circle())
            }
        }
    }

    /// When you tapped Start.
    private var start: Date? { model.book.activeSession.flatMap { Timestamp.date($0.startedAt) } }
}

/// The next page's name, to tap, and on the last page Finish.
private struct PagerFoot: View {
    let workout: Workout
    @ObservedObject var selection: PagerSelection
    let finish: () -> Void

    var body: some View {
        let ids = WorkoutPager.pages(workout)
        let current = selection.id.flatMap { id in ids.firstIndex(of: id) } ?? 0
        if current + 1 < ids.count {
            let next = ids[current + 1]
            Button {
                selection.show(next)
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
            FinishBar(workout: workout, show: { selection.show($0) }, finish: finish).frame(height: 56)
        }
    }
}

/// One page's entry on the right-edge rail.
struct RailMark: Equatable {
    let id: String
    let kind: Rail.Mark
}

/// A pill for each exercise and a dot for the warmup and the last page, down the right edge. The pages take the taps on
/// it, so a swipe can start there too.
private struct PagerRail: View {
    let workout: Workout
    @ObservedObject var selection: PagerSelection

    /// The pages with a mark: dots for the warmup and finish, pills for the exercises between.
    static func marks(_ workout: Workout) -> [RailMark] {
        guard !workout.onlyCardio else { return [] }
        return workout.stations.map { RailMark(id: $0.id, kind: $0.kind == .warmup ? .dot : .pill) }
            + [RailMark(id: WorkoutPager.finishPage, kind: .dot)]
    }

    var body: some View {
        let marks = Self.marks(workout)
        let done = Set(workout.stations.filter(\.done).map(\.id))
        GeometryReader { box in
            let rail = Rail(marks: marks.map(\.kind), height: box.size.height)
            VStack(spacing: 0) {
                ForEach(marks, id: \.id) { item in
                    let on = item.id == selection.id ?? marks[0].id
                    mark(item.kind, on: on, done: done.contains(item.id), scale: rail.scale)
                        .frame(width: Space.page)
                        .frame(width: Rail.width, height: rail.step(for: item.kind), alignment: .trailing)
                        .accessibilityElement()
                        .contentShape(.accessibility, Rectangle())
                        .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
                        .accessibilityLabel("Go to \(pagerName(item.id, in: workout))")
                        .accessibilityAction { selection.show(item.id) }
                        .identifier(AccessibilityId.child(.workoutRail, item.id))
                }
            }
            .frame(maxHeight: .infinity)
            .animation(Motion.change, value: selection.id)
            .animation(Motion.change, value: done)
        }
        .frame(width: Rail.width)
        .allowsHitTesting(false)
    }

    @ViewBuilder
    private func mark(_ kind: Rail.Mark, on: Bool, done: Bool, scale: CGFloat) -> some View {
        let fill = on ? Style.accent : (done ? Style.success : Style.past)
        switch kind {
        case .dot:
            let diameter = min(CGFloat(on ? 9 : 7), CGFloat(on ? 12 : 9) * scale)
            Circle().fill(fill).frame(width: diameter, height: diameter)
        case .pill:
            let height = CGFloat(on ? 28 : 22) * scale
            let width = min(CGFloat(on ? 8 : 6), height)
            Capsule().fill(fill).frame(width: width, height: height)
        }
    }
}

private func pagerName(_ id: String, in workout: Workout) -> String {
    guard let station = workout.stations.first(where: { $0.id == id }) else { return "Finish" }
    return WorkoutNames.title(station, in: workout)
}

/// One page with its bars under it.
struct WorkoutPage: View {
    let id: String
    let model: AppModel
    let workout: Workout
    let selection: PagerSelection
    @Binding var warmupSkipped: Bool
    let swap: (Swapping) -> Void
    let next: () -> Void

    var body: some View {
        #if DEBUG
        let _ = selection.pages?.drew()
        #endif
        VStack(spacing: 0) {
            page
            bars
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .environment(model)
        .environmentObject(model.strap)
        .byobotStyle()
    }

    @ViewBuilder
    private var page: some View {
        let stations = workout.stations
        if let place = stations.firstIndex(where: { $0.id == id }) {
            let station = stations[place]
            if let plan = CardioPlan(station, in: workout) {
                CardioPage(workout: workout, plan: plan, resting: restPage == id,
                           after: stations.dropFirst(place + 1).filter { !$0.done }, swap: swap,
                           open: { selection.show($0.id) }, finish: { selection.show(WorkoutPager.finishPage) })
            } else {
                StationPage(workout: workout, station: station, resting: restPage == id, warmupSkipped: $warmupSkipped,
                            swap: swap, skip: next)
            }
        } else {
            FinishPage(workout: workout, selection: selection)
        }
    }

    /// The page the rest is on: the one it follows while that has a set left, else the one with the next set to do.
    private var restPage: String? {
        guard let rest = model.rest else { return nil }
        if let last = rest.after.flatMap(workout.station(of:)), last.next != nil { return last.id }
        return workout.next.flatMap { workout.station(of: $0.id)?.id }
    }

    /// A lift's page has the rest's buttons in its own footer.
    private var restsInBars: Bool {
        guard restPage == id, let station = workout.stations.first(where: { $0.id == id }) else { return false }
        return station.kind == .cardio || station.kind == .warmup
    }

    /// The cardio under way on another page, and the rest's buttons.
    private var bars: some View {
        VStack(spacing: 0) {
            if let (plan, step) = model.cardioStep, plan.station.id != id, id != WorkoutPager.finishPage {
                CardioBar(plan: plan, step: step) { selection.show(plan.station.id) }
                    .padding(.top, Space.s)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if restsInBars {
                RestBar(onAdd: { model.addRest() }, onSkip: { withAnimation(Motion.change) { model.endRest() } })
                    .padding(.top, 12)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(.horizontal, Space.page)
        .animation(Motion.change, value: model.rest != nil)
    }
}

/// The cardio under way, on every other page: its step's clock or its rest's, and a tap back to it.
private struct CardioBar: View {
    @Environment(AppModel.self) var model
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
