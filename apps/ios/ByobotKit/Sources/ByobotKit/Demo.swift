// Sample data to look around the app with, such as for App Review. It lives in a store of its own.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum Demo {
    /// What a demo store starts with, as one `log batch`: a plan followed for twelve weeks, with a workout on the weekday
    /// of `today` (`YYYY-MM-DD`) and another later the same Monday-to-Sunday week (earlier on a Sunday), a track session
    /// of 800s and a treadmill run with lifts after it on other days that week, and three months of lifts, runs and 800s
    /// at `example_gym`, the last lifts three days ago. Without `planned`, only the three months.
    public static func records(today: String, planned: Bool = true, calendar: Calendar = .contract) -> JSONValue {
        let noon = LocalDate.date(today, calendar: calendar) ?? Date()
        func day(_ offset: Int) -> String { LocalDate.adding(days: offset, to: noon, calendar: calendar) }
        func at(_ offset: Int, minutes: Int) -> JSONValue {
            let date = calendar.date(byAdding: .day, value: offset, to: noon) ?? noon
            return .string(Timestamp.string(date.addingTimeInterval(Double(minutes * 60)), zone: calendar.timeZone))
        }
        func wholeDay(_ offset: Int) -> JSONValue {
            let start = calendar.startOfDay(for: calendar.date(byAdding: .day, value: offset, to: noon) ?? noon)
            let end = calendar.date(byAdding: .day, value: 1, to: start) ?? start
            return .object(["start": .string(Timestamp.string(start, zone: calendar.timeZone)),
                            "end": .string(Timestamp.string(end, zone: calendar.timeZone))])
        }
        func record(_ kind: String, _ id: String?, _ payload: [String: JSONValue]) -> JSONValue {
            var record: [String: JSONValue] = ["kind": .string(kind), "payload": .object(payload)]
            if let id { record["id"] = .string(id) }
            return .object(record)
        }
        let (plan, done) = (uuid(), uuid())
        let left = 6 - (LocalDate.week(containing: noon, calendar: calendar).firstIndex(of: day(0)) ?? 0)
        let upperDay = left > 0 ? min(2, left) : -2
        let trackDay = left >= 2 ? 1 : -1
        let mixedDay = left >= 3 ? 3 : left - 3
        func measure(_ value: Double, _ unit: String? = nil) -> JSONValue {
            var measure: [String: JSONValue] = ["value": .number(value)]
            if let unit { measure["unit"] = .string(unit) }
            return .object(measure)
        }
        func target(_ id: String, _ activity: String, reps: Double, warmup: Bool = false, notes: String? = nil) -> JSONValue {
            var effort: [String: JSONValue] = ["id": .string(id), "activity_id": .string(activity),
                                               "metrics": .object(["reps": measure(reps)])]
            if warmup { effort["warmup"] = .bool(true) }
            if let notes { effort["notes"] = .string(notes) }
            return .object(effort)
        }
        func plank(_ side: Side) -> JSONValue {
            .object(["id": .string("demo_upper_plank_\(side.rawValue)"), "activity_id": "side_plank",
                     "side": .string(side.rawValue), "metrics": .object(["duration": measure(30, "s")])])
        }
        func block(_ id: String, rounds: Int, _ efforts: [JSONValue]) -> JSONValue {
            .object(["id": .string(id), "rounds": .number(Double(rounds)),
                     "metrics": .object(["rest": measure(2, "min")]), "efforts": .array(efforts)])
        }
        func link(_ kind: String, _ id: String) -> JSONValue {
            .object(["part_of": .object(["kind": .string(kind), "id": .string(id)])])
        }
        let lower = [
            block("demo_lower_warmup", rounds: 1,
                  [target("demo_lower_goblet", "goblet_squat", reps: 10, warmup: true)]),
            block("demo_lower_main", rounds: 3, [target("demo_lower_squat", "barbell_back_squat", reps: 5)]),
            block("demo_lower_more", rounds: 3, [
                target("demo_lower_rdl", "barbell_romanian_deadlift", reps: 8,
                       notes: "Soft knees. Push your hips back and keep the bar on your legs."),
                target("demo_lower_lunge", "walking_lunge", reps: 10),
            ]),
        ]
        let upper = [
            block("demo_upper_main", rounds: 3, [
                target("demo_upper_press", "dumbbell_bench_press", reps: 8),
                target("demo_upper_pull", "pull_up_overhand_grip", reps: 6),
            ]),
            block("demo_upper_core", rounds: 2, [plank(.left), plank(.right)]),
            block("demo_upper_curls", rounds: 1, [10, 8, 6].map { reps in
                target("demo_upper_curl_\(reps)", "dumbbell_curl", reps: Double(reps))
            }),
        ]
        func run(_ id: String, on activity: String = "outdoor_run", warmup: Bool = false,
                 _ metrics: [String: JSONValue]) -> JSONValue {
            var effort: [String: JSONValue] = ["id": .string(id), "activity_id": .string(activity), "metrics": .object(metrics)]
            if warmup { effort["warmup"] = .bool(true) }
            return .object(effort)
        }
        let track: [JSONValue] = [
            .object(["id": "demo_track_warm", "efforts": .array([
                run("demo_track_easy", warmup: true, ["duration": measure(10, "min"), "pace": measure(531, "s/[mi_i]")]),
            ])]),
            .object(["id": "demo_track_800s", "rounds": .number(6), "metrics": .object(["rest": measure(90, "s")]),
                     "efforts": .array([run("demo_track_800", ["distance": measure(800, "m"),
                                                               "duration": .object(["min": .number(224), "max": .number(232),
                                                                                    "unit": "s"])])])]),
            .object(["id": "demo_track_cool", "efforts": .array([
                run("demo_track_jog", warmup: true, ["duration": measure(10, "min"), "pace": measure(555, "s/[mi_i]")]),
            ])]),
        ]
        let mixed: [JSONValue] = [
            .object(["id": "demo_mixed_run", "efforts": .array([
                run("demo_mixed_treadmill", on: "treadmill_run", ["duration": measure(15, "min"), "pace": measure(600, "s/[mi_i]"),
                                                              "incline": measure(1, "%")]),
            ])]),
            block("demo_mixed_squat", rounds: 3, [target("demo_mixed_goblet", "goblet_squat", reps: 10)]),
            block("demo_mixed_lunge", rounds: 3, [target("demo_mixed_lunges", "walking_lunge", reps: 10)]),
        ]
        let workouts = [("demo_lower", "Lower body", 0, lower), ("demo_upper", "Upper body", upperDay, upper),
                        ("demo_track", "Track 800s", trackDay, track), ("demo_mixed", "Run and legs", mixedDay, mixed)]
        func workout(_ id: String, _ name: String, on offset: Int, _ blocks: [JSONValue]) -> JSONValue {
            let date = calendar.date(byAdding: .day, value: offset, to: noon) ?? noon
            return .object(["id": .string(id), "name": .string(name), "blocks": .array(blocks),
                            "days": .array([.string(LocalDate.weekday(of: date, calendar: calendar).rawValue)])])
        }
        let monday = LocalDate.week(containing: calendar.date(byAdding: .day, value: -84, to: noon) ?? noon, calendar: calendar)[0]
        let gym = ["barbell", "bench", "cable", "chest_press_machine", "dumbbell", "exercise_bike", "lat_pulldown", "leg_press",
                   "pull_up_bar", "rack", "row_machine", "rower", "treadmill"]
        var records = [
            record("location", "example_gym", ["name": "Example Gym", "equipment": .array(gym.map(JSONValue.string))]),
            record("setting", "current_location", ["value": "example_gym"]),
            record("plan", plan, ["name": "Example strength", "workouts": .array(workouts.map { workout($0, $1, on: $2, $3) })]),
            record("setting", "followed_plans", ["value": .array([
                .object(["from": .string(monday), "plan_id": .string(plan)]),
            ])]),
            record("session", done, ["name": "Lower body", "location_id": "example_gym",
                                                  "status": "completed", "links": link("plan", plan),
                                                  "time": .object(["start": at(-3, minutes: -240),
                                                                   "end": at(-3, minutes: -190)])]),
        ]
        let beforeThePlanWasMade = planned ? workouts.filter { _, _, offset, _ in offset < 0 } : []
        for (id, name, offset, blocks) in beforeThePlanWasMade {
            records.append(record("planned_session", uuid(), [
                "time": wholeDay(offset), "name": .string(name), "blocks": .array(blocks),
                "links": .object(["part_of": .object(["kind": "plan", "id": .string(plan), "part": .string(id)])]),
            ]))
        }
        let lifts: [(String, Double, Double)] = [("barbell_back_squat", 5, 77.5), ("barbell_back_squat", 5, 77.5),
                                                 ("barbell_romanian_deadlift", 8, 57.5)]
        for (n, lift) in lifts.enumerated() {
            records.append(record("effort", nil, [
                "activity_id": .string(lift.0), "round": .number(n == 1 ? 2 : 1), "status": "completed",
                "links": link("session", done), "time": .object(["start": at(-3, minutes: -230 + n * 5)]),
                "metrics": .object(["reps": measure(lift.1), "load": measure(lift.2, "kg")]),
            ]))
        }
        struct Past {
            let activity: String, minute: Int, metrics: [String: JSONValue], warmup: Bool

            init(_ activity: String, _ minute: Int, _ metrics: [String: JSONValue], warmup: Bool = false) {
                (self.activity, self.minute, self.metrics, self.warmup) = (activity, minute, metrics, warmup)
            }
        }
        /// A session `ago` days back, each effort so many minutes in.
        func past(_ name: String, _ ago: Int, minutes: Int, answers planned: String? = nil,
                  _ efforts: [Past]) {
            let id = uuid()
            var links: [String: JSONValue] = ["part_of": .object(["kind": "plan", "id": .string(plan)])]
            if let planned { links["answers"] = .object(["kind": "planned_session", "id": .string(planned)]) }
            let session: [String: JSONValue] = [
                "name": .string(name), "location_id": "example_gym", "status": "completed", "links": .object(links),
                "time": .object(["start": at(-ago, minutes: -240), "end": at(-ago, minutes: minutes - 240)]),
            ]
            records.append(record("session", id, session))
            for effort in efforts {
                var links: [String: JSONValue] = ["part_of": .object(["kind": "session", "id": .string(id)])]
                if let planned {
                    links["answers"] = .object(["kind": "planned_session", "id": .string(planned), "part": "demo_800"])
                }
                var payload: [String: JSONValue] = [
                    "activity_id": .string(effort.activity), "status": "completed", "links": .object(links),
                    "time": .object(["start": at(-ago, minutes: effort.minute - 240)]), "metrics": .object(effort.metrics),
                ]
                if effort.warmup { payload["warmup"] = .bool(true) }
                records.append(record("effort", nil, payload))
            }
        }
        func sets(_ activity: String, from minute: Int, _ count: Int, reps: Int, load: Double? = nil, warmup: Bool = false)
            -> [Past] {
            (0..<count).map { n in
                var metrics = ["reps": measure(Double(n == count - 1 && !warmup ? reps - 1 : reps))]
                if let load { metrics["load"] = measure(load, "kg") }
                return Past(activity, minute + n * 4, metrics, warmup: warmup)
            }
        }
        for week in 0..<12 {
            let back = Double(week), steps = Double((week + 1) / 2) * 2.5
            if week > 0 {
                past("Lower body", 7 * week + 3, minutes: 52,
                     sets("goblet_squat", from: 2, 1, reps: 10, load: 16, warmup: true)
                         + sets("barbell_back_squat", from: 8, 4, reps: 5, load: 77.5 - steps)
                         + sets("barbell_romanian_deadlift", from: 26, 3, reps: 8, load: 57.5 - steps)
                         + sets("walking_lunge", from: 38, 3, reps: 10, load: 12))
            }
            let press = sets("dumbbell_bench_press", from: 4, 4, reps: 8, load: 22 - Double(week / 4) * 2)
                + sets("pull_up_overhand_grip", from: 20, 3, reps: 8 - week / 4)
            let more = week < 8 ? sets("barbell_bent_over_row", from: 32, 3, reps: 8, load: 60 - steps)
                + sets("barbell_curl", from: 44, 2, reps: 10, load: 30) + sets("dumbbell_lateral_raise", from: 52, 2, reps: 12, load: 8)
                : sets("barbell_standing_overhead_press", from: 32, 3, reps: 6, load: 40)
            let curls = zip([10, 8, 6], [10.0, 12, 14]).enumerated().flatMap { n, set in
                sets("dumbbell_curl", from: 57 + n, 1, reps: set.0 + 1, load: set.1)
            }
            let row = Past("rower", 60, ["distance": measure(2000, "m"), "duration": measure(516 + back * 1.5, "s"),
                                         "heart_rate": measure(152, "/min")])
            past("Upper body", 7 * week + 5, minutes: 72, press + more + curls + [row])
            past("Easy run", 7 * week + 1, minutes: 45,
                 [Past("outdoor_run", 0, ["distance": measure(8, "km"), "duration": measure(2620 + back * 14, "s"),
                                      "heart_rate": measure(145 + (back / 2).rounded(), "/min")])])
            if week >= 8 {
                past("Bike ride", 7 * week + 6, minutes: 60,
                     [Past("outdoor_ride", 0, ["distance": measure(24, "km"), "duration": measure(3300 + back * 20, "s")])])
            }
            let plannedId = uuid(), slow = week < 4 ? 0.0 : 6
            records.append(record("planned_session", plannedId, [
                "time": wholeDay(-7 * week - 9), "name": "Track 800s",
                "blocks": .array([.object(["id": "demo_800s", "rounds": .number(6), "efforts": .array([
                    run("demo_800", ["distance": measure(800, "m"),
                                     "duration": .object(["min": .number(224 + slow), "max": .number(232 + slow), "unit": "s"])]),
                ])])]),
            ]))
            past("Track 800s", 7 * week + 9, minutes: 50, answers: plannedId, (0..<6).map { n in
                let seconds = 227 + back * 0.9 + Double([3, 1, 0, 2, 4, 1][n] + (week * 5 + n) % 3)
                return Past("outdoor_run", 10 + n * 6, ["distance": measure(800, "m"), "duration": measure(seconds, "s"),
                                                     "heart_rate": measure(166, "/min")])
            })
        }
        guard planned else {
            let ahead: [JSONValue] = [plan, "followed_plans"].map(JSONValue.string)
            return .array(records.filter { !ahead.contains($0["id"] ?? .null) })
        }
        return .array(records)
    }

    /// A session in progress that an agent started with no plan, with a set in it, as one `log batch`.
    public static func started() -> JSONValue {
        let session = uuid()
        let set: [String: JSONValue] = [
            "activity_id": "barbell_back_squat", "status": "completed", "time": .object(["start": .string(Timestamp.now())]),
            "links": .object(["part_of": .object(["kind": "session", "id": .string(session)])]),
            "metrics": .object(["reps": .object(["value": .number(5)]), "load": .object(["value": .number(80), "unit": "kg"])]),
        ]
        return .array([
            .object(["kind": "session", "id": .string(session), "payload": .object([
                "name": "Squats", "status": "in_progress", "time": .object(["start": .string(Timestamp.now())])])]),
            .object(["kind": "effort", "payload": .object(set)]),
        ])
    }

    private static func uuid() -> String { UUID().uuidString.lowercased() }
}
