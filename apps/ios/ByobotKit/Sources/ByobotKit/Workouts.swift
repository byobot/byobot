// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// A workout you can start: your plan's, one you finished, or a simple one to begin with.
public struct KnownWorkout: Equatable, Hashable, Identifiable, Sendable {
    public enum Kind: Hashable, Sendable {
        /// The planned session it is.
        case planned(String)
        /// The session you did.
        case done(String)
        /// The starter with this id.
        case starter(String)
    }

    public var kind: Kind
    public var name: String
    /// The exercises in it, or how far and how long the cardio went.
    public var detail: String
    /// What you do in it after the warmup, in order.
    public var activityIds: [String]
    /// The day it is planned for, or the day you did it.
    public var day: String?

    public var id: String {
        switch kind {
        case .planned(let id), .done(let id), .starter(let id): id
        }
    }

    public var isPlanned: Bool {
        if case .planned = kind { return true }
        return false
    }

    /// `Tomorrow`, `Tuesday`, `Last done Wednesday` or `Last done Dec 15`. Nil for a starter.
    public func label(today: String = LocalDate.today()) -> String? {
        isPlanned ? when(today: today) : named(today).map { "Last done \($0)" }
    }

    /// `Tomorrow`, `Yesterday`, `Wednesday` or `Dec 15`. Nil for a starter.
    public func when(today: String = LocalDate.today()) -> String? {
        named(today).map { $0.prefix(1).uppercased() + $0.dropFirst() }
    }

    private func named(_ today: String) -> String? {
        guard let day, let date = LocalDate.date(day), let now = LocalDate.date(today) else { return nil }
        switch Calendar.contract.dateComponents([.day], from: now, to: date).day ?? 0 {
        case 0: return "today"
        case 1: return "tomorrow"
        case -1: return "yesterday"
        case -6...6: return date.formatted(.dateTime.weekday(.wide))
        default:
            let sameYear = day.prefix(4) == today.prefix(4)
            return date.formatted(sameYear ? .dateTime.month(.abbreviated).day() : .dateTime.month(.abbreviated).day().year())
        }
    }
}

/// A workout to start as it is, and what starting it asks for.
public struct StartCard: Equatable, Identifiable, Sendable {
    public var workout: KnownWorkout
    public var session: PlannedSession

    public var id: String { workout.id }

    public init(workout: KnownWorkout, session: PlannedSession) {
        self.workout = workout
        self.session = session
    }
}

/// One activity of a session you finished: its working sets, and how far and how long they went.
public struct DoneActivity: Decodable, Equatable, Sendable {
    public var session: String
    public var activity: String
    public var sets: Int
    public var meters: Double?
    public var seconds: Double?
    /// The distance of each set, when they're all the same.
    public var each: Double?
    /// The unit most of the distance was logged in.
    public var unit: String?

    /// `5 km in 26:10`, `6 × 800 m` or `20:00`.
    var amount: String {
        if sets > 1, let each { return "\(sets) × \(Recap.amount(each, "distance", in: unit ?? "m"))" }
        let far = meters.map { Recap.amount($0, "distance", in: unit ?? "m") }
        return [far, seconds.map { CardioFormat.clock($0.rounded()) }].compactMap { $0 }.joined(separator: " in ")
    }
}

/// Each workout you can start, once.
public struct Workouts: Equatable, Sendable {
    /// Your plan's in the week ahead, by day.
    public private(set) var coming: [KnownWorkout] = []
    /// Those you did, newest first.
    public private(set) var done: [KnownWorkout] = []
    private var starters: [KnownWorkout] = []

    /// `done` is what every finished session came to, in the order done.
    public init(_ book: Book, done: [DoneActivity], today: String) {
        var seen: Set<[String]> = []
        /// A plan's workout is the same one after you swap an exercise. Without a plan, a name only says which muscles.
        func add(_ kind: KnownWorkout.Kind, _ name: String?, plan: String?, _ ids: [String], day: String, detail: String?) {
            guard !ids.isEmpty else { return }
            let name = name ?? book.workoutName(ids)
            let key = [name.lowercased()], exact = key + ids.sorted()
            guard !seen.contains(plan == nil ? exact : key) else { return }
            seen.formUnion(plan == nil ? [exact] : [key, exact])
            let workout = KnownWorkout(kind: kind, name: name, detail: detail ?? ids.map(book.name(of:)).joined(separator: ", "),
                                       activityIds: ids, day: day)
            if workout.isPlanned { coming.append(workout) } else { self.done.append(workout) }
        }
        let week = LocalDate.adding(days: 6, to: LocalDate.date(today) ?? Date())
        for session in book.plannedSessions
        where session.planId != nil && session.day > today && session.day <= week && session.isOn {
            let ids = session.blocks.flatMap(\.efforts).filter { $0.warmup != true }.map(\.activityId).uniqued
            let main = book.isCardio(ids) ? book.workout(session).cardio.first : nil
            add(.planned(session.id), session.name, plan: session.planId, ids, day: session.day,
                detail: ids.count == 1 ? main?.amount : nil)
        }
        let did = Dictionary(grouping: done, by: \.session)
        let finished = book.finishedSessions.sorted {
            (Timestamp.micros($0.startedAt) ?? 0) > (Timestamp.micros($1.startedAt) ?? 0)
        }
        for session in finished {
            let rows = did[session.id] ?? []
            let cardio = rows.count == 1 && book.isCardio([rows[0].activity]) && !rows[0].amount.isEmpty
            add(.done(session.id), session.name, plan: session.planId, rows.map(\.activity),
                day: String(session.startedAt.prefix(10)), detail: cardio ? rows[0].amount : nil)
        }
        let names = Set(self.done.map { $0.name.lowercased() })
        starters = Starter.all.filter { starter in
            !names.contains(starter.name.lowercased()) && starter.blocks.flatMap(\.efforts).allSatisfy { book.activity($0.activityId) != nil }
        }.map { starter in
            let ids = starter.blocks.flatMap(\.efforts).filter { $0.warmup != true }.map(\.activityId).uniqued
            return KnownWorkout(kind: .starter(starter.id), name: starter.name,
                                detail: ids.map(book.name(of:)).joined(separator: ", "), activityIds: ids)
        }
    }

    /// What Today offers with nothing planned: the workouts of your last four weeks of training, the one you did longest
    /// ago first. Starters come after them until there are three, and alone before your first.
    public var cards: [KnownWorkout] {
        guard let newest = done.first?.day.flatMap({ LocalDate.date($0) }) else { return starters }
        let from = LocalDate.adding(days: -28, to: newest)
        let recent = done.filter { ($0.day ?? "") >= from }.prefix(6)
        return recent.reversed() + starters.prefix(max(0, 3 - recent.count))
    }

    /// Those with every word of `text` in their name or an exercise's, or only in their name when it names muscles, which
    /// list their exercises. With nothing typed, your plan's and the last 10 you did.
    public func find(_ text: String, in book: Book) -> Workouts {
        let words = text.split(whereSeparator: \.isWhitespace)
        let muscles = MuscleGroup.allCases.contains { $0.isNamed(words.joined(separator: " ")) }
        let holds = { (workout: KnownWorkout) in
            let names = ([workout.name] + (muscles ? [] : workout.activityIds.map(book.name(of:)))).joined(separator: "\n")
            return words.allSatisfy { names.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
        }
        var found = self
        found.coming = coming.filter(holds)
        found.done = words.isEmpty ? Array(done.prefix(10)) : done.filter(holds)
        return found
    }
}

extension Book {
    private static let lower = [MuscleGroup.quads, .hamstrings, .glutes, .calves].reduce(into: Set()) { $0.formUnion($1.muscles) }

    func isCardio(_ activityIds: [String]) -> Bool {
        !activityIds.isEmpty && activityIds.allSatisfy { activity($0)?.isCardio == true }
    }

    /// What to call a workout nobody named: its one exercise, else the part of the body its lifts mainly work, after the
    /// cardio it has too: `Treadmill Run + Core`.
    public func workoutName(_ activityIds: [String]) -> String {
        let ids = activityIds.uniqued
        if ids.count == 1 { return name(of: ids[0]) }
        let cardio = ids.filter { isCardio([$0]) }
        if cardio.count == ids.count { return "Cardio" }
        let lifts = liftsName(ids.filter { !cardio.contains($0) })
        return cardio.isEmpty ? lifts : "\(cardio.count == 1 ? name(of: cardio[0]) : "Cardio") + \(lifts)"
    }

    private func liftsName(_ ids: [String]) -> String {
        let muscles = Set(ids.flatMap { activity($0)?.targets?.main ?? [] })
        let legs = !muscles.isDisjoint(with: Self.lower)
        let upper = !muscles.subtracting(Self.lower).subtracting(MuscleGroup.core.muscles).isEmpty
        switch (legs, upper) {
        case (true, true): return "Full body"
        case (true, false): return "Lower body"
        case (false, true): return "Upper body"
        case (false, false): return muscles.isEmpty ? "Workout" : "Core"
        }
    }

    /// `planned` as it's saved now, or as it is while it isn't saved.
    public func current(_ planned: PlannedSession) -> PlannedSession { plannedSession(planned.id) ?? planned }

    /// It's not in your plan: you're about to start it, or did and its session has its id.
    public func isUnplanned(_ planned: PlannedSession) -> Bool {
        drafts.contains(planned.id) || sessions.contains { $0.id == planned.id }
    }
}

extension Block {
    /// What a set came to rather than what it asked for.
    static let measured: Set<String> = ["heart_rate", "rest", "rpe", "rir"]

    /// `activity` as you did it `last`, in block `number`: as many sets, with the reps and weight of each when the
    /// weight changed, else the first's. With no last time, three sets to fill in, or 20 minutes of cardio.
    init(_ activity: Activity, last: [Metrics], number: Int) {
        let done = last.map { $0.filter { !Self.measured.contains($0.key) } }
        let sets: [Metrics]
        let rounds: Int
        if activity.isCardio {
            sets = [done.count == 1 ? done[0] : ["duration": .exact(1200, unit: "s")]]
            rounds = 1
        } else if Set(done.map { $0["load"] }).count > 1 {
            sets = done
            rounds = 1
        } else {
            sets = [done.first ?? [:]]
            rounds = done.isEmpty ? 3 : done.count
        }
        self.init(id: "b\(number)", rounds: rounds, efforts: sets.enumerated().map { index, metrics in
            PlannedEffort(id: "b\(number)_\(index + 1)", activityId: activity.id, metrics: metrics.isEmpty ? nil : metrics)
        })
    }
}

extension Sequence where Element: Hashable {
    /// Each once, where it first comes.
    var uniqued: [Element] {
        var seen: Set<Element> = []
        return filter { seen.insert($0).inserted }
    }
}
