// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// All your plans.
struct PlansView: View {
    let open: (String) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.m) {
                PlansList(open: open)
            }
            .padding(.horizontal, Space.page)
            .padding(.bottom, Space.xl)
        }
        .background(Style.background)
        .navigationTitle("Plans")
        .navigationBarTitleDisplayMode(.large)
        .undoToast()
    }
}

/// The plan you follow, then the rest, and one to add.
struct PlansList: View {
    @EnvironmentObject var model: AppModel
    let open: (String) -> Void
    @State private var naming = false

    var body: some View {
        let following = model.book.following(on: LocalDate.today())
        let others = model.book.plans.filter { $0.id != following?.plan.id }
        if let following {
            SectionLabel("Following")
            Card(padding: 0) { row(following.plan, following.period()) }
            SectionLabel("Your plans")
        }
        Card(padding: 0) {
            ForEach(others) { plan in
                row(plan, model.book.lastFollowed(plan.id)?.period())
                RowDivider().padding(.horizontal, 18)
            }
            AddRow(title: "Plan") { naming = true }
                .padding(.horizontal, Space.m)
                .accessibilityLabel("Add plan")
                .identifier(.plansAdd)
        }
        .nameAlert("New plan", isPresented: $naming, action: "Create") { name in
            Task {
                if let id = await model.addPlan(name) { open(id) }
            }
        }
    }

    private func row(_ plan: Plan, _ period: String?) -> some View {
        let days = Set(plan.workouts.flatMap(\.days)).count
        let detail = [days == 1 ? "1 day" : "\(days) days", period].compactMap { $0 }.joined(separator: " · ")
        return Button { open(plan.id) } label: {
            HStack(spacing: Space.m) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(plan.payload.name).font(.body.weight(.semibold)).foregroundStyle(Style.text)
                        .multilineTextAlignment(.leading)
                    Text(detail).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
                }
                Spacer(minLength: 0)
                Chevron()
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 14)
            .contentShape(Rectangle())
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.plain)
        .identifier(AccessibilityId.child(.plansPlan, plan.payload.name))
    }
}

/// One plan: its week, what you can do with it, and following it.
struct PlanView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let id: String
    let open: (PlanPlace) -> Void
    @State private var renaming = false
    @State private var following = false

    var body: some View {
        if let plan = model.book.plan(id) {
            let last = model.book.lastFollowed(id)
            ScrollView {
                VStack(alignment: .leading, spacing: Space.m) {
                    VStack(alignment: .leading, spacing: 0) {
                        if let last { Text(last.period()).label().foregroundStyle(Style.accent) }
                        ScreenTitle(plan.payload.name).identifier(.planName)
                        PlanSize(plan: plan)
                    }
                    PlanWeek(plan: plan, open: open)
                }
                .padding(.horizontal, Space.page)
                .padding(.bottom, Space.xl)
            }
            .background(Style.background)
            .undoToast()
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { menu(plan) }
            .safeAreaInset(edge: .bottom) {
                if !followed(last) {
                    BottomAction(aboveTabBar: true) {
                        Button("Follow") { following = true }.buttonStyle(.primary).identifier(.planFollow)
                    }
                }
            }
            .nameAlert("Rename plan", isPresented: $renaming, name: plan.payload.name, action: "Save") { name in
                model.change(plan) { $0.name = name }
            }
            .sheet(isPresented: $following) {
                FollowSheet(plan: plan)
            }
        } else {
            ContentUnavailableView("Not one of your plans any more", systemImage: "list.bullet.rectangle")
                .background(Style.background)
        }
    }

    /// You follow it now, and nothing comes after.
    private func followed(_ last: Following?) -> Bool {
        guard let last else { return false }
        return last.from <= LocalDate.today() && last.until == nil
    }

    private func menu(_ plan: Plan) -> some View {
        Menu {
            Button("Rename", systemImage: "pencil") { renaming = true }.identifier(.planRename)
            Button("Duplicate", systemImage: "plus.square.on.square") {
                Task { await model.duplicate(plan, name: "\(plan.payload.name) copy") }
                dismiss()
            }
            .identifier(.planDuplicate)
            Toggle("Raise weights", systemImage: "arrow.up", isOn: Binding {
                plan.raisesWeights
            } set: { raise in
                model.change(plan) { $0.weights = raise ? nil : .repeat }
            })
            .identifier(.planRaise)
            Button("Delete plan", systemImage: "trash", role: .destructive) {
                model.remove(plan)
                dismiss()
            }
            .identifier(.planDelete)
        } label: {
            Label("More", systemImage: "ellipsis")
        }
        .tint(Style.text)
        .identifier(.planMore)
    }
}

/// When to start following a plan: today, next Monday, or for next week alone.
private struct FollowSheet: View {
    private enum Start: Hashable { case today, monday, week }

    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let plan: Plan
    @State private var start = Start.today

    var body: some View {
        let next = LocalDate.week(containing: LocalDate.date(LocalDate.adding(days: 7)) ?? Date())
        VStack(alignment: .leading, spacing: Space.m) {
            Text("Follow \(plan.payload.name)").font(.title3.bold()).foregroundStyle(Style.text)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.bottom, Space.xs)
            choice(.today, "From today", "", .followToday)
            choice(.monday, "From Monday", PastDay.short(next[0]), .followMonday)
            if model.book.following(on: LocalDate.today()) != nil {
                choice(.week, "Just next week", LocalDate.range(next[0], next[6]), .followWeek)
            }
            Button("Follow") {
                model.follow(plan, from: start == .today ? LocalDate.today() : next[0], until: start == .week ? next[6] : nil)
                dismiss()
            }
            .buttonStyle(.primary)
            .padding(.top, Space.s)
            .identifier(.followConfirm)
        }
        .padding(.horizontal, Space.page)
        .padding(.vertical, Space.xl)
        .fittedSheet()
        .presentationDragIndicator(.visible)
        .presentationBackground(Style.surface)
        .byobotStyle()
    }

    private func choice(_ value: Start, _ title: String, _ dates: String, _ id: AccessibilityId) -> some View {
        let on = start == value
        return Button { start = value } label: {
            HStack(spacing: Space.s) {
                Text(title).font(.body.weight(.medium)).foregroundStyle(Style.text)
                Text(dates).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary)
                Spacer(minLength: 0)
                Image(systemName: on ? "checkmark.circle.fill" : "circle")
                    .font(.title2)
                    .foregroundStyle(on ? Style.accentFill : Style.tertiary)
            }
            .padding(.horizontal, Space.l)
            .frame(minHeight: 56)
            .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
        .identifier(id)
    }
}
