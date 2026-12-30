// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Observation
import SwiftUI

/// A plan being made: by your AI, or by you with a workout for each day you train.
@MainActor @Observable
final class PlanMaker: Identifiable {
    enum Page {
        /// Whether to make it with your AI.
        case ask
        case days, workouts
        /// Your AI has the message, and the plan is to come.
        case sent
    }

    /// The pages on top of these.
    enum Step: Hashable {
        case plan(String)
        case workout(PlanPlace)
        /// A workout of your own for the day in hand.
        case build(PlanPlace)
    }

    static let message = "Use byobot to make me a weekly training plan. Ask about my goals, days and equipment first."

    private(set) var page: Page
    var path: [Step] = []
    private(set) var days: Set<Weekday> = []
    /// The day in hand.
    private(set) var day = Weekday.monday
    private(set) var choices: [PlanWorkout] = []
    /// The AI that made the plan.
    private(set) var author: String?
    /// The plan so far, kept from its first workout on.
    private(set) var planId: String?
    let isFirst: Bool
    @ObservationIgnored private var asked: Bool
    /// The name it has until you change it.
    @ObservationIgnored private var given = ""
    @ObservationIgnored private var writing = false
    @ObservationIgnored private let before: Set<String>
    @ObservationIgnored private unowned let model: AppModel

    init(_ model: AppModel) {
        self.model = model
        before = Set(model.book.plans.map(\.id))
        isFirst = before.isEmpty
        asked = model.assistant != nil
        page = model.assistant == nil ? .days : .ask
    }

    private var plan: Plan? { model.book.plan(planId) }

    func load() async { choices = await model.choices() }

    func workout(on day: Weekday) -> PlanWorkout? { plan?.workouts.first { $0.days.contains(day) } }

    /// What the day in hand can have, as the plan has it if it's in there, then those you built.
    var rows: [PlanWorkout] {
        let there = plan?.workouts ?? []
        return choices.map { choice in there.first { $0.id == choice.id } ?? choice }
            + there.filter { built in !built.blocks.isEmpty && !choices.contains { $0.id == built.id } }
    }

    /// Nothing to go back to on this page.
    var isRoot: Bool { page == .ask || page == .sent || (page == .days && !asked) }

    func back() {
        switch page {
        case .workouts: show(.days)
        case .days where asked: show(.ask)
        default: close()
        }
    }

    private func show(_ page: Page) {
        if page == .ask { asked = true }
        withAnimation(Motion.change) { self.page = page }
    }

    /// Hand your AI the message, in its app if byobot can open it.
    func ask(_ open: (URL) -> Void) {
        guard let assistant = model.assistant else { return }
        guard assistant.writes else { return show(.ask) }
        if assistant.app?.takesMessage != true { UIPasteboard.general.string = Self.message }
        if let app = assistant.app { open(app.chat(saying: Self.message)) }
        show(.sent)
    }

    func makeItMyself() { show(.days) }

    /// Open the plan your AI made, once it's here.
    func look() {
        guard page == .sent, path.isEmpty,
              let made = model.book.plans.first(where: { !before.contains($0.id) && $0.id != planId }) else { return }
        if let plan { model.remove(plan, undoable: false) }
        author = model.assistant?.name
        planId = made.id
        path = [.plan(made.id)]
    }

    func toggle(_ day: Weekday) {
        if days.remove(day) == nil { days.insert(day) }
    }

    /// Go on to the workouts, with those on days you took out gone.
    func pickWorkouts() {
        guard !days.isEmpty else { return }
        write { [self] in
            if let plan {
                let days = days, was = given, new = model.book.planName(days: days.count, besides: plan.id)
                await model.change(plan) {
                    $0.keep(days)
                    if $0.name == was { $0.name = new }
                }.value
                given = new
            }
            day = left.first ?? days.inOrder[0]
            show(.workouts)
        }
    }

    func turn(to day: Weekday) { withAnimation(Motion.change) { self.day = day } }

    func pick(_ workout: PlanWorkout) {
        write { [self] in
            await put(workout)
            goOn()
        }
    }

    /// Build a workout for the day in hand, or go on with the one you built.
    func build() {
        write { [self] in
            var built = workout(on: day)
            if built == nil || choices.contains(where: { $0.id == built?.id }) {
                let new = PlanWorkout(name: day.name, days: [day])
                await put(new)
                built = new
            }
            if let planId, let built { path = [.build(PlanPlace(plan: planId, workout: built.id))] }
        }
    }

    /// Leaving a workout with nothing in it takes it out.
    func leftPages(_ pages: [Step]) {
        guard path.isEmpty, case .build(let place) = pages.last, let plan,
              plan.workouts.contains(where: { $0.id == place.workout && $0.blocks.isEmpty }) else { return }
        model.change(plan) { $0.workouts?.removeAll { $0.id == place.workout } }
    }

    /// On to the next day without a workout, or to the plan when each has one.
    func goOn() {
        guard let planId else { return }
        guard let next = left.first(where: { $0.number > day.number }) ?? left.first else {
            path = [.plan(planId)]
            return
        }
        path = []
        turn(to: next)
    }

    private var left: [Weekday] { days.inOrder.filter { workout(on: $0) == nil } }

    private func put(_ workout: PlanWorkout) async {
        let day = day
        if let plan {
            await model.change(plan) { $0.put(workout, on: day) }.value
        } else {
            given = model.book.planName(days: days.count)
            var new = PlanPayload(name: given)
            new.put(workout, on: day)
            planId = await model.addPlan(new)
        }
    }

    /// One change at a time, so a second tap can't make a second plan.
    private func write(_ work: @escaping @MainActor () async -> Void) {
        guard !writing else { return }
        writing = true
        Task {
            await work()
            writing = false
        }
    }

    /// Stop making it. What you picked so far goes, with Undo.
    func close() {
        if author == nil, let plan { model.remove(plan) }
        leave(to: nil)
    }

    func leave(to tab: AppTab?) {
        if let tab { model.tab = tab }
        model.maker = nil
    }
}
