// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// Everything you've lifted, as a share of the space station, which colors in as it grows.
struct AllTimeCard: View {
    let kilograms: Double
    /// `kilograms` in the unit you lift in.
    let weight: String

    var body: some View {
        let stations = kilograms / SpaceStation.kilograms
        HStack(spacing: Space.l) {
            VStack(alignment: .leading, spacing: Space.xs) {
                Text("All time").label().foregroundStyle(Style.tertiary)
                Text(weight).font(.stat).foregroundStyle(Style.text)
                Text(share(stations)).font(.footnote.monospacedDigit()).foregroundStyle(Style.secondary)
            }
            Spacer(minLength: 0)
            SpaceStation(filled: min(stations, 1))
        }
        .padding(.horizontal, 18)
        .padding(.vertical, Space.l)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
        .accessibilityElement(children: .combine)
        .identifier(.recapAllTime)
    }

    private func share(_ stations: Double) -> String {
        if stations >= 1.05 { return "\(stations.formatted(.number.precision(.fractionLength(0...1)))) space stations" }
        return stations.formatted(.percent.precision(.fractionLength(stations < 0.1 ? 0...1 : 0...0))) + " of the space station"
    }
}

private struct SpaceStation: View {
    /// NASA's figure for the International Space Station.
    static let kilograms = 419_725.0
    private static let cell = 2

    let filled: Double

    var body: some View {
        let columns = Self.grid[0].count
        let colored = Int((filled * Double(columns)).rounded(.up))
        Canvas { context, _ in
            for (y, row) in Self.grid.enumerated() {
                for (x, key) in row.enumerated() where key != "." {
                    let color = x < colored ? Mascot.colors[key]! : Style.drain
                    context.fill(Path(CGRect(x: x * Self.cell, y: y * Self.cell, width: Self.cell, height: Self.cell)),
                                 with: .color(color), style: FillStyle(antialiased: false))
                }
            }
        }
        .frame(width: CGFloat(columns * Self.cell), height: CGFloat(Self.grid.count * Self.cell))
        .accessibilityHidden(true)
    }

    private static let grid = [
        "ppp#ppp.ppp#ppp...........................ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp...........................ppp#ppp.ppp#ppp",
        "hhh#hhh.hhh#hhh...........................hhh#hhh.hhh#hhh",
        "ppp#ppp.ppp#ppp...........sgggg...........ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp...........sgggg...........ppp#ppp.ppp#ppp",
        "hhh#hhh.hhh#hhh...........sgggg...........hhh#hhh.hhh#hhh",
        "ppp#ppp.ppp#ppp.....ggggggsgggggggggg.....ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp.....ggggggsssssgggggg.....ppp#ppp.ppp#ppp",
        "hhh#hhh.hhh#hhh.....ggggggsgggggggggg.....hhh#hhh.hhh#hhh",
        "ppp#ppp.ppp#ppp...........sgggg...........ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp...........sgggg...........ppp#ppp.ppp#ppp",
        "...s.......s..............sssss..............s.......s...",
        "...sssssssssssssssssssssssssssssssssssssssssssssssssss...",
        "...s#ss#ss#ss#ss#sssssssssssssssssssssss#ss#ss#ss#ss#s...",
        "...sssssssssssssssssssssssssssssssssssssssssssssssssss...",
        "...s.......s..............sgggg..............s.......s...",
        "ppp#ppp.ppp#ppp...........sssss...........ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp....gggggggsggggggggggg....ppp#ppp.ppp#ppp",
        "hhh#hhh.hhh#hhh....gggggggsggggggggggg....hhh#hhh.hhh#hhh",
        "ppp#ppp.ppp#ppp....gggggggsggggggggggg....ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp....sssssssssssssssssss....ppp#ppp.ppp#ppp",
        "hhh#hhh.hhh#hhh...........sgggg...........hhh#hhh.hhh#hhh",
        "ppp#ppp.ppp#ppp...........sgggg...........ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp...........sgggg...........ppp#ppp.ppp#ppp",
        "hhh#hhh.hhh#hhh............sss............hhh#hhh.hhh#hhh",
        "ppp#ppp.ppp#ppp............sss............ppp#ppp.ppp#ppp",
        "ppp#ppp.ppp#ppp............sss............ppp#ppp.ppp#ppp",
    ]
}
