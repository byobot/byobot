// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Monday to Sunday as circles across the full width, to turn on and off. One is always on.
struct DayCircles: View {
    @Binding var days: Set<Weekday>
    /// Half the space between two circles, which a press counts for too.
    private let margin = Space.xs / 2

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Weekday.allCases, id: \.self) { day in
                let on = days.contains(day)
                Button {
                    if !on { days.insert(day) } else if days.count > 1 { days.remove(day) }
                } label: {
                    Text(day.name.prefix(1))
                        .font(.body.weight(.semibold))
                        .foregroundStyle(on ? .white : Style.secondary)
                        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                        .frame(maxWidth: .infinity, minHeight: 52)
                        .background(on ? Style.accentFill : Style.raised, in: Circle().inset(by: margin))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(day.name)
                .accessibilityAddTraits(on ? .isSelected : [])
                .identifier(AccessibilityId.child(.daysDay, day.rawValue))
            }
        }
        .padding(-margin)
        .sensoryFeedback(.selection, trigger: days)
    }
}

/// A new workout of a plan: the days it's on and its name.
struct NewWorkoutSheet: View {
    @Environment(\.dismiss) private var dismiss
    let add: (PlanWorkout) -> Void
    @State private var name = ""
    @State private var days: Set<Weekday>
    @FocusState private var naming: Bool

    /// It starts on the first day none of the plan's workouts take.
    init(taken: Set<Weekday>, add: @escaping (PlanWorkout) -> Void) {
        self.add = add
        _days = State(initialValue: [Weekday.allCases.first { !taken.contains($0) } ?? .monday])
    }

    var body: some View {
        let typed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        VStack(alignment: .leading, spacing: Space.l) {
            Text("New workout").font(.title3.bold()).foregroundStyle(Style.text)
            DayCircles(days: $days)
            TextField("Name", text: $name)
                .font(.body.weight(.medium))
                .submitLabel(.done)
                .focused($naming)
                .padding(.horizontal, Space.l)
                .frame(height: 52)
                .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
                .identifier(.newWorkoutName)
            Button("Add workout") {
                dismiss()
                add(PlanWorkout(name: typed, days: days))
            }
            .buttonStyle(.primary)
            .disabled(typed.isEmpty)
            .opacity(typed.isEmpty ? 0.4 : 1)
            .identifier(.newWorkoutAdd)
        }
        .padding(.horizontal, Space.page)
        .fittedSheet()
        .presentationDragIndicator(.visible)
        .presentationBackground(Style.surface)
        .onAppear { naming = true }
        .byobotStyle()
    }
}

/// The days a workout of a plan is on.
struct DaysSheet: View {
    @Environment(\.dismiss) private var dismiss
    let name: String
    let save: (Set<Weekday>) -> Void
    @State private var days: Set<Weekday>

    init(name: String, days: [Weekday], save: @escaping (Set<Weekday>) -> Void) {
        self.name = name
        self.save = save
        _days = State(initialValue: Set(days))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text(name).font(.title3.bold()).foregroundStyle(Style.text)
            DayCircles(days: $days)
            Button("Done") {
                save(days)
                dismiss()
            }
            .buttonStyle(.primary)
            .identifier(.daysDone)
        }
        .padding(.horizontal, Space.page)
        .fittedSheet()
        .presentationDragIndicator(.visible)
        .presentationBackground(Style.surface)
        .byobotStyle()
    }
}

extension View {
    /// Asks for a name; one left blank changes nothing.
    func nameAlert(_ title: String, isPresented: Binding<Bool>, name: String = "", action: String,
                   run: @escaping (String) -> Void) -> some View {
        modifier(NameAlert(title: title, isPresented: isPresented, name: name, action: action, run: run))
    }
}

private struct NameAlert: ViewModifier {
    let title: String
    @Binding var isPresented: Bool
    let name: String
    let action: String
    let run: (String) -> Void
    @State private var typed = ""

    func body(content: Content) -> some View {
        content
            .onChange(of: isPresented) { if isPresented { typed = name } }
            .alert(title, isPresented: $isPresented) {
                TextField("Name", text: $typed).identifier(.nameField)
                Button(action) {
                    let name = typed.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !name.isEmpty { run(name) }
                }
                .identifier(.nameSave)
                Button("Cancel", role: .cancel) {}
            }
    }
}
