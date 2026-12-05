// Times in the contract's formats.
//
// Copyright The byobot Authors. Licensed under Apache-2.0.

import Foundation

/// RFC 3339 timestamps and calendar dates as the contract writes them.
public enum Timestamp {
    private static func formatter(_ zone: TimeZone) -> ISO8601DateFormatter {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        f.timeZone = zone
        return f
    }

    /// With the local offset and milliseconds, for example `2026-11-21T07:26:09.123-05:00` (`Z` only in UTC).
    public static func string(_ date: Date, zone: TimeZone = .current) -> String {
        formatter(zone).string(from: date)
    }

    public static func now() -> String {
        string(Date())
    }

    /// The instant a contract timestamp names, in microseconds since 1970, as the core reads it; nil if it isn't one.
    public static func micros(_ text: String) -> Int64? {
        let b = Array(text.utf8)
        func number(_ from: Int, _ count: Int) -> Int? {
            guard from + count <= b.count else { return nil }
            var n = 0
            for c in b[from..<(from + count)] {
                guard c >= 48, c <= 57 else { return nil }
                n = n * 10 + Int(c - 48)
            }
            return n
        }
        func at(_ i: Int, _ c: Character) -> Bool { i < b.count && b[i] == c.asciiValue }
        guard at(4, "-"), at(7, "-"), at(10, "T"), at(13, ":"), at(16, ":"),
              let year = number(0, 4), let month = number(5, 2), let day = number(8, 2),
              let hour = number(11, 2), let minute = number(14, 2), let second = number(17, 2),
              LocalDate.valid(year: year, month: month, day: day), hour < 24, minute < 60, second < 60 else { return nil }
        var i = 19, fraction = 0
        if at(i, ".") {
            var digits = 0
            i += 1
            while let d = number(i, 1) {
                guard digits < 6 else { return nil }
                fraction = fraction * 10 + d
                digits += 1
                i += 1
            }
            guard digits > 0 else { return nil }
            for _ in digits..<6 { fraction *= 10 }
        }
        var offset = 0
        if at(i, "Z"), i + 1 == b.count {
        } else if at(i, "+") || at(i, "-"), i + 6 == b.count, at(i + 3, ":"),
                  let h = number(i + 1, 2), let m = number(i + 4, 2), h < 24, m < 60 {
            offset = (h * 60 + m) * (at(i, "-") ? -1 : 1)
        } else {
            return nil
        }
        let seconds = Int64(LocalDate.daysSinceEpoch(year: year, month: month, day: day)) * 86_400
            + Int64(hour * 3600 + minute * 60 + second - offset * 60)
        return seconds * 1_000_000 + Int64(fraction)
    }

    /// Parse any contract timestamp (any offset, with or without a fraction).
    public static func date(_ text: String) -> Date? {
        micros(text).map { Date(timeIntervalSince1970: Double($0) / 1_000_000) }
    }

    /// The phone's IANA zone, where the contract can name it.
    public static func zone(_ zone: TimeZone = .current) -> String? {
        let id = zone.identifier == "GMT" ? "UTC" : zone.identifier  // Foundation names UTC "GMT"
        return id.range(of: "^(UTC|[A-Z][A-Za-z_-]*(/[A-Za-z0-9_+-]+){1,2})$", options: .regularExpression) != nil ? id : nil
    }
}

extension Calendar {
    /// Gregorian in the phone's time zone: contract dates and ids are Gregorian whatever calendar the phone shows.
    public static var contract: Calendar {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = .current
        c.locale = Locale(identifier: "en_US_POSIX")
        return c
    }
}

/// `YYYY-MM-DD` on the phone's local day, as plans schedule sessions.
public enum LocalDate {
    public static func string(_ date: Date, calendar: Calendar = .contract) -> String {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
    }

    public static func today(calendar: Calendar = .contract) -> String {
        string(Date(), calendar: calendar)
    }

    public static func adding(days: Int, to date: Date = Date(), calendar: Calendar = .contract) -> String {
        string(calendar.date(byAdding: .day, value: days, to: date) ?? date, calendar: calendar)
    }

    /// Whether the calendar has this day.
    public static func valid(year: Int, month: Int, day: Int) -> Bool {
        guard (1...12).contains(month), day >= 1 else { return false }
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
        let days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        return day <= days[month - 1]
    }

    /// A `YYYY-MM-DD` the calendar has.
    public static func valid(_ text: String) -> Bool {
        let parts = text.split(separator: "-", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0].count == 4, parts[1].count == 2, parts[2].count == 2,
              parts.allSatisfy({ $0.allSatisfy(\.isASCII) && $0.allSatisfy(\.isNumber) }),
              let y = Int(parts[0]), let m = Int(parts[1]), let d = Int(parts[2]) else { return false }
        return valid(year: y, month: m, day: d)
    }

    /// Days from 1970-01-01 to a Gregorian date.
    static func daysSinceEpoch(year: Int, month: Int, day: Int) -> Int {
        let y = month <= 2 ? year - 1 : year
        let era = (y >= 0 ? y : y - 399) / 400
        let yoe = y - era * 400
        let doy = (153 * (month + (month > 2 ? -3 : 9)) + 2) / 5 + day - 1
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        return era * 146_097 + doe - 719_468
    }

    /// The date at noon in the given calendar, for display.
    public static func date(_ text: String, calendar: Calendar = .contract) -> Date? {
        let parts = text.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        return calendar.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: 12))
    }
}
