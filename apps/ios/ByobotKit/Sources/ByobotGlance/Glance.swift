// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// A workout at a glance, for the Lock Screen and the Dynamic Island: what you're doing now, and what follows once its
/// time is up.
public struct Glance: Codable, Hashable, Sendable {
    public var now: Phase
    /// Shows in place of `now` once its clock has run out, since the phone may be asleep then.
    public var next: Phase?
    /// Beats per minute, with a strap on.
    public var heartRate: Int?

    public init(now: Phase, next: Phase? = nil, heartRate: Int? = nil) {
        self.now = now
        self.next = next
        self.heartRate = heartRate
    }

    /// An interval, a rest or a set still to do.
    public struct Phase: Codable, Hashable, Sendable {
        public var caption: String
        public var clock: Clock
        /// `Target 3:44–3:52`, or a set's reps and weight.
        public var detail: String?
        public var controls: [Control]

        public init(caption: String, clock: Clock, detail: String? = nil, controls: [Control] = []) {
            self.caption = caption
            self.clock = clock
            self.detail = detail
            self.controls = controls
        }

        /// When its time is up.
        public var endsAt: Date? {
            if case .down(_, let end) = clock { return end }
            return nil
        }
    }

    /// The big line.
    public enum Clock: Codable, Hashable, Sendable {
        case down(from: Date, to: Date)
        case up(from: Date)
        case stopped(String)
        /// An exercise's name in place of a clock.
        case name(String)
    }

    /// A button, and what it says.
    public struct Control: Codable, Hashable, Sendable {
        public var action: Action
        public var title: String

        public init(_ action: Action, _ title: String) {
            self.action = action
            self.title = title
        }
    }

    public enum Action: String, Codable, Hashable, Sendable {
        case end, pause, resume, addRest = "add_rest", skipRest = "skip_rest"
    }
}
