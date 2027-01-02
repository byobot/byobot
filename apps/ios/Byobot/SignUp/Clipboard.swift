// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI
import UniformTypeIdentifiers

enum Clipboard {
    /// Whether it holds a link, which iOS tells without telling what it is.
    @MainActor static func hasLink() async -> Bool {
        let links: Set<PartialKeyPath<UIPasteboard.DetectedValues>> = [\.probableWebURL, \.links]
        let found = try? await UIPasteboard.general.detectedPatterns(for: links)
        return found?.isEmpty == false
    }

    /// What it holds as text. iOS asks you first, and the page goes on moving while it does.
    @MainActor static func text() async -> String? {
        await text(in: UIPasteboard.general.itemProviders)
    }

    static func text(in providers: [NSItemProvider]) async -> String? {
        for provider in providers {
            if let link = await load(NSURL.self, from: provider) { return link.absoluteString }
            if let text = await load(NSString.self, from: provider) { return text as String }
        }
        return nil
    }

    private static func load<T: NSItemProviderReading>(_ type: T.Type, from provider: NSItemProvider) async -> T? {
        guard provider.canLoadObject(ofClass: type) else { return nil }
        return await withCheckedContinuation { done in
            _ = provider.loadObject(ofClass: type) { object, _ in done.resume(returning: object as? T) }
        }
    }

    /// Copy a sign-in key: it stays on this phone and is gone in ten minutes.
    @MainActor static func copy(key: String) {
        UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: key]],
                                      options: [.localOnly: true, .expirationDate: Date(timeIntervalSinceNow: 600)])
    }
}

/// The system's own Paste button, which iOS trusts, so it doesn't ask.
struct PasteLink: UIViewRepresentable {
    let pasted: @MainActor (String?) -> Void

    func makeUIView(context: Context) -> Target {
        let look = UIPasteControl.Configuration()
        look.displayMode = .iconAndLabel
        look.cornerStyle = .fixed
        look.cornerRadius = Radius.button
        look.baseBackgroundColor = UIColor(named: "AccentFill")
        look.baseForegroundColor = .white
        let target = Target()
        let button = UIPasteControl(configuration: look)
        button.target = target
        button.accessibilityIdentifier = AccessibilityId.openInvitePaste.rawValue
        button.translatesAutoresizingMaskIntoConstraints = false
        target.addSubview(button)
        NSLayoutConstraint.activate([
            button.leadingAnchor.constraint(equalTo: target.leadingAnchor),
            button.trailingAnchor.constraint(equalTo: target.trailingAnchor),
            button.topAnchor.constraint(equalTo: target.topAnchor),
            button.bottomAnchor.constraint(equalTo: target.bottomAnchor),
        ])
        return target
    }

    func updateUIView(_ target: Target, context: Context) { target.pasted = pasted }

    final class Target: UIView {
        var pasted: (@MainActor (String?) -> Void)?

        override init(frame: CGRect) {
            super.init(frame: frame)
            pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: [UTType.url.identifier, UTType.plainText.identifier])
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("made in code") }

        override func paste(itemProviders: [NSItemProvider]) {
            Task { @MainActor [weak self] in
                let text = await Clipboard.text(in: itemProviders)
                self?.pasted?(text)
            }
        }
    }
}
