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

/// The name, in the mascot's pixels.
struct Wordmark: View {
    let cell: CGFloat

    var body: some View {
        Canvas { context, _ in
            for (y, row) in Mascot.wordmark.enumerated() {
                for (x, on) in row.enumerated() where on != "." {
                    context.fill(Path(CGRect(x: CGFloat(x) * cell, y: CGFloat(y) * cell, width: cell, height: cell)),
                                 with: .color(Style.text), style: FillStyle(antialiased: false))
                }
            }
        }
        .frame(width: CGFloat(Mascot.wordmark[0].count) * cell, height: CGFloat(Mascot.wordmark.count) * cell)
        .accessibilityElement()
        .accessibilityLabel("byobot")
        .accessibilityAddTraits(.isHeader)
    }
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
