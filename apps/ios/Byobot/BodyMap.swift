// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// The figure the body map draws, chosen in Settings.
enum Figure: String, CaseIterable, Identifiable {
    case man, woman

    static let key = "figure"

    var id: String { rawValue }
    var title: String { rawValue.capitalized }
}

struct FigureSection: View {
    @AppStorage(Figure.key) private var figure = Figure.man

    var body: some View {
        Section("Body map") {
            Picker("Body map", selection: $figure) {
                ForEach(Figure.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .listRowBackground(Color.clear)
            .listRowInsets(EdgeInsets())
            .identifier(.settingsFigure)
        }
    }
}

enum BodySide: String, CaseIterable {
    case front, back

    var title: String { rawValue.capitalized }
}

/// Each muscle filled by its sets per week, on the figure from BodyMap.json.
struct BodyMap: View {
    let figure: Figure
    let side: BodySide
    let setsPerWeek: [String: Double]

    var body: some View {
        let drawing = BodyOutlines.shared.drawing(figure, side)
        Canvas { context, size in
            let scale = min(size.width / drawing.box.width, size.height / drawing.box.height)
            let origin = CGPoint(x: (size.width - drawing.box.width * scale) / 2 - drawing.box.minX * scale,
                                 y: (size.height - drawing.box.height * scale) / 2 - drawing.box.minY * scale)
            for piece in drawing.pieces {
                let color = piece.muscle.map { Heat.color(setsPerWeek[$0] ?? 0) } ?? Style.bodyNeutral
                context.fill(piece.path.applying(CGAffineTransform(a: scale, b: 0, c: 0, d: scale,
                                                                    tx: origin.x, ty: origin.y)),
                             with: .color(color))
            }
        }
        .aspectRatio(drawing.box.width / drawing.box.height, contentMode: .fit)
        .accessibilityElement()
        .accessibilityLabel(label(drawing))
    }

    /// The muscles drawn on this side with their sets, most first.
    private func label(_ drawing: BodyOutlines.Drawing) -> String {
        var worked: [(muscle: String, sets: Double)] = []
        for muscle in Set(drawing.pieces.compactMap(\.muscle)) {
            if let sets = setsPerWeek[muscle], sets > 0 { worked.append((muscle, sets)) }
        }
        worked.sort { ($1.sets, $0.muscle) < ($0.sets, $1.muscle) }
        let parts = worked.map { "\($0.muscle.replacingOccurrences(of: "_", with: " ")) \(Heat.sets($0.sets))" }
        return "\(side.title): " + (parts.isEmpty ? "no sets" : parts.joined(separator: ", "))
    }
}

/// The five steps of sets per week, from none to ten or more.
enum Heat {
    static let steps = ["0", "1–3", "4–6", "7–9", "10+"]

    static func step(_ sets: Double) -> Int {
        sets <= 0 ? 0 : sets < 4 ? 1 : sets < 7 ? 2 : sets < 10 ? 3 : 4
    }

    static func color(_ sets: Double) -> Color { Style.heat[step(sets)] }

    /// `1 set`, `2.5 sets`.
    static func sets(_ value: Double) -> String {
        "\(value.formatted(.number.precision(.fractionLength(0...1)))) \(value == 1 ? "set" : "sets")"
    }
}

/// The steps' colors in a row, each over its range.
struct HeatLegend: View {
    var body: some View {
        HStack(spacing: Space.xs) {
            ForEach(Heat.steps.indices, id: \.self) { index in
                VStack(spacing: Space.xs) {
                    Capsule().fill(Style.heat[index]).frame(height: 8)
                    Text(Heat.steps[index]).font(.caption2.monospacedDigit()).foregroundStyle(Style.tertiary)
                }
            }
        }
        .accessibilityHidden(true)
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
