// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

extension View {
    /// A List row drawn as part of a card on the page: the card's corners round at its first and last row, and a
    /// hairline under the row starts at the name column.
    func cardRow(top: Bool, bottom: Bool, divider: Bool = false) -> some View {
        listRowInsets(EdgeInsets(top: 0, leading: Space.page + 14, bottom: 0, trailing: Space.page + 4))
            .listRowSeparator(.hidden)
            .listRowBackground(
                UnevenRoundedRectangle(topLeadingRadius: top ? Radius.card : 0,
                                       bottomLeadingRadius: bottom ? Radius.card : 0,
                                       bottomTrailingRadius: bottom ? Radius.card : 0,
                                       topTrailingRadius: top ? Radius.card : 0,
                                       style: .continuous)
                    .fill(Style.surface)
                    .overlay(alignment: .bottom) {
                        if divider {
                            Rectangle().fill(Style.line).frame(height: 1).padding(.leading, 56)
                        }
                    }
                    .padding(.horizontal, Space.page)
            )
    }

    /// The page behind an overview List.
    func overviewList() -> some View {
        listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(Style.background)
            .environment(\.defaultMinListRowHeight, 0)
    }
}

/// One exercise or drill: its number, or a green check once it's done, its name and what's planned, and a swap.
struct OverviewRow: View {
    let number: Int
    let name: String
    var meta = ""
    var load: String?
    /// The load goes up from last time.
    var raised = false
    /// It has a note.
    var noted = false
    var done = false
    /// In a superset, whose numbers sit on a pink wash.
    var grouped = false
    /// The identifier of its name and what's planned, which stay apart from its swap button's.
    var nameId: String?
    var swapId: String?
    var onSwap: (() -> Void)?

    var body: some View {
        HStack(spacing: Space.m) {
            Group {
                if done {
                    RowCheck()
                } else {
                    Text(String(format: "%02d", number))
                        .font(.caption.weight(grouped ? .bold : .semibold).monospacedDigit())
                        .foregroundStyle(grouped ? Style.accent : Style.tertiary)
                }
            }
            .frame(width: 30)
            VStack(alignment: .leading, spacing: 3) {
                Text(name)
                    .font(.body.weight(.medium))
                    .foregroundStyle(Style.text)
                    .strikethrough(done)
                    .lineLimit(2)
                if !meta.isEmpty {
                    HStack(spacing: 6) {
                        (Text(meta).foregroundStyle(Style.secondary) + weight).lineLimit(1).minimumScaleFactor(0.8)
                        if noted {
                            Image(systemName: "note.text").foregroundStyle(Style.accent).accessibilityLabel("Has a note")
                        }
                    }
                    .font(.footnote)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            .identifier(nameId ?? "")
            if let onSwap { SwapArrows(name: name, id: swapId ?? AccessibilityId.workoutSwap.rawValue, swap: onSwap) }
        }
        .padding(.vertical, 9)
        .frame(minHeight: 58)
        .opacity(done ? 0.5 : 1)
    }
}

extension OverviewRow {
    private var weight: Text {
        guard let load else { return Text("") }
        let shown = Text(raised ? "↑\(load)" : load).fontWeight(.semibold).foregroundStyle(raised ? Style.accent : Style.text)
        return Text(" · ").foregroundStyle(Style.secondary) + shown
    }
}

/// The arrows at the end of a row that swap what's on it.
struct SwapArrows: View {
    let name: String
    let id: String
    let swap: () -> Void

    var body: some View {
        Button(action: swap) {
            Image(systemName: "arrow.left.arrow.right")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Style.secondary)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Swap \(name)")
        .identifier(id)
    }
}

/// The pink row at the end of a card that adds to it, such as Add exercise.
struct AddRow: View {
    let title: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: Space.m) {
                Image(systemName: "plus").font(.system(size: 15, weight: .bold)).frame(width: 30)
                Text(title).font(.body.weight(.medium))
                Spacer(minLength: 0)
            }
            .foregroundStyle(Style.accent)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// A card's label on the page, such as EXERCISES, with a count at its right.
struct OverviewHeader: View {
    let title: String
    var trailing = ""

    var body: some View {
        HStack {
            Text(title).label()
            Spacer()
            Text(trailing).label()
        }
        .foregroundStyle(Style.tertiary)
        .padding(.top, Space.xl)
        .padding(.bottom, Space.s)
        .listRowInsets(EdgeInsets(top: 0, leading: Space.page, bottom: 0, trailing: Space.page))
        .listRowSeparator(.hidden)
        .listRowBackground(Color.clear)
    }
}
