// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import Observation
import SwiftUI

/// The workouts Today offers when nothing is planned, and the one in front.
@MainActor @Observable
final class Deck {
    private(set) var cards: [StartCard] = []
    var showing: String?
    /// The ones you changed, by their card, as saved.
    @ObservationIgnored private var changed: [String: PlannedSession] = [:]

    var front: StartCard? { cards.first { $0.id == showing } ?? cards.first }

    func load(_ model: AppModel) async {
        guard let new = await model.cards() else { return }
        let kept = new.map { card in
            changed[card.id].flatMap { model.book.drafts.contains($0.id) ? StartCard(workout: card.workout, session: $0) : nil } ?? card
        }
        if kept.map(\.id) != cards.map(\.id) { showing = nil }
        if kept != cards { cards = kept }
    }

    /// Take back what you changed on another page and didn't start.
    func dropOthers(_ model: AppModel) {
        if !changed.values.contains(where: { model.book.drafts.contains($0.id) }) { model.dropDrafts() }
    }

    /// The card's workout, saved so it can change.
    func change(_ card: StartCard, _ model: AppModel) async -> PlannedSession? {
        guard let saved = await model.saveDraft(card.session) else { return nil }
        changed[card.id] = saved
        if let index = cards.firstIndex(where: { $0.id == card.id }) { cards[index].session = saved }
        return saved
    }
}

/// The cards side by side, with the next one's edge showing. A swipe moves by one.
struct DeckCards: View {
    @Environment(AppModel.self) var model
    @Environment(\.navigate) private var navigate
    @Bindable var deck: Deck

    var body: some View {
        let one = deck.cards.count == 1
        VStack(spacing: Space.m) {
            ScrollView(.horizontal) {
                HStack(alignment: .top, spacing: OneCard.gap) {
                    ForEach(deck.cards) { card in
                        DeckCard(card: card, when: card.workout.label()) {
                            Task {
                                if let saved = await deck.change(card, model) { navigate.to(.workout(saved.id)) }
                            }
                        }
                        .equatable()
                        .frame(maxHeight: .infinity)
                        .containerRelativeFrame(.horizontal) { width, _ in one ? width - 2 * Space.page : OneCard.width(in: width) }
                        .accessibilityElement(children: .contain)
                        .identifier(AccessibilityId.child(.todayCard, card.workout.name))
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                .scrollTargetLayout()
                .padding(.horizontal, Space.page)
            }
            .scrollTargetBehavior(OneCard())
            .scrollPosition(id: $deck.showing, anchor: .center)
            .scrollIndicators(.hidden)
            .scrollDisabled(one)
            .padding(.horizontal, -Space.page)
            .id(deck.cards.map(\.id))
            if !one { DeckDots(deck: deck) }
        }
    }
}

/// Drawn again only when its workout changes, not as the cards move.
private struct DeckCard: View, Equatable {
    @Environment(AppModel.self) var model
    let card: StartCard
    let when: String?
    let change: () -> Void

    var body: some View {
        let session = model.book.current(card.session)
        WorkoutCard(workout: model.book.workout(session), title: (when, session.name), change: change)
    }

    nonisolated static func == (a: Self, b: Self) -> Bool { a.card == b.card && a.when == b.when }
}

private struct DeckDots: View {
    let deck: Deck

    var body: some View {
        HStack(spacing: 7) {
            ForEach(deck.cards) { card in
                let on = card.id == deck.front?.id
                Capsule().fill(on ? Style.text : Style.past).frame(width: on ? 18 : 7, height: 7)
            }
        }
        .animation(Motion.change, value: deck.showing)
        .accessibilityHidden(true)
    }
}

/// Starts the card in front.
struct DeckStart: View {
    let deck: Deck

    var body: some View {
        if let front = deck.front {
            BottomAction(aboveTabBar: true) {
                StartButton(session: front.session).identifier(.todayStart)
            }
        }
    }
}

/// Where a swipe along the cards comes to rest.
private struct OneCard: ScrollTargetBehavior {
    static let gap = Space.m

    /// Narrower than the page, for the next card's edge.
    static func width(in page: CGFloat) -> CGFloat { page - 2 * Space.page - Space.xl }

    func updateTarget(_ target: inout ScrollTarget, context: TargetContext) {
        target.rect.origin.x = CardStep.rest(from: context.originalTarget.rect.minX, toward: target.rect.minX,
                                             step: Self.width(in: context.containerSize.width) + Self.gap,
                                             end: context.contentSize.width - context.containerSize.width)
    }
}
