// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// How the sign-up trail is sized on a phone: whole-pixel cells, sky above the reel, and the columns left off the side.
public enum TrailLayout {
    public static let columns: CGFloat = 102
    public static let rows: CGFloat = 40

    public static func small(height: CGFloat) -> Bool { height < 700 }

    /// Whole pixels, sized so a keyboard-up step still holds the title, the field and Continue, and so the trail still
    /// covers the screen's width.
    public static func cell(width: CGFloat, height: CGFloat, topInset: CGFloat) -> CGFloat {
        let isSmall = Self.small(height: height)
        let preferred: CGFloat = isSmall ? 4 : 6
        let room = height - (isSmall ? 260 : 336) - (isSmall ? 236 : 260)
        var size = preferred
        while size > 3, sky(cell: size, topInset: topInset, height: height) + rows * size > room { size -= 1 }
        while visible(width: width, cell: size) < width { size += 1 }
        return size
    }

    public static func skip(width: CGFloat, cell: CGFloat) -> CGFloat {
        let cropped = (columns - 8) * cell
        return columns * cell > width && cropped >= width ? 8 : 0
    }

    /// The trail's width on screen, after any columns left off the side.
    public static func visible(width: CGFloat, cell: CGFloat) -> CGFloat {
        (columns - skip(width: width, cell: cell)) * cell
    }

    /// Sky that fills the status bar and one more cell, on the reel's grid.
    public static func sky(cell: CGFloat, topInset: CGFloat, height: CGFloat) -> CGFloat {
        let top = topInset > 0 ? topInset : (Self.small(height: height) ? 20 : 59)
        let need = top + cell
        return (need / cell).rounded(.up) * cell
    }

    /// The trail band: the sky plus the reel.
    public static func band(width: CGFloat, height: CGFloat, topInset: CGFloat) -> CGFloat {
        let size = Self.cell(width: width, height: height, topInset: topInset)
        return sky(cell: size, topInset: topInset, height: height) + rows * size
    }
}
