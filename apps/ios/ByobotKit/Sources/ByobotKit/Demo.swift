// Sample data to look around the app with, such as for App Review. It lives in a store of its own.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum Demo {
    /// What a demo store starts with, as one `log batch`: a plan with a session `today` (`YYYY-MM-DD`) and another
    /// later the same Monday-to-Sunday week (earlier on a Sunday), a track session of 800s and a treadmill run with lifts
    /// after it on other days that week, and a session three days ago at `example_gym`. Without `planned`, only the session.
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
        let (plan, lowerId, upperId, trackId, mixedId, done) = (uuid(), uuid(), uuid(), uuid(), uuid(), uuid())
        let left = 6 - (LocalDate.week(containing: noon, calendar: calendar).firstIndex(of: day(0)) ?? 0)
        let upperDay = left > 0 ? min(2, left) : -2
        let trackDay = left >= 2 ? 1 : -1
        let mixedDay = left >= 3 ? 3 : left - 3
        func measure(_ value: Double, _ unit: String? = nil) -> JSONValue {
            var measure: [String: JSONValue] = ["value": .number(value)]
            if let unit { measure["unit"] = .string(unit) }
            return .object(measure)
        }
        func target(_ id: String, _ activity: String, reps: Double, load: Double?, warmup: Bool = false,
                    notes: String? = nil) -> JSONValue {
            var metrics = ["reps": measure(reps)]
            if let load { metrics["load"] = measure(load, "kg") }
            var effort: [String: JSONValue] = ["id": .string(id), "activity_id": .string(activity),
                                               "metrics": .object(metrics)]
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
                  [target("demo_lower_goblet", "goblet_squat", reps: 10, load: 16, warmup: true)]),
            block("demo_lower_main", rounds: 3, [target("demo_lower_squat", "barbell_back_squat", reps: 5, load: 80)]),
            block("demo_lower_more", rounds: 3, [
                target("demo_lower_rdl", "barbell_romanian_deadlift", reps: 8, load: 60,
                       notes: "Soft knees. Push your hips back and keep the bar on your legs."),
                target("demo_lower_lunge", "walking_lunge", reps: 10, load: 12),
            ]),
        ]
        let upper = [
            block("demo_upper_main", rounds: 3, [
                target("demo_upper_press", "dumbbell_bench_press", reps: 8, load: 22),
                target("demo_upper_pull", "pull_up_overhand_grip", reps: 6, load: nil),
            ]),
            block("demo_upper_core", rounds: 2, [plank(.left), plank(.right)]),
            block("demo_upper_curls", rounds: 1, zip([10.0, 8, 6], [10.0, 12, 14]).map { reps, load in
                target("demo_upper_curl_\(Int(reps))", "dumbbell_curl", reps: reps, load: load)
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
            block("demo_mixed_squat", rounds: 3, [target("demo_mixed_goblet", "goblet_squat", reps: 10, load: 20)]),
            block("demo_mixed_lunge", rounds: 3, [target("demo_mixed_lunges", "walking_lunge", reps: 10, load: 12)]),
        ]
        let gym = ["barbell", "bench", "cable", "chest_press_machine", "dumbbell", "exercise_bike", "lat_pulldown", "leg_press",
                   "pull_up_bar", "rack", "row_machine", "rower", "treadmill"]
        var records = [
            record("location", "example_gym", ["name": "Example Gym", "equipment": .array(gym.map(JSONValue.string))]),
            record("setting", "current_location", ["value": "example_gym"]),
            record("plan", plan, ["name": "Example strength block", "starts_on": .string(day(-7)),
                                         "ends_on": .string(day(49))]),
            record("planned_session", lowerId, ["time": wholeDay(0), "name": "Lower body",
                                                     "links": link("plan", plan), "blocks": .array(lower)]),
            record("planned_session", upperId, ["time": wholeDay(upperDay), "name": "Upper body",
                                                     "links": link("plan", plan), "blocks": .array(upper)]),
            record("planned_session", trackId, ["time": wholeDay(trackDay), "name": "Track 800s",
                                                     "links": link("plan", plan), "blocks": .array(track)]),
            record("planned_session", mixedId, ["time": wholeDay(mixedDay), "name": "Run and legs",
                                                     "links": link("plan", plan), "blocks": .array(mixed)]),
            record("session", done, ["name": "Lower body", "location_id": "example_gym",
                                                  "status": "completed",
                                                  "time": .object(["start": at(-3, minutes: -240),
                                                                   "end": at(-3, minutes: -190)])]),
        ]
        let lifts: [(String, Double, Double)] = [("barbell_back_squat", 5, 77.5), ("barbell_back_squat", 5, 77.5),
                                                 ("barbell_romanian_deadlift", 8, 57.5)]
        for (n, lift) in lifts.enumerated() {
            records.append(record("effort", nil, [
                "activity_id": .string(lift.0), "round": .number(n == 1 ? 2 : 1), "status": "completed",
                "links": link("session", done), "time": .object(["start": at(-3, minutes: -230 + n * 5)]),
                "metrics": .object(["reps": measure(lift.1), "load": measure(lift.2, "kg")]),
            ]))
        }
        guard planned else {
            return .array(records.filter { !["plan", "planned_session"].contains($0["kind"]?.string) })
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
