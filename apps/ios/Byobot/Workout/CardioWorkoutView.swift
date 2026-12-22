// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Combine
import SwiftUI

/// A cardio session as you do it: the step to do now on its own clock, with its targets, and the steps to come.
/// It guides and keeps time: distance, pace and heart rate come in afterward from Apple Health and WHOOP.
struct CardioWorkoutView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let plannedId: String
    @State private var now = Date()
    @State private var showOverview = false
    @State private var adding = false
    @State private var swapping = false
    @State private var askSave = false
    @State private var summary: CardioSummary?
    @State private var finishedSteps = 0
    private let ticker = Timer.publish(every: 0.25, on: .main, in: .common).autoconnect()

    private var planned: PlannedSession? { model.book.plannedSession(plannedId) }
    private var running: Bool { model.book.activeSession?.plannedSessionId == plannedId }

    var body: some View {
        Group {
            if let planned, let plan = CardioPlan(model.book.workout(planned)) {
                if running && !showOverview {
                    live(planned, plan)
                } else {
                    overview(planned, plan)
                }
            } else {
                ContentUnavailableView("Not in your plan any more", systemImage: "calendar.badge.exclamationmark")
                    .identifier(.workoutMissing)
            }
        }
        .background(Style.background)
        .navigationTitle(planned?.name ?? "")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if running {
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        withAnimation(Motion.change) { showOverview.toggle() }
                    } label: {
                        Image(systemName: showOverview ? "timer" : "list.bullet")
                    }
                    .accessibilityLabel(showOverview ? "Back to the clock" : "Workout")
                    .identifier(.cardioOverview)
                }
            }
        }
        .onAppear { resume() }
        .onReceive(ticker) { tick in
            now = tick
            model.tick(now: tick)
            advance(tick)
        }
        .sheet(isPresented: $adding) {
            if let planned, let plan = CardioPlan(model.book.workout(planned)) {
                AddSheet(title: "Add", parts: [AddSheet.Part(title: "Cardio", items: addable(plan))]) { item in
                    add(item.id, to: plan, in: planned)
                }
            }
        }
        .sheet(isPresented: $swapping) {
            if let planned, let plan = CardioPlan(model.book.workout(planned)) {
                AddSheet(title: "Swap", parts: [AddSheet.Part(title: "Cardio", items: swaps(plan))]) { item in
                    swap(plan, to: item.id)
                }
            }
        }
        .saveChangesPrompt(isPresented: $askSave, planName: planned?.name ?? "", justThisTime: { finish(keeping: false) },
                           save: { finish(keeping: true) })
        .sheet(item: $summary, onDismiss: { dismiss() }) { summary in
            CardioSummaryView(summary: summary)
                .byobotStyle()
        }
    }

    @ViewBuilder
    private func live(_ planned: PlannedSession, _ plan: CardioPlan) -> some View {
        let clock = model.cardioClock
        VStack(spacing: Space.s) {
            ForEach(plan.finished.suffix(2)) { step in
                FinishedStepRow(step: step)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            if let rest = model.rest {
                RestPill(rest: rest, now: now)
                    .transition(.opacity.combined(with: .scale(scale: 0.96)))
            } else if let step = plan.current {
                StepCard(step: step, elapsed: clock?.elapsed(at: now) ?? 0, paused: clock?.isPaused ?? false)
                    .transition(.opacity)
            } else {
                DoneCard(elapsed: elapsed(now))
            }
            UpcomingList(steps: model.rest == nil ? plan.upcoming : Array(plan.steps.drop(while: { $0.slot.logged != nil })))
        }
        .padding(.horizontal, Space.page)
        .padding(.top, Space.s)
        .frame(maxHeight: .infinity, alignment: .top)
        .animation(Motion.change, value: plan.finished.count)
        .animation(Motion.change, value: model.rest == nil)
        .finishCheck(on: finishedSteps)
        .safeAreaInset(edge: .bottom) {
            bar(planned, plan, clock)
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.s)
                .background(Style.background)
        }
    }

    @ViewBuilder
    private func bar(_ planned: PlannedSession, _ plan: CardioPlan, _ clock: CardioClock?) -> some View {
        if model.rest != nil {
            RestBar(onAdd: addRest, onSkip: skipRest)
        } else if clock?.isPaused == true {
            ActionBar(secondary: .init(title: "Finish", icon: "checkmark", id: .cardioFinish) { askToFinish() },
                      primary: .init(title: "Resume", icon: "play.fill", id: .cardioResume) {
                          model.cardioClock = clock?.resuming(at: Date())
                      })
        } else if let step = plan.current {
            ActionBar(secondary: .init(title: "Pause", icon: "pause.fill", id: .cardioPause) {
                          model.cardioClock = clock?.pausing(at: Date())
                      },
                      primary: .init(title: endLabel(step), icon: "forward.end.fill", id: .cardioEnd) {
                          end(step, in: planned, at: Date())
                      })
        } else {
            ActionBar(secondary: .init(title: "Pause", icon: "pause.fill", id: .cardioPause) {
                          model.cardioClock = clock?.pausing(at: Date())
                      },
                      primary: .init(title: "Finish", icon: "checkmark", id: .cardioFinish) { askToFinish() })
        }
    }

    private func endLabel(_ step: CardioStep) -> String {
        switch step.kind {
        case .warmUp: return "Skip warm-up"
        case .coolDown: return "Skip cool-down"
        case .interval(let n, _): return "End interval \(n)"
        case .steady: return "End " + (step.name.split(separator: " ").last.map(String.init)?.lowercased() ?? "step")
        }
    }

    /// Picks the clock up where the session left it: after the last step logged and the rest taken after it, or at the
    /// start. A rest that was under way when the app closed counts as planned.
    private func resume(at now: Date = Date()) {
        guard running, model.cardioClock == nil, let active = model.book.activeSession else { return }
        let last = planned.flatMap { CardioPlan(model.book.workout($0))?.finished.last }
        guard let effort = last?.slot.logged, let end = Timestamp.date(effort.payload.time.end ?? effort.performedAt)
        else {
            model.cardioClock = CardioClock(startedAt: Timestamp.date(active.startedAt) ?? now)
            return
        }
        let rest = effort.payload.metrics?["rest"]?.bounds("rest")?.lowerBound ?? last?.rest ?? 0
        model.cardioClock = CardioClock(startedAt: min(now, end.addingTimeInterval(rest)))
    }

    private func advance(_ now: Date) {
        guard running, model.rest == nil, let planned, let step = CardioPlan(model.book.workout(planned))?.current,
              let end = model.cardioClock?.ranOut(step, by: now) else { return }
        self.end(step, in: planned, at: end)
    }

    private func end(_ step: CardioStep, in planned: PlannedSession, at end: Date) {
        let taken = model.cardioClock?.elapsed(at: end) ?? 0
        let rest = step.rest ?? 0
        model.log(step.slot, metrics: step.logged(after: taken), in: planned, rest: rest)
        model.cardioClock = .after(end, rest: model.rest)
        finishedSteps += 1
        Haptics.done()
    }

    private func addRest() {
        model.addRest()
        model.cardioClock?.startedAt.addTimeInterval(30)
    }

    private func skipRest() {
        model.endRest()
        model.cardioClock = CardioClock(startedAt: Date())
    }

    private func elapsed(_ now: Date) -> TimeInterval {
        model.book.activeSession.flatMap { Timestamp.date($0.startedAt) }.map { now.timeIntervalSince($0) } ?? 0
    }

    @ViewBuilder
    private func overview(_ planned: PlannedSession, _ plan: CardioPlan) -> some View {
        let parts = plan.parts
        List {
            OverviewHeader(title: "Workout", trailing: "About \(Format.duration(plan.estimate))")
            ForEach(Array(parts.enumerated()), id: \.element.id) { i, part in
                OverviewRow(number: i + 1, name: part.name, meta: part.meta, done: part.done,
                            nameId: AccessibilityId.child(.cardioPart, part.id),
                            swapId: AccessibilityId.child(.cardioSwap, part.id),
                            onSwap: running && canSwap(part) ? { swapping = true } : nil)
                    .cardRow(top: i == 0, bottom: !running && i == parts.count - 1, divider: running || i < parts.count - 1)
                    .moveDisabled(!running || part.started)
                    .swipeActions {
                        if running && !part.started && parts.count > 1 {
                            Button("Delete", role: .destructive) { model.remove(part.id, saying: "\(part.name) removed") }
                                .tint(Style.dangerFill)
                                .identifier(.cardioDelete)
                        }
                    }
            }
            .onMove { from, to in move(plan, from: from, to: to) }
            if running {
                AddRow(title: "Add") { adding = true }
                    .cardRow(top: false, bottom: true)
                    .identifier(.cardioAdd)
            }
        }
        .overviewList()
        .safeAreaInset(edge: .bottom) {
            if model.book.activeSession == nil {
                ActionBar(primary: .init(title: "Start", icon: "play.fill", id: .cardioStart) {
                    model.start(planned)
                    model.arrive()
                    model.cardioClock = CardioClock(startedAt: Date())
                })
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.s)
            }
        }
        .overlay(alignment: .bottom) { UndoToast().padding(.bottom, 92) }
    }

    private func canSwap(_ part: CardioPart) -> Bool {
        guard !part.started else { return false }
        switch part.steps[0].kind {
        case .steady, .interval: return true
        case .warmUp, .coolDown: return false
        }
    }

    private func move(_ plan: CardioPlan, from: IndexSet, to: Int) {
        guard let index = from.first else { return }
        model.move(plan.moves(from: index, to: to))
    }

    /// The parts the plan lacks, each started from the session's main activity.
    private func addable(_ plan: CardioPlan) -> [AddSheet.Item] {
        let kinds = Set(plan.steps.map { CardioAddition(kind: $0.kind) })
        let main = plan.steps.first { $0.slot.effort.warmup != true } ?? plan.steps[0]
        let open = !running || plan.current != nil
        let warmUpOpen = !running || plan.finished.isEmpty
        return CardioAddition.allCases.filter { !kinds.contains($0) && open && ($0 != .warmUp || warmUpOpen) }
            .map { AddSheet.Item(id: $0.rawValue, name: $0.title(main.name), detail: $0.detail(main)) }
    }

    private func add(_ id: String, to plan: CardioPlan, in planned: PlannedSession) {
        guard let addition = CardioAddition(rawValue: id) else { return }
        let main = plan.steps.first { $0.slot.effort.warmup != true } ?? plan.steps[0]
        let cool = plan.parts.firstIndex { $0.steps[0].kind == .coolDown } ?? plan.parts.count
        let after = plan.parts.firstIndex { !$0.done } ?? plan.parts.count
        let at: Int
        switch addition {
        case .warmUp: at = 0
        case .coolDown: at = plan.parts.count
        case .intervals, .steady: at = max(cool, running ? after : 0)
        }
        model.add(main.slot.activityId, at: at + 1, targets: addition.targets(main), warmup: addition.isWarmup,
                  rounds: addition.rounds)
    }

    private func swaps(_ plan: CardioPlan) -> [AddSheet.Item] {
        let current = Set(plan.steps.map(\.slot.activityId))
        return model.book.activities.filter { $0.tags?.contains("cardio") == true && !current.contains($0.id) }
            .sorted { $0.name < $1.name }
            .map { AddSheet.Item(id: $0.id, name: $0.name, detail: "", available: $0.needs.allSatisfy { model.book.gym?.has($0) ?? true }) }
    }

    /// Every step still to come moves to the new activity together, so a treadmill session becomes a rower session.
    private func swap(_ plan: CardioPlan, to activityId: String) {
        for effort in Set(plan.parts.filter { !$0.started }.flatMap { $0.steps.map(\.slot.effort.id) }) {
            model.swap(effort, to: activityId)
        }
    }

    private func askToFinish() {
        if model.book.changedSinceStart {
            askSave = true
        } else {
            finish(keeping: false)
        }
    }

    private func finish(keeping: Bool) {
        guard let planned else { return }
        let workout = model.book.workout(planned)
        Task {
            guard let performed = await model.finish(keepChanges: keeping) else { return }
            let done = CardioPlan(model.book.workout(planned)) ?? CardioPlan(workout)
            summary = done.map { CardioSummary(plan: $0, name: planned.name, duration: performed.duration) }
        }
    }
}

/// What the Add sheet offers a cardio session.
private enum CardioAddition: String, CaseIterable, Hashable {
    case warmUp = "warm_up", intervals, steady, coolDown = "cool_down"

    init(kind: CardioStep.Kind) {
        switch kind {
        case .warmUp: self = .warmUp
        case .coolDown: self = .coolDown
        case .steady: self = .steady
        case .interval: self = .intervals
        }
    }

    func title(_ main: String) -> String {
        switch self {
        case .warmUp: return "Warm-up"
        case .intervals: return "Intervals"
        case .steady: return main
        case .coolDown: return "Cool-down"
        }
    }

    func detail(_ main: CardioStep) -> String {
        switch self {
        case .warmUp, .coolDown: return "5:00"
        case .intervals: return main.meters == nil ? "4 × 2:00 · 1:00 rest" : "4 × 400 m · 1:00 rest"
        case .steady: return "20:00"
        }
    }

    var isWarmup: Bool { self == .warmUp || self == .coolDown }
    var rounds: Int { self == .intervals ? 4 : 1 }

    /// A start to edit from: the main step's pace, incline and heart rate, at an easy length.
    func targets(_ main: CardioStep) -> Metrics {
        var out = main.slot.effort.metrics?.filter { ["pace", "incline", "heart_rate"].contains($0.key) } ?? [:]
        switch self {
        case .warmUp, .coolDown:
            out["duration"] = .exact(300, unit: "s")
            out["heart_rate"] = nil
        case .steady:
            out["duration"] = .exact(1200, unit: "s")
        case .intervals:
            if main.meters == nil {
                out["duration"] = .exact(120, unit: "s")
            } else {
                out["distance"] = .exact(400, unit: "m")
            }
            out["rest"] = .exact(60, unit: "s")
        }
        return out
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
            Text(clock)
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

    /// Time left on a timed step; a distance step's own time so far.
    private var clock: String {
        if let seconds = step.seconds { return CardioFormat.clock(max(0, seconds - elapsed.rounded(.down))) }
        return CardioFormat.clock(elapsed.rounded(.down))
    }
}

private struct DoneCard: View {
    let elapsed: TimeInterval

    var body: some View {
        VStack(spacing: Space.s) {
            Text("PLAN DONE").label().foregroundStyle(Style.success).identifier(.cardioCaption)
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

/// Every step still to come, with the rest between intervals as a slim line.
private struct UpcomingList: View {
    let steps: [CardioStep]

    var body: some View {
        ScrollView {
            VStack(spacing: 6) {
                ForEach(steps) { step in
                    HStack(spacing: Space.m) {
                        Text(step.title).font(.subheadline.weight(.medium)).foregroundStyle(Style.text)
                        Spacer(minLength: 0)
                        Text(step.plan).font(.subheadline).foregroundStyle(Style.secondary).lineLimit(1)
                    }
                    .padding(.horizontal, Space.m)
                    .frame(height: 40)
                    .overlay(RoundedRectangle(cornerRadius: Radius.control, style: .continuous).stroke(Style.raised))
                    .identifier(AccessibilityId.child(.cardioUpcoming, step.id))
                    if let rest = step.rest {
                        Text("\(CardioFormat.clock(rest)) rest").font(.caption).foregroundStyle(Style.tertiary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.leading, Space.m)
                    }
                }
            }
            .padding(.top, Space.xs)
        }
        .scrollIndicators(.hidden)
    }
}

/// The page after a cardio session: how long it took, the intervals done, and each step's time.
private struct CardioSummaryView: View {
    let summary: CardioSummary
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                Text(heading).label().foregroundStyle(Style.success).identifier(.cardioSummaryHeading)
                Text(summary.name).font(.screenTitle).foregroundStyle(Style.text)
                HStack(spacing: Space.s) {
                    if let duration = summary.duration { stat("Time", CardioFormat.clock(duration)) }
                    if summary.intervals > 0 { stat("Intervals", "\(summary.intervalsDone)/\(summary.intervals)") }
                }
                VStack(spacing: 0) {
                    ForEach(summary.rows) { row in
                        HStack {
                            Text(row.title).foregroundStyle(Style.secondary)
                            Spacer()
                            Text(CardioFormat.clock(row.seconds)).font(.body.weight(.semibold).monospacedDigit())
                                .foregroundStyle(Style.text)
                            if let result = row.result {
                                Text(result.word).font(.subheadline.weight(.semibold))
                                    .foregroundStyle(result == .onTarget ? Style.success : Style.accent)
                                    .frame(width: 80, alignment: .trailing)
                            }
                        }
                        .frame(height: 40)
                        .identifier(AccessibilityId.child(.cardioSummaryRow, row.id))
                    }
                }
                .padding(.horizontal, Space.l)
                .padding(.vertical, Space.s)
                .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
            }
            .padding(.horizontal, Space.page)
            .padding(.top, Space.xl)
        }
        .background(Style.background)
        .safeAreaInset(edge: .bottom) {
            ActionBar(primary: .init(title: "Done", id: .cardioSummaryDone) { dismiss() })
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.s)
        }
    }

    private var heading: String {
        let target = summary.onTarget
        return target.of > 0 ? "\(target.hit) of \(target.of) intervals on target" : "Saved"
    }

    private func stat(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).label().foregroundStyle(Style.secondary)
            Text(value).font(.stat).foregroundStyle(Style.text)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
    }
}
