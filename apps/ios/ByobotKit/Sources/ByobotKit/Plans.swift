// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public typealias Plan = Record<PlanPayload>

extension Record where Payload == PlanPayload {
    public var workouts: [PlanWorkout] { payload.workouts ?? [] }
    /// Weights go up once they're earned, unless the plan repeats them.
    public var raisesWeights: Bool { payload.weights != .repeat }
}

extension PlanPayload {
    /// Change the workout `id`, if it's still there.
    public mutating func change(_ id: String, _ edit: (inout PlanWorkout) -> Void) {
        guard let i = workouts?.firstIndex(where: { $0.id == id }) else { return }
        edit(&workouts![i])
    }

    /// Have `workout` on `day` in place of what's there. One it already has is then on both days.
    public mutating func put(_ workout: PlanWorkout, on day: Weekday) {
        var all = workouts ?? []
        for i in all.indices { all[i].days.removeAll { $0 == day } }
        if let i = all.firstIndex(where: { $0.id == workout.id }) {
            all[i].days = Set(all[i].days + [day]).inOrder
        } else {
            var new = workout
            new.days = [day]
            all.append(new)
        }
        workouts = all.filter { !$0.days.isEmpty }
    }

    /// Only train on `days`: a workout with none of them goes.
    public mutating func keep(_ days: Set<Weekday>) {
        for i in (workouts ?? []).indices { workouts![i].days.removeAll { !days.contains($0) } }
        workouts?.removeAll { $0.days.isEmpty }
    }
}

extension PlanWorkout {
    /// A new workout with nothing in it yet.
    public init(name: String, days: Set<Weekday>) {
        self.init(id: UUID().uuidString.lowercased(), name: name, days: days.inOrder, blocks: [])
    }

    /// The same workout under a name of its own, with ids of its own.
    public func copy(name: String) -> PlanWorkout {
        let part = { UUID().uuidString.lowercased() }
        var copy = self
        (copy.id, copy.name) = (part(), name)
        copy.blocks = blocks.map { block in
            var block = block
            block.id = part()
            for i in block.efforts.indices { block.efforts[i].id = part() }
            return block
        }
        return copy
    }
}

extension Block {
    /// What a plan leaves to the week it's done in.
    private static let weights: Set<String> = ["load", "assistance", "pct_of_1rm"]

    var unweighted: Block {
        var block = self
        for i in block.efforts.indices {
            let asks = (block.efforts[i].metrics ?? [:]).filter { !Self.weights.contains($0.key) }
            block.efforts[i].metrics = asks.isEmpty ? nil : asks
        }
        return block
    }
}

extension Set<Weekday> {
    /// Monday first.
    public var inOrder: [Weekday] { sorted { $0.number < $1.number } }
}

extension Weekday {
    /// 0 for Monday to 6 for Sunday.
    public var number: Int { Self.allCases.firstIndex(of: self) ?? Self.allCases.count }

    /// `Monday`.
    public var name: String { rawValue.capitalized }
}

extension [Weekday] {
    /// `Monday`, or `Mon, Thu`.
    public var short: String { count == 1 ? self[0].name : map { String($0.name.prefix(3)) }.joined(separator: ", ") }
}

/// A workout of a plan. `id` stands beside the ids of the days it's done on.
public struct PlanPlace: Hashable, Sendable {
    public var plan: String
    public var workout: String

    public init(plan: String, workout: String) {
        self.plan = plan
        self.workout = workout
    }

    public init?(id: String) {
        guard let slash = id.firstIndex(of: "/") else { return nil }
        self.init(plan: String(id[..<slash]), workout: String(id[id.index(after: slash)...]))
    }

    public var id: String { "\(plan)/\(workout)" }
}

/// What the core says of a planned day beside its workout.
public struct PlanDay: Equatable, Sendable {
    /// The plan's workout it is; nil for a day outside a plan, such as a race.
    public var place: PlanPlace?
    /// The date the plan has it on, once it moved.
    public var movedFrom: String?
    /// It was moved, skipped or changed for this week alone.
    public var changed = false
    /// By planned effort.
    public var weights: [String: NextWeight] = [:]

    public init(place: PlanPlace? = nil, movedFrom: String? = nil, changed: Bool = false, weights: [String: NextWeight] = [:]) {
        self.place = place
        self.movedFrom = movedFrom
        self.changed = changed
        self.weights = weights
    }
}

/// The weight an exercise asks for: why it's that, each set, and the sets it came from.
public struct NextWeight: Decodable, Equatable, Sendable {
    public var why: String
    public var sets: [Metrics]
    public var last: LastTime?

    public var raised: Bool { why == "raised" }

    public init(why: String, sets: [Metrics], last: LastTime? = nil) {
        self.why = why
        self.sets = sets
        self.last = last
    }

    private struct Last: Decodable {
        var date: String?
        var locationId: String?
        var sets: [Done]

        enum CodingKeys: String, CodingKey {
            case date, sets
            case locationId = "location_id"
        }
    }

    /// Reps and reps in reserve come as bare numbers.
    private struct Done: Decodable {
        var reps: Double?
        var load: Measure?
        var assistance: Measure?
        var rir: Double?

        var metrics: Metrics {
            ["reps": reps.map { Measure.exact($0) }, "load": load, "assistance": assistance, "rir": rir.map { Measure.exact($0) }]
                .compactMapValues { $0 }
        }
    }

    private enum CodingKeys: String, CodingKey { case why, sets, last }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        why = try c.decode(String.self, forKey: .why)
        sets = try c.decodeIfPresent([Done].self, forKey: .sets)?.map(\.metrics) ?? []
        last = try c.decodeIfPresent(Last.self, forKey: .last).map {
            LastTime(sets: $0.sets.map(\.metrics), locationId: $0.locationId, date: $0.date)
        }
    }
}

/// `plan now`: the days laid out and which plan is followed from when.
struct PlanNow: Decodable {
    struct Day: Decodable {
        var session: PlannedSession
        var plan: PlanDay

        enum CodingKeys: String, CodingKey {
            case id, blocks, changed
            case planId = "plan_id"
            case workoutId = "workout_id"
            case movedFrom = "moved_from"
        }

        private struct Weighed: Decodable {
            struct Effort: Decodable {
                var id: String
                var weight: NextWeight?
            }
            var efforts: [Effort]
        }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            session = PlannedSession(id: try c.decode(String.self, forKey: .id), payload: try PlannedSessionPayload(from: decoder))
            let planId = try c.decodeIfPresent(String.self, forKey: .planId)
            let workoutId = try c.decodeIfPresent(String.self, forKey: .workoutId)
            let weighed = try c.decode([Weighed].self, forKey: .blocks).flatMap(\.efforts)
            plan = PlanDay(place: planId.flatMap { plan in workoutId.map { PlanPlace(plan: plan, workout: $0) } },
                           movedFrom: try c.decodeIfPresent(String.self, forKey: .movedFrom),
                           changed: try c.decodeIfPresent(Bool.self, forKey: .changed) ?? false,
                           weights: Dictionary(weighed.compactMap { e in e.weight.map { (e.id, $0) } },
                                               uniquingKeysWith: { a, _ in a }))
        }
    }

    struct Followed: Decodable { var id: String }

    /// The one followed today.
    var plan: Followed?
    var followed: [FollowedPlan]
    var days: [Readable<Day>]
}

/// A plan while you follow it: from a day on, through `until` when something else comes after.
public struct Following: Equatable, Sendable {
    public var plan: Plan
    public var from: String
    public var until: String?

    /// `since Nov 2`, `until Jan 3` or `from Jan 4`, or `Jan 4 – 10` for a while that's past or to come.
    public func period(today: String = LocalDate.today()) -> String {
        if let until {
            return from <= today && until >= today ? "until \(PastDay.short(until, today: today))" : LocalDate.range(from, until)
        }
        return "\(from > today ? "from" : "since") \(PastDay.short(from, today: today))"
    }
}

extension Book {
    public func plan(_ id: String?) -> Plan? {
        id.flatMap { id in plans.first { $0.id == id } }
    }

    /// The plan followed on `date`, else the next one to come.
    public func following(on date: String) -> Following? {
        let now = followed.lastIndex { $0.from <= date }
        let coming = followed.indices.first { followed[$0].from > date && plan(followed[$0].planId) != nil }
        return now.flatMap(following(at:)) ?? coming.flatMap(following(at:))
    }

    /// The last time `plan` was followed, or will be.
    public func lastFollowed(_ plan: String) -> Following? {
        followed.lastIndex { $0.planId == plan }.flatMap(following(at:))
    }

    /// What you follow after what you follow on `date`.
    public func next(after date: String) -> Following? {
        let now = max(date, following(on: date)?.from ?? date)
        return followed.indices.first { followed[$0].from > now && plan(followed[$0].planId) != nil }.flatMap(following(at:))
    }

    /// What to call a plan of so many days before you name it: `3-day plan`, or `3-day plan 2` with one already there.
    public func planName(days: Int, besides id: String? = nil) -> String {
        let name = "\(days)-day plan"
        let taken = Set(plans.filter { $0.id != id }.map(\.payload.name))
        guard taken.contains(name) else { return name }
        return (2...).lazy.map { "\(name) \($0)" }.first { !taken.contains($0) } ?? name
    }

    private func following(at index: Int) -> Following? {
        guard let plan = plan(followed[index].planId) else { return nil }
        let after = followed.indices.contains(index + 1) ? LocalDate.date(followed[index + 1].from) : nil
        return Following(plan: plan, from: followed[index].from, until: after.map { LocalDate.adding(days: -1, to: $0) })
    }

    /// The workout as `place`'s plan has it, for every week.
    public func workout(at place: PlanPlace) -> Workout? {
        plan(place.plan)?.workouts.first { $0.id == place.workout }.map { workout($0, in: place.plan) }
    }

    /// A workout of `plan`, or of one that isn't made yet.
    public func workout(_ workout: PlanWorkout, in plan: String = "") -> Workout {
        let place = PlanPlace(plan: plan, workout: workout.id)
        let session = PlannedSessionPayload(time: RecordTime(start: ""), name: workout.name, locationId: workout.locationId,
                                            blocks: workout.blocks)
        return Workout(session: PlannedSession(id: place.id, payload: session), place: place, library: activities)
    }

    /// The plan's workout or the planned session `id` names.
    public func workout(_ id: String) -> Workout? {
        plannedSession(id).map { workout($0) } ?? PlanPlace(id: id).flatMap(workout(at:))
    }

    /// The plan's week in order: each day with the workout on it.
    public func week(of plan: Plan) -> [PlanWeekday] {
        Weekday.allCases.flatMap { day in
            plan.workouts.filter { $0.days.contains(day) }.compactMap { workout in
                self.workout(at: PlanPlace(plan: plan.id, workout: workout.id)).map { PlanWeekday(day: day, workout: $0) }
            }
        }
    }

    /// What the workout in progress changed that its plan could keep. Weights and notes aren't among them.
    public func changesToPlan(_ planned: PlannedSession) -> [PlanChange] {
        guard activeSession?.plannedSessionId == planned.id, let inPlan else { return [] }
        return PlanChange.between(inPlan, planned.blocks, name: name(of:)) { activity($0)?.isCardio == true }
    }
}

/// One workout of a plan's week, on one of its days.
public struct PlanWeekday: Identifiable, Sendable {
    public var day: Weekday
    public var workout: Workout
    public var id: String { "\(day.rawValue)/\(workout.session.id)" }
}

extension Sequence where Element == PlanWeekday {
    /// `5 days · 51 sets · 2 cardio days`.
    public var size: String {
        let all = Array(self)
        let days = Set(all.map(\.day)).count
        let sets = all.reduce(0) { $0 + $1.workout.sets.total }
        let cardio = all.filter(\.workout.onlyCardio).count
        let count = { (n: Int, noun: String) in n == 0 ? nil : "\(n) \(noun)\(n == 1 ? "" : "s")" }
        return [count(days, "day"), count(sets, "set"), count(cardio, "cardio day")].compactMap { $0 }.joined(separator: " · ")
    }

    /// Each muscle's sets in a week.
    public var setsPerMuscle: [String: Double] {
        reduce(into: [:]) { out, day in out.merge(day.workout.setsPerMuscle, uniquingKeysWith: +) }
    }
}

extension Workout {
    /// Its working sets by muscle: one for each a set mainly works and a half for each it helps. Cardio has none.
    public var setsPerMuscle: [String: Double] {
        var out: [String: Double] = [:]
        for set in stations.filter({ $0.kind != .warmup && $0.kind != .cardio }).flatMap(\.working.sets) {
            guard let targets = activity(set[0].activityId)?.targets else { continue }
            for muscle in targets.main ?? [] { out[muscle, default: 0] += 1 }
            for muscle in targets.synergists ?? [] { out[muscle, default: 0] += 0.5 }
        }
        return out
    }

    /// `15 sets`, or about how long it takes when it's all cardio.
    public var amount: String {
        let sets = self.sets.total
        if sets > 0 { return "\(sets) set\(sets == 1 ? "" : "s")" }
        return cardioTime.flatMap { $0 > 0 ? CardioFormat.duration($0) : nil } ?? ""
    }

    /// Its exercises and its cardio by name, without the warmup's drills: `Outdoor Run 6 × 800 m, Goblet Squat`.
    public var contents: String {
        stations.filter { $0.kind != .warmup }.flatMap { station -> [String] in
            guard let plan = CardioPlan(station, in: self) else { return station.activities.map { name($0.id) } }
            return [plan.steps.contains(where: \.isInterval) ? "\(plan.name) \(plan.amount)" : plan.name]
        }
        .joined(separator: ", ")
    }
}

/// One difference between a workout as you did it and as its plan has it.
public struct PlanChange: Identifiable, Equatable, Sendable {
    public var name: String
    /// `4 → 5 sets`, `20:00 → 6 × 2:00`, `barbell → dumbbell`, `added` or `removed`.
    public var detail: String
    public var id: String { "\(name) \(detail)" }

    /// Each exercise's change in the order they're done, then whether they moved. A swap is one exercise fully taking
    /// another's place.
    static func between(_ before: [Block], _ after: [Block], name: (String) -> String,
                        isCardio: (String) -> Bool = { _ in false }) -> [PlanChange] {
        let was = Lifted(before), now = Lifted(after)
        var swaps: [String: String] = [:]
        for id in now.order {
            guard let old = was.efforts[id]?.activityId, let new = now.efforts[id]?.activityId,
                  !now.activities.contains(old), !was.activities.contains(new), swaps[new] == nil,
                  !swaps.values.contains(old) else { continue }
            swaps[new] = old
        }
        var out: [PlanChange] = []
        for activity in now.activities {
            let before = swaps[activity] ?? activity
            guard let old = was.sets[before] else {
                out.append(PlanChange(name: name(activity), detail: "added"))
                continue
            }
            var title = name(activity)
            var details: [String] = []
            if before != activity {
                let swap = Self.swap(name(before), name(activity))
                title = swap.name
                details.append(swap.detail)
            }
            if isCardio(activity) {
                details += lengths(was.lengths[before] ?? [], now.lengths[activity] ?? [])
                details += targets(was, now, of: activity, isCardio: true)
                if !details.isEmpty { out.append(PlanChange(name: title, detail: details.joined(separator: ", "))) }
                continue
            }
            let new = now.sets[activity] ?? Lifted.Count()
            if old.working != new.working { details.append("\(old.working) → \(new.working) sets") }
            if old.warmup != new.warmup { details.append("\(old.warmup) → \(new.warmup) warmup sets") }
            details += targets(was, now, of: activity)
            if !details.isEmpty { out.append(PlanChange(name: title, detail: details.joined(separator: ", "))) }
        }
        let kept = Set(now.activities.map { swaps[$0] ?? $0 })
        out += was.activities.filter { !kept.contains($0) }.map { PlanChange(name: name($0), detail: "removed") }
        let common = Set(was.order).intersection(now.order)
        if was.order.filter(common.contains) != now.order.filter(common.contains) {
            out.append(PlanChange(name: "Order", detail: "changed"))
        }
        return out
    }

    /// `Romanian Deadlift` and `barbell → dumbbell`, or the first name and `→ Leg Press` when they share no ending.
    private static func swap(_ old: String, _ new: String) -> (name: String, detail: String) {
        let a = old.split(separator: " "), b = new.split(separator: " ")
        let shared = zip(a.reversed(), b.reversed()).prefix { $0 == $1 }.count
        guard shared > 0, shared < a.count, shared < b.count else { return (old, "→ \(new)") }
        let start = { (words: [Substring]) in words.dropLast(shared).joined(separator: " ").lowercased() }
        return (a.suffix(shared).joined(separator: " "), "\(start(a)) → \(start(b))")
    }

    /// The parts of some cardio that aren't in both: `20:00 → 6 × 2:00`, or `5:00 warmup added`.
    private static func lengths(_ old: [String], _ new: [String]) -> [String] {
        var gone = old, here: [String] = []
        for part in new {
            if let same = gone.firstIndex(of: part) { gone.remove(at: same) } else { here.append(part) }
        }
        let texts = [gone, here].map { $0.joined(separator: " + ") }
        if gone.isEmpty { return here.isEmpty ? [] : [texts[1] + " added"] }
        return [here.isEmpty ? texts[0] + " removed" : texts.joined(separator: " → ")]
    }

    /// The targets that differ on `activity`'s efforts, each once: `5–8 → 3–5 reps` or `2 → 3 min rest`.
    private static func targets(_ was: Lifted, _ now: Lifted, of activity: String, isCardio: Bool = false) -> [String] {
        var out: [String] = []
        for id in now.order {
            guard let old = was.efforts[id], let new = now.efforts[id], new.activityId == activity,
                  old.activityId == activity else { continue }
            let before = old.metrics ?? [:], after = new.metrics ?? [:]
            let isTarget = before["distance"] != nil && after["distance"] != nil
            let length: Set = isCardio ? isTarget ? ["distance"] : ["distance", "duration"] : []
            for code in MetricRegistry.sorted(Set(before.keys).union(after.keys).subtracting(length)) where before[code] != after[code] {
                if code == "rir" {
                    let feel = { (m: Measure?) in
                        EffortScale.feel.choice(for: m?.startingNumber ?? 1).map { $0.title.lowercased() } ?? ""
                    }
                    let text = "\(feel(before[code])) → \(feel(after[code]))"
                    if feel(before[code]) != feel(after[code]), !out.contains(text) { out.append(text) }
                    continue
                }
                let noun = code == "reps" || code == "rest" ? " \(code)" : " \(MetricSpec.label(for: code).lowercased())"
                let text = "\(before[code]?.display ?? "none") → \(after[code]?.display ?? "none")\(noun)"
                if !out.contains(text) { out.append(text) }
            }
        }
        return out
    }

    /// Blocks by exercise, without the weights a plan leaves out.
    private struct Lifted {
        struct Count {
            var working = 0
            var warmup = 0
        }

        /// By id, each with the rest of its block when it has none of its own.
        var efforts: [String: PlannedEffort] = [:]
        var order: [String] = []
        var activities: [String] = []
        var sets: [String: Count] = [:]
        /// Each part of some cardio, such as `6 × 800 m` and `5:00 warmup`.
        var lengths: [String: [String]] = [:]

        init(_ blocks: [Block]) {
            for block in blocks {
                for effort in block.efforts {
                    var effort = effort
                    var metrics = effort.metrics ?? [:]
                    for weight in ["load", "assistance", "pct_of_1rm"] { metrics[weight] = nil }
                    if metrics["rest"] == nil { metrics["rest"] = block.metrics?["rest"] }
                    effort.metrics = metrics
                    efforts[effort.id] = effort
                    order.append(effort.id)
                    if !activities.contains(effort.activityId) { activities.append(effort.activityId) }
                    let rounds = effort.side == .right ? 0 : max(1, block.rounds ?? 1)
                    let length = metrics["distance"]?.display ?? metrics["duration"]?.seconds.map(CardioFormat.clock) ?? "any time"
                    lengths[effort.activityId, default: []].append(
                        (rounds > 1 ? "\(rounds) × " : "") + length + (effort.warmup == true ? " warmup" : ""))
                    if effort.warmup == true {
                        sets[effort.activityId, default: Count()].warmup += rounds
                    } else {
                        sets[effort.activityId, default: Count()].working += rounds
                    }
                }
            }
        }
    }
}
