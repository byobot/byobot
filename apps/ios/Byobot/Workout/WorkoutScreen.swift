// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// A planned session's page: the cardio clock when every effort in it is cardio, else the lifting screen.
struct WorkoutScreen: View {
    @EnvironmentObject var model: AppModel
    let plannedId: String

    var body: some View {
        if let planned = model.book.plannedSession(plannedId), CardioPlan(model.book.workout(planned)) != nil {
            CardioWorkoutView(plannedId: plannedId)
        } else {
            WorkoutView(plannedId: plannedId)
        }
    }
}
