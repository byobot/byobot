// The robot turtle, drawn cell by cell from the mascot's pixel grid, as the CLI draws it.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

struct Turtle: View {
    var face: Mascot.Face = .idle
    /// Points per grid cell; whole numbers keep the edges crisp.
    var cell: CGFloat = 4

    var body: some View { Cells(grid: Mascot.grid(face), cell: cell) }
}

/// Any grid of mascot cells.
struct Cells: View {
    let grid: [String]
    let cell: CGFloat

    var body: some View {
        Canvas { context, _ in context.draw(grid, at: .zero, cell: cell) }
            .frame(width: CGFloat(grid[0].count) * cell, height: CGFloat(grid.count) * cell)
            .accessibilityHidden(true)
    }
}

extension GraphicsContext {
    func draw(_ grid: [String], at origin: CGPoint, cell: CGFloat) {
        var paths: [Character: Path] = [:]
        for (y, row) in grid.enumerated() {
            for (x, key) in row.enumerated() where Mascot.colors[key] != nil {
                paths[key, default: Path()].addRect(CGRect(x: origin.x + CGFloat(x) * cell,
                                                           y: origin.y + CGFloat(y) * cell, width: cell, height: cell))
            }
        }
        for (key, path) in paths {
            fill(path, with: .color(Mascot.colors[key]!), style: FillStyle(antialiased: false))
        }
    }
}

/// An empty state: the turtle above a line of text.
struct TurtleNote: View {
    let face: Mascot.Face
    let text: String

    var body: some View {
        VStack(spacing: 12) {
            Turtle(face: face, cell: 3)
            Text(text).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 8)
    }
}
