// A session with no plan, or one whose plan is gone: what you've logged, tap to edit, swipe to undo.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

struct SessionView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    /// The planned session this screen continues, or nil for an unplanned one.
    let plannedId: String?
    @State private var logging: LogTarget?
    @State private var confirmFinish = false

    private var active: PerformedSession? { model.book.activeSession }

    /// This screen's session is the one running.
    private var running: Bool {
        guard let active else { return false }
        return active.plannedSessionId == plannedId
    }

    var body: some View {
        List {
            if running, let active {
                Section("Logged") {
                    ForEach(model.book.efforts(inSession: active.id)) { effort in
                        Button {
                            logging = LogTarget(editing: effort)
                        } label: {
                            VStack(alignment: .leading) {
                                Text(model.book.name(of: effort.activityId)).foregroundStyle(.primary)
                                Text(Format.metrics(effort.metrics)).font(.subheadline).foregroundStyle(.secondary)
                            }
                        }
                        .identifier(AccessibilityId.child(.sessionLogged, effort.id))
                        .swipeActions {
                            Button("Undo", role: .destructive) { model.undo(effort) }
                                .tint(Style.dangerFill)
                                .identifier(.sessionUndo)
                        }
                    }
                }
            }
            Section {
                if running || active == nil { GymMenu() }
                if running {
                    Button("Log something else") { logging = LogTarget(editing: nil) }.identifier(.sessionLogElse)
                    Button("Finish session") { confirmFinish = true }.identifier(.sessionFinish)
                } else if active != nil {
                    Text("Finish the session you're in before starting another.").foregroundStyle(.secondary)
                        .identifier(.sessionBlocked)
                } else {
                    Button("Start a session") { model.start(nil, name: "Session") }.identifier(.sessionStart)
                }
            }
        }
        .navigationTitle(active?.name ?? "session")
        .sheet(item: $logging) { target in
            NavigationStack {
                LogEffortView(planned: nil, round: nil, activity: nil, editing: target.editing)
            }
            .environmentObject(model)
            .byobotStyle()
        }
        .confirmationDialog("Finish this session?", isPresented: $confirmFinish, titleVisibility: .visible) {
            Button("Finish") {
                Task {
                    await model.finish()
                    dismiss()
                }
            }
            .identifier(.sessionFinishConfirm)
        }
    }
}

struct LogTarget: Identifiable {
    var editing: PerformedEffort?
    var id: String { editing?.id ?? "-" }
}
