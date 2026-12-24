// Copyright The byobot Authors. Licensed under Apache-2.0.

import ActivityKit
import AppIntents
import ByobotGlance
import SwiftUI
import WidgetKit

@main
struct ByobotWidgets: WidgetBundle {
    var body: some Widget { WorkoutWidget() }
}

struct WidgetIntents: AppIntentsPackage {
    static var includedPackages: [any AppIntentsPackage.Type] { [GlanceIntents.self] }
}

/// The workout on the Lock Screen, in the 160 points iOS gives it: its clock, target and heart rate, with buttons that
/// work without unlocking.
struct WorkoutWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: WorkoutActivity.self) { context in
            LockScreenView(workout: context.attributes, glance: context.state, phase: Self.phase(context))
                .activityBackgroundTint(Ink.background)
                .activitySystemActionForegroundColor(Ink.text)
        } dynamicIsland: { context in
            let phase = Self.phase(context)
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Text(phase.caption).font(.caption.weight(.semibold)).textCase(.uppercase)
                        .foregroundStyle(Ink.accent).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.trailing) { HeartRateText(bpm: context.state.heartRate) }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(alignment: .leading, spacing: 10) {
                        ClockLine(phase: phase, size: 34)
                        Controls(controls: phase.controls).id(phase)
                    }
                }
            } compactLeading: {
                ClockText(clock: phase.clock).font(.caption.weight(.bold)).foregroundStyle(Ink.accent)
                    .frame(maxWidth: 56)
            } compactTrailing: {
                if let bpm = context.state.heartRate {
                    Text("\(bpm)").font(.caption.weight(.bold).monospacedDigit())
                } else {
                    Image(systemName: "figure.strengthtraining.traditional").foregroundStyle(Ink.accent)
                }
            } minimal: {
                Image(systemName: "timer").foregroundStyle(Ink.accent)
            }
            .keylineTint(Ink.accent)
        }
    }

    /// What's on now: once its time is up, what follows it.
    private static func phase(_ context: ActivityViewContext<WorkoutActivity>) -> Glance.Phase {
        context.isStale ? context.state.next ?? context.state.now : context.state.now
    }
}

private struct LockScreenView: View {
    let workout: WorkoutActivity
    let glance: Glance
    let phase: Glance.Phase

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(phase.caption).font(.footnote.weight(.semibold)).textCase(.uppercase).tracking(0.8)
                    .foregroundStyle(Ink.accent)
                Spacer()
                HeartRateText(bpm: glance.heartRate)
                Text(workout.startedAt, style: .timer)
                    .font(.footnote.monospacedDigit()).foregroundStyle(Ink.secondary)
                    .multilineTextAlignment(.trailing)
                    .frame(maxWidth: 58)
            }
            .lineLimit(1)
            ClockLine(phase: phase, size: 38)
            Controls(controls: phase.controls).id(phase)
        }
        .padding(14)
    }
}

/// The big clock, or the exercise's name, with its target beside it.
private struct ClockLine: View {
    let phase: Glance.Phase
    let size: CGFloat

    var body: some View {
        if case .name = phase.clock {
            VStack(alignment: .leading, spacing: 2) {
                ClockText(clock: phase.clock).font(.title2.bold()).foregroundStyle(Ink.text)
                if let detail = phase.detail { Text(detail).font(.callout).foregroundStyle(Ink.secondary) }
            }
        } else {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                ClockText(clock: phase.clock).font(.system(size: size, weight: .bold)).foregroundStyle(Ink.text)
                if let detail = phase.detail {
                    Text(detail).font(.callout.weight(.semibold)).foregroundStyle(Ink.secondary)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            .lineLimit(1)
        }
    }
}

/// A clock the system keeps, so it runs while the app sleeps.
private struct ClockText: View {
    let clock: Glance.Clock

    var body: some View {
        Group {
            switch clock {
            case .down(let start, let end): Text(timerInterval: start...max(start, end), countsDown: true)
            case .up(let start): Text(start, style: .timer)
            case .stopped(let reading): Text(reading)
            case .name(let name): Text(name)
            }
        }
        .monospacedDigit()
        .lineLimit(1)
        .minimumScaleFactor(0.7)
    }
}

private struct HeartRateText: View {
    let bpm: Int?

    var body: some View {
        if let bpm {
            Label("\(bpm)", systemImage: "heart.fill")
                .font(.footnote.weight(.bold).monospacedDigit())
                .foregroundStyle(Ink.text)
        }
    }
}

/// Up to two buttons, the pink one on the right. Each is a Toggle, which iOS shows as pressed at once and until the app's
/// next update, where a Button would look untouched while iOS wakes the app.
private struct Controls: View {
    let controls: [Glance.Control]

    var body: some View {
        if !controls.isEmpty {
            HStack(spacing: 8) {
                ForEach(controls, id: \.action) { control in
                    Toggle(isOn: false, intent: WorkoutControl(control)) { Text(control.title) }
                        .toggleStyle(ControlStyle(main: control == controls.last))
                        .accessibilityRemoveTraits(.isToggle)
                        .accessibilityAddTraits(.isButton)
                }
            }
        }
    }
}

private struct ControlStyle: ToggleStyle {
    let main: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(main ? .bold : .semibold))
            .foregroundStyle(main ? .white : Ink.text)
            .lineLimit(1)
            .minimumScaleFactor(0.8)
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 44)
            .background(main ? Ink.accentFill : Ink.raised, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .opacity(configuration.isOn ? 0.4 : 1)
    }
}

/// The app's dark colors, which the Lock Screen keeps in both modes.
private enum Ink {
    static let background = Color(red: 0x18 / 255, green: 0x19 / 255, blue: 0x1E / 255).opacity(0.92)
    static let raised = Color(red: 0x41 / 255, green: 0x43 / 255, blue: 0x4C / 255)
    static let text = Color(red: 0xF2 / 255, green: 0xF3 / 255, blue: 0xF6 / 255)
    static let secondary = Color(red: 0xAA / 255, green: 0xAE / 255, blue: 0xB9 / 255)
    static let accent = Color(red: 0xF2 / 255, green: 0x5F / 255, blue: 0xA4 / 255)
    static let accentFill = Color(red: 0xE1 / 255, green: 0x12 / 255, blue: 0x73 / 255)
}
