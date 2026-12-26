// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A planned session from its overview to its last step: the list of everything in it to change before or after you
/// start, and once you have, a page for the warm-up, each exercise, each superset and the cardio that you swipe between.
struct WorkoutView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let plannedId: String
    @State private var now = Date()
    @State private var paging = false
    @State private var page: String?
    @State private var swapping: Swapping?
    @State private var adding: Adding?
    @State private var askToSave = false
    @State private var askUnfinished = false
    @State private var finishAnyway = false
    @State private var summary: SessionSummary?
    @State private var warmUpSkipped = false
    private let ticker = Timer.publish(every: 0.25, on: .main, in: .common).autoconnect()

    private var planned: PlannedSession? { model.book.plannedSession(plannedId) }
    private var running: Bool { model.book.activeSession?.plannedSessionId == plannedId }

    var body: some View {
        Group {
            if let planned {
                let workout = model.book.workout(planned)
                ZStack {
                    WorkoutOverview(workout: workout, editable: running || !model.book.isDone(planned), now: now,
                                    warmUpSkipped: warmUpSkipped, open: open, swap: { swapping = $0 },
                                    add: { adding = $0 }, primary: { primary(workout) })
                    if paging && running {
                        WorkoutPager(workout: workout, page: $page, now: now, warmUpSkipped: $warmUpSkipped,
                                     overview: { withAnimation(Motion.change) { paging = false } },
                                     swap: { swapping = $0 }, finish: finish)
                            .transition(.move(edge: .bottom))
                            .zIndex(1)
                    }
                }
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
        .navigationTitle(paging && running ? "" : (planned?.name ?? "Workout"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(paging && running ? .hidden : .visible, for: .navigationBar)
        .toolbar(.hidden, for: .tabBar)
        .onAppear { goToCardio() }
        .onChange(of: running) { goToCardio() }
        .onReceive(ticker) { now = $0 }
        .task(id: running) {
            if running { await model.followWorkout() }
        }
        .sheet(item: $swapping) { item in
            SwapSheet(item: item, plannedId: plannedId)
                .environmentObject(model)
        }
        .unfinishedPrompt(isPresented: $askUnfinished, workout: planned.map { model.book.workout($0) },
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
        page = station ?? page
        withAnimation(Motion.change) { paging = true }
    }

    /// Cardio under way opens on its clock, as does a workout that starts with it.
    private func goToCardio() {
        guard running else { return }
        model.pickUpCardio(in: plannedId)
        if let cardio = model.cardioStep?.plan.station { open(cardio.id) }
    }

    /// The overview's big button: start, then go to where you are.
    private func primary(_ workout: Workout) {
        guard running else {
            if let planned, model.book.activeSession == nil { model.start(planned) }
            return
        }
        let next = workout.stations.first { !$0.done && !($0.kind == .warmUp && warmUpSkipped) }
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
            summary = workout.summary(extras: extras, performed: performed)
        }
    }
}
