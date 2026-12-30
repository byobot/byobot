// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// A simple workout to begin with, before you have your own.
struct Starter {
    let id: String
    let name: String
    let blocks: [Block]

    static let all = [
        lifts("full_body", "Full body", ["goblet_squat", "dumbbell_bench_press", "cable_seated_row", "dumbbell_romanian_deadlift", "plank"]),
        easyRun,
        lifts("upper_body", "Upper body", ["barbell_bench_press", "machine_lat_pulldown", "dumbbell_lateral_raise", "cable_seated_row",
                                           "dumbbell_curl"]),
        lifts("lower_body", "Lower body", ["barbell_back_squat", "barbell_romanian_deadlift", "machine_leg_press",
                                           "machine_seated_leg_curl", "machine_standing_calf_raise"]),
    ]

    private static func lifts(_ id: String, _ name: String, _ activities: [String]) -> Starter {
        Starter(id: "starter_\(id)", name: name, blocks: activities.enumerated().map { index, activity in
            let asks: Metrics = activity == "plank" ? ["duration": .exact(30, unit: "s")] : ["reps": Measure(min: 8, max: 12)]
            return Block(id: "b\(index + 1)", rounds: 3,
                         efforts: [PlannedEffort(id: "b\(index + 1)_1", activityId: activity, metrics: asks)])
        })
    }

    private static let easyRun = Starter(id: "starter_easy_run", name: "Easy run",
                                         blocks: [(5.0, true), (20, false), (5, true)].enumerated().map { index, part in
        Block(id: "b\(index + 1)", rounds: 1, efforts: [
            PlannedEffort(id: "b\(index + 1)_1", activityId: "outdoor_run", warmup: part.1 ? true : nil,
                          metrics: ["duration": .exact(part.0 * 60, unit: "s")]),
        ])
    })
}
