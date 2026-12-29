// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// What a workout comes to in things you can picture: `an elephant`, `10,000 basketballs`, `18 Titanics`.
public struct Comparison: Equatable, Sendable {
    /// The animation that goes with it, by file name.
    public var scene: String
    /// `You lifted an elephant.`
    public var finished: String
    /// `An elephant so far.`
    public var soFar: String
    /// `I lifted an elephant.`, to share.
    public var shared: String

    fileprivate init(scene: String, did: String, thing: String) {
        self.scene = scene
        finished = "You \(did) \(thing)."
        soFar = "\(thing.prefix(1).uppercased())\(thing.dropFirst()) so far."
        shared = "I \(did) \(thing)."
    }

    /// What `kilograms` of lifting comes to, nil for too little to compare. `turn` is the workout's place among yours: one
    /// thing you could count, such as elephants, then one you couldn't, such as basketballs, each time the next that fits.
    public static func lifted(_ kilograms: Double, turn: Int) -> Comparison? {
        let fits = { (few: Bool) in Thing.all.filter { ($0.counted != nil) == few }.compactMap { $0.comparison(kilograms) } }
        let few = fits(true), many = fits(false)
        if few.isEmpty { return many.isEmpty ? nil : many[turn % many.count] }
        if many.isEmpty { return few[turn % few.count] }
        return turn.isMultiple(of: 2) ? few[turn / 2 % few.count] : many[turn / 2 % many.count]
    }

    /// How many Titanics end to end `meters` goes past, nil when that isn't close to a whole number.
    public static func passed(_ meters: Double, on activityId: String?) -> Comparison? {
        guard let count = Count.whole(meters / Thing.titanicMeters, in: 1...10_000) else { return nil }
        let rounded = count > 100 ? Count.rounded(Double(count)) : count
        return Comparison(scene: "titanic", did: "\(Travel(activityId).verb) past",
                          thing: rounded == 1 ? "the Titanic" : "\(rounded.formatted()) Titanics")
    }

    /// How far the space station flew in `seconds`, for a workout with no weight or distance. Nil under a minute.
    public static func during(_ seconds: TimeInterval, on activityId: String?, miles: Bool) -> Comparison? {
        guard seconds >= 60 else { return nil }
        let hourly = miles ? 17_500.0 : 28_000
        let flown = "\(Count.rounded(seconds / 3600 * hourly).formatted()) \(miles ? "miles" : "km")"
        let verb = activityId == nil ? "trained" : Travel(activityId).verb
        var out = Comparison(scene: "station", did: "\(verb) while", thing: "the space station flew \(flown)")
        out.soFar = "The space station has flown \(flown) so far."
        return out
    }
}

/// How you got along during cardio.
private struct Travel {
    let verb: String

    init(_ activityId: String?) {
        let words = Set((activityId ?? "").split { !$0.isLetter }.map(String.init))
        let verbs = [("run", "ran"), ("walk", "walked"), ("hike", "hiked"), ("ride", "rode"), ("bike", "rode"),
                     ("rower", "rowed"), ("row", "rowed"), ("swim", "swam")]
        verb = verbs.first { words.contains($0.0) }?.1 ?? "went"
    }
}

/// Something with a known weight.
private struct Thing {
    /// The Titanic's 882 feet 9 inches.
    static let titanicMeters = 269.06

    var kilograms: Double
    /// Few enough to count, so the number has to come out close to whole; else how many are worth naming.
    var counted: ClosedRange<Int>?
    var atLeast = 1
    var scene: (Int) -> String
    var words: (Int) -> String

    /// Weights from the San Diego Zoo, FIBA, the National Park Service, the American Kennel Club, the Holstein
    /// Association, the R&A, Steinway, the US Mint, Formula 1 and NASA.
    static let all: [Thing] = [
        Thing(kilograms: 6000, counted: 1...20, scene: { $0 == 1 ? "elephant" : "elephants" },
              words: { several($0, "an elephant", "elephants") }),
        Thing(kilograms: 0.6, atLeast: 100, scene: { _ in "basketballs" }, words: { several($0, "", "basketballs") }),
        Thing(kilograms: 943.5, counted: 1...9, scene: { _ in "liberty_bell" },
              words: { "the Liberty Bell" + ($0 == 1 ? "" : $0 == 2 ? " twice" : " \($0) times") }),
        Thing(kilograms: 12.25, atLeast: 10, scene: { _ in "corgis" }, words: { several($0, "", "corgis") }),
        Thing(kilograms: 680.4, counted: 1...5, scene: { "cows_\($0)" }, words: { several($0, "a cow", "cows") }),
        Thing(kilograms: 0.04593, atLeast: 100, scene: { _ in "golf_balls" }, words: { several($0, "", "golf balls") }),
        Thing(kilograms: 480, counted: 1...2, scene: { "pianos_\($0)" },
              words: { several($0, "a grand piano", "grand pianos") }),
        Thing(kilograms: 0.00567 * 4, atLeast: 100, scene: { _ in "quarters" },
              words: { "$\($0.formatted()) in quarters" }),
        Thing(kilograms: 768, counted: 2...2, scene: { _ in "race_cars" }, words: { several($0, "", "race cars") }),
        Thing(kilograms: 1025, counted: 1...3, scene: { "rovers_\($0)" },
              words: { several($0, "a Mars rover", "Mars rovers") }),
    ]

    private static func several(_ count: Int, _ one: String, _ many: String) -> String {
        count == 1 ? one : "\(count.formatted()) \(many)"
    }

    func comparison(_ total: Double) -> Comparison? {
        let exact = total / kilograms
        let count: Int
        if let counted {
            guard let whole = Count.whole(exact, in: counted) else { return nil }
            count = whole
        } else {
            count = Count.rounded(exact)
            guard count >= atLeast else { return nil }
        }
        return Comparison(scene: scene(count), did: "lifted", thing: words(count))
    }
}

private enum Count {
    /// The whole number within 5% of `exact`, if it's in `range`.
    static func whole(_ exact: Double, in range: ClosedRange<Int>) -> Int? {
        let count = Int(capped: exact)
        return range.contains(count) && abs(Double(count) - exact) <= 0.05 * exact ? count : nil
    }

    /// To two figures: 10,083 as 10,000.
    static func rounded(_ exact: Double) -> Int {
        guard exact >= 100 else { return Int(capped: exact) }
        let place = pow(10, floor(log10(exact)) - 1)
        return Int(capped: (exact / place).rounded() * place)
    }
}
