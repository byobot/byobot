// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// A tab's page: its header, then cards down a scrolling column on the page color.
struct Screen<Header: View, Content: View>: View {
    @ViewBuilder var header: Header
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.m) {
                header.padding(.bottom, Space.xs)
                content
            }
            .padding(.horizontal, Space.page)
            .padding(.bottom, Space.xl)
        }
        .background(Style.background)
        .toolbar(.hidden, for: .navigationBar)
    }
}

/// A tab's header: a pink line above the title, an optional line under it, and Settings at the top right.
struct ScreenHeader<Trailing: View>: View {
    let eyebrow: String
    let title: String
    var subtitle: String?
    var turtle = false
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HeaderRows {
            if turtle { Turtle(cell: 2) }
            Text(eyebrow).label().foregroundStyle(Style.accent)
            Spacer(minLength: Space.s)
            trailing
        } title: {
            ScreenTitle(title)
            if let subtitle {
                Text(subtitle).font(.subheadline).foregroundStyle(Style.secondary)
            }
        }
    }
}

/// A header's two rows, with Settings at the end of the first.
struct HeaderRows<Top: View, Title: View>: View {
    @ViewBuilder var top: Top
    @ViewBuilder var title: Title

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(alignment: .center, spacing: Space.s) {
                top
                SettingsGear()
            }
            title
        }
        .padding(.top, Space.s)
    }
}

/// A page of cards that a tab opens, under a title that scrolls with them.
struct TitledPage<Content: View>: View {
    let title: String
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Space.m) {
                ScreenTitle(title)
                content
            }
            .padding(.horizontal, Space.page)
            .padding(.bottom, Space.xl)
        }
        .background(Style.background)
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct ScreenTitle: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        EdgeText(text, .style(.largeTitle))
            .padding(.top, Space.xs)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A title you can change, with a pencil beside it.
struct NamedTitle: View {
    let name: String
    let id: AccessibilityId
    let rename: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: Space.m) {
            ScreenTitle(name).identifier(id)
            Button(action: rename) {
                Image(systemName: "pencil")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Style.secondary)
                    .frame(width: 32, height: 32)
                    .background(Style.surface, in: Circle())
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.leading, -6)
            .accessibilityLabel("Rename")
            .identifier(.planRename)
        }
    }
}

extension ScreenHeader where Trailing == EmptyView {
    init(eyebrow: String, title: String, subtitle: String? = nil, turtle: Bool = false) {
        self.init(eyebrow: eyebrow, title: title, subtitle: subtitle, turtle: turtle) { EmptyView() }
    }
}

/// The round gear at the top right of each tab, which opens Settings.
private struct SettingsGear: View {
    var body: some View {
        NavigationLink {
            SettingsView()
        } label: {
            Image(systemName: "gearshape")
                .font(.system(size: 17, weight: .medium))
                .foregroundStyle(Style.secondary)
                .frame(width: 40, height: 40)
                .background(Style.surface, in: Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Settings")
        .identifier(.settingsOpen)
    }
}

/// A rounded card on the page.
struct Card<Content: View>: View {
    var padding: CGFloat = 18
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.card, style: .continuous))
    }
}

/// A card's small label and an optional action at its right, like Edit.
struct CardLabel: View {
    let text: String
    var action: (title: String, run: () -> Void)?

    var body: some View {
        HStack {
            Text(text).label().foregroundStyle(Style.tertiary)
            Spacer()
            if let action {
                Button(action.title, action: action.run)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Style.accent)
            }
        }
    }
}

/// A number that counts toward a target, like sets this week.
struct StatTile: View {
    let label: String
    let value: String
    var of: String?
    var note: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).label().foregroundStyle(Style.tertiary)
            HStack(alignment: .firstTextBaseline, spacing: 3) {
                Text(value).font(.stat).foregroundStyle(Style.text)
                if let of {
                    Text("/ \(of)").font(.footnote.weight(.medium).monospacedDigit()).foregroundStyle(Style.secondary)
                }
            }
            if let note {
                Text(note).font(.caption).foregroundStyle(Style.tertiary)
            }
        }
        .padding(Space.m)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.tile, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}

extension View {
    /// A thin line around it, as on what's still to come.
    func outlined(_ radius: CGFloat) -> some View {
        overlay(RoundedRectangle(cornerRadius: radius, style: .continuous).stroke(Style.raised))
    }
}

/// The one big pink action on a screen.
struct PrimaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .foregroundStyle(.white)
            .buttonLabel()
            .frame(maxWidth: .infinity, minHeight: 56)
            .background(Style.accentFill, in: RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
            .opacity(configuration.isPressed ? 0.88 : 1)
            .scaleEffect(configuration.isPressed ? 0.98 : 1)
            .animation(Motion.press, value: configuration.isPressed)
    }
}

/// A quieter action: pink text on a card's color, or plain text under a pink button.
struct SecondaryButtonStyle: ButtonStyle {
    var color = Style.accent

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .foregroundStyle(color)
            .buttonLabel()
            .frame(maxWidth: .infinity, minHeight: 50)
            .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.button, style: .continuous))
            .opacity(configuration.isPressed ? 0.7 : 1)
            .animation(Motion.press, value: configuration.isPressed)
    }
}

extension ButtonStyle where Self == PrimaryButtonStyle {
    static var primary: PrimaryButtonStyle { PrimaryButtonStyle() }
}

extension ButtonStyle where Self == SecondaryButtonStyle {
    static var secondary: SecondaryButtonStyle { SecondaryButtonStyle() }
    static var quiet: SecondaryButtonStyle { SecondaryButtonStyle(color: Style.text) }
}

/// A button in a sheet's bar, in the text color: pink is hard to read on the bar's glass.
struct SheetButton: ToolbarContent {
    let placement: ToolbarItemPlacement
    let title: String
    let id: AccessibilityId
    let action: () -> Void

    init(_ title: String, _ placement: ToolbarItemPlacement, id: AccessibilityId, action: @escaping () -> Void) {
        self.title = title
        self.placement = placement
        self.id = id
        self.action = action
    }

    var body: some ToolbarContent {
        ToolbarItem(placement: placement) {
            Button(title, action: action).tint(Style.text).identifier(id)
        }
    }
}

/// Anything else in a bar, in the text color for the same reason.
struct BarItem<Content: View>: ToolbarContent {
    let placement: ToolbarItemPlacement
    @ViewBuilder let content: Content

    var body: some ToolbarContent {
        ToolbarItem(placement: placement) { content.tint(Style.text) }
    }
}

/// A screen's main action, pinned at the bottom with the page fading in behind it.
struct BottomAction<Content: View>: View {
    var aboveTabBar = false
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(.horizontal, Space.page)
            .padding(.top, Space.xl)
            .padding(.bottom, aboveTabBar ? Space.tabBar : Space.s)
            .background(LinearGradient(stops: [.init(color: Style.background.opacity(0), location: 0),
                                               .init(color: Style.background, location: 0.34)],
                                       startPoint: .top, endPoint: .bottom))
    }
}

/// Two or three choices side by side, as wide as their names, like Strength and Cardio.
struct Switcher<Value: Hashable>: View {
    let options: [(value: Value, title: String)]
    @Binding var selection: Value

    var body: some View {
        HStack(spacing: 0) {
            ForEach(options.indices, id: \.self) { index in
                let option = options[index]
                let on = option.value == selection
                Button {
                    withAnimation(Motion.change) { selection = option.value }
                } label: {
                    Text(option.title)
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(on ? Style.text : Style.secondary)
                        .padding(.horizontal, 11)
                        .frame(minHeight: 34)
                        .background {
                            if on { RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Style.raised) }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(3)
        .background(Style.surface, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
        .fixedSize()
    }
}

/// A choice of a few as wide as the card it's on, such as what a part of the cardio is.
struct SegmentRow<Value: Hashable>: View {
    let options: [(value: Value, title: String)]
    let selection: Value
    var allowed: (Value) -> Bool = { _ in true }
    let pick: (Value) -> Void

    var body: some View {
        HStack(spacing: 0) {
            ForEach(options, id: \.value) { option in
                let on = option.value == selection
                Button {
                    if !on { withAnimation(Motion.change) { pick(option.value) } }
                } label: {
                    Text(option.title)
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(on ? Style.text : allowed(option.value) ? Style.secondary : Style.tertiary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .padding(.horizontal, Space.xs)
                        .frame(maxWidth: .infinity, minHeight: 38)
                        .background {
                            if on {
                                RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Style.surface)
                                    .shadow(color: .black.opacity(0.12), radius: 2, y: 1)
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(!allowed(option.value))
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(3)
        .background(Style.raised, in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
    }
}

/// The pill on a page that swaps what it's about.
struct SwapPill: View {
    let name: String
    let swap: () -> Void

    var body: some View {
        Button(action: swap) {
            Label("Swap", systemImage: "arrow.left.arrow.right")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Style.text)
                .padding(.horizontal, 12)
                .frame(height: 34)
                .background(Style.raised, in: Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Swap \(name)")
        .identifier(.workoutSwap)
    }
}

/// The small capitals over the cards that follow.
struct SectionLabel: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text).label().foregroundStyle(Style.tertiary)
            .padding(.top, Space.s)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A card of rows with hairlines between them, and one under them that opens the rest.
struct RowCard<Item, Row: View, Last: View>: View {
    let items: [Item]
    @ViewBuilder let row: (Item) -> Row
    @ViewBuilder var last: Last

    var body: some View {
        Card(padding: 6) {
            ForEach(items.indices, id: \.self) { index in
                if index > 0 { RowDivider().padding(.horizontal, Space.m) }
                row(items[index])
            }
            last
        }
    }
}

extension RowCard where Last == EmptyView {
    init(_ items: [Item], @ViewBuilder row: @escaping (Item) -> Row) {
        self.init(items: items, row: row) { EmptyView() }
    }
}

/// A row's chevron.
struct Chevron: View {
    var body: some View {
        Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Style.tertiary)
            .accessibilityHidden(true)
    }
}

/// One exercise in a list: its number, name, sets and load. In a superset the numbers sit on a pink wash.
struct PlanRow: View {
    let number: Int?
    let name: String
    var sets: String = ""
    var load: String = ""
    /// The load goes up from last time.
    var raised = false
    var grouped = false

    var body: some View {
        HStack(spacing: Space.m) {
            Text(number.map { String(format: "%02d", $0) } ?? "")
                .font(.caption.weight(grouped ? .semibold : .regular).monospacedDigit())
                .foregroundStyle(grouped ? Style.accent : Style.tertiary)
                .frame(width: 30)
            Text(name).font(.body.weight(.medium)).foregroundStyle(Style.text)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: Space.s) {
                Text(sets).foregroundStyle(Style.secondary)
                Text(raised ? "↑\(load)" : load).foregroundStyle(raised ? Style.accent : Style.text)
            }
            .font(.footnote.monospacedDigit())
            .lineLimit(1)
            .layoutPriority(1)
        }
        .padding(.vertical, Space.xs)
        .frame(minHeight: 40)
        .accessibilityElement(children: .combine)
    }
}

/// Rows done together: a capsule of pink behind their numbers says they're one superset.
struct SupersetGroup<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        VStack(spacing: 0) { content }
            .background(alignment: .leading) {
                Capsule().fill(Style.tint).frame(width: 30).padding(.vertical, 7)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Superset")
    }
}

/// A hairline between rows inside a card.
struct RowDivider: View {
    var body: some View {
        Rectangle().fill(Style.line).frame(height: 1)
    }
}
