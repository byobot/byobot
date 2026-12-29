// Copyright The byobot Authors. Licensed under Apache-2.0.

/// The grid each finish story is drawn on.
public enum SceneGrid {
    public static let columns = 148
    public static let rows = 74

    /// The smallest cell that fills `width`, a whole number of the screen's pixels so the art stays sharp.
    public static func cell(filling width: Double, scale: Double) -> Double {
        (width * scale / Double(columns)).rounded(.up) / scale
    }
}
