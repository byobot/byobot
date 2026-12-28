// Copyright The byobot Authors. Licensed under Apache-2.0.

import CoreText
import SwiftUI
import UIKit

/// Large bold type at the page's margin. Its first letter lines up with the cards' edge, not the space a font leaves
/// before it.
struct EdgeText: View {
    enum Size {
        case style(UIFont.TextStyle)
        case points(CGFloat)
    }

    let text: String
    let size: Size
    @Environment(\.dynamicTypeSize) private var typeSize

    init(_ text: String, _ size: Size) {
        self.text = text
        self.size = size
    }

    var body: some View {
        let font = self.font
        Text(text).font(Font(font as CTFont)).foregroundStyle(Style.text)
            .padding(.leading, -Self.space(before: text, in: font))
    }

    private var font: UIFont {
        switch size {
        case .points(let points):
            return .monospacedDigitSystemFont(ofSize: points, weight: .bold)
        case .style(let style):
            let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(typeSize))
            let points = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits).pointSize
            return .systemFont(ofSize: points, weight: .bold)
        }
    }

    private static func space(before text: String, in font: UIFont) -> CGFloat {
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: String(text.prefix(1)), attributes: [.font: font]))
        let ink = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
        return ink.isNull || ink.isEmpty ? 0 : max(0, ink.minX)
    }
}
