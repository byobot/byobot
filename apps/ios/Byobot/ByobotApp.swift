// The byobot iPhone app: your week's plan, logged set by set.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import AppIntents
import ByobotGlance
import ByobotKit
import SwiftUI

@main
struct ByobotApp: App {
    @StateObject private var model = AppModel.shared
    @Environment(\.scenePhase) private var phase

    init() {
        Style.setUpBars()
        WorkoutControl.run = { await AppModel.shared.control($0) }
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .environmentObject(model.strap)
                .byobotStyle()
                .task(id: phase == .active && model.book.activeSession != nil) {
                    if phase == .active, model.book.activeSession != nil { await model.followWorkout() }
                }
                .task(id: model.book.activeSession?.id) { await model.keepTime() }
        }
        .onChange(of: phase) { _, now in
            switch now {
            case .active:
                // Coming to the front: a new day may show another plan, and Apple Health and your server may have more.
                Task {
                    await model.refresh()
                    await model.readHealth()
                    await model.sync()
                }
            case .background:
                model.scheduleBackgroundSync()
            default:
                break
            }
        }
        .backgroundTask(.appRefresh(AppModel.backgroundSync)) { [model] in
            await model.scheduleBackgroundSync()
            await model.sync()
        }
    }
}

struct ByobotIntents: AppIntentsPackage {
    static var includedPackages: [any AppIntentsPackage.Type] { [GlanceIntents.self] }
}
