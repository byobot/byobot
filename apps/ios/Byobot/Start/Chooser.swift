// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// Everything you can start, once you ask for something else than what's up next.
struct ChoosePage: View {
    @AppStorage(StrengthOrCardio.key) private var cardio = false

    var body: some View {
        Chooser { EmptyView() }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                BarItem(placement: .principal) { StrengthOrCardio(cardio: $cardio).frame(width: 260) }
            }
            .toolbar(.hidden, for: .tabBar)
    }
}

/// Which kind of workout the list holds.
struct StrengthOrCardio: View {
    /// Where the choice is kept.
    static let key = "startCardio"

    @Binding var cardio: Bool

    var body: some View {
        Switcher(options: [(false, "Strength"), (true, "Cardio")], selection: $cardio).identifier(.startMode)
    }
}

/// Your plan's coming workouts, then the ones you've done, in large type under `header`, with a search over them and
/// Build your own at the bottom.
struct Chooser<Header: View>: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.navigate) private var navigate
    @Environment(\.dynamicTypeSize) private var typeSize
    var aboveTabBar = false
    @ViewBuilder let header: Header
    @AppStorage(StrengthOrCardio.key) private var cardio = false
    @State private var known: Workouts?
    @State private var text = ""
    @State private var searching = false
    @State private var building = false
    @FocusState private var typing: Bool

    var body: some View {
        let items = known?.find(text, cardio: cardio, in: model.book) ?? []
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                if !searching { header }
                ForEach(items) { item in
                    Button {
                        navigate.to(.pages(items, item.id))
                    } label: {
                        KnownWorkoutRow(workout: item, search: text)
                    }
                    .buttonStyle(.plain)
                    .identifier(AccessibilityId.child(.startWorkout, item.name))
                }
                if known != nil && items.isEmpty {
                    Text("Nothing found.").foregroundStyle(Style.secondary).identifier(.startNone)
                }
                if !searching && !model.demo && model.book.sessions.isEmpty {
                    Button("Look around with sample data") { model.startDemo() }
                        .buttonStyle(.secondary)
                        .identifier(.todaySample)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.s)
        }
        .background(Style.background)
        .safeAreaInset(edge: .bottom) {
            BottomAction(aboveTabBar: aboveTabBar && !searching) { dock }
        }
        .onAppear { model.dropDrafts() }
        .task(id: model.book.generation) { known = await model.workouts() ?? known }
        .onChange(of: typing) { if typing { withAnimation(Motion.change) { searching = true } } }
        .sheet(isPresented: $building) { BuildSheet(cardio: cardio) }
    }

    /// The search field, and Build your own or, while you search, a way out of it.
    private var dock: some View {
        let side = typeSize.isAccessibilitySize && !searching ? AnyLayout(VStackLayout(spacing: 10)) : AnyLayout(HStackLayout(spacing: 10))
        return side {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").font(.body.weight(.semibold))
                TextField("Search", text: $text)
                    .focused($typing)
                    .submitLabel(.search)
                    .autocorrectionDisabled()
                    .foregroundStyle(Style.text)
                    .identifier(.startSearch)
            }
            .foregroundStyle(Style.secondary)
            .padding(.horizontal, Space.l)
            .frame(maxWidth: .infinity, minHeight: 56)
            .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
            .contentShape(Rectangle())
            .onTapGesture { typing = true }
            if searching {
                Button {
                    text = ""
                    typing = false
                    withAnimation(Motion.change) { searching = false }
                } label: {
                    Image(systemName: "xmark").font(.body.weight(.semibold)).foregroundStyle(Style.text)
                        .frame(width: 56, height: 56)
                        .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Stop searching")
                .identifier(.startSearchEnd)
            } else {
                Button { building = true } label: {
                    Label("Build your own", systemImage: "plus").padding(.horizontal, Space.l)
                }
                .buttonStyle(.primary)
                .fixedSize(horizontal: !typeSize.isAccessibilitySize, vertical: false)
                .identifier(.startBuild)
            }
        }
    }
}

/// A workout in the list: when, its name in large type, and what's in it, with what you searched for in pink.
private struct KnownWorkoutRow: View {
    let workout: KnownWorkout
    let search: String
    @ScaledMetric(relativeTo: .title2) private var size: CGFloat = 25

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let label = workout.label() {
                Text(label).label().foregroundStyle(workout.isPlanned ? Style.accent : Style.tertiary)
            }
            Text(marked(workout.name)).font(.system(size: size, weight: .bold)).foregroundStyle(Style.text)
            if !workout.detail.isEmpty {
                Text(marked(workout.detail)).font(.subheadline.monospacedDigit()).foregroundStyle(Style.secondary).lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func marked(_ text: String) -> AttributedString {
        var out = AttributedString(text)
        for word in search.split(whereSeparator: \.isWhitespace) {
            if let range = out.range(of: word, options: [.caseInsensitive, .diacriticInsensitive]) {
                out[range].foregroundColor = Style.accent
            }
        }
        return out
    }
}

/// The Add sheet, to pick everything in a workout of your own at once.
private struct BuildSheet: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.navigate) private var navigate
    let cardio: Bool

    var body: some View {
        let parts = Adding.exercise.parts(model.book, model.book.workout(PlannedSession.empty))
        AddSheet(title: "Build your own", parts: cardio ? parts.suffix(1) + parts.dropLast() : parts, several: true) { picked in
            Task {
                if let session = await model.workout(of: picked.map(\.id)) { navigate.to(.built(session)) }
            }
        }
    }
}
