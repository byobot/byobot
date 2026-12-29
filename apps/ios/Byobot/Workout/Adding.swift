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
            AddSheet(title: "Add exercise", parts: adding.parts(model.book, workout)) { $0.forEach(add) }
        case .drill:
            AddSheet(title: "Add drill", parts: adding.parts(model.book, workout)) { $0.forEach(add) }
        case .part(let station):
            let plan = workout.cardio.first { $0.station.id == station }
            AddSheet(title: "Add to \(plan?.name ?? "cardio")", parts: [adding.cardio(model.book)]) { picked in
                for item in picked { model.addPart(kind, of: item.id, to: station, in: workout.session.id) }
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
    private func add(_ item: AddItem) {
        let planned = workout.session.id
        let activity = model.book.activity(item.id)
        if adding == .exercise {
            let isCardio = activity?.isCardio == true
            model.add(item.id, targets: isCardio ? ["duration": .exact(1200, unit: "s")] : nil, rounds: isCardio ? 1 : 3, in: planned)
            return
        }
        let timed = activity?.defaultMetrics?.contains("duration") == true
        let target: Metrics = timed ? ["duration": .exact(30, unit: "s")] : ["reps": .exact(10)]
        let warmup = workout.stations.first { $0.kind == .warmup }
        model.add(item.id, to: warmup?.id, at: warmup == nil ? 1 : nil, targets: target, warmup: true, in: planned)
    }
}

extension Adding {
    /// Recent ones first, then the rest that fit the gym you're at, then cardio, which leads a workout of nothing else.
    func parts(_ book: Book, _ workout: Workout) -> [AddPart] {
        let drill = { (a: Activity) in a.tags?.contains("mobility") == true }
        let fits = { (a: Activity) in self == .drill ? drill(a) : !drill(a) && !a.isCardio }
        let here = book.currentLocationId
        var recent: [String] = []
        for effort in book.efforts.reversed() where effort.payload.locationId == nil || effort.payload.locationId == here {
            if !recent.contains(effort.activityId) { recent.append(effort.activityId) }
        }
        let recents = recent.compactMap(book.activity).filter(fits).prefix(5).map { Self.item($0, book) }
        let gym = book.location(here)?.name ?? "this gym"
        let rest = Self.sorted(book.activities.filter { fits($0) && !recent.prefix(5).contains($0.id) }, book)
        let lifts = [AddPart(title: "Recent at \(gym)", items: Array(recents)),
                     AddPart(title: self == .drill ? "Drills" : "Fits \(gym)", items: rest)]
        guard self == .exercise else { return lifts }
        return workout.onlyCardio ? [cardio(book)] + lifts : lifts + [cardio(book)]
    }

    func cardio(_ book: Book) -> AddPart {
        AddPart(title: "Cardio", items: Self.sorted(book.activities.filter(\.isCardio), book))
    }

    /// The ones you have everything for first.
    private static func sorted(_ activities: [Activity], _ book: Book) -> [AddItem] {
        activities.sorted { (book.missing(for: $0).isEmpty ? 0 : 1, $0.name) < (book.missing(for: $1).isEmpty ? 0 : 1, $1.name) }
            .map { item($0, book) }
    }

    private static func item(_ activity: Activity, _ book: Book) -> AddItem {
        let missing = book.missing(for: activity)
        return AddItem(id: activity.id, name: activity.name,
                             detail: missing.isEmpty ? "" : "Needs " + missing.map(book.equipmentName).joined(separator: ", "),
                             available: missing.isEmpty || activity.isCardio)
    }
}
