// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// The figure the body map draws, chosen in Settings.
enum Figure: String, CaseIterable, Identifiable {
    case man, woman

    static let key = "figure"

    var id: String { rawValue }
    var title: String { rawValue.capitalized }
}

enum BodySide: String, CaseIterable {
    case front, back
}

/// Front and back side by side, each muscle filled by its step, over what the steps stand for.
struct BodyMap: View {
    let sets: [String: Double]
    let steps: HeatSteps
    var height: CGFloat = 318
    @AppStorage(Figure.key) private var figure = Figure.man

    var body: some View {
        VStack(spacing: Space.m) {
            HStack(spacing: Space.m) {
                ForEach(BodySide.allCases, id: \.self) { side in
                    BodyFigure(drawing: BodyOutlines.shared.drawing(figure, side)) { steps.step(sets[$0] ?? 0) }
                        .frame(maxWidth: .infinity)
                }
            }
            .frame(maxHeight: height)
            HStack(spacing: Space.xs) {
                ForEach(steps.labels.indices, id: \.self) { index in
                    VStack(spacing: Space.xs) {
                        Capsule().fill(Style.heat[index]).frame(height: 8)
                        Text(steps.labels[index]).font(.caption2.monospacedDigit()).foregroundStyle(Style.tertiary)
                    }
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
    }

    /// Each muscle with sets, most first: `quads 12 sets, lats 11 sets`.
    private var label: String {
        let worked = sets.filter { $0.value > 0 }.sorted { ($1.value, $0.key) < ($0.value, $1.key) }
        let parts = worked.map { muscle, sets in
            let count = sets.formatted(.number.precision(.fractionLength(0...1)))
            return "\(muscle.replacingOccurrences(of: "_", with: " ")) \(count) \(sets == 1 ? "set" : "sets")"
        }
        return parts.isEmpty ? "No sets" : parts.joined(separator: ", ")
    }
}

/// The sets at which a muscle's color steps up. The first step is none.
struct HeatSteps {
    /// Sets a week.
    static let week = HeatSteps(from: [1, 4, 7, 10])

    private let starts: [Int]
    let labels: [String]

    /// `starts` holds where each of the four steps after none begins.
    init(from starts: [Int]) {
        self.starts = starts
        labels = ["0"] + starts.indices.map { index in
            guard index + 1 < starts.count else { return "\(starts[index])+" }
            let last = starts[index + 1] - 1
            return last == starts[index] ? "\(last)" : "\(starts[index])–\(last)"
        }
    }

    func step(_ sets: Double) -> Int {
        sets <= 0 ? 0 : max(1, starts.filter { Double($0) <= sets }.count)
    }
}

/// One side of the figure from BodyMap.json.
private struct BodyFigure: View {
    let drawing: BodyOutlines.Drawing
    let step: (String) -> Int

    var body: some View {
        Canvas { context, size in
            let scale = min(size.width / drawing.box.width, size.height / drawing.box.height)
            let origin = CGPoint(x: (size.width - drawing.box.width * scale) / 2 - drawing.box.minX * scale,
                                 y: (size.height - drawing.box.height * scale) / 2 - drawing.box.minY * scale)
            for piece in drawing.pieces {
                let color = piece.muscle.map { Style.heat[step($0)] } ?? Style.bodyNeutral
                context.fill(piece.path.applying(CGAffineTransform(a: scale, b: 0, c: 0, d: scale,
                                                                    tx: origin.x, ty: origin.y)),
                             with: .color(color))
            }
        }
        .aspectRatio(drawing.box.width / drawing.box.height, contentMode: .fit)
    }
}

/// The figures' outlines: for each figure and side, its box and its pieces, each a muscle or the body around them.
struct BodyOutlines: Decodable {
    struct Drawing: Decodable {
        let box: CGRect
        let pieces: [Piece]

        enum CodingKeys: String, CodingKey { case box, pieces }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            let b = try c.decode([CGFloat].self, forKey: .box)
            box = CGRect(x: b[0], y: b[1], width: b[2], height: b[3])
            pieces = try c.decode([Piece].self, forKey: .pieces)
        }
    }

    struct Piece: Decodable {
        let muscle: String?
        let path: Path

        enum CodingKeys: String, CodingKey { case muscle, outlines }

        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            muscle = try c.decodeIfPresent(String.self, forKey: .muscle)
            var path = Path()
            for points in try c.decode([[CGFloat]].self, forKey: .outlines) {
                path.addLines(stride(from: 0, to: points.count - 1, by: 2).map { CGPoint(x: points[$0], y: points[$0 + 1]) })
                path.closeSubpath()
            }
            self.path = path
        }
    }

    let figures: [String: [String: Drawing]]

    init(from decoder: Decoder) throws {
        figures = try decoder.singleValueContainer().decode([String: [String: Drawing]].self)
    }

    func drawing(_ figure: Figure, _ side: BodySide) -> Drawing {
        guard let drawing = figures[figure.rawValue]?[side.rawValue] else { fatalError("BodyMap.json lacks \(figure) \(side)") }
        return drawing
    }

    static let shared: BodyOutlines = {
        guard let url = Bundle.main.url(forResource: "BodyMap", withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let outlines = try? JSONDecoder().decode(BodyOutlines.self, from: data) else {
            fatalError("BodyMap.json is missing or unreadable")
        }
        return outlines
    }()
}
