// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Someone joining a server from an invite: what they've answered, and what the turtle does meanwhile.
@MainActor
final class Joining: ObservableObject {
    enum Page {
        case username, name, email, key, fill
        /// The key is in and the door opens.
        case door
        case joined
    }

    enum Pick: Equatable {
        case empty, asking, free
        /// Someone has it, and this one like it is free.
        case taken(String?)
    }

    let invite: Invite
    let standing: Invite.Standing
    private unowned let model: AppModel

    @Published private(set) var page: Page
    @Published private(set) var take: Take
    @Published private(set) var username: String
    @Published private(set) var pick = Pick.empty
    @Published private(set) var name = ""
    @Published private(set) var email = ""
    @Published private(set) var key: Invite.Key?
    @Published private(set) var problem: String?
    @Published private(set) var working = false
    /// The key was copied, so it can be filled in.
    @Published var copied = false
    /// It was offered to a password manager and isn't there.
    @Published var unsaved = false

    private var asking: Task<Void, Never>?
    private var spent = false

    init(_ invite: Invite, _ standing: Invite.Standing, model: AppModel) {
        self.invite = invite
        self.standing = standing
        self.model = model
        username = standing.username ?? ""
        page = standing.fixed ? .name : .username
        take = Take([Trail.walkIn, Trail.username.up, Trail.username.blink, Trail.username.up])
        if standing.fixed {
            take = Take([Trail.walkIn, Trail.toName, Trail.name.up])
        } else if !username.isEmpty {
            enter(username: username, again: true)
        }
    }

    /// What to call them so far.
    var called: String { name.isEmpty ? username : name }

    /// Another server than the one this build comes with, by its name if it has one, and its address.
    var elsewhere: String? {
        guard invite.server.address != Hosted.server else { return nil }
        return [standing.serverName, invite.server.address].compactMap { $0 }.joined(separator: ", ")
    }

    func enter(username typed: String, again: Bool = false) {
        let fits = typed.lowercased().replacingOccurrences(of: " ", with: "_").filter { letter in
            letter.isASCII && (letter.isLetter || letter.isNumber || letter == "_")
        }
        let cleaned = String(fits.prefix(40))
        guard cleaned != username || again else {
            if cleaned != typed { objectWillChange.send() }
            return
        }
        asking?.cancel()
        username = cleaned
        problem = nil
        pick = cleaned.isEmpty ? .empty : .asking
        if !again { take = Take([Trail.username.reading(cleaned.count)]) }
        guard !cleaned.isEmpty else { return }
        asking = Task {
            try? await Task.sleep(for: .milliseconds(350))
            guard !Task.isCancelled else { return }
            await ask(for: cleaned)
        }
    }

    private func ask(for name: String) async {
        do {
            let found = try await invite.pick(name)
            guard name == username else { return }
            pick = found.free ? .free : .taken(found.like)
            if found.free { take = take.then([Trail.username.nod, Trail.username.happy]) }
        } catch {
            guard name == username, !Task.isCancelled else { return }
            pick = .empty
            handle(error)
        }
    }

    func enter(name typed: String) {
        let kept = String(typed.prefix(40))
        guard kept != name else { return }
        name = kept
        take = Take([kept.isEmpty ? Trail.name.up : Trail.name.reading(kept.count)])
    }

    func enter(email typed: String) {
        let had = hasEmail
        email = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        problem = nil
        if had != hasEmail { take = Take([hasEmail ? Trail.envelopeSealed : Trail.envelopeEmpty]) }
    }

    var hasEmail: Bool {
        let parts = email.split(separator: "@", omittingEmptySubsequences: false)
        return parts.count == 2 && !parts[0].isEmpty && parts[1].contains(".") && !parts[1].hasSuffix(".") && !parts[1].hasPrefix(".")
    }

    /// Go on from the page that's showing.
    func next() {
        guard !working else { return }
        problem = nil
        switch page {
        case .username:
            guard pick == .free else { return }
            show(.name, Take([Trail.toName, Trail.name.up, Trail.name.blink, Trail.name.up]))
        case .name:
            name = name.trimmingCharacters(in: .whitespaces)
            let hop: [Trail.Clip] = name.isEmpty ? [] : [Trail.nameHop]
            if standing.asksEmail {
                show(.email, Take(hop + [Trail.toEmail, Trail.envelopeOut, hasEmail ? Trail.envelopeSealed : Trail.envelopeEmpty]))
            } else {
                makeKey(hop + [Trail.toEmail])
            }
        case .email:
            guard hasEmail else { return }
            makeKey([Trail.envelopeSealed, Trail.envelopeIn])
        case .key:
            show(.fill, Take([Trail.toDoor, Trail.door]))
        case .fill, .door, .joined:
            break
        }
    }

    /// Go back a page. From the first one that leaves sign-up.
    func back() {
        problem = nil
        switch page {
        case .name where !standing.fixed: show(.username, Take([Trail.username.happy]))
        case .email: show(.name, Take([Trail.name.happy]))
        case .key where standing.asksEmail: show(.email, Take([Trail.envelopeSealed]))
        case .key: show(.name, Take([Trail.name.happy]))
        case .fill: show(.key, Take([Trail.key]))
        default: model.joining = nil
        }
    }

    private func show(_ page: Page, _ take: Take) {
        withAnimation(Motion.change) { self.page = page }
        self.take = take
    }

    private func makeKey(_ first: [Trail.Clip]) {
        working = true
        Task {
            defer { working = false }
            do {
                key = try await invite.makeKey(email: standing.asksEmail ? email : nil)
                (copied, unsaved) = (false, false)
                show(.key, Take(first + [Trail.toKey, Trail.keyOut, Trail.key]))
            } catch {
                handle(error)
            }
        }
    }

    /// The key as someone typed it back.
    func join(filling typed: String) {
        let plain = { (key: String) -> String in key.lowercased().filter { $0.isLetter || $0.isNumber } }
        guard let key, plain(typed) == plain(key.signInKey) else {
            problem = "That isn’t the key. Go back to see it again."
            return
        }
        join()
    }

    /// Open the account with the key, sign in with it and take the logbook. Each part that's done stays done.
    func join() {
        guard !working, let key else { return }
        let from = page
        working = true
        problem = nil
        if from != .fill { take = Take([Trail.toDoor, Trail.door]) }
        show(.door, take)
        Task {
            defer { working = false }
            do {
                if !spent {
                    try await invite.join(with: key)
                    spent = true
                }
                if !model.hasLogbook {
                    try await model.signIn(invite.server.address, as: username, key: key.signInKey)
                }
                guard model.hasLogbook else {
                    stay(on: from)
                    problem = model.syncProblem ?? "Your server didn’t answer. Try again."
                    return
                }
                if !name.isEmpty { model.callMe(name) }
                take = take.then([Trail.wind, Trail.keyIn])
                try? await Task.sleep(for: .seconds(UIAccessibility.isReduceMotionEnabled ? 0 : take.left()))
                show(.joined, Take([Trail.through, Trail.hops, Trail.arrived]))
            } catch {
                stay(on: from)
                handle(error)
            }
        }
    }

    private func stay(on page: Page) { show(page, Take([page == .fill ? Trail.door : Trail.key])) }

    func done() { withAnimation(Motion.change) { model.joining = nil } }

    /// An invite that's gone ends it. Anything else can be tried again.
    private func handle(_ error: Error) {
        guard let refusal = error as? Refusal else {
            problem = error.localizedDescription
            return
        }
        if refusal.code == "not_found" {
            model.message = AppModel.spentInvite
            model.joining = nil
        } else {
            problem = "\(refusal.message.prefix(1).uppercased())\(refusal.message.dropFirst())."
        }
    }
}
