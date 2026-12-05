// The byobot iPhone app: your week's plan, logged set by set.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

@main
struct ByobotApp: App {
    @StateObject private var model = AppModel()
    @Environment(\.scenePhase) private var phase

    init() { Style.setUpBars() }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .byobotStyle()
        }
        .onChange(of: phase) { _, now in
            // Coming to the front: a new day may show another plan, and Apple Health may have more.
            guard now == .active else { return }
            Task {
                await model.refresh()
                await model.readHealth()
            }
        }
    }
}
