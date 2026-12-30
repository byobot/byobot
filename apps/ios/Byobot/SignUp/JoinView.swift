// Copyright The byobot Authors. Licensed under Apache-2.0.

import AuthenticationServices
import ByobotKit
import SwiftUI

/// Joining from an invite: a username, a name, an email address and a key, then you're in.
struct JoinView: View {
    private enum Sheet: String, Identifiable {
        case email, ai, whoop
        var id: String { rawValue }
    }

    @Environment(AppModel.self) var model
    @ObservedObject var joining: Joining
    @Environment(\.authorizationController) private var passwords
    @FocusState private var typing: Bool
    @State private var filled = ""
    @State private var saving = false
    @State private var sheet: Sheet?
    @State private var whoop: URL?

    var body: some View {
        NavigationStack {
            TrailPage(take: joining.take) { content } buttons: { buttons }
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    if joining.page != .door, joining.page != .joined {
                        BarItem(placement: .topBarLeading) {
                            Button { back() } label: { Image(systemName: isFirst ? "xmark" : "chevron.backward") }
                                .accessibilityLabel(isFirst ? "Close" : "Back")
                                .disabled(joining.working)
                                .identifier(.joinBack)
                        }
                    }
                }
        }
        .sheet(item: $sheet) { sheet in
            Group {
                switch sheet {
                case .email:
                    NavigationStack {
                        EmailView(sent: true)
                            .toolbar { SheetButton("Later", .cancellationAction, id: .emailLater) { self.sheet = nil } }
                    }
                case .ai: ConnectAISheet()
                case .whoop:
                    if let whoop { WebPage(url: whoop) { self.sheet = nil } }
                }
            }
            .byobotStyle()
            .onDisappear { Task { await model.readAccount() } }
        }
    }

    private var isFirst: Bool { joining.page == (joining.standing.fixed ? .name : .username) }

    private func back() {
        filled = ""
        joining.back()
    }

    @ViewBuilder private var content: some View {
        switch joining.page {
        case .username: username
        case .name:
            Question("What should we call you?")
            AnswerField(prompt: "Your name", text: Binding(get: { joining.name }, set: { joining.enter(name: $0) }),
                        kind: .givenName, id: .joinName, next: joining.next)
            Problem(text: joining.problem, id: .joinProblem)
        case .email:
            Question(joining.name.isEmpty ? "What’s your email?" : "What’s your email, \(joining.name)?")
            AnswerField(prompt: "you@example.com", text: Binding(get: { joining.email }, set: { joining.enter(email: $0) }),
                        kind: .emailAddress, id: .joinEmail, next: joining.next)
            Problem(text: joining.problem, id: .joinProblem)
        case .key: key
        case .fill: fill
        case .door: Color.clear.frame(height: 1).accessibilityLabel("Joining")
        case .joined: joined
        }
    }

    @ViewBuilder private var username: some View {
        if let elsewhere = joining.elsewhere {
            Text(elsewhere).font(.subheadline).foregroundStyle(Style.secondary).padding(.bottom, Space.xs)
                .identifier(.joinServer)
        }
        Question("Pick a username")
        AnswerField(prompt: "sam", text: Binding(get: { joining.username }, set: { joining.enter(username: $0) }),
                    kind: .username, id: .joinUsername, next: joining.next) {
            switch joining.pick {
            case .free:
                Image(systemName: "checkmark").font(.title3.bold()).foregroundStyle(Style.success)
                    .accessibilityLabel("Free")
                    .identifier(.joinFree)
            case .asking: ProgressView()
            case .empty, .taken: EmptyView()
            }
        }
        if case .taken(let like) = joining.pick {
            HStack(spacing: Space.m) {
                Text("Someone has this one").font(.callout).foregroundStyle(Style.danger).identifier(.joinTaken)
                Spacer(minLength: 0)
                if let like {
                    Button("Use \(like)") { joining.enter(username: like) }
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(Style.accent)
                        .padding(.horizontal, Space.l)
                        .frame(minHeight: 44)
                        .background(Style.surface, in: Capsule())
                        .identifier(.joinUseLike)
                }
            }
            .padding(.top, Space.s)
        }
        Problem(text: joining.problem, id: .joinProblem)
    }

    @ViewBuilder private var key: some View {
        Question(joining.unsaved ? "It isn’t saved yet" : "This key is yours, \(joining.called)")
        Text(joining.unsaved ? "Save it or copy it somewhere safe. Nobody can look it up for you."
                             : "You’ll need it to sign in on a new phone. Nobody can look it up for you.")
            .foregroundStyle(Style.secondary)
            .padding(.top, Space.s)
        Card {
            HStack(spacing: Space.s) {
                Text(keyText).font(.title3.monospaced()).lineSpacing(6).foregroundStyle(Style.text)
                    .minimumScaleFactor(0.7)
                    .accessibilityLabel(joining.key?.signInKey ?? "")
                    .identifier(.joinKey)
                Spacer(minLength: 0)
                CopyButton(label: "Copy key", copied: joining.copied, action: copy).identifier(.joinCopy)
            }
        }
        .padding(.top, Space.l)
        Problem(text: joining.problem, id: .joinProblem)
    }

    /// Two lines of its groups of five.
    private var keyText: String {
        let groups = (joining.key?.signInKey ?? "").split(separator: "-")
        guard groups.count > 3 else { return groups.joined(separator: "-") }
        return groups.prefix(3).joined(separator: "-") + "-\n" + groups.dropFirst(3).joined(separator: "-")
    }

    @ViewBuilder private var fill: some View {
        Question("Now fill it in")
        Card(padding: Space.l) {
            LabeledContent("Username", value: joining.username).frame(minHeight: 36)
            RowDivider().padding(.vertical, Space.s)
            HStack {
                Text("Sign-in key")
                SecureField("Tap to fill", text: $filled)
                    .textContentType(.password)
                    .multilineTextAlignment(.trailing)
                    .submitLabel(.join)
                    .focused($typing)
                    .onSubmit(tryFilled)
                    .identifier(.joinFill)
            }
            .frame(minHeight: 36)
        }
        .padding(.top, Space.l)
        .onAppear { typing = true }
        Problem(text: joining.problem, id: .joinProblem)
    }

    /// Another key than theirs is cleared, to fill in again.
    private func tryFilled() {
        joining.join(filling: filled)
        if joining.problem != nil { filled = "" }
    }

    @ViewBuilder private var joined: some View {
        let account = model.serverAccount
        Question("You’re in, \(joining.called)")
        Card(padding: Space.l) {
            Offer(title: "Your AI", detail: model.assistant?.name ?? "Plans your week", action: "Connect",
                  done: model.assistant != nil, id: .joinedAi) { sheet = .ai }
            if let email = account?.email, email.asked, let address = email.address {
                RowDivider()
                Offer(title: "Confirm your email", detail: address, action: "Enter code", done: email.confirmed,
                      id: .joinedEmail) { sheet = .email }
            }
            if model.health.available {
                RowDivider()
                Offer(title: "Apple Health", detail: "Sleep, weight, heart", action: "Turn on", done: model.healthEnabled,
                      id: .joinedHealth) { Task { await model.enableHealth() } }
            }
            if let connected = account?.whoop, connected != .notOffered {
                RowDivider()
                Offer(title: "WHOOP", detail: "Recovery and strain", action: "Connect", done: connected == .connected,
                      id: .joinedWhoop) { connectWhoop() }
            }
        }
        .padding(.top, Space.l)
        .readsAssistant()
    }

    private func connectWhoop() {
        Task {
            whoop = await model.whoopLink()
            if whoop != nil { sheet = .whoop }
        }
    }

    @ViewBuilder private var buttons: some View {
        switch joining.page {
        case .username: goOn(joining.pick == .free)
        case .name:
            if joining.name.isEmpty {
                Button("Skip") { joining.next() }.buttonStyle(.quiet).disabled(joining.working).identifier(.joinSkip)
            } else {
                goOn(true)
            }
        case .email: goOn(joining.hasEmail)
        case .key:
            if joining.copied {
                goOn(true)
            } else if canSave {
                Button("Save key") { Task { await save() } }.buttonStyle(.primary).disabled(saving).identifier(.joinSave)
            } else {
                Button("Copy key", action: copy).buttonStyle(.primary).identifier(.joinSave)
            }
        case .fill:
            Button("Join", action: tryFilled)
                .buttonStyle(.primary)
                .opacity(filled.isEmpty ? 0.5 : 1)
                .disabled(filled.isEmpty)
                .identifier(.joinJoin)
        case .door: EmptyView()
        case .joined:
            Button("Make your plan") {
                joining.done()
                model.makePlan()
            }
            .buttonStyle(.primary)
            .identifier(.joinedPlan)
            Button("Later") { joining.done() }.buttonStyle(.quiet).identifier(.joinedLater)
        }
    }

    private func goOn(_ ready: Bool) -> some View {
        Button("Continue") { joining.next() }
            .buttonStyle(.primary)
            .opacity(ready ? 1 : 0.5)
            .disabled(!ready || joining.working)
            .identifier(.joinContinue)
    }

    private var canSave: Bool {
        guard #available(iOS 26.2, *) else { return false }
        return Hosted.saves(joining.invite.server)
    }

    private func copy() {
        guard let key = joining.key?.signInKey else { return }
        Clipboard.copy(key: key)
        joining.copied = true
    }

    /// Hand the key to the phone's password manager, then ask for it back: iOS doesn't say whether it was saved.
    private func save() async {
        guard #available(iOS 26.2, *), let key = joining.key?.signInKey,
              let place = ASAutoFillURLScope(url: joining.invite.server),
              let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first
        else { return }
        saving = true
        defer { saving = false }
        let credential = ASPasswordCredential(user: joining.username, password: key)
        try? await ASCredentialDataManager().save(password: credential, for: place, title: "byobot", anchor: window)
        let asked = try? await passwords.performRequests([ASAuthorizationPasswordProvider().createRequest()],
                                                         options: .preferImmediatelyAvailableCredentials)
        if case .password(let found)? = asked, found.password == key {
            joining.join()
        } else {
            joining.unsaved = true
        }
    }
}

/// Something to set up now or later, on the page that says you're in.
private struct Offer: View {
    let title: String
    let detail: String
    let action: String
    let done: Bool
    let id: AccessibilityId
    let run: () -> Void

    var body: some View {
        HStack(spacing: Space.m) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.headline).foregroundStyle(Style.text)
                Text(detail).font(.subheadline).foregroundStyle(Style.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            if done {
                Image(systemName: "checkmark").font(.headline).foregroundStyle(Style.success)
                    .accessibilityLabel("Done")
            } else {
                Button(action, action: run)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Style.text)
                    .padding(.horizontal, Space.l)
                    .frame(minHeight: 36)
                    .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
                    .buttonStyle(.plain)
                    .identifier(id)
            }
        }
        .frame(minHeight: 72)
    }
}

/// The copy icon, which turns into a check once it's used.
struct CopyButton: View {
    let label: String
    let copied: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: copied ? "checkmark" : "square.on.square")
                .font(.title3.weight(.medium))
                .foregroundStyle(copied ? Style.success : Style.accent)
                .frame(width: 44, height: 44)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(copied ? "Copied" : label)
    }
}
