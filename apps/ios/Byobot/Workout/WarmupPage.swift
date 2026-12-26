// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The warmup drills one at a time: a timed drill runs down on its button, a drill of reps is done with one press.
struct WarmupPage: View {
    @EnvironmentObject var model: AppModel
    let workout: Workout
    let station: Station
    @Binding var skipped: Bool
    let skip: () -> Void
    @State private var running: Countdown?
    @State private var typing: Typing?

    var body: some View {
        let current = station.next
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                header
                VStack(spacing: 0) {
                    ForEach(station.slots.filter { $0.logged != nil }) { row($0) }
                }
                if let current { card(current) }
                VStack(spacing: 0) {
                    ForEach(station.slots.filter { $0.logged == nil && $0.id != current?.id }) { row($0) }
                }
            }
            .padding(.horizontal, Space.page)
            .padding(.top, Space.l)
            .padding(.trailing, 14)
        }
        .scrollBounceBehavior(.basedOnSize)
        .task(id: running) {
            guard let running else { return }
            let left = running.remaining(at: Date())
            try? await Task.sleep(for: .seconds(left))
            guard !Task.isCancelled, self.running == running, running.isDone(at: Date()),
                  let slot = station.next, slot.id == running.after else { return }
            finish(slot, seconds: running.seconds)
            Haptics.restOver()
        }
        .sheet(item: $typing) { typing in
            NumberPad(title: typing.title, start: typing.start, unit: typing.unit, entry: .whole) { value in
                set(typing.field, to: value, on: typing.slot)
            }
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 6) {
                Text("00").font(.footnote.weight(.semibold).monospacedDigit()).foregroundStyle(Style.tertiary)
                Text("Warmup").font(.system(size: 30, weight: .bold)).foregroundStyle(Style.text)
                    .identifier(.workoutPageTitle)
                Text(subtitle).foregroundStyle(Style.secondary)
            }
            Spacer()
            if !station.done {
                Button("Skip") {
                    running = nil
                    skipped = true
                    skip()
                }
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Style.text)
                .padding(.horizontal, 14)
                .frame(height: 34)
                .background(Style.raised, in: Capsule())
                .buttonStyle(.plain)
                .identifier(.workoutSkipWarmup)
            }
        }
    }

    private var subtitle: String {
        let count = station.slots.count
        let done = station.slots.filter { $0.logged != nil }.count
        guard station.done else { return "\(done) of \(Format.drills(count))" }
        let times = station.slots.compactMap { $0.logged.flatMap { Timestamp.date($0.payload.time.end ?? $0.performedAt) } }
        guard let start = model.book.activeSession.flatMap({ Timestamp.date($0.startedAt) }), let end = times.max()
        else { return Format.drills(count) }
        return "\(Format.drills(count)) · \(Format.clock(end.timeIntervalSince(start)))"
    }

    private func row(_ slot: Slot) -> some View {
        HStack(spacing: 12) {
            Text(workout.name(slot.activityId))
                .foregroundStyle(slot.logged != nil ? Style.text : Style.tertiary)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            Text(WorkoutNames.target(values(slot))).font(.subheadline).foregroundStyle(Style.tertiary)
            Group {
                if slot.logged != nil { RowCheck() } else { Color.clear }
            }
            .frame(width: 24)
        }
        .frame(height: 42)
        .padding(.horizontal, 4)
        .overlay(alignment: .bottom) { Rectangle().fill(Style.line).frame(height: 1) }
        .identifier(AccessibilityId.child(.workoutDrill, slot.effort.id))
    }

    private func card(_ slot: Slot) -> some View {
        let field = slot.isTimed ? "duration" : "reps"
        let value = values(slot)[field]
        let on = running?.after == slot.id ? running : nil
        return TimelineView(.periodic(from: .now, by: 0.25)) { context in
            let now = context.date
            VStack(alignment: .leading, spacing: 14) {
                Text("\(position(slot)) of \(station.slots.count)").label().foregroundStyle(Style.tertiary)
                Text(workout.name(slot.activityId))
                    .font(.system(size: 26, weight: .bold))
                    .foregroundStyle(Style.text)
                    .lineLimit(3)
                    .identifier(.workoutFocusName)
                HStack(spacing: 8) {
                    HStack(spacing: 0) {
                        if on == nil { nudge(field, -1, slot) }
                        Button {
                            guard on == nil else { return }
                            typing = Typing(slot: slot, field: field, measure: value)
                        } label: {
                            Text(on.map { Format.clock($0.remaining(at: now)) } ?? WorkoutNames.target(values(slot)))
                                .font(.headline.monospacedDigit())
                                .foregroundStyle(Style.text)
                                .frame(maxWidth: .infinity, minHeight: 56)
                        }
                        .buttonStyle(.plain)
                        .identifier(.workoutTarget)
                        if on == nil { nudge(field, 1, slot) }
                    }
                    .background(alignment: .leading) {
                        GeometryReader { box in
                            let left = on.map { $0.seconds > 0 ? $0.remaining(at: now) / $0.seconds : 0 } ?? 1
                            Rectangle().fill(Style.raised).frame(width: box.size.width * left)
                                .animation(.linear(duration: 0.25), value: left)
                        }
                    }
                    .background(Style.surface)
                    .clipShape(RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
                    Button {
                        press(slot)
                    } label: {
                        Text(slot.isTimed && on == nil ? "Start" : "Done")
                            .contentTransition(.opacity)
                    }
                    .buttonStyle(BarButtonStyle(prominent: true))
                    .identifier(.workoutTimer)
                }
            }
            .padding(18)
            .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
            .animation(Motion.change, value: on != nil)
        }
    }

    private func nudge(_ field: String, _ direction: Int, _ slot: Slot) -> some View {
        Button {
            let next = Nudge.apply(values(slot), field, direction)
            if let measure = next[field] { model.drafts[slot.draftId] = values(slot).merging([field: measure]) { $1 } }
        } label: {
            Text(direction < 0 ? "−" : "+").font(.title3).foregroundStyle(Style.secondary).frame(width: 40, height: 56)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(direction < 0 ? "Less" : "More")
        .identifier(AccessibilityId.child(direction < 0 ? .nudgeMinus : .nudgePlus, field))
    }

    private func position(_ slot: Slot) -> Int {
        (station.slots.firstIndex { $0.id == slot.id } ?? 0) + 1
    }

    private func values(_ slot: Slot) -> Metrics {
        slot.logged?.payload.metrics ?? model.drafts[slot.draftId] ?? model.book.asPlanned(slot, in: workout)
    }

    private func press(_ slot: Slot) {
        if slot.isTimed, running?.after != slot.id {
            guard let seconds = values(slot)["duration"]?.seconds, seconds > 0 else { return finish(slot, seconds: nil) }
            model.arrive()
            running = Countdown(startedAt: Date(), seconds: seconds, after: slot.id)
            Haptics.lift()
            return
        }
        finish(slot, seconds: running.map { $0.elapsed(at: Date()) })
    }

    /// Log the drill as done, with the seconds it ran when it was timed.
    private func finish(_ slot: Slot, seconds: TimeInterval?) {
        running = nil
        var metrics = values(slot)
        if let seconds { metrics["duration"] = .exact(seconds.rounded(), unit: "s") }
        withAnimation(Motion.change) { model.log(slot, metrics: metrics, in: workout.session) }
    }

    private func set(_ field: String, to value: Double, on slot: Slot) {
        var metrics = values(slot)
        metrics[field] = .exact(value.rounded(), unit: field == "duration" ? "s" : nil)
        model.drafts[slot.draftId] = metrics
    }
}

/// A number the keypad is typing, for which set and field.
struct Typing: Identifiable {
    var slot: Slot
    var field: String
    var measure: Measure?
    var id: String { "\(slot.id):\(field)" }

    var title: String {
        switch field {
        case "load": "Weight"
        case "duration": "Seconds"
        default: Format.words(field).capitalized
        }
    }

    var start: String { SetCard.number(measure, field) == "BW" ? "0" : SetCard.number(measure, field) }

    var unit: String? {
        switch field {
        case "duration": "s"
        case "reps": nil
        default: measure?.unit.map(UnitLabel.text)
        }
    }
}
