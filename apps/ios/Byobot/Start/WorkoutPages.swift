// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The workouts of the list a page at a time, to look at, change or start: swipe up for the next one, which its name at
/// the bottom also opens. A long one scrolls to its end first.
struct WorkoutPages: View {
    private struct Page: Identifiable {
        var id: String
        var known: KnownWorkout?
        var name: String
        var label: String
        var isPlanned: Bool
    }

    @EnvironmentObject var model: AppModel
    @Environment(\.navigate) private var navigate
    private let pages: [Page]
    @State private var showing: String?
    /// Each page's workout, once it's read, and saved if you changed it.
    @State private var sessions: [String: PlannedSession]

    init(known: [KnownWorkout], opening id: String) {
        pages = known.map {
            Page(id: $0.id, known: $0, name: $0.name, label: $0.label() ?? "New", isPlanned: $0.isPlanned)
        }
        _showing = State(initialValue: id)
        _sessions = State(initialValue: [:])
    }

    init(built session: PlannedSession) {
        pages = [Page(id: "built", name: session.name, label: "New", isPlanned: false)]
        _showing = State(initialValue: "built")
        _sessions = State(initialValue: ["built": session])
    }

    var body: some View {
        let index = pages.firstIndex { $0.id == showing } ?? 0
        let next = index + 1 < pages.count ? pages[index + 1] : nil
        VStack(spacing: 0) {
            GeometryReader { box in
                if box.size.height > 1 { scroll(box.size.height) }
            }
            .clipped()
            foot(next)
            start(pages[index])
        }
        .background(Style.background)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .accessibilityAction(named: "Next workout") { show(next) }
        .accessibilityAction(named: "Previous workout") { show(index > 0 ? pages[index - 1] : nil) }
    }

    /// The pages, each `height` tall, opened on the one showing.
    private func scroll(_ height: CGFloat) -> some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical) {
                LazyVStack(spacing: 0) {
                    ForEach(pages) { page in
                        content(page).frame(height: height)
                    }
                }
                .scrollTargetLayout()
            }
            .scrollTargetBehavior(.paging)
            .scrollPosition(id: $showing)
            .scrollIndicators(.hidden)
            .scrollBounceBehavior(.basedOnSize)
            .onAppear { proxy.scrollTo(showing, anchor: .top) }
        }
    }

    private func content(_ page: Page) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.l) {
                VStack(alignment: .leading, spacing: Space.xs) {
                    Text(page.label).label().foregroundStyle(page.isPlanned ? Style.accent : Style.tertiary)
                    Text(page.name).font(.screenTitle).foregroundStyle(Style.text)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                        .identifier(.startName)
                }
                if let session = session(page) {
                    WorkoutCard(workout: model.book.workout(session)) { change(page) }
                }
            }
            .padding(.horizontal, Space.page)
            .padding(.vertical, Space.s)
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize)
        .task {
            if sessions[page.id] == nil, let known = page.known { sessions[page.id] = await model.session(for: known) }
        }
    }

    @ViewBuilder
    private func foot(_ next: Page?) -> some View {
        if let next {
            Button { show(next) } label: {
                Label(next.name, systemImage: "arrow.up")
                    .font(.callout.weight(.semibold))
                    .foregroundStyle(Style.secondary)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.horizontal, Space.page)
            .identifier(.startNext)
        }
    }

    private func start(_ page: Page) -> some View {
        let busy = model.book.activeSession != nil
        return Button(busy ? "Finish your other workout first" : "Start \(page.name)") {
            guard let session = session(page) else { return }
            let started = model.start(session)
            Task {
                await started.value
                if let id = model.book.activeSession?.plannedSessionId { navigate.into(id) }
            }
        }
        .buttonStyle(.primary)
        .disabled(busy || session(page) == nil)
        .padding(.horizontal, Space.page)
        .padding(.vertical, Space.s)
        .identifier(.startStart)
    }

    /// The page's workout as it now stands.
    private func session(_ page: Page) -> PlannedSession? {
        sessions[page.id].map { model.book.plannedSession($0.id) ?? $0 }
    }

    private func show(_ page: Page?) {
        guard let page else { return }
        withAnimation(Motion.change) { showing = page.id }
    }

    /// Open the page's workout to change it, saved first when it isn't one of your plan's.
    private func change(_ page: Page) {
        guard let session = session(page) else { return }
        Task {
            var saved = session
            if session.id.isEmpty {
                guard let draft = await model.saveDraft(session) else { return }
                saved = draft
                sessions[page.id] = draft
            }
            navigate.to(.workout(saved.id))
        }
    }
}
