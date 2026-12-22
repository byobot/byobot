// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A planned session from its overview to its last set: the list of everything in it, and once you start, a page for
/// the warm-up, each exercise and each superset that you swipe between, then a page to finish.
struct WorkoutView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let plannedId: String
    @State private var now = Date()
    @State private var paging = false
    @State private var page: String?
    @State private var swapping: Swapping?
    @State private var adding: Adding?
    @State private var askToSave = false
    @State private var summary: SessionSummary?
    @State private var warmUpSkipped = false
    private let ticker = Timer.publish(every: 0.25, on: .main, in: .common).autoconnect()

    private var planned: PlannedSession? { model.book.plannedSession(plannedId) }
    private var running: Bool { model.book.activeSession?.plannedSessionId == plannedId }

    var body: some View {
        Group {
            if let planned {
                let workout = model.book.workout(planned)
                ZStack {
                    WorkoutOverview(workout: workout, running: running, now: now, warmUpSkipped: warmUpSkipped,
                                    open: open, swap: { swapping = $0 }, add: { adding = $0 },
                                    primary: { primary(workout) })
                    if paging && running {
                        WorkoutPager(workout: workout, page: $page, now: now, warmUpSkipped: $warmUpSkipped,
                                     overview: { withAnimation(Motion.change) { paging = false } },
                                     swap: { swapping = $0 }, add: { adding = $0 }, finish: finish)
                            .transition(.move(edge: .bottom))
                            .zIndex(1)
                    }
                }
            } else {
                ContentUnavailableView("Not in your plan any more", systemImage: "calendar.badge.exclamationmark")
                    .identifier(.workoutMissing)
            }
        }
        .background(Style.background)
        .navigationTitle(paging && running ? "" : (planned?.name ?? "Workout"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(paging && running ? .hidden : .visible, for: .navigationBar)
        .toolbar(.hidden, for: .tabBar)
        .onReceive(ticker) { tick in
            now = tick
            model.tick(now: tick)
        }
        .task(id: running) {
            if running { await model.followWorkout() }
        }
        .sheet(item: $swapping) { item in
            SwapSheet(item: item)
                .environmentObject(model)
        }
        .sheet(item: $adding) { item in
            AddSheet(title: item.title, parts: item.parts(model.book)) { picked in item.pick(picked, model) }
        }
        .saveChangesPrompt(isPresented: $askToSave, planName: planned?.name ?? "this workout",
                           justThisTime: { end(keeping: false) }, save: { end(keeping: true) })
        .sheet(item: $summary, onDismiss: { dismiss() }) { summary in
            NavigationStack { SummaryView(summary: summary, names: { model.book.name(of: $0) }) }
                .byobotStyle()
        }
    }

    /// Open the page for `station`, or the next one to do.
    private func open(_ station: String?) {
        guard running else { return }
        page = station ?? page
        withAnimation(Motion.change) { paging = true }
    }

    /// The overview's big button: start, then go to where you are.
    private func primary(_ workout: Workout) {
        guard let planned else { return }
        if !running {
            guard model.book.activeSession == nil else { return }
            model.start(planned)
            return
        }
        let stations = workout.stations
        let warmUp = stations.first { $0.kind == .warmUp && !$0.done && !warmUpSkipped }
        let next = warmUp ?? stations.first { $0.kind != .warmUp && !$0.done }
        if let next {
            open(next.id)
        } else {
            page = WorkoutPager.finishPage
            withAnimation(Motion.change) { paging = true }
        }
    }

    private func finish() {
        if model.book.changedSinceStart {
            askToSave = true
        } else {
            end(keeping: false)
        }
    }

    private func end(keeping: Bool) {
        guard let planned else { return }
        let workout = model.book.workout(planned)
        let extras = model.book.activeSession.map { model.book.extras(inSession: $0.id) } ?? []
        Task {
            guard let performed = await model.finish(keepChanges: keeping) else { return }
            paging = false
            summary = workout.summary(extras: extras, performed: performed)
        }
    }
}

/// What a swap sheet swaps: an exercise's blocks whole, one exercise of a superset, or a warm-up drill.
struct Swapping: Identifiable {
    /// The blocks or planned efforts `workout swap` names.
    var targets: [String]
    var activityId: String
    /// The activity the workout started with, when it was swapped since.
    var plannedActivityId: String?
    var id: String { targets.joined(separator: ",") }

    /// An exercise whole: its blocks with sets still to do, else all of them.
    static func exercise(_ station: Station) -> Swapping {
        let left = station.blocks.filter { block in station.slots.contains { $0.block.id == block.id && $0.logged == nil } }
        return Swapping(targets: (left.isEmpty ? station.blocks : left).map(\.id),
                        activityId: station.activities.first?.id ?? "",
                        plannedActivityId: station.slots.first?.plannedActivityId)
    }
}

/// What an add sheet adds: an exercise, or a drill to the warm-up.
enum Adding: String, Identifiable {
    case exercise, drill

    var id: String { rawValue }
    var title: String { self == .exercise ? "Add exercise" : "Add drill" }

    /// Recent ones first, then the rest that fit the gym you're at.
    func parts(_ book: Book) -> [AddSheet.Part] {
        let drill = { (a: Activity) in a.tags?.contains("mobility") == true }
        let cardio = { (a: Activity) in a.tags?.contains("cardio") == true }
        let fits = { (a: Activity) in self == .drill ? drill(a) : !drill(a) && !cardio(a) }
        let here = book.currentLocationId
        var recent: [String] = []
        for effort in book.efforts.reversed() where effort.payload.locationId == nil || effort.payload.locationId == here {
            if !recent.contains(effort.activityId) { recent.append(effort.activityId) }
        }
        let item = { (a: Activity) -> AddSheet.Item in
            let missing = a.needs.filter { !(book.gym?.has($0) ?? true) }
            return AddSheet.Item(id: a.id, name: a.name,
                                 detail: missing.isEmpty ? "" : "Needs " + missing.map(Format.words).joined(separator: ", "),
                                 available: missing.isEmpty)
        }
        let recents = recent.compactMap(book.activity).filter(fits).prefix(5).map(item)
        let gym = book.location(here)?.name ?? "this gym"
        let rest = book.activities.filter { fits($0) && !recent.prefix(5).contains($0.id) }
            .map(item)
            .sorted { ($0.available ? 0 : 1, $0.name) < ($1.available ? 0 : 1, $1.name) }
        return [AddSheet.Part(title: "Recent at \(gym)", items: Array(recents)),
                AddSheet.Part(title: self == .drill ? "Drills" : "Fits \(gym)", items: rest)]
    }

    /// Add what you picked to the workout in progress: an exercise of three sets at the end, a drill to the warm-up.
    @MainActor
    func pick(_ item: AddSheet.Item, _ model: AppModel) {
        guard let planned = model.book.plannedSession(model.book.activeSession?.plannedSessionId) else { return }
        let workout = model.book.workout(planned)
        let last = model.book.lastTime(item.id).sets.last
        switch self {
        case .exercise:
            model.add(item.id, targets: last.map { $0.filter { ["reps", "load"].contains($0.key) } }, rounds: 3)
        case .drill:
            let timed = model.book.activity(item.id)?.defaultMetrics?.contains("duration") == true
            let target: Metrics = timed ? ["duration": .exact(30, unit: "s")] : ["reps": .exact(10)]
            if let warmUp = workout.stations.first(where: { $0.kind == .warmUp }) {
                model.add(item.id, to: warmUp.id, targets: target, warmup: true)
            } else {
                model.add(item.id, at: 1, targets: target, warmup: true)
            }
        }
    }
}
