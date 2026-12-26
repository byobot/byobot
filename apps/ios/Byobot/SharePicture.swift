// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import CoreTransferable
import SwiftUI
import UniformTypeIdentifiers

/// A picture of what a workout came to, drawn when you share it.
struct SharePicture: Transferable {
    let comparison: Comparison
    /// `3,420 kg · Lower body`.
    let caption: String
    let scheme: ColorScheme

    static var transferRepresentation: some TransferRepresentation {
        DataRepresentation(exportedContentType: .png) { (picture: SharePicture) in try await picture.png() }
            .suggestedFileName("byobot.png")
    }

    @MainActor
    private func png() throws -> Data {
        let renderer = ImageRenderer(content: Poster(picture: self).environment(\.colorScheme, scheme))
        renderer.scale = 3
        guard let data = renderer.uiImage?.pngData() else { throw CocoaError(.fileWriteUnknown) }
        return data
    }
}

private struct Poster: View {
    let picture: SharePicture

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                if let frame = Reel(picture.comparison.scene)?.frames.last { SceneView.picture(frame) }
            }
            .frame(width: 390, height: SceneView.height)
            .clipped()
            .padding(.top, 44)
            VStack(alignment: .leading, spacing: 0) {
                words
                Spacer(minLength: Space.m)
                wordmark
            }
            .padding(28)
        }
        .frame(width: 390, height: 488, alignment: .topLeading)
        .background(Style.background)
    }

    private var words: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(picture.comparison.shared).font(.system(size: 36, weight: .bold)).foregroundStyle(Style.text)
                .minimumScaleFactor(0.7)
            Text(picture.caption).font(.body).foregroundStyle(Style.secondary)
        }
    }

    private var wordmark: some View {
        Canvas { context, _ in
            for (y, row) in Mascot.wordmark.enumerated() {
                for (x, cell) in row.enumerated() where cell != "." {
                    context.fill(Path(CGRect(x: x * 3, y: y * 3, width: 3, height: 3)), with: .color(Style.text),
                                 style: FillStyle(antialiased: false))
                }
            }
        }
        .frame(width: CGFloat(Mascot.wordmark[0].count) * 3, height: CGFloat(Mascot.wordmark.count) * 3)
    }
}

/// Shares the picture of a workout, when there's something to compare it with.
struct ShareRecap<Icon: View>: View {
    @Environment(\.colorScheme) private var scheme
    let recap: Recap
    let name: String?
    let turn: Int
    let seconds: TimeInterval
    @ViewBuilder let icon: Icon

    var body: some View {
        if let comparison = recap.comparison(turn: turn, after: seconds) {
            let amount = recap.kilograms > 0 ? recap.weight(recap.kilograms) : CardioFormat.duration(seconds)
            let caption = [amount, name].compactMap { $0 }.joined(separator: " · ")
            ShareLink(item: SharePicture(comparison: comparison, caption: caption, scheme: scheme),
                      preview: SharePreview(comparison.shared)) { icon }
            .accessibilityLabel("Share a picture")
            .identifier(.recapShare)
        }
    }
}
