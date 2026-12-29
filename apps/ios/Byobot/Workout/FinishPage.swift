// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The last page: what the workout comes to so far, pictured, then what's left to do and each exercise beside the last
/// time.
struct FinishPage: View {
    @Environment(AppModel.self) var model
    let workout: Workout
    let selection: PagerSelection
    @State private var playing = false

    var body: some View {
        if let session = model.book.activeSession, let start = Timestamp.date(session.startedAt) {
            TimelineView(.periodic(from: start, by: 60)) { _ in
                RecapView(name: workout.session.name, recap: model.book.recap(workout),
                          turn: model.book.place(of: session), seconds: Date.now.timeIntervalSince(start),
                          finished: !workout.unfinished, playing: playing)
            }
            .overlay(alignment: .bottom) {
                LinearGradient(colors: [Style.background.opacity(0), Style.background], startPoint: .top, endPoint: .bottom)
                    .frame(height: Space.xl)
                    .allowsHitTesting(false)
            }
            .onReceive(selection.$id) { playing = $0 == WorkoutPager.finishPage }
        }
    }
}

/// Finish, and with something left the way back to it. It waits for the page to land, so a second tap on the last
/// page's name isn't one on Finish.
struct FinishBar: View {
    let workout: Workout
    let show: (String) -> Void
    let finish: () -> Void
    @State private var landed = false

    var body: some View {
        ZStack {
            Color.clear
            if landed {
                Group {
                    if let left {
                        ActionBar(secondary: .init(title: "Finish", id: .workoutFinish, run: finish),
                                  primary: .init(title: WorkoutNames.title(left, in: workout), id: .recapNext) { show(left.id) })
                    } else {
                        ActionBar(primary: .init(title: "Finish", icon: "checkmark", id: .workoutFinish, run: finish))
                    }
                }
                .transition(.opacity)
            }
        }
        .padding(.horizontal, Space.page)
        .task {
            try? await Task.sleep(for: .milliseconds(350))
            withAnimation(Motion.change) { landed = true }
        }
    }

    /// The first page with a working set or a cardio step still to do.
    private var left: Station? {
        workout.stations.first { station in
            station.kind == .cardio ? !station.done : station.working.contains { $0.logged == nil }
        }
    }
}
