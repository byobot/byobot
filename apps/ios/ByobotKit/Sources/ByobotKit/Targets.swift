// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// What to change in a block or planned effort: its rounds, whether it's a warmup, and targets to set or, where nil, to
/// take out.
public struct TargetChange: Equatable, Sendable {
    public var id: String
    public var targets: [String: Measure?]
    public var rounds: Int?
    public var warmup: Bool?

    public init(id: String, targets: [String: Measure?] = [:], rounds: Int? = nil, warmup: Bool? = nil) {
        self.id = id
        self.targets = targets
        self.rounds = rounds
        self.warmup = warmup
    }

    var changesNothing: Bool { targets.isEmpty && rounds == nil && warmup == nil }
}

/// What the length of some cardio is typed in.
public enum LengthUnit: String, CaseIterable, Identifiable, Sendable {
    case time, meters = "m", kilometers = "km", miles = "[mi_i]"

    public var id: String { rawValue }
    public var isTime: Bool { self == .time }

    public var label: String {
        switch self {
        case .time: "Time"
        case .meters: "Meters"
        case .kilometers: "Kilometers"
        case .miles: "Miles"
        }
    }

    /// `m`, and nil for a time.
    public var unit: String? { isTime ? nil : UnitLabel.text(rawValue) }
}

/// A number of the plan to type over: an exercise's sets, a step's time, the rest between intervals.
public struct TargetField: Identifiable, Equatable, Sendable {
    public enum Kind: String, Sendable {
        case sets, intervals, reps, load, effort, time, distance, target, pace, speed, incline, power, rest
        case heartRate = "heart_rate"
    }

    /// How it's typed.
    public enum Entry: Sendable { case whole, decimal, time }

    public var kind: Kind
    /// The block or planned effort it belongs to.
    public var part: String
    public var measure: Measure?
    /// The unit of a first number typed over none.
    var newUnit: String?
    /// What it can be typed in, for the length of some cardio.
    public var lengths: [LengthUnit] = []

    /// What its length is typed in now.
    public var length: LengthUnit { kind == .distance ? LengthUnit(rawValue: measure?.unit ?? "m") ?? .meters : .time }

    public var id: String { "\(part).\(kind.rawValue)" }

    public var label: String {
        switch kind {
        case .load: "Weight"
        case .heartRate: "Heart rate"
        default: kind.rawValue.prefix(1).uppercased() + kind.rawValue.dropFirst()
        }
    }

    public var entry: Entry {
        switch kind {
        case .sets, .intervals, .reps, .effort, .power, .heartRate: .whole
        case .load, .distance, .speed, .incline: .decimal
        case .time, .target, .pace, .rest: .time
        }
    }

    /// `5–8`, `10:00` or `8.0`, and `–` with nothing planned.
    public var value: String { reading.value }
    /// `kg`, `/ mi` or `mph`.
    public var unit: String? { reading.unit }

    private var reading: (value: String, unit: String?) {
        guard let measure, let code = kind.code, let own = measure.range else {
            return (measure?.display ?? (kind == .rest ? CardioFormat.clock(0) : "–"), measure == nil ? blankUnit : nil)
        }
        switch kind {
        case .time, .target, .rest:
            return (CardioFormat.clock(measure.bounds(code) ?? own), nil)
        case .pace, .speed:
            let perKm = measure.bounds(code) ?? own
            let text = kind == .pace ? CardioFormat.pace(perKm, unit: measure.unit)
                : CardioFormat.speed(perKm, unit: measure.unit)
            let parts = text.split(separator: " ", maxSplits: 1).map(String.init)
            return (parts[0], parts.count > 1 ? parts[1] : nil)
        default:
            return (CardioFormat.range(own), measure.unit.map(UnitLabel.text))
        }
    }

    /// The unit beside `–` for something to set on a machine.
    private var blankUnit: String? {
        switch kind {
        case .speed: CardioFormat.speedUnit(newUnit)
        case .pace: "/ " + CardioFormat.paceUnit(newUnit).label
        case .incline, .power: newUnit
        default: nil
        }
    }

    /// The target with `typed` in it: seconds for a time or a pace. One you hold within a range, such as a pace, keeps
    /// the range's width around it. Nil when the metric can't be that.
    func retargeted(to typed: Double) -> Measure? {
        let new: Measure
        switch kind {
        case .sets, .intervals: return nil
        case .reps, .effort: new = .exact(typed.rounded())
        case .load: new = .exact(typed, unit: measure?.unit ?? newUnit)
        case .time, .rest: new = .exact(typed, unit: "s")
        case .distance: new = .exact(typed, unit: measure?.unit ?? "m")
        case .incline: new = .exact(typed, unit: "%")
        case .target:
            let seconds = measure?.bounds("duration").map { Measure(min: $0.lowerBound, max: $0.upperBound, unit: "s") }
            new = (seconds ?? .exact(typed, unit: "s")).centered(on: typed)
        case .pace, .power, .heartRate: new = (measure ?? .exact(typed, unit: newUnit)).centered(on: typed)
        case .speed:
            guard typed > 0 else { return nil }
            let own = measure ?? .exact(0, unit: newUnit)
            let perHour = own.unit == "s/[mi_i]" || own.unit == "s/km" ? own : .exact(0, unit: "s/km")
            new = perHour.centered(on: (3600 / typed).rounded())
        }
        guard let code = kind.code, let spec = MetricRegistry.spec(code), typed > 0 || [.load, .effort, .incline].contains(kind),
              new.range.map({ spec.inBounds($0.lowerBound, unit: new.unit) && spec.inBounds($0.upperBound, unit: new.unit) })
                == true else { return nil }
        return new
    }
}

extension TargetField.Kind {
    /// The metric it changes; nil for a block's rounds.
    var code: String? {
        switch self {
        case .sets, .intervals: nil
        case .effort: "rir"
        case .time, .target: "duration"
        case .speed: "pace"
        default: rawValue
        }
    }
}

extension Measure {
    /// Its ends in its own unit: an exact value at both, or the range it names.
    var range: ClosedRange<Double>? {
        guard let lo = value?.number ?? min ?? max, let hi = value?.number ?? max ?? min else { return nil }
        return Swift.min(lo, hi)...Swift.max(lo, hi)
    }

    /// The same width around `middle`, in whole numbers, or `middle` itself for an exact value.
    func centered(on middle: Double) -> Measure {
        guard let min, let max, max > min else { return .exact(middle, unit: unit) }
        let low = Swift.max(0, (middle - (max - min) / 2).rounded())
        return Measure(min: low, max: low + (max - min), unit: unit)
    }
}

/// The numbers of one planned effort, side by side, with the sets it covers when the exercise has several.
public struct TargetRow: Identifiable, Equatable, Sendable {
    public var id: String
    public var label: String?
    public var fields: [TargetField]
}

extension Workout {
    /// The numbers to change for an overview row: a cardio part's, else those of `activityId` in the row's exercise or
    /// superset, one line for each run of sets planned the same.
    public func targets(of row: WorkoutRow, activityId: String? = nil) -> [TargetRow] {
        if let part = row.part { return targets(of: part) }
        let efforts = row.station.blocks.flatMap { block in block.efforts.map { (block, $0) } }
            .filter { activityId == nil || $0.1.activityId == activityId }
        var set = 1
        return efforts.map { block, effort in
            let count = Swift.max(1, block.rounds ?? 1)
            let side: String? = switch effort.side {
            case .left?: "L"
            case .right?: "R"
            default: nil
            }
            let label = effort.warmup == true ? "W" : side ?? (count > 1 ? "\(set)–\(set + count - 1)" : "\(set)")
            if effort.warmup != true { set += count }
            let alone = block.efforts.count == 1 || row.station.kind == .superset
            let own = effort.metrics?["rest"]
            let rest = effort.warmup == true ? [] : [TargetField(kind: .rest, part: own == nil ? block.id : effort.id,
                                                                 measure: own ?? block.metrics?["rest"])]
            return TargetRow(id: effort.id, label: efforts.count > 1 ? label : nil,
                             fields: (alone ? [roundsField(.sets, of: block)] : []) + targets(of: effort) + rest)
        }
    }

    /// A lift's or a drill's own numbers: its time, or its reps and its weight if it's loaded. A plan holds no weights,
    /// so there it's how hard the sets should feel.
    public func targets(of effort: PlannedEffort) -> [TargetField] {
        let planned = effort.metrics ?? [:]
        let field = { (kind: TargetField.Kind, code: String) in
            TargetField(kind: kind, part: effort.id, measure: planned[code], newUnit: kind == .load ? loadUnit : nil)
        }
        if planned["duration"] != nil, planned["reps"] == nil { return [field(.time, "duration")] }
        if place != nil { return [field(.reps, "reps")] + (effort.warmup == true ? [] : [field(.effort, "rir")]) }
        let loaded = planned["load"] != nil || activity(effort.activityId)?.isLoaded == true
        return [field(.reps, "reps")] + (loaded ? [field(.load, "load")] : [])
    }

    private func targets(of part: CardioPart) -> [TargetRow] {
        let block = part.block
        let first = part.steps.filter { $0.slot.round == part.steps[0].slot.round }
        return first.enumerated().map { i, step in
            let effort = step.slot.effort
            let planned = effort.metrics ?? [:]
            var fields = i == 0 && step.slot.rounds > 1 ? [roundsField(.intervals, of: block)] : []
            var length = step.meters == nil ? TargetField(kind: .time, part: effort.id, measure: planned["duration"])
                : TargetField(kind: .distance, part: effort.id, measure: planned["distance"])
            let far: LengthUnit = length.length == .kilometers || length.length != .miles && !usesMiles ? .kilometers : .miles
            length.lengths = step.logs?.contains("distance") == false ? [] : [.time, .meters, far]
            fields.append(length)
            if step.meters != nil { fields.append(TargetField(kind: .target, part: effort.id, measure: planned["duration"])) }
            if i == first.count - 1, step.slot.rounds > 1 {
                let own = planned["rest"]
                fields.append(TargetField(kind: .rest, part: own == nil ? block.id : effort.id,
                                          measure: own ?? block.metrics?["rest"]))
            }
            for code in ["pace", "incline", "power", "heart_rate"]
            where step.dials.contains(code) || step.targets.contains(where: { $0.code == code }) {
                let kind = code == "pace" && step.isTreadmill ? .speed : TargetField.Kind(rawValue: code)
                if let kind {
                    fields.append(TargetField(kind: kind, part: effort.id, measure: planned[code], newUnit: newUnit(code, step)))
                }
            }
            return TargetRow(id: effort.id, fields: fields)
        }
    }

    private func newUnit(_ code: String, _ step: CardioStep) -> String? {
        switch code {
        case "pace": step.slot.activityId == "rower" ? "s/(500.m)" : usesMiles ? "s/[mi_i]" : "s/km"
        case "incline": "%"
        case "power": "W"
        default: "/min"
        }
    }

    /// Its distances and paces are in miles, or its weights in pounds when it has none.
    private var usesMiles: Bool {
        let units = session.blocks.flatMap(\.efforts).flatMap { [$0.metrics?["pace"]?.unit, $0.metrics?["distance"]?.unit] }
        for unit in units {
            if unit == "s/[mi_i]" || unit == "[mi_i]" { return true }
            if unit == "s/km" || unit == "km" { return false }
        }
        return loadUnit == "[lb_av]"
    }

    private func roundsField(_ kind: TargetField.Kind, of block: Block) -> TargetField {
        TargetField(kind: kind, part: block.id, measure: .exact(Double(Swift.max(1, block.rounds ?? 1))))
    }

    /// What typing `typed` over `field` changes, with a length `in` a unit of its own. A new distance keeps the pace, so
    /// its target time moves with it. Later sets of the exercise planned with the same number, and warmups just when it
    /// is one, take it too. Zero takes out a rest or what a machine is set to. Nothing when it can't be that number or
    /// already is.
    public func changes(_ field: TargetField, to typed: Double, in length: LengthUnit? = nil) -> [TargetChange] {
        if let length, length != field.length {
            guard typed > 0 else { return [] }
            return [TargetChange(id: field.part, targets: length.isTime
                ? ["duration": .exact(typed, unit: "s"), "distance": Measure?.none]
                : ["distance": .exact(typed, unit: length.rawValue), "duration": Measure?.none])]
        }
        if field.kind == .sets || field.kind == .intervals {
            let rounds = Int(Swift.min(100, typed.rounded()))
            return rounds < 1 || Double(rounds) == field.measure?.startingNumber ? []
                : [TargetChange(id: field.part, rounds: rounds)]
        }
        guard let code = field.kind.code else { return [] }
        if [.rest, .speed, .pace, .power].contains(field.kind), typed == 0 {
            return field.measure == nil ? [] : [TargetChange(id: field.part, targets: [code: Measure?.none])]
        }
        guard let new = field.retargeted(to: typed), new != field.measure else { return [] }
        var change = TargetChange(id: field.part, targets: [code: new])
        if field.kind == .distance, let old = field.measure?.range?.lowerBound, old > 0,
           let time = effort(field.part)?.metrics?["duration"]?.bounds("duration") {
            let low = (time.lowerBound * typed / old).rounded(), high = (time.upperBound * typed / old).rounded()
            change.targets["duration"] = low == high ? Measure.exact(low, unit: "s") : Measure(min: low, max: high, unit: "s")
        }
        return [change] + later(field).map { TargetChange(id: $0, targets: [code: new]) }
    }

    /// The efforts after `field`'s in the same lift, planned with the same number.
    private func later(_ field: TargetField) -> [String] {
        guard let code = field.kind.code, let this = effort(field.part),
              let station = stations.first(where: { $0.blocks.contains { $0.efforts.contains { $0.id == this.id } } }),
              station.kind == .exercise else { return [] }
        return station.blocks.flatMap(\.efforts).drop(while: { $0.id != this.id }).dropFirst()
            .filter { ($0.warmup == true) == (this.warmup == true) && $0.metrics?[code] == field.measure }
            .map(\.id)
    }

    func effort(_ id: String) -> PlannedEffort? {
        session.blocks.flatMap(\.efforts).first { $0.id == id }
    }

    /// The unit its other weights are in.
    private var loadUnit: String {
        session.blocks.flatMap(\.efforts).compactMap { $0.metrics?["load"]?.unit }.first ?? usualLoadUnit
    }
}
