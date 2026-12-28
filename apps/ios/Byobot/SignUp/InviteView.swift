// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import LinkPresentation
import SwiftUI

/// The server's admin sends someone an invite. It's ready as the page opens, and made as it goes.
struct InviteView: View {
    static let title = "You’re invited to byobot"

    @EnvironmentObject var model: AppModel
    @State private var take = Take([InviteCard.idle, InviteCard.out, InviteCard.ready])
    @State private var invites: Invites?
    /// On the share sheet now, then the one that was, and whether it went.
    @State private var sending: NewInvite?
    @State private var made: NewInvite?
    @State private var sent = false
    @State private var copied = false
    @State private var problem: String?
    @State private var working = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.s) {
                card
                Problem(text: problem, id: .inviteProblem)
                if let invites { lists(invites) }
            }
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.m)
        }
        .background(Style.background)
        .navigationTitle("Invite someone")
        .safeAreaInset(edge: .bottom) {
            Button("Send invite", action: send)
                .buttonStyle(.primary)
                .disabled(working)
                .identifier(.inviteSend)
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.m)
        }
        .sheet(item: $sending, onDismiss: shared) { invite in
            ShareInvite(link: invite.link) { done in (sent, sending) = (done, nil) }.presentationDetents([.medium, .large])
        }
        .task { await read() }
        .refreshable { await read() }
    }

    private var card: some View {
        VStack(spacing: 0) {
            TakeView(reel: "invite", take: take, cell: 5)
            HStack {
                Text(Self.title).font(.headline).foregroundStyle(Style.text)
                Spacer(minLength: 0)
                CopyButton(label: "Copy invite", copied: copied) {
                    make { invite in
                        UIPasteboard.general.url = invite.link
                        copied = true
                    }
                }
                .disabled(working)
                .identifier(.inviteCopy)
            }
            .padding(.leading, Space.l)
            .padding(.trailing, Space.s)
            .frame(minHeight: 64)
        }
        .background(Style.surface)
        .clipShape(RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
        .overlay { RoundedRectangle(cornerRadius: Radius.card, style: .continuous).strokeBorder(Style.line, lineWidth: 1) }
    }

    @ViewBuilder private func lists(_ invites: Invites) -> some View {
        if !invites.open.isEmpty {
            CardLabel(text: "Not used yet").padding(.top, Space.m)
            Card(padding: Space.l) {
                ForEach(invites.open) { invite in
                    if invite != invites.open.first { RowDivider() }
                    row(invite.username ?? "Invite", at: invite.madeAt) {
                        Button("Cancel") { cancel(invite) }
                            .fontWeight(.semibold)
                            .foregroundStyle(Style.accent)
                            .disabled(working)
                            .identifier(.inviteCancel)
                    }
                    .identifier(.inviteOpen)
                }
            }
        }
        if !invites.joined.isEmpty {
            CardLabel(text: "Joined").padding(.top, Space.m)
            Card(padding: Space.l) {
                ForEach(invites.joined) { person in
                    if person != invites.joined.first { RowDivider() }
                    row(person.username, at: person.joinedAt) {}.identifier(.inviteJoined)
                }
            }
        }
    }

    private func row<End: View>(_ name: String, at time: String, @ViewBuilder _ end: () -> End) -> some View {
        HStack(spacing: Space.m) {
            Text(name).foregroundStyle(Style.text)
            Spacer(minLength: 0)
            Text(Format.ago(time)).font(.subheadline).foregroundStyle(Style.secondary)
            end()
        }
        .frame(minHeight: 52)
        .accessibilityElement(children: .contain)
    }

    private func send() {
        make { invite in
            sending = invite
            made = invite
            sent = false
        }
    }

    /// An invite that isn't sent after all is cancelled, so only the ones that went are waiting.
    private func shared() {
        guard let made else { return }
        if sent {
            take = take.then([InviteCard.fly, InviteCard.shut, InviteCard.hops, InviteCard.happy, InviteCard.idle,
                              InviteCard.out, InviteCard.ready])
        }
        run {
            if !sent { try await model.cancelInvite(made.id) }
        }
    }

    private func make(_ use: @escaping @MainActor (NewInvite) -> Void) {
        copied = false
        run { use(try await model.invite()) }
    }

    private func cancel(_ invite: Invites.Open) {
        run { try await model.cancelInvite(invite.id) }
    }

    private func run(_ work: @escaping @MainActor () async throws -> Void) {
        (working, problem) = (true, nil)
        Task {
            do { try await work() } catch { problem = error.localizedDescription }
            await read()
            working = false
        }
    }

    private func read() async {
        do { invites = try await model.invites() } catch { problem = error.localizedDescription }
    }
}

/// The share sheet with the invite's link and its card.
private struct ShareInvite: UIViewControllerRepresentable {
    let link: URL
    let finished: @MainActor (Bool) -> Void

    func makeUIViewController(context: Context) -> UIActivityViewController {
        let sheet = UIActivityViewController(activityItems: [Item(link)], applicationActivities: nil)
        sheet.completionWithItemsHandler = { _, sent, _, _ in finished(sent) }
        return sheet
    }

    func updateUIViewController(_ sheet: UIActivityViewController, context: Context) {}

    private final class Item: NSObject, UIActivityItemSource {
        private let link: URL

        init(_ link: URL) { self.link = link }

        func activityViewControllerPlaceholderItem(_ sheet: UIActivityViewController) -> Any { link }

        func activityViewController(_ sheet: UIActivityViewController, itemForActivityType type: UIActivity.ActivityType?) -> Any? {
            link
        }

        func activityViewControllerLinkMetadata(_ sheet: UIActivityViewController) -> LPLinkMetadata? {
            let card = LPLinkMetadata()
            (card.originalURL, card.url, card.title) = (link, link, InviteView.title)
            if let picture = Reel("invite")?.frame(at: TimeInterval(InviteCard.ready.lowerBound) * Take.tick) {
                card.imageProvider = NSItemProvider(object: Self.large(picture))
            }
            return card
        }

        /// The picture at ten times its size, its pixels still square.
        private static func large(_ picture: CGImage) -> UIImage {
            let size = CGSize(width: picture.width * 10, height: picture.height * 10)
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            return UIGraphicsImageRenderer(size: size, format: format).image { context in
                context.cgContext.interpolationQuality = .none
                UIImage(cgImage: picture).draw(in: CGRect(origin: .zero, size: size))
            }
        }
    }
}
