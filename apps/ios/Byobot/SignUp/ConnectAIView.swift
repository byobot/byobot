// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// How the AI you already use reaches your logbook.
struct ConnectAIView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var copied = false

    private var address: String { "\(model.server?.absoluteString ?? "")/mcp" }

    var body: some View {
        SettingsPage(title: "Connect your AI") {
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
                step(1, "In Claude or ChatGPT, add a connector with this address.")
                step(2, "Sign in with **\(model.serverAccount?.account ?? "your username")** and your key.")
                step(3, "Keep **Also let it make changes** ticked so it can write your plan.")
            }
        }
        .toolbar { SheetButton("Done", .confirmationAction, id: .connectAiDone) { dismiss() } }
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
