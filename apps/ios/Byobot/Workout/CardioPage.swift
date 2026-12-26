// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A run, a ride or time on a machine as you do it, in one list: the steps done, the one to do now on its own clock, with
/// its targets, and the steps to come. The list follows the step to do now, with the last one done above it, until its end
/// is on screen; from there that step makes its way down. Scroll anywhere: the list returns when the next step or rest
/// begins. It shows your heart rate with a strap on; distance and pace come in afterward from Apple Health and WHOOP.
struct CardioPage: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let plan: CardioPlan
    let resting: Bool
    /// The lifts that follow.
    let after: [Station]
    /// On to the next page.
    let next: () -> Void
    let finish: () -> Void

    /// The step on the clock, else the one the clock would start on.
    private var step: CardioStep? { onClock ?? plan.current }
    private var onClock: CardioStep? { model.cardioClock.flatMap { plan.step($0.slotId) } }

    var body: some View {
        let clock = onClock == nil ? nil : model.cardioClock
        VStack(spacing: Space.s) {
            HStack(spacing: Space.m) {
                Text(plan.name).font(.title3.bold()).foregroundStyle(Style.text).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .identifier(.workoutPageTitle)
                if let step {
                    NoteButton(effort: step.slot.effort, name: step.name, plannedId: workout.session.id)
                }
            }
            ScrollViewReader { proxy in
                ScrollView {
                    steps(clock)
                        .padding(.bottom, Space.s)
                        .animation(Motion.change, value: plan.finished.count)
                        .animation(Motion.change, value: resting)
                }
                .scrollIndicators(.hidden)
                .scrollBounceBehavior(.basedOnSize)
                .onAppear { follow(proxy) }
                .onChange(of: plan.finished.last?.id) { Task { withAnimation(Motion.change) { follow(proxy) } } }
                .onChange(of: resting) { Task { withAnimation(Motion.change) { follow(proxy) } } }
            }
            if !resting { bar(clock).padding(.bottom, Space.s) }
        }
        .padding(.horizontal, Space.page)
        .padding(.top, Space.s)
        .frame(maxHeight: .infinity, alignment: .top)
    }

    /// Scroll to the last step done, or as near as the end of the list allows.
    private func follow(_ proxy: ScrollViewProxy) {
        if let last = plan.finished.last { proxy.scrollTo(last.id, anchor: .top) }
    }

    private func steps(_ clock: CardioClock?) -> some View {
        VStack(spacing: Space.s) {
            ForEach(plan.finished) { step in
                FinishedStepRow(step: step)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if resting, let rest = model.rest {
                RestPill(rest: rest)
                    .transition(.opacity.combined(with: .scale(scale: 0.96)))
            } else if let step {
                TimelineView(.periodic(from: .now, by: 0.25)) { context in
                    VStack(spacing: Space.s) {
                        StepCard(step: step, elapsed: clock?.elapsed(at: context.date) ?? 0, paused: clock?.isPaused ?? false)
                        HeartRateStrip(average: model.stepHeartRate(at: context.date),
                                       target: step.slot.effort.metrics?["heart_rate"]?.bounds("heart_rate"),
                                       highest: model.book.highestHeartRate)
                    }
                }
                .transition(.opacity)
            } else {
                DoneCard(name: after.isEmpty ? "Plan" : plan.name, elapsed: elapsed)
            }
            UpcomingList(steps: resting ? plan.remaining : plan.remaining.filter { $0.id != step?.id },
                         lifts: after.map { (WorkoutNames.title($0, in: workout), WorkoutNames.meta($0.slots, swapped: false)) })
        }
    }

    @ViewBuilder
    private func bar(_ clock: CardioClock?) -> some View {
        if let clock, clock.isPaused {
            ActionBar(secondary: .init(title: after.isEmpty ? "Finish" : "Finish workout", icon: "checkmark",
                                       id: .cardioFinish, run: finish),
                      primary: .init(title: "Resume", icon: "play.fill", id: .cardioResume) { model.resumeCardio() })
        } else if clock != nil, let step {
            ActionBar(secondary: .init(title: "Pause", icon: "pause.fill", id: .cardioPause) { model.pauseCardio() },
                      primary: .init(title: step.endLabel, icon: "forward.end.fill", id: .cardioEnd) {
                          model.endCardioStep()
                      })
        } else if step != nil {
            ActionBar(primary: .init(title: "\(plan.finished.isEmpty ? "Start" : "Resume") \(plan.name)", icon: "play.fill",
                                     id: .cardioStart) { model.startCardio(plan.station) })
        } else if after.isEmpty {
            ActionBar(primary: .init(title: "Finish", icon: "checkmark", id: .cardioFinish, run: finish))
        } else {
            ActionBar(primary: .init(title: "Start lifts", icon: "play.fill", id: .cardioLifts, run: next))
        }
    }

    /// From the first step's start to the last one's end.
    private var elapsed: TimeInterval {
        let logged = plan.finished.compactMap { $0.slot.logged?.payload.time }
        guard let start = logged.first.flatMap({ Timestamp.date($0.start) }),
              let end = logged.last.flatMap({ Timestamp.date($0.end ?? $0.start) }) else { return 0 }
        return end.timeIntervalSince(start)
    }
}

/// The step to do now: what it is, its clock, and the targets to hold.
private struct StepCard: View {
    let step: CardioStep
    let elapsed: TimeInterval
    let paused: Bool

    var body: some View {
        VStack(spacing: Space.s) {
            Text(paused ? "PAUSED" : step.caption).label()
                .foregroundStyle(paused ? Style.warning : Style.tertiary)
                .identifier(.cardioCaption)
            Text(step.reading(after: elapsed))
                .font(.system(size: 64, weight: .bold).monospacedDigit())
                .foregroundStyle(Style.text)
                .contentTransition(.numericText(countsDown: step.seconds != nil))
                .identifier(.cardioClock)
            if let target = step.target {
                Text("Target \(CardioFormat.clock(target))")
                    .font(.subheadline).foregroundStyle(Style.secondary)
                    .identifier(.cardioTargetTime)
            }
            if !step.targets.isEmpty {
                HStack(spacing: Space.s) {
                    ForEach(step.targets) { target in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(target.label).font(.caption2.weight(.semibold)).tracking(0.6)
                                .foregroundStyle(Style.tertiary)
                            Text(target.value).font(.headline.monospacedDigit()).foregroundStyle(Style.text)
                                .lineLimit(1).minimumScaleFactor(0.7)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, Space.m)
                        .frame(height: 52)
                        .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
                        .accessibilityElement(children: .combine)
                        .identifier(AccessibilityId.child(.cardioTarget, target.code))
                    }
                }
                .padding(.top, Space.xs)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(18)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
    }
}

private struct DoneCard: View {
    let name: String
    let elapsed: TimeInterval

    var body: some View {
        VStack(spacing: Space.s) {
            Text(name + " done").label().foregroundStyle(Style.success).identifier(.cardioCaption)
            Text(CardioFormat.clock(elapsed))
                .font(.system(size: 64, weight: .bold).monospacedDigit())
                .foregroundStyle(Style.text)
                .identifier(.cardioClock)
        }
        .frame(maxWidth: .infinity)
        .padding(18)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
        .identifier(.cardioDone)
    }
}

/// A step you've done, above the clock: its time, and how a distance step's time compares with its target.
private struct FinishedStepRow: View {
    let step: CardioStep

    var body: some View {
        let seconds = step.taken
        let result = seconds.flatMap(step.result(after:))
        HStack(spacing: Space.m) {
            RowCheck()
            Text(step.title).font(.subheadline.weight(.medium)).foregroundStyle(Style.secondary)
            Spacer(minLength: 0)
            if let seconds {
                Text(CardioFormat.clock(seconds)).font(.subheadline.weight(.semibold).monospacedDigit())
                    .foregroundStyle(Style.text)
            }
            if let result {
                Text(result.word).font(.subheadline.weight(.semibold))
                    .foregroundStyle(result == .onTarget ? Style.success : Style.accent)
            }
        }
        .padding(.horizontal, Space.m)
        .frame(height: 44)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
        .identifier(AccessibilityId.child(.cardioFinished, step.id))
    }
}

/// Every step still to come, with the rest between intervals as a slim line, then the lifts.
private struct UpcomingList: View {
    let steps: [CardioStep]
    let lifts: [(name: String, plan: String)]

    var body: some View {
        VStack(spacing: 6) {
            ForEach(steps) { step in
                row(step.title, step.plan)
                    .identifier(AccessibilityId.child(.cardioUpcoming, step.id))
                if let rest = step.rest {
                    Text("\(CardioFormat.clock(rest)) rest").font(.caption).foregroundStyle(Style.tertiary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.leading, Space.m)
                }
            }
            ForEach(lifts.indices, id: \.self) { row(lifts[$0].name, lifts[$0].plan) }
        }
        .padding(.top, Space.xs)
    }

    private func row(_ name: String, _ plan: String) -> some View {
        HStack(spacing: Space.m) {
            Text(name).font(.subheadline.weight(.medium)).foregroundStyle(Style.text).lineLimit(1)
            Spacer(minLength: 0)
            Text(plan).font(.subheadline).foregroundStyle(Style.secondary).lineLimit(1)
        }
        .padding(.horizontal, Space.m)
        .frame(height: 40)
        .overlay(RoundedRectangle(cornerRadius: Radius.control, style: .continuous).stroke(Style.raised))
    }
}
