// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// What an add sheet adds: an exercise or some cardio, or a drill to the warmup.
enum Adding: String, Identifiable {
    case exercise, drill

    var id: String { rawValue }

    func title(_ workout: Workout) -> String {
        switch self {
        case .drill: "Add drill"
        case .exercise: workout.cardio.isEmpty ? "Add exercise" : "Add"
        }
    }

    /// Recent ones first, then the rest that fit the gym you're at. Cardio leads a workout that has some still to do,
    /// after the parts it lacks, and otherwise comes last.
    func parts(_ book: Book, _ workout: Workout) -> [AddSheet.Part] {
        let drill = { (a: Activity) in a.tags?.contains("mobility") == true }
        let fits = { (a: Activity) in self == .drill ? drill(a) : !drill(a) && !a.isCardio }
        let here = book.currentLocationId
        var recent: [String] = []
        for effort in book.efforts.reversed() where effort.payload.locationId == nil || effort.payload.locationId == here {
            if !recent.contains(effort.activityId) { recent.append(effort.activityId) }
        }
        let missing = { (a: Activity) in a.needs.filter { !(book.gym?.has($0) ?? true) } }
        let item = { (a: Activity) -> AddSheet.Item in
            let missing = missing(a)
            return AddSheet.Item(id: a.id, name: a.name,
                                 detail: missing.isEmpty ? "" : "Needs " + missing.map(Format.words).joined(separator: ", "),
                                 available: missing.isEmpty || a.isCardio)
        }
        let recents = recent.compactMap(book.activity).filter(fits).prefix(5).map(item)
        let gym = book.location(here)?.name ?? "this gym"
        let sorted = { (activities: [Activity]) in
            activities.sorted { (missing($0).isEmpty ? 0 : 1, $0.name) < (missing($1).isEmpty ? 0 : 1, $1.name) }.map(item)
        }
        let rest = sorted(book.activities.filter { fits($0) && !recent.prefix(5).contains($0.id) })
        let lifts = [AddSheet.Part(title: "Recent at \(gym)", items: Array(recents)),
                     AddSheet.Part(title: self == .drill ? "Drills" : "Fits \(gym)", items: rest)]
        guard self == .exercise else { return lifts }
        let cardio = AddSheet.Part(title: "Cardio", items: sorted(book.activities.filter(\.isCardio)))
        guard let plan = Self.cardioLeft(workout) else { return lifts + [cardio] }
        return [AddSheet.Part(title: plan.name, items: CardioAddition.missing(from: plan)), cardio] + lifts
    }

    /// The cardio with a step still to do.
    private static func cardioLeft(_ workout: Workout) -> CardioPlan? { workout.cardio.first { $0.current != nil } }

    /// Add what you picked: an exercise of three sets or 20 minutes of cardio at the end, a drill to the warmup, a part
    /// to the cardio. A workout of only cardio still ends with its cool-down.
    @MainActor
    func pick(_ item: AddSheet.Item, _ workout: Workout, _ model: AppModel) {
        let planned = workout.session.id
        switch self {
        case .exercise:
            let plan = Self.cardioLeft(workout)
            if let plan, let part = CardioAddition(rawValue: item.id) {
                let first = workout.session.blocks.firstIndex { $0.id == plan.station.id } ?? 0
                model.add(plan.main.slot.activityId, at: first + part.position(in: plan) + 1,
                          targets: part.targets(plan), warmup: part.isWarmup, rounds: part.rounds, in: planned)
            } else if model.book.activity(item.id)?.isCardio == true {
                var targets = plan.map { $0.main.slot.activityId == item.id ? $0.held : [:] } ?? [:]
                targets["duration"] = .exact(1200, unit: "s")
                model.add(item.id, at: plan.flatMap { workout.onlyCardio ? $0.beforeCoolDown + 1 : nil }, targets: targets,
                          rounds: 1, in: planned)
            } else {
                model.add(item.id, rounds: 3, in: planned)
            }
        case .drill:
            let timed = model.book.activity(item.id)?.defaultMetrics?.contains("duration") == true
            let target: Metrics = timed ? ["duration": .exact(30, unit: "s")] : ["reps": .exact(10)]
            if let warmup = workout.stations.first(where: { $0.kind == .warmup }) {
                model.add(item.id, to: warmup.id, targets: target, warmup: true, in: planned)
            } else {
                model.add(item.id, at: 1, targets: target, warmup: true, in: planned)
            }
        }
    }
}

private extension CardioPlan {
    /// The step that more of the same takes its activity and targets from.
    var main: CardioStep { steps.first { !$0.slot.isWarmup } ?? steps[0] }

    /// The main step's pace, incline and heart rate.
    var held: Metrics {
        main.slot.effort.metrics?.filter { ["pace", "incline", "heart_rate"].contains($0.key) } ?? [:]
    }

    /// Where among its parts one goes to come before a cool-down not begun, else the end.
    var beforeCoolDown: Int { parts.firstIndex { $0.steps[0].kind == .coolDown && !$0.started } ?? parts.count }
}

/// A part that cardio can have one of: a warmup, intervals or a cool-down.
private enum CardioAddition: String, CaseIterable, Hashable {
    case warmup, intervals, coolDown = "cool_down"

    init?(kind: CardioStep.Kind) {
        switch kind {
        case .warmup: self = .warmup
        case .coolDown: self = .coolDown
        case .interval: self = .intervals
        case .steady: return nil
        }
    }

    /// The parts `plan` lacks. A warmup only goes before anything's done.
    static func missing(from plan: CardioPlan) -> [AddSheet.Item] {
        let kinds = Set(plan.steps.compactMap { CardioAddition(kind: $0.kind) })
        return allCases.filter { !kinds.contains($0) && ($0 != .warmup || plan.finished.isEmpty) }
            .map { AddSheet.Item(id: $0.rawValue, name: $0.title, detail: $0.detail(plan)) }
    }

    /// Where it goes among the parts: the warmup first, the cool-down last, intervals before the cool-down.
    func position(in plan: CardioPlan) -> Int {
        switch self {
        case .warmup: 0
        case .coolDown: plan.parts.count
        case .intervals: plan.beforeCoolDown
        }
    }

    private var title: String {
        switch self {
        case .warmup: "Warmup"
        case .intervals: "Intervals"
        case .coolDown: "Cool-down"
        }
    }

    private func detail(_ plan: CardioPlan) -> String {
        switch self {
        case .warmup, .coolDown: "5:00"
        case .intervals: plan.main.meters == nil ? "4 × 2:00 · 1:00 rest" : "4 × 400 m · 1:00 rest"
        }
    }

    var isWarmup: Bool { self == .warmup || self == .coolDown }
    var rounds: Int { self == .intervals ? 4 : 1 }

    /// A start to edit from: what the main step holds, at an easy length.
    func targets(_ plan: CardioPlan) -> Metrics {
        var out = plan.held
        switch self {
        case .warmup, .coolDown:
            out["duration"] = .exact(300, unit: "s")
            out["heart_rate"] = nil
        case .intervals:
            if plan.main.meters == nil {
                out["duration"] = .exact(120, unit: "s")
            } else {
                out["distance"] = .exact(400, unit: "m")
            }
            out["rest"] = .exact(60, unit: "s")
        }
        return out
    }
}
