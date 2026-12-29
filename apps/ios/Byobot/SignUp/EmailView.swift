// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The address your server can write to you at: the code that confirms it, or another address.
struct EmailView: View {
    /// A code is on its way already.
    let sent: Bool
    @Environment(AppModel.self) var model
    @Environment(\.dismiss) private var dismiss
    @FocusState private var typing: Bool
    @State private var take = Take([Trail.arrived])
    @State private var changing = false
    @State private var address = ""
    /// Where the last code went.
    @State private var sentTo: String?
    @State private var code = ""
    @State private var problem: String?
    @State private var working = false

    var body: some View {
        TrailPage(take: take) {
            if changing { change } else { confirm }
            Problem(text: problem, id: .emailProblem)
        } buttons: {
            if changing {
                Button("Continue") { send(to: address) }
                    .buttonStyle(.primary)
                    .opacity(address.contains("@") ? 1 : 0.5)
                    .disabled(!address.contains("@") || working)
                    .identifier(.emailSend)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.hidden, for: .navigationBar)
        .task {
            let email = model.serverAccount?.email
            sentTo = email?.address
            if email?.address == nil || email?.confirmed == true {
                changing = true
            } else if sent {
                take = Take([Trail.codeOut, Trail.code])
            } else if let address = email?.address {
                send(to: address)
            }
        }
    }

    @ViewBuilder private var confirm: some View {
        Question("Check your email")
        Text("We sent a code to \(sentTo ?? "")").foregroundStyle(Style.secondary).padding(.top, Space.s)
        CodeField(code: $code, typing: $typing).padding(.top, Space.l)
            .onAppear { typing = true }
            .onChange(of: code) { if code.count == CodeField.digits { check() } }
        HStack {
            Button("Send it again") { send(to: sentTo ?? "") }.identifier(.emailAgain)
            Spacer()
            Button("Change email") {
                (changing, problem) = (true, nil)
                take = Take([Trail.arrived])
            }
            .identifier(.emailChange)
        }
        .font(.callout.weight(.semibold))
        .foregroundStyle(Style.accent)
        .frame(minHeight: 44)
        .padding(.top, Space.xs)
        .disabled(working)
    }

    @ViewBuilder private var change: some View {
        Question("What’s your email?")
        AnswerField(prompt: sentTo ?? "you@example.com", text: $address, kind: .emailAddress, id: .emailAddress) {
            if address.contains("@"), !working { send(to: address) }
        }
    }

    private func send(to address: String) {
        run {
            try await model.sendCode(to: address)
            (sentTo, code, changing) = (address, "", false)
            take = Take([Trail.codeOut, Trail.code])
        }
    }

    private func check() {
        run {
            do {
                try await model.confirmEmail(code)
                dismiss()
            } catch {
                code = ""
                throw error
            }
        }
    }

    private func run(_ work: @escaping @MainActor () async throws -> Void) {
        guard !working else { return }
        (working, problem) = (true, nil)
        Task {
            do { try await work() } catch { problem = error.localizedDescription }
            working = false
        }
    }
}

/// A code's digits, a box each, over one field that takes them all and that iOS fills from the email.
private struct CodeField: View {
    static let digits = 6

    @Binding var code: String
    let typing: FocusState<Bool>.Binding

    var body: some View {
        TextField("", text: Binding(get: { code }, set: { code = String($0.filter(\.isNumber).prefix(Self.digits)) }))
            .keyboardType(.numberPad)
            .textContentType(.oneTimeCode)
            .focused(typing)
            .foregroundStyle(.clear)
            .tint(.clear)
            .frame(maxWidth: .infinity, minHeight: 58)
            .background(boxes)
            .accessibilityLabel("Code")
            .identifier(.emailCode)
    }

    private var boxes: some View {
        HStack(spacing: Space.s) {
            ForEach(0..<Self.digits, id: \.self) { place in
                let box = RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
                Text(digit(place)).font(.title.bold().monospacedDigit()).foregroundStyle(Style.text)
                    .frame(maxWidth: .infinity, minHeight: 58)
                    .background(Style.surface, in: box)
                    .overlay { if place == code.count { box.strokeBorder(Style.accent, lineWidth: 2) } }
            }
        }
        .accessibilityHidden(true)
    }

    private func digit(_ place: Int) -> String {
        place < code.count ? String(code[code.index(code.startIndex, offsetBy: place)]) : ""
    }
}
