// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A planned session from its overview to its last step: the list of everything in it to change before or after you
/// start, and once you have, a page for the warmup, each exercise, each superset and the cardio that you swipe between.
struct WorkoutView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let plannedId: String
    @State private var paging = false
    @State private var overviewOpen = false
    @State private var selection = PagerSelection()
    @State private var swapping: Swapping?
    @State private var adding: Adding?
    @State private var askToSave = false
    @State private var askUnfinished = false
    @State private var finishAnyway = false
    @State private var summary: SessionSummary?
    @State private var warmupSkipped = false

    private var planned: PlannedSession? { model.book.plannedSession(plannedId) }
    private var running: Bool { model.book.activeSession?.plannedSessionId == plannedId }
    private var workout: Workout? { planned.map { model.book.workout($0) } }
    /// A running cardio-only workout opens on its page, unless the overview was asked for.
    private var onPages: Bool {
        guard running else { return false }
        if paging { return true }
        return workout?.onlyCardio == true && !overviewOpen
    }

    var body: some View {
        Group {
            if let planned {
                let workout = model.book.workout(planned)
                ZStack {
                    if !onPages {
                        WorkoutOverview(workout: workout, editable: running || !model.book.isDone(planned),
                                        warmupSkipped: warmupSkipped, open: open, swap: { swapping = $0 },
                                        add: { adding = $0 }, primary: { primary(workout) })
                    }
                    if onPages {
                        WorkoutPager(workout: workout, selection: selection, warmupSkipped: $warmupSkipped,
                                     overview: {
                                         overviewOpen = true
                                         paging = false
                                     },
                                     swap: { swapping = $0 }, finish: finish)
                            .transition(workout.onlyCardio ? .opacity : .move(edge: .bottom))
                            .zIndex(1)
                    }
                }
                .animation(running ? Motion.change : nil, value: onPages)
                .sheet(item: $adding) { item in
                    AddSheet(title: item.title(workout), parts: item.parts(model.book, workout)) { picked in
                        item.pick(picked, workout, model)
                    }
                }
            } else {
                ContentUnavailableView("Not in your plan any more", systemImage: "calendar.badge.exclamationmark")
                    .identifier(.workoutMissing)
            }
        }
        .background(Style.background)
        .navigationTitle(onPages ? "" : (planned?.name ?? "Workout"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(onPages ? .hidden : .visible, for: .navigationBar)
        .toolbar(.hidden, for: .tabBar)
        .onAppear { goToCardio() }
        .onChange(of: running) { goToCardio() }
        .task(id: running) {
            if running { await model.followWorkout() }
        }
        .sheet(item: $swapping) { item in
            SwapSheet(item: item, plannedId: plannedId)
                .environmentObject(model)
        }
        .unfinishedPrompt(isPresented: $askUnfinished, workout: workout,
                          keepGoing: {}, finishAnyway: { finishAnyway = true })
        .onChange(of: askUnfinished) { _, showing in
            guard !showing, finishAnyway else { return }
            finishAnyway = false
            proceed()
        }
        .saveChangesPrompt(isPresented: $askToSave, planName: planned?.name ?? "this workout",
                           justThisTime: { end(keeping: false) }, save: { end(keeping: true) })
        .sheet(item: $summary, onDismiss: { dismiss() }) { summary in
            Group {
                if let cardio = summary.cardio.first, summary.rows.isEmpty, summary.extras.isEmpty {
                    CardioSummaryView(name: summary.name, duration: summary.duration, summary: cardio)
                } else {
                    NavigationStack { SummaryView(summary: summary, names: { model.book.name(of: $0) }) }
                }
            }
            .byobotStyle()
        }
    }

    /// Open the page for `station`, or the next one to do.
    private func open(_ station: String?) {
        guard running else { return }
        if !onPages { selection.resting = nil }
        selection.show(station ?? selection.id)
        overviewOpen = false
        paging = true
    }

    /// Cardio under way opens on its clock, as does a workout of only cardio, which skips the overview on the way in.
    private func goToCardio() {
        guard running else { return }
        model.pickUpCardio(in: plannedId)
        guard let cardio = model.cardioStep?.plan.station else { return }
        if workout?.onlyCardio == true { selection.show(cardio.id) } else { open(cardio.id) }
    }

    /// The overview's big button: start, then go to where you are.
    private func primary(_ workout: Workout) {
        guard running else {
            if let planned, model.book.activeSession == nil { model.start(planned) }
            return
        }
        let next = workout.stations.first { !$0.done && !($0.kind == .warmup && warmupSkipped) }
        if let next, next.kind == .cardio, !next.started, model.cardioClock == nil { model.startCardio(next) }
        open(next?.id ?? WorkoutPager.pages(workout).last)
    }

    private func finish() {
        if let planned, model.book.workout(planned).unfinished {
            askUnfinished = true
        } else {
            proceed()
        }
    }

    private func proceed() {
        if let planned, model.book.changed(planned) {
            askToSave = true
        } else {
            end(keeping: false)
        }
    }

    private func end(keeping: Bool) {
        guard let planned else { return }
        let workout = model.book.workout(planned)
        let extras = model.book.activeSession.map { model.book.extras(inSession: $0.id) } ?? []
        Task {
            guard let performed = await model.finish(keepChanges: keeping) else { return }
            paging = false
            overviewOpen = false
            summary = workout.summary(extras: extras, performed: performed)
        }
    }
}
