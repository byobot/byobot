import ImageIO
import XCTest
@testable import ByobotKit

final class InvitePictureTests: XCTestCase {
    /// The app hands the share sheet the frame of its invite where the invite is out.
    func testTheShareSheetShowsTheLinksPicture() throws {
        let link = try frames("crates/byobot/src/host/invite.png")
        let app = try frames("apps/ios/Byobot/SignUp/Reels/invite.gif")
        let ready = FrameClock.index(at: FrameClock.epoch + 0.6, holds: app.map(\.hold))

        let shown = try drawing(on: app[ready].image, cell: 1)
        XCTAssertEqual(shown.count, 24)
        XCTAssertEqual(shown, try drawing(on: link[0].image, cell: 20))
        XCTAssertFalse(shown.joined().contains(nil), "only the mascot's colors")
    }

    private func frames(_ path: String) throws -> [(image: CGImage, hold: Double)] {
        let url = Fixtures.root.appendingPathComponent(path)
        let source = try XCTUnwrap(CGImageSourceCreateWithURL(url as CFURL, nil), path)
        return try (0..<CGImageSourceGetCount(source)).map { i in
            let image = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, i, nil))
            let properties = CGImageSourceCopyPropertiesAtIndex(source, i, nil) as? [CFString: Any]
            let gif = properties?[kCGImagePropertyGIFDictionary] as? [CFString: Any]
            return (image, gif?[kCGImagePropertyGIFUnclampedDelayTime] as? Double ?? 0)
        }
    }

    /// What's drawn on the picture's ink, `cell` pixels to one of its own: the mascot's color in each, or nil for another.
    private func drawing(on picture: CGImage, cell: Int) throws -> [[Character?]] {
        let (width, height) = (picture.width, picture.height)
        let context = try XCTUnwrap(CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
            space: XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB)), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        context.draw(picture, in: CGRect(x: 0, y: 0, width: width, height: height))
        let data = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)
        let bytes = Array(UnsafeBufferPointer(start: data, count: width * height * 4))
        let mascot = try colors()
        let color = { (x: Int, y: Int) -> Character? in
            let at = (y * width + x) * 4
            return mascot.first { _, rgb in (0..<3).allSatisfy { abs(rgb[$0] - Int(bytes[at + $0])) <= 2 } }?.key
        }
        let drawn = (0..<width * height).filter { color($0 % width, $0 / width) != "#" }
        let columns = drawn.map { $0 % width }, rows = drawn.map { $0 / width }
        let left = try XCTUnwrap(columns.min()), right = try XCTUnwrap(columns.max())
        let top = try XCTUnwrap(rows.min()), bottom = try XCTUnwrap(rows.max())
        return stride(from: top + cell / 2, through: bottom, by: cell).map { y in
            stride(from: left + cell / 2, through: right, by: cell).map { x in color(x, y) }
        }
    }

    private func colors() throws -> [Character: [Int]] {
        let file = try Data(contentsOf: Fixtures.root.appendingPathComponent("brand/mascot.json"))
        let mascot = try JSONSerialization.jsonObject(with: file)
        let palette = try XCTUnwrap((mascot as? [String: Any])?["palette"] as? [String: [String: Any]])
        return try palette.reduce(into: [:]) { colors, entry in
            let hex = try XCTUnwrap(entry.value["hex"] as? String)
            let rgb = try XCTUnwrap(Int(hex.dropFirst(), radix: 16))
            colors[Character(entry.key)] = [rgb >> 16, rgb >> 8 & 0xFF, rgb & 0xFF]
        }
    }
}
