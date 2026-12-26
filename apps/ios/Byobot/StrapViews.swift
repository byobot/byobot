// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Pick the strap to read during a workout, and see that it's on.
struct StrapView: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var strap: Strap

    var body: some View {
        SettingsPage(title: "Heart rate strap") {
            if let device = strap.device {
                LabeledContent(device.name, value: strap.bpm.map { "\($0) bpm" } ?? "Not connected")
                    .identifier(.strapDevice)
                Button("Forget this strap", role: .destructive) { strap.forget() }
                    .tint(Style.danger)
                    .foregroundStyle(Style.danger)
                    .identifier(.strapForget)
            } else if strap.searching {
                ForEach(strap.found) { device in
                    Button(device.name) { strap.pick(device) }
                        .identifier(AccessibilityId.child(.strapFound, device.name))
                }
                HStack(spacing: Space.s) {
                    ProgressView()
                    Text("Looking for a strap").foregroundStyle(Style.secondary)
                }
                .identifier(.strapSearching)
            } else {
                Button("Connect a strap") { strap.search() }.identifier(.strapConnect)
            }
            if let problem = strap.problem {
                Text(problem).foregroundStyle(Style.danger).identifier(.strapProblem)
            }
        }
        .onAppear { strap.follow(true) }
        .onDisappear {
            strap.stopSearching()
            strap.follow(model.book.activeSession != nil)
        }
    }
}

/// Your heart rate now, at the top of a workout's pages with a strap on.
struct HeartRateChip: View {
    @EnvironmentObject var strap: Strap

    var body: some View {
        if let bpm = strap.bpm {
            Label("\(bpm)", systemImage: "heart.fill")
                .font(.subheadline.weight(.semibold).monospacedDigit())
                .foregroundStyle(Style.text)
                .labelStyle(PinkIcon())
                .frame(height: 40)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Heart rate \(bpm)")
                .identifier(.strapBpm)
        }
    }

    private struct PinkIcon: LabelStyle {
        func makeBody(configuration: Configuration) -> some View {
            HStack(spacing: 5) {
                configuration.icon.font(.footnote).foregroundStyle(Style.accent)
                configuration.title
            }
        }
    }
}

/// A cardio step's heart rate with a strap on: now, with its zone or how far off the plan it is, and the step's average.
struct HeartRateStrip: View {
    @EnvironmentObject var strap: Strap
    /// The step's average so far.
    let average: Int?
    /// The range planned to hold.
    let target: ClosedRange<Double>?
    /// Your highest of the last year, which zones are a share of.
    let highest: Double?

    var body: some View {
        if let bpm = strap.bpm {
            HStack(spacing: Space.s) {
                tile("Heart rate", bpm, note: note(bpm)).identifier(.strapNow)
                tile("Average", average, note: nil).identifier(.strapAverage)
            }
            .transition(.opacity)
        }
    }

    private func note(_ bpm: Int) -> (text: String, color: Color)? {
        if let target {
            let off = Double(bpm) < target.lowerBound ? target.lowerBound - Double(bpm)
                : max(0, Double(bpm) - target.upperBound)
            return off == 0 ? ("On target", Style.success)
                : ("\(Int(off.rounded(.up))) \(Double(bpm) < target.lowerBound ? "low" : "high")", Style.accent)
        }
        return highest.map { ("Zone \(HeartRate.zone(bpm, highest: $0))", Style.secondary) }
    }

    private func tile(_ label: String, _ bpm: Int?, note: (text: String, color: Color)?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label).font(.caption2.weight(.semibold)).textCase(.uppercase).tracking(0.6)
                .foregroundStyle(Style.tertiary)
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(bpm.map(String.init) ?? "–").font(.title3.weight(.bold).monospacedDigit()).foregroundStyle(Style.text)
                Text("bpm").font(.caption).foregroundStyle(Style.secondary)
                Spacer(minLength: 0)
                if let note { Text(note.text).font(.caption.weight(.semibold)).foregroundStyle(note.color) }
            }
            .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Space.m)
        .frame(height: 58)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}
