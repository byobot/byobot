// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Connecting the AI you already use, on a page of its own: `app`'s steps, or which one first.
struct ConnectAISheet: View {
    @Environment(\.dismiss) private var dismiss
    var app: Assistant.App?

    var body: some View {
        NavigationStack {
            if let app { ConnectSteps(app: app, done: { dismiss() }) } else { ConnectAIView(done: { dismiss() }) }
        }
    }
}

struct ConnectAIView: View {
    /// Closes the sheet it's in.
    var done: (() -> Void)?

    var body: some View {
        SettingsPage(title: "Which AI do you use?") {
            Section {
                ForEach(Assistant.App.allCases, id: \.self) { app in row(app.rawValue, app) }
                row("Another one", nil)
            }
        }
        .navigationBarTitleDisplayMode(.large)
        .toolbar {
            if let done { SheetButton("Done", .confirmationAction, id: .connectAiDone, action: done) }
        }
    }

    private func row(_ name: String, _ app: Assistant.App?) -> some View {
        NavigationLink(name) { ConnectSteps(app: app, done: done) }.identifier(AccessibilityId.child(.connectAiApp, name))
    }
}

/// How one AI reaches your logbook.
private struct ConnectSteps: View {
    @Environment(AppModel.self) var model
    @Environment(\.openURL) private var openURL
    let app: Assistant.App?
    let done: (() -> Void)?
    @State private var copied = false

    private var address: String { "\(model.server?.absoluteString ?? "")/mcp" }

    var body: some View {
        SettingsPage(title: app?.rawValue ?? "Your AI") {
            Section {
                HStack {
                    Text(address).font(.footnote.monospaced()).lineLimit(1).minimumScaleFactor(0.7)
                    Spacer(minLength: 0)
                    CopyButton(label: "Copy address", copied: copied) {
                        UIPasteboard.general.string = address
                        copied = true
                    }
                    .identifier(.connectAiCopy)
                }
            }
            Section {
                step(1, add)
                step(2, "Sign in with **\(model.serverAccount?.account ?? "your username")** and your key.")
                step(3, "Keep **Also let it make changes** ticked so it can write your plan.")
            }
        }
        .toolbar {
            if let done { SheetButton("Done", .confirmationAction, id: .connectAiDone, action: done) }
        }
        .safeAreaInset(edge: .bottom) {
            if app == .claude, let link = Assistant.claudeConnector(for: address) {
                BottomAction(aboveTabBar: done == nil) {
                    Button("Add it in Claude") { openURL(link) }.buttonStyle(.primary).identifier(.connectAiOpen)
                }
            }
        }
    }

    private var add: LocalizedStringKey {
        switch app {
        case .claude: "In Claude, add a custom connector with this address."
        case .chatGPT: "On chatgpt.com, open **Plugins** and add a custom MCP server with this address."
        case .gemini: "On gemini.google.com, open **Settings**, then **Connected Apps**, and add a custom app with this address."
        case nil: "In your AI’s settings, add a connector with this address."
        }
    }

    private func step(_ number: Int, _ text: LocalizedStringKey) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.m) {
            Text("\(number)").font(.footnote.bold()).foregroundStyle(Style.accent)
                .frame(width: 26, height: 26)
                .background(Style.raised, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            Text(text)
        }
    }
}

extension View {
    /// Looks up which AI reaches your logbook as this shows, and once you're back from connecting one.
    func readsAssistant() -> some View { modifier(ReadsAssistant()) }
}

private struct ReadsAssistant: ViewModifier {
    @Environment(AppModel.self) var model
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        content.task(id: phase) {
            if phase == .active { await model.readAssistant() }
        }
    }
}
