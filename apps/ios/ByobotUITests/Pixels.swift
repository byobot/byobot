// Copyright The byobot Authors. Licensed under Apache-2.0.

import UIKit
import XCTest

/// What a part of the screen looks like now, for checks on color and margins that no element carries.
struct Pixels: Equatable {
    private let width: Int
    private let scale: CGFloat
    private let bytes: [UInt8]

    init(_ frame: CGRect) throws {
        let screen = XCUIScreen.main.screenshot().image
        let scale = screen.scale
        let box = CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale,
                         height: frame.height * scale).integral
        let part = try XCTUnwrap(screen.cgImage?.cropping(to: box), "nothing on screen at \(frame)")
        let space = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
        let context = try XCTUnwrap(CGContext(data: nil, width: part.width, height: part.height, bitsPerComponent: 8,
                                              bytesPerRow: part.width * 4, space: space,
                                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.draw(part, in: CGRect(x: 0, y: 0, width: part.width, height: part.height))
        let data = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)
        bytes = Array(UnsafeBufferPointer(start: data, count: part.width * part.height * 4))
        width = part.width
        self.scale = scale
    }

    /// White, as text in dark mode, closer than `margin` points to the left or right edge, or anywhere without one.
    func hasWhite(within margin: CGFloat? = nil) -> Bool {
        has(within: margin) { min($0, $1, $2) > 200 }
    }

    /// The dark mode's pink as text.
    var hasPink: Bool { has { $0 > 200 && $1 < 140 && $2 > 110 } }

    /// One color all over, as before anything is drawn.
    var isPlain: Bool { bytes.indices.allSatisfy { bytes[$0] == bytes[$0 % 4] } }

    /// The average of every color, from 0 to 255.
    var brightness: Double {
        let colors = bytes.indices.filter { $0 % 4 != 3 }
        return colors.reduce(0) { $0 + Double(bytes[$1]) } / Double(max(colors.count, 1))
    }

    /// The color of its first pixel, such as #18191E.
    var color: String { "#" + bytes.prefix(3).map { String(format: "%02X", $0) }.joined() }

    /// How much of it is one of `colors`, such as 0x18191E, give or take what a screenshot rounds: from 0 to 1.
    func share(of colors: UInt32...) -> Double {
        let shades = colors.map { color in [16, 8, 0].map { Int(color >> $0 & 0xFF) } }
        let pixels = stride(from: 0, to: bytes.count, by: 4)
        let hits = pixels.filter { i in
            shades.contains { shade in shade.indices.allSatisfy { abs(shade[$0] - Int(bytes[i + $0])) <= 4 } }
        }
        return Double(hits.count) / Double(max(bytes.count / 4, 1))
    }

    /// The average of every color in each column, from left to right.
    var columns: [Double] {
        (0..<width).map { x in
            let pixels = stride(from: x * 4, to: bytes.count, by: width * 4)
            let sum = pixels.reduce(0) { $0 + Int(bytes[$1]) + Int(bytes[$1 + 1]) + Int(bytes[$1 + 2]) }
            return (Double(sum) / Double(3 * max(bytes.count / (width * 4), 1))).rounded()
        }
    }

    /// The width and height, in points, of pixels that differ from the top-left corner.
    var inkSize: CGSize {
        guard bytes.count >= 4, width > 0 else { return .zero }
        let bg = (Int(bytes[0]), Int(bytes[1]), Int(bytes[2]))
        let height = bytes.count / (width * 4)
        var minX = width, maxX = -1, minY = height, maxY = -1
        for y in 0..<height {
            for x in 0..<width {
                let i = (y * width + x) * 4
                let diff = max(abs(Int(bytes[i]) - bg.0), abs(Int(bytes[i + 1]) - bg.1), abs(Int(bytes[i + 2]) - bg.2))
                if diff > 30 {
                    minX = min(minX, x)
                    maxX = max(maxX, x)
                    minY = min(minY, y)
                    maxY = max(maxY, y)
                }
            }
        }
        guard maxX >= minX, maxY >= minY else { return .zero }
        return CGSize(width: CGFloat(maxX - minX + 1) / scale, height: CGFloat(maxY - minY + 1) / scale)
    }

    /// The widest run of columns, in points, that are the top-left corner's color between two that aren't.
    var widestGap: CGFloat {
        let inked = (0..<width).filter { x in
            stride(from: x * 4, to: bytes.count, by: width * 4).contains { i in
                (0..<3).contains { abs(Int(bytes[i + $0]) - Int(bytes[$0])) > 30 }
            }
        }
        return CGFloat(zip(inked, inked.dropFirst()).map { $1 - $0 - 1 }.max() ?? 0) / scale
    }

    private func has(within margin: CGFloat? = nil, _ matches: (UInt8, UInt8, UInt8) -> Bool) -> Bool {
        let edge = margin.map { Int($0 * scale) } ?? width
        return stride(from: 0, to: bytes.count, by: 4).contains { i in
            let x = i / 4 % width
            return (x < edge || x >= width - edge) && matches(bytes[i], bytes[i + 1], bytes[i + 2])
        }
    }
}
