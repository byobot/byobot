// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotGlance
import Foundation

extension Workout {
    /// The workout at a glance, with its `rest` and cardio `clock` as they run.
    public func glance(rest: Countdown?, clock: CardioClock?, heartRate: Int?) -> Glance {
        if let clock, let plan = cardio(holding: clock.slotId), let step = plan.step(clock.slotId) {
            let doing = phase(step, on: clock)
            if let rest, rest.endsAt == clock.startedAt {
                return Glance(now: phase(rest, before: step.title), next: doing, heartRate: heartRate)
            }
            return Glance(now: doing, next: doing.endsAt.flatMap { phase(after: step, in: plan, from: $0) },
                          heartRate: heartRate)
        }
        guard let next else {
            return Glance(now: .init(caption: "All done", clock: .name(session.name)), heartRate: heartRate)
        }
        guard let rest else { return Glance(now: phase(next), heartRate: heartRate) }
        return Glance(now: phase(rest, before: nextName ?? ""), next: phase(next), heartRate: heartRate)
    }

    private func phase(_ step: CardioStep, on clock: CardioClock) -> Glance.Phase {
        let start = clock.startedAt.addingTimeInterval(clock.paused)
        let time: Glance.Clock
        if let paused = clock.pausedAt {
            time = .stopped(step.reading(after: clock.elapsed(at: paused)))
        } else if let seconds = step.seconds {
            time = .down(from: start, to: start.addingTimeInterval(seconds))
        } else {
            time = .up(from: start)
        }
        let detail = step.target.map { "Target \(CardioFormat.clock($0))" } ?? step.targets.first?.value
        return .init(caption: clock.isPaused ? "Paused" : step.caption, clock: time, detail: detail, controls: [
            .init(.end, step.endLabel), clock.isPaused ? .init(.resume, "Resume") : .init(.pause, "Pause"),
        ])
    }

    private func phase(after step: CardioStep, in plan: CardioPlan, from end: Date) -> Glance.Phase? {
        guard let following = plan.remaining.first(where: { $0.id != step.id }) else { return nil }
        if let rest = step.rest { return phase(Countdown(startedAt: end, seconds: rest), before: following.title) }
        return phase(following, on: CardioClock(slotId: following.id, startedAt: end))
    }

    private func phase(_ rest: Countdown, before next: String) -> Glance.Phase {
        .init(caption: "Rest", clock: .down(from: rest.startedAt, to: rest.endsAt), detail: "Next: \(next)",
              controls: [.init(.addRest, "+30s"), .init(.skipRest, "Skip rest")])
    }

    /// A set or a drill to do.
    private func phase(_ slot: Slot) -> Glance.Phase {
        let alike = station(of: slot.id)?.slots
            .filter { $0.activityId == slot.activityId && $0.isWarmUp == slot.isWarmUp }.sets ?? []
        let number = (alike.firstIndex { $0.contains { $0.id == slot.id } } ?? 0) + 1
        let planned = slot.effort.metrics ?? [:]
        let detail = [planned["reps"].map { "\($0.display) reps" }, planned["load"]?.display,
                      planned["reps"] == nil ? planned["duration"]?.display : nil,
                      slot.side.map { "\($0.rawValue) side" }].compactMap { $0 }
        if let step = cardio(holding: slot.id)?.step(slot.id) {
            return .init(caption: "Next", clock: .name(step.title == step.name ? step.name : "\(step.name), \(step.title)"),
                         detail: step.amount)
        }
        return .init(caption: slot.isWarmUp ? "Warm-up" : "Set \(number) of \(alike.count)",
                     clock: .name(name(slot.activityId)), detail: detail.isEmpty ? nil : detail.joined(separator: " · "))
    }
}
