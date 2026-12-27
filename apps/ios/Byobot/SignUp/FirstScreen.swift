// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The first thing someone sees: the turtle's day, and the ways in. An invite that waits on the clipboard is a tap away.
struct FirstScreen: View {
    private enum Page: Hashable {
        case openInvite, signIn, ownServer
    }

    @EnvironmentObject var model: AppModel
    @Environment(\.scenePhase) private var phase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pages: [Page] = []
    @State private var start = Date()
    @State private var invited = false
    @State private var accepted: Date?
    @State private var busy = false

    var body: some View {
        NavigationStack(path: $pages) {
            VStack(spacing: 0) {
                DayStory(start: start, accepted: accepted).ignoresSafeArea(edges: .top)
                Wordmark(cell: 6).padding(.top, Space.xl).padding(.bottom, Space.xl)
                VStack(spacing: Space.s) { ways }
                    .padding(.horizontal, Space.page)
                    .padding(.bottom, Space.m)
                    .disabled(busy)
            }
            .background(Style.background)
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: Page.self) { page in
                switch page {
                case .openInvite: OpenInvite(opened: bring) { pages.append(.ownServer) }
                case .signIn: SignInView(ownServer: false)
                case .ownServer: SignInView(ownServer: true)
                }
            }
        }
        .task(id: phase) {
            if phase == .active, accepted == nil { invited = await Clipboard.hasLink() }
        }
        .task(id: model.opened) {
            guard let invite = model.opened else { return }
            await accept(invite)
        }
    }

    @ViewBuilder private var ways: some View {
        if invited {
            Text("You’re invited").font(.title2.weight(.semibold)).foregroundStyle(Style.text)
                .padding(.bottom, Space.xs)
                .identifier(.welcomeInvited)
            Button("Accept invite") { fromClipboard() }.buttonStyle(.primary).identifier(.welcomeAccept)
        } else {
            Button("I have an invite") { pages = [.openInvite] }.buttonStyle(.primary).identifier(.welcomeInvite)
        }
        Button("Sign in") { pages = [Hosted.server == nil ? .ownServer : .signIn] }
            .buttonStyle(.quiet)
            .identifier(.welcomeSignIn)
        if !invited {
            Button("Look around") { model.startDemo() }
                .font(.callout.weight(.semibold))
                .foregroundStyle(Style.accent)
                .frame(minHeight: 44)
                .identifier(.welcomeSample)
        }
    }

    private func fromClipboard() {
        busy = true
        Task {
            let text = await Clipboard.text()
            busy = false
            if let invite = text.flatMap(Invite.init) { bring(invite) } else { pages = [.openInvite] }
        }
    }

    private func bring(_ invite: Invite) { model.opened = invite }

    /// The turtle takes the invite and leaves with it, while the server says what it's for.
    private func accept(_ invite: Invite) async {
        pages = []
        busy = true
        let left = Date()
        accepted = left
        async let found = model.look(at: invite)
        let leaves = reduceMotion ? left : DayStory.clock.left(since: start, accepted: left)
        try? await Task.sleep(for: .seconds(max(0, leaves.timeIntervalSinceNow)))
        let joining = await found
        busy = false
        model.opened = nil
        if let joining {
            withAnimation(Motion.change) { model.joining = joining }
        } else {
            (start, accepted) = (Date(), nil)
        }
    }
}

/// For an invite that isn't on the clipboard, or that you'd rather paste yourself.
private struct OpenInvite: View {
    let opened: (Invite) -> Void
    let ownServer: () -> Void
    @State private var problem: String?

    var body: some View {
        TrailPage(take: Take([Trail.username.idle])) {
            Question("Open your invite")
            Text("Tap the link you were sent, or paste it here.").font(.body).foregroundStyle(Style.secondary)
                .padding(.top, Space.s)
            Problem(text: problem, id: .openInviteProblem)
        } buttons: {
            PasteLink { text in
                if let invite = text.flatMap(Invite.init) { opened(invite) } else { problem = "That isn’t a byobot invite." }
            }
            .frame(height: 56)
            Button("Use your own server", action: ownServer).buttonStyle(.quiet).identifier(.openInviteOwnServer)
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Signed in, with the logbook still to come.
struct WaitingForLogbook: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        TrailPage(take: Take([Trail.arrived])) {
            Question("Getting your logbook")
            Text("From \(model.serverName)").foregroundStyle(Style.secondary).padding(.top, Space.s)
                .identifier(.welcomeSignedIn)
            Problem(text: model.syncProblem, id: .welcomeProblem)
        } buttons: {
            Button("Try again") { Task { await model.sync() } }
                .buttonStyle(.primary)
                .disabled(model.syncing)
                .identifier(.welcomeTryAgain)
            Button("Sign out") { Task { await model.signOut() } }.buttonStyle(.quiet).identifier(.welcomeSignOut)
        }
    }
}

/// The byobot server this build comes with, if it has one. Any other is typed in.
enum Hosted {
    static let server: String? = {
        let named = Bundle.main.object(forInfoDictionaryKey: "ByobotServer") as? String ?? ""
        return named.isEmpty ? nil : named
    }()

    /// This build may save a sign-in key for `server`: the two name each other.
    static func saves(_ server: URL) -> Bool { server.host() == Self.server && server.port == nil }
}
