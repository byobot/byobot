// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// What an add sheet adds: an exercise or some cardio, or a drill to the warm-up.
enum Adding: String, Identifiable {
    case exercise, drill

    var id: String { rawValue }

    func title(_ workout: Workout) -> String {
        switch self {
        case .drill: "Add drill"
        case .exercise: workout.cardio.isEmpty ? "Add exercise" : "Add"
        }
    }

    /// Recent ones first, then the rest that fit the gym you're at. Cardio leads a workout that has some, with the parts
    /// it lacks, and otherwise comes last.
    func parts(_ book: Book, _ workout: Workout) -> [AddSheet.Part] {
        let drill = { (a: Activity) in a.tags?.contains("mobility") == true }
        let fits = { (a: Activity) in self == .drill ? drill(a) : !drill(a) && !a.isCardio }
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
        let sorted = { (activities: [Activity]) in
            activities.map(item).sorted { ($0.available ? 0 : 1, $0.name) < ($1.available ? 0 : 1, $1.name) }
        }
        let rest = sorted(book.activities.filter { fits($0) && !recent.prefix(5).contains($0.id) })
        let lifts = [AddSheet.Part(title: "Recent at \(gym)", items: Array(recents)),
                     AddSheet.Part(title: self == .drill ? "Drills" : "Fits \(gym)", items: rest)]
        guard self == .exercise else { return lifts }
        guard let plan = workout.cardio.first(where: { $0.current != nil }) else {
            return lifts + [AddSheet.Part(title: "Cardio", items: sorted(book.activities.filter(\.isCardio)))]
        }
        return [AddSheet.Part(title: "Cardio", items: CardioAddition.missing(from: plan))] + lifts
    }

    /// Add what you picked: an exercise of three sets or 20 minutes of cardio at the end, a drill to the warm-up, a part
    /// to the cardio.
    @MainActor
    func pick(_ item: AddSheet.Item, _ workout: Workout, _ model: AppModel) {
        let planned = workout.session.id
        switch self {
        case .exercise:
            if let part = CardioAddition(rawValue: item.id), let plan = workout.cardio.first(where: { $0.current != nil }) {
                let first = workout.session.blocks.firstIndex { $0.id == plan.station.id } ?? 0
                model.add(part.main(plan).slot.activityId, at: first + part.position(in: plan) + 1,
                          targets: part.targets(plan), warmup: part.isWarmUp, rounds: part.rounds, in: planned)
            } else if model.book.activity(item.id)?.isCardio == true {
                model.add(item.id, targets: ["duration": .exact(1200, unit: "s")], rounds: 1, in: planned)
            } else {
                model.add(item.id, rounds: 3, in: planned)
            }
        case .drill:
            let timed = model.book.activity(item.id)?.defaultMetrics?.contains("duration") == true
            let target: Metrics = timed ? ["duration": .exact(30, unit: "s")] : ["reps": .exact(10)]
            if let warmUp = workout.stations.first(where: { $0.kind == .warmUp }) {
                model.add(item.id, to: warmUp.id, targets: target, warmup: true, in: planned)
            } else {
                model.add(item.id, at: 1, targets: target, warmup: true, in: planned)
            }
        }
    }
}

/// A part that cardio can have one of: a warm-up, intervals, a steady stretch or a cool-down.
private enum CardioAddition: String, CaseIterable, Hashable {
    case warmUp = "warm_up", intervals, steady, coolDown = "cool_down"

    init(kind: CardioStep.Kind) {
        switch kind {
        case .warmUp: self = .warmUp
        case .coolDown: self = .coolDown
        case .steady: self = .steady
        case .interval: self = .intervals
        }
    }

    /// The parts `plan` lacks. A warm-up only goes before anything's done.
    static func missing(from plan: CardioPlan) -> [AddSheet.Item] {
        let kinds = Set(plan.steps.map { CardioAddition(kind: $0.kind) })
        return allCases.filter { !kinds.contains($0) && ($0 != .warmUp || plan.finished.isEmpty) }
            .map { AddSheet.Item(id: $0.rawValue, name: $0.title(plan), detail: $0.detail(plan)) }
    }

    /// The step its activity and targets come from.
    func main(_ plan: CardioPlan) -> CardioStep {
        plan.steps.first { !$0.slot.isWarmUp } ?? plan.steps[0]
    }

    /// Where it goes among the parts: the warm-up first, the cool-down last, the rest before the cool-down.
    func position(in plan: CardioPlan) -> Int {
        let parts = plan.parts
        switch self {
        case .warmUp: return 0
        case .coolDown: return parts.count
        case .intervals, .steady: return parts.firstIndex { $0.steps[0].kind == .coolDown && !$0.started } ?? parts.count
        }
    }

    private func title(_ plan: CardioPlan) -> String {
        switch self {
        case .warmUp: "Warm-up"
        case .intervals: "Intervals"
        case .steady: main(plan).name
        case .coolDown: "Cool-down"
        }
    }

    private func detail(_ plan: CardioPlan) -> String {
        switch self {
        case .warmUp, .coolDown: "5:00"
        case .intervals: main(plan).meters == nil ? "4 × 2:00 · 1:00 rest" : "4 × 400 m · 1:00 rest"
        case .steady: "20:00"
        }
    }

    var isWarmUp: Bool { self == .warmUp || self == .coolDown }
    var rounds: Int { self == .intervals ? 4 : 1 }

    /// A start to edit from: the main step's pace, incline and heart rate, at an easy length.
    func targets(_ plan: CardioPlan) -> Metrics {
        let main = self.main(plan)
        var out = main.slot.effort.metrics?.filter { ["pace", "incline", "heart_rate"].contains($0.key) } ?? [:]
        switch self {
        case .warmUp, .coolDown:
            out["duration"] = .exact(300, unit: "s")
            out["heart_rate"] = nil
        case .steady:
            out["duration"] = .exact(1200, unit: "s")
        case .intervals:
            if main.meters == nil {
                out["duration"] = .exact(120, unit: "s")
            } else {
                out["distance"] = .exact(400, unit: "m")
            }
            out["rest"] = .exact(60, unit: "s")
        }
        return out
    }
}
