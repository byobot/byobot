// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI

/// The turtle's way through sign-up, as clips of the reel `trail`: a stop for each question, and the walks between.
enum Trail {
    typealias Clip = Range<Int>

    static let walkIn = 0..<20
    static let username = Stop(first: 20)
    static let name = Stop(first: 34)
    static let nameHop = 48..<61
    static let toName = 61..<85
    static let toEmail = 85..<109
    static let envelopeOut = 109..<116
    static let envelopeEmpty = 116..<117
    static let envelopeSealed = 117..<125
    static let envelopeIn = 125..<131
    static let toKey = 131..<155
    static let keyOut = 155..<162
    static let key = 162..<163
    static let toDoor = 163..<187
    static let door = 187..<188
    static let wind = 188..<206
    static let keyIn = 206..<213
    static let through = 213..<243
    static let hops = 243..<268
    static let arrived = 268..<269
    static let codeOut = 269..<276
    static let code = 276..<277
    static let waiting = 277..<278

    /// Where a name is typed: the turtle looks up at the question, follows the letters and nods.
    struct Stop {
        let first: Int

        var idle: Clip { first..<first + 1 }
        var up: Clip { first + 1..<first + 2 }
        var nod: Clip { first + 5..<first + 10 }
        var happy: Clip { first + 10..<first + 11 }
        var blink: Clip { first + 11..<first + 14 }

        func reading(_ letters: Int) -> Clip {
            let at = first + 1 + min(max(letters, 1), 3)
            return at..<at + 1
        }
    }
}

/// The turtle's card on the Invite someone page, as clips of the reel `invite`.
enum InviteCard {
    static let idle = 0..<8
    static let out = 8..<15
    static let ready = 15..<16
    static let fly = 16..<32
    static let shut = 32..<38
    static let hops = 38..<61
    static let happy = 61..<62
}

/// Clips played once, one after another. The last frame stays.
struct Take: Equatable {
    static let tick: TimeInterval = 0.04

    let frames: [Int]
    let began: Date

    init(_ clips: [Trail.Clip], began: Date = Date()) {
        frames = clips.flatMap { Array($0) }
        self.began = began
    }

    private init(frames: [Int], began: Date) {
        self.frames = frames
        self.began = began
    }

    /// This take to its end, then `clips`.
    func then(_ clips: [Trail.Clip], now: Date = Date()) -> Take {
        Take(frames: Array(frames.dropFirst(index(at: now))) + clips.flatMap { Array($0) }, began: now)
    }

    /// How long until it rests.
    func left(at now: Date = Date()) -> TimeInterval {
        max(0, began.addingTimeInterval(TimeInterval(frames.count) * Self.tick).timeIntervalSince(now))
    }

    var ticks: [Date] { frames.indices.map { began.addingTimeInterval(TimeInterval($0) * Self.tick) } }

    func frame(at now: Date) -> Int { frames[index(at: now)] }

    private func index(at now: Date) -> Int {
        min(frames.count - 1, max(0, Int((now.timeIntervalSince(began) + FrameClock.tolerance) / Self.tick)))
    }
}

/// A take of one of the turtle's reels, a pixel to a cell.
struct TakeView: View {
    let reel: String
    let take: Take
    let cell: CGFloat
    /// Cells of the reel left off the screen's left edge, or nil to center it.
    var skip: CGFloat?
    static let rows: CGFloat = 40
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var shown: Reel?

    var body: some View {
        Color.clear
            .frame(height: Self.rows * cell)
            .overlay(alignment: skip == nil ? .top : .topLeading) {
                if let shown {
                    TimelineView(.explicit(reduceMotion ? [take.began] : take.ticks)) { timeline in
                        picture(shown, at: reduceMotion ? .distantFuture : timeline.date)
                    }
                    .id(take.began)
                }
            }
            .clipped()
            .accessibilityHidden(true)
            .task(id: reel) { shown = await Reel.read(reel) }
    }

    private func picture(_ reel: Reel, at date: Date) -> some View {
        let frame = reel.frame(at: TimeInterval(take.frame(at: date)) * Take.tick)
        return Image(decorative: frame, scale: 1).interpolation(.none).resizable()
            .frame(width: CGFloat(frame.width) * cell, height: CGFloat(frame.height) * cell)
            .offset(x: -(skip ?? 0) * cell)
    }
}

/// A page under the turtle's band: a question or some rows, and its buttons at the bottom.
struct TrailPage<Content: View, Buttons: View>: View {
    let take: Take
    @ViewBuilder let content: Content
    @ViewBuilder let buttons: Buttons
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(spacing: 0) {
            TakeView(reel: "trail_\(scheme.reels)", take: take, cell: Screens.small ? 4 : 6, skip: Screens.small ? 0 : 8)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) { content }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Space.page)
                    .padding(.vertical, Screens.small ? 10 : Space.l)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
        .ignoresSafeArea(.container, edges: .top)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: Space.s) { buttons }
                .padding(.horizontal, Space.page)
                .padding(.vertical, Space.m)
        }
        .background(Style.background)
    }
}

enum Screens {
    /// The smallest iPhone, with less room above its keyboard.
    @MainActor static var small: Bool { UIScreen.main.bounds.height < 700 }
}

/// A page's question, in the turtle's voice.
struct Question: View {
    let text: String
    let id: AccessibilityId

    init(_ text: String, id: AccessibilityId = .joinQuestion) {
        self.text = text
        self.id = id
    }

    var body: some View {
        EdgeText(text, .style(Screens.small ? .title1 : .largeTitle))
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
            .identifier(id)
    }
}

/// An answer typed under a question, on a dashed line like the turtle's ground. It has the keyboard as it appears, and
/// the return key goes on.
struct AnswerField<Mark: View>: View {
    let prompt: String
    @Binding var text: String
    let kind: UITextContentType
    let id: AccessibilityId
    let next: () -> Void
    @ViewBuilder let mark: Mark
    @FocusState private var typing: Bool

    var body: some View {
        VStack(spacing: Space.s) {
            HStack(spacing: Space.s) {
                TextField(prompt, text: $text)
                    .font(.title2.weight(.semibold))
                    .foregroundStyle(Style.text)
                    .textContentType(kind)
                    .keyboardType(kind == .emailAddress ? .emailAddress : .default)
                    .textInputAutocapitalization(kind == .givenName ? .words : .never)
                    .autocorrectionDisabled()
                    .submitLabel(.continue)
                    .focused($typing)
                    .onSubmit {
                        next()
                        typing = true
                    }
                    .identifier(id)
                mark
            }
            .frame(minHeight: 36)
            Dashes().stroke(Style.tertiary, style: StrokeStyle(lineWidth: 3, dash: [8, 8])).frame(height: 3)
        }
        .padding(.top, Space.l)
        .onAppear { typing = true }
    }

    private struct Dashes: Shape {
        func path(in rect: CGRect) -> Path {
            Path { path in
                path.move(to: CGPoint(x: rect.minX, y: rect.midY))
                path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
            }
        }
    }
}

/// What went wrong, under what it's about.
struct Problem: View {
    let text: String?
    let id: AccessibilityId

    var body: some View {
        if let text {
            Text(text).font(.callout).foregroundStyle(Style.danger).padding(.top, Space.m).identifier(id)
        }
    }
}

extension AnswerField where Mark == EmptyView {
    init(prompt: String, text: Binding<String>, kind: UITextContentType, id: AccessibilityId, next: @escaping () -> Void) {
        self.init(prompt: prompt, text: text, kind: kind, id: id, next: next) { EmptyView() }
    }
}
