// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// What an add sheet adds: exercises or cardio, a drill to the warmup, or a part to the cardio `of` a page.
enum Adding: Hashable, Identifiable {
    case exercise, drill, part(of: String)

    var id: Self { self }
}

/// Everything you can add to `workout`, to pick from.
struct AddingSheet: View {
    @Environment(AppModel.self) var model
    let adding: Adding
    let workout: Workout
    @State private var kind = CardioPart.Kind.warmup

    var body: some View {
        switch adding {
        case .exercise:
            AddSheet(title: "Add exercise", groups: model.book.exercises(cardioFirst: workout.onlyCardio)) { $0.forEach(add) }
        case .drill:
            AddSheet(title: "Add drill", groups: [model.book.drills]) { $0.forEach(add) }
        case .part(let station):
            let plan = workout.cardio.first { $0.station.id == station }
            AddSheet(title: "Add to \(plan?.name ?? "cardio")", groups: [model.book.cardio]) { picked in
                for activity in picked { model.addPart(kind, of: activity.id, to: station, in: workout.session.id) }
            } top: { _ in
                KindSwitch(kind: kind, allowed: { $0 != .warmup || allowsWarmup(plan) }) { kind = $0 }
                    .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
            }
            .onAppear { kind = suggested(plan) }
        }
    }

    /// A warmup only goes before work that hasn't begun.
    private func allowsWarmup(_ plan: CardioPlan?) -> Bool {
        let timing = workout.running ? model.cardioClock?.slotId : nil
        return plan?.steps.contains { !$0.slot.isWarmup && ($0.slot.logged != nil || $0.id == timing) } == false
    }

    /// The first of a warmup, a cooldown and intervals that it lacks.
    private func suggested(_ plan: CardioPlan?) -> CardioPart.Kind {
        let has = Set(plan?.parts.map(\.kind) ?? [])
        return [.warmup, .cooldown, .intervals].first { !has.contains($0) && ($0 != .warmup || allowsWarmup(plan)) } ?? .steady
    }

    /// An exercise of three sets or 20 minutes of cardio goes at the end, a drill in the warmup.
    private func add(_ activity: Activity) {
        let planned = workout.session.id
        if adding == .exercise {
            model.add(activity.id, targets: activity.isCardio ? ["duration": .exact(1200, unit: "s")] : nil,
                      rounds: activity.isCardio ? 1 : 3, in: planned)
            return
        }
        let timed = activity.defaultMetrics?.contains("duration") == true
        let target: Metrics = timed ? ["duration": .exact(30, unit: "s")] : ["reps": .exact(10)]
        let warmup = workout.stations.first { $0.kind == .warmup }
        model.add(activity.id, to: warmup?.id, at: warmup == nil ? 1 : nil, targets: target, warmup: true, in: planned)
    }
}
