// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

public enum HeartRate {
    /// Beats per minute from a strap's Bluetooth heart rate measurement; nil when it can't feel your skin.
    public static func bpm(_ measurement: Data) -> Int? {
        let bytes = [UInt8](measurement)
        guard let flags = bytes.first else { return nil }
        let wide = flags & 0b1 != 0
        let offTheSkin = flags & 0b110 == 0b100
        guard !offTheSkin, bytes.count > (wide ? 2 : 1) else { return nil }
        let bpm = wide ? Int(bytes[1]) | Int(bytes[2]) << 8 : Int(bytes[1])
        return bpm > 0 ? bpm : nil
    }

    /// The zone from 1 to 5: 60, 70, 80 and 90% of `highest` begin the ones after the first.
    public static func zone(_ bpm: Int, highest: Double) -> Int {
        [0.6, 0.7, 0.8, 0.9].filter { Double(bpm) >= highest * $0 }.count + 1
    }
}

/// What a strap read during a workout.
public struct HeartRateTrace: Sendable {
    private var readings: [(at: Date, bpm: Int)] = []

    public init() {}

    public mutating func add(_ bpm: Int, at time: Date) {
        readings.append((time, bpm))
    }

    /// The average from `start` to `end`; nil with nothing read then.
    public func average(from start: Date, to end: Date) -> Int? {
        let during = readings.reversed().prefix { $0.at >= start }.filter { $0.at <= end }
        guard !during.isEmpty else { return nil }
        return Int((Double(during.reduce(0) { $0 + $1.bpm }) / Double(during.count)).rounded())
    }
}
