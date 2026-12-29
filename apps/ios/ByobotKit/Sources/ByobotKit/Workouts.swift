// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// A workout you can start: your plan's, one you finished, or one you haven't done yet.
public struct KnownWorkout: Equatable, Hashable, Identifiable, Sendable {
    public enum Kind: Hashable, Sendable {
        /// The planned session it is.
        case planned(String)
        /// The session you did.
        case done(String)
        case new
    }

    public var kind: Kind
    public var name: String
    /// The exercises in it, or how far and how long the cardio went.
    public var detail: String
    /// What you do in it after the warmup, in order.
    public var activityIds: [String]
    public var isCardio: Bool
    /// The day it is planned for, or the day you did it.
    public var day: String

    public var id: String {
        switch kind {
        case .planned(let id), .done(let id): id
        case .new: activityIds.joined(separator: " ")
        }
    }

    public var isPlanned: Bool {
        if case .planned = kind { return true }
        return false
    }

    /// `Tomorrow`, `Tuesday`, `Last done Wednesday` or `Last done Dec 15`. Nil for one you haven't done.
    public func label(today: String = LocalDate.today()) -> String? {
        guard kind != .new, let date = LocalDate.date(day), let now = LocalDate.date(today) else { return nil }
        let days = Calendar.contract.dateComponents([.day], from: now, to: date).day ?? 0
        let named: String
        switch days {
        case 0: named = "today"
        case 1: named = "tomorrow"
        case -1: named = "yesterday"
        case -6...6: named = date.formatted(.dateTime.weekday(.wide))
        default:
            let sameYear = day.prefix(4) == today.prefix(4)
            named = date.formatted(sameYear ? .dateTime.month(.abbreviated).day() : .dateTime.month(.abbreviated).day().year())
        }
        return isPlanned ? named.prefix(1).uppercased() + named.dropFirst() : "Last done \(named)"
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
    /// Your plan's in the week ahead by day, then those you did, newest first, then the kinds of cardio you haven't done.
    /// With no strength among them yet, a few lifts to begin with end the list.
    public private(set) var all: [KnownWorkout] = []

    static let firstLifts = ["barbell_back_squat", "barbell_bench_press", "cable_wide_grip_lat_pulldown",
                             "barbell_romanian_deadlift", "dumbbell_standing_overhead_press",
                             "barbell_bent_over_row"]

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
            all.append(KnownWorkout(kind: kind, name: name, detail: detail ?? ids.map(book.name(of:)).joined(separator: ", "),
                                    activityIds: ids, isCardio: book.isCardio(ids), day: day))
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
        let known = Set(all.filter(\.isCardio).flatMap(\.activityIds))
        let lifts = all.contains { !$0.isCardio } ? [] : Self.firstLifts.filter { book.activity($0) != nil }
        for id in book.activities.filter({ $0.isCardio && !known.contains($0.id) }).map(\.id) + lifts {
            add(.new, nil, plan: nil, [id], day: "", detail: "")
        }
    }

    /// Those with every word of `text` in their name or an exercise's, in the same order. With nothing typed, only the
    /// strength or the cardio ones.
    public func find(_ text: String, cardio: Bool, in book: Book) -> [KnownWorkout] {
        let words = text.split(whereSeparator: \.isWhitespace)
        if words.isEmpty { return all.filter { $0.isCardio == cardio } }
        return all.filter { workout in
            let names = ([workout.name] + workout.activityIds.map(book.name(of:))).joined(separator: "\n")
            return words.allSatisfy { names.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
        }
    }
}

extension Book {
    private static let lower: Set<String> = ["quads", "hamstrings", "glutes", "calves", "adductors", "abductors", "hip_flexors"]
    private static let core: Set<String> = ["abs", "obliques", "erector_spinae"]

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
        let upper = !muscles.subtracting(Self.lower).subtracting(Self.core).isEmpty
        switch (legs, upper) {
        case (true, true): return "Full body"
        case (true, false): return "Lower body"
        case (false, true): return "Upper body"
        case (false, false): return muscles.isEmpty ? "Workout" : "Core"
        }
    }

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
