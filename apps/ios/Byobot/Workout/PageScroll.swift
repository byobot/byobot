// Copyright The byobot Authors. Licensed under Apache-2.0.

import ByobotKit
import SwiftUI
import UIKit

/// The workout's pages one above another. A swipe moves one page, stepping on with every quick flick without waiting for
/// the last one to settle, and `selection` or a tap on the rail scrolls past any number of them in the same short time.
/// Pages are drawn only while none is moving: the one showing at once, and the others one by one after it, the closest
/// first.
struct PageScroll: UIViewControllerRepresentable {
    let ids: [String]
    /// The pages the rail has a mark for.
    let marked: [String]
    let selection: PagerSelection
    let page: (String) -> WorkoutPage

    func makeUIViewController(context: Context) -> PageScrollController { PageScrollController(selection) }

    func updateUIViewController(_ pages: PageScrollController, context: Context) {
        pages.show(self, context.transaction)
    }
}

final class PageScrollController: UIViewController {
    /// Between two pages, seen only as they move.
    private static let gap: CGFloat = 32
    private static let spring: TimeInterval = 0.2
    private static let dissolve: TimeInterval = 0.14

    private let selection: PagerSelection
    private let scroll = PagingScrollView()
    private var pages: PageScroll?
    /// What changed while a page was moving.
    private var waiting: PageScroll?
    private var hosts: [String: UIHostingController<WorkoutPage>] = [:]
    /// The pages still to be drawn as the workout now stands.
    private var stale: Set<String> = []
    private var drawing = false
    private var laidOut = CGSize.zero
    /// Counts the scrolls to a page, so one that another took over from doesn't end it.
    private var slides = 0
    private var sliding = false
    /// The page the scroll is on or already headed for, so a quick second flick steps past it.
    private var committed = 0
    private var dragStart: CGFloat = 0
    private var pendingSlide: (place: Int, velocity: CGFloat)?
    #if DEBUG
    /// Counts each time a page was drawn again while a finger moved it, for the UI tests.
    private var redrawn = 0
    #endif

    private var ids: [String] { pages?.ids ?? [] }
    private var moving: Bool { sliding || scroll.isDragging || scroll.isDecelerating }
    /// From one page's top to the next one's.
    private var stride: CGFloat { scroll.bounds.height }

    init(_ selection: PagerSelection) {
        self.selection = selection
        super.init(nibName: nil, bundle: nil)
        selection.pages = self
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:)") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.clipsToBounds = true
        scroll.isPagingEnabled = false
        scroll.decelerationRate = .fast
        scroll.alwaysBounceVertical = true
        scroll.showsVerticalScrollIndicator = false
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.scrollsToTop = false
        scroll.delegate = self
        scroll.accessibilityIdentifier = AccessibilityId.child(.workoutPages, "0")
        view.addSubview(scroll)
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapRail))
        tap.delegate = self
        view.addGestureRecognizer(tap)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if view.bounds.size != laidOut { layOut() }
    }

    func show(_ pages: PageScroll, _ transaction: Transaction) {
        guard !moving else { return waiting = pages }
        self.pages = pages
        for (id, host) in hosts where !pages.ids.contains(id) {
            host.willMove(toParent: nil)
            host.view.removeFromSuperview()
            host.removeFromParent()
            hosts[id] = nil
        }
        stale = Set(pages.ids)
        if laidOut != .zero { withTransaction(transaction) { layOut() } }
    }

    /// Scroll to the page `id`, from wherever the pages are. Not while a finger holds them.
    func move(to id: String) -> Bool {
        guard laidOut != .zero, let place = ids.firstIndex(of: id) else { return true }
        guard !scroll.isDragging else { return false }
        if !moving, abs(scroll.contentOffset.y - CGFloat(place) * stride) < 0.5 {
            committed = place
            syncFoot(landed: true)
            return true
        }
        slide(to: place, velocity: 0, dissolve: UIAccessibility.isReduceMotionEnabled)
        return true
    }

    private func slide(to place: Int, velocity: CGFloat, dissolve: Bool) {
        let current = scroll.layer.presentation()?.bounds.minY ?? scroll.contentOffset.y
        let start = current / stride
        (min(place, Int(start.rounded(.down)))...max(place, Int(start.rounded(.up)))).forEach(draw)
        scroll.layoutIfNeeded()
        slides += 1
        sliding = true
        committed = place
        if scroll.isDecelerating { scroll.setContentOffset(scroll.contentOffset, animated: false) }
        let slide = slides
        let end = CGPoint(x: 0, y: CGFloat(place) * stride)
        let target = FootTransition.progress(offset: end.y, stride: stride, count: ids.count)
        if target < 1 || !selection.foot.landed { selection.foot.landed = false }
        withAnimation(dissolve ? .easeInOut(duration: Self.dissolve) : .spring(duration: Self.spring, bounce: 0)) {
            selection.foot.progress = target
        }
        if dissolve {
            UIView.transition(with: scroll, duration: Self.dissolve,
                              options: [.transitionCrossDissolve, .allowUserInteraction],
                              animations: { self.scroll.contentOffset = end }, completion: { _ in self.arrive(slide) })
        } else {
            let remaining = end.y - current
            let initial = abs(remaining) > 1 ? min(max((velocity * 1000) / remaining, 0), 4) : 0
            UIView.animate(springDuration: Self.spring, bounce: 0, initialSpringVelocity: initial,
                           options: [.beginFromCurrentState, .allowUserInteraction],
                           animations: { self.scroll.contentOffset = end }, completion: { _ in self.arrive(slide) })
        }
    }

    private func arrive(_ slide: Int) {
        guard slide == slides else { return }
        sliding = false
        rest()
    }

    /// The page chosen fills the view, at once.
    private func layOut() {
        laidOut = view.bounds.size
        guard laidOut.height > 1 else { return laidOut = .zero }
        let showing = selection.id.flatMap(ids.firstIndex) ?? 0
        committed = showing
        UIView.performWithoutAnimation {
            scroll.frame = CGRect(x: 0, y: 0, width: laidOut.width, height: laidOut.height + Self.gap)
            scroll.contentSize = CGSize(width: laidOut.width, height: stride * CGFloat(ids.count))
            scroll.contentOffset = CGPoint(x: 0, y: stride * CGFloat(showing))
            for place in ids.indices {
                guard let host = hosts[ids[place]] else { continue }
                host.view.frame = frame(place)
                host.view.layoutIfNeeded()
            }
        }
        draw(showing)
        syncFoot(landed: !moving)
        settle()
    }

    private func rest() {
        guard !moving, stride > 0, !ids.isEmpty else { return }
        let place = min(max(Int((scroll.contentOffset.y / stride).rounded()), 0), ids.count - 1)
        committed = place
        syncFoot(landed: true)
        if selection.id != ids[place] {
            withAnimation(Motion.press) { selection.id = ids[place] }
        }
        if let waiting {
            self.waiting = nil
            show(waiting, Transaction())
        } else {
            settle()
        }
    }

    /// Keep the bottom bar in step with the scroll without adding an animation on top of a finger's drag.
    private func syncFoot(landed: Bool) {
        let next = FootTransition.progress(offset: scroll.contentOffset.y, stride: stride, count: ids.count)
        let onFinish = landed && next >= 0.999
        guard selection.foot.progress != next || selection.foot.landed != onFinish else { return }
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) {
            if selection.foot.progress != next { selection.foot.progress = next }
            if selection.foot.landed != onFinish { selection.foot.landed = onFinish }
        }
    }

    /// VoiceOver reads the page showing, and the others get ready to be.
    private func settle() {
        for host in hosts.values { host.view.accessibilityElementsHidden = !scroll.bounds.intersects(host.view.frame) }
        drawNext()
    }

    /// Draw the closest page that isn't as it should be, then the next one, a moment apart to leave room for a finger.
    private func drawNext() {
        let showing = selection.id.flatMap(ids.firstIndex) ?? 0
        let next = ids.indices.filter { stale.contains(ids[$0]) }.min { abs($0 - showing) < abs($1 - showing) }
        guard !drawing, let next else { return }
        drawing = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
            guard let self else { return }
            drawing = false
            if moving || scroll.isTracking { drawNext() } else { draw(next); settle() }
        }
    }

    /// Have the page at `place` on screen as the workout now stands.
    private func draw(_ place: Int) {
        guard let pages, ids.indices.contains(place), stale.remove(ids[place]) != nil else { return }
        if let host = hosts[ids[place]] { return host.rootView = pages.page(ids[place]) }
        var plain = Transaction()
        plain.disablesAnimations = true
        withTransaction(plain) {
            UIView.performWithoutAnimation {
                let host = UIHostingController(rootView: pages.page(ids[place]))
                host.safeAreaRegions = []
                host.view.backgroundColor = .clear
                host.view.frame = frame(place)
                host.view.accessibilityElementsHidden = true
                hosts[ids[place]] = host
                addChild(host)
                scroll.addSubview(host.view)
                host.didMove(toParent: self)
                host.view.layoutIfNeeded()
            }
        }
    }

    private func frame(_ place: Int) -> CGRect {
        CGRect(x: 0, y: stride * CGFloat(place), width: laidOut.width, height: laidOut.height)
    }

    #if DEBUG
    func drew() {
        guard scroll.isDragging || scroll.isDecelerating else { return }
        redrawn += 1
        scroll.accessibilityIdentifier = AccessibilityId.child(.workoutPages, "\(redrawn)")
    }
    #endif
}

extension PageScrollController: UIScrollViewDelegate {
    /// A finger takes over from a scroll to a page where it has come to.
    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        pendingSlide = nil
        if selection.foot.landed { selection.foot.landed = false }
        if sliding {
            slides += 1
            sliding = false
            let now = scroll.layer.presentation()?.bounds.origin ?? scroll.contentOffset
            scroll.layer.removeAllAnimations()
            scroll.contentOffset = now
            syncFoot(landed: false)
        } else if stride > 0, !ids.isEmpty {
            committed = min(max(Int((scroll.contentOffset.y / stride).rounded()), 0), ids.count - 1)
        }
        dragStart = scroll.contentOffset.y
    }

    /// A swipe can run ahead of the pages drawn at rest.
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard !sliding, moving, stride > 0 else { return }
        syncFoot(landed: false)
        let first = Int((scroll.contentOffset.y / stride).rounded(.down))
        draw(first)
        draw(first + 1)
    }

    func scrollViewWillEndDragging(_ scrollView: UIScrollView, withVelocity velocity: CGPoint,
                                   targetContentOffset: UnsafeMutablePointer<CGPoint>) {
        guard stride > 0, !ids.isEmpty else { return }
        let place = PageStep.target(from: committed, start: dragStart, offset: scroll.contentOffset.y,
                                    stride: stride, velocity: velocity.y, count: ids.count)
        committed = place
        if selection.id != ids[place] {
            withAnimation(Motion.press) { selection.id = ids[place] }
        }
        let maxY = CGFloat(ids.count - 1) * stride
        if (place == 0 && scroll.contentOffset.y < 0) || (place == ids.count - 1 && scroll.contentOffset.y > maxY) {
            return
        }
        targetContentOffset.pointee = scroll.contentOffset
        pendingSlide = (place, velocity.y)
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
        if let pending = pendingSlide {
            pendingSlide = nil
            slide(to: pending.place, velocity: pending.velocity, dissolve: false)
            return
        }
        if !decelerate { rest() }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) { rest() }
}

/// The rail's taps.
extension PageScrollController: UIGestureRecognizerDelegate {
    private func mark(at point: CGPoint) -> String? {
        guard let marked = pages?.marked, point.x >= view.bounds.width - Rail.width else { return nil }
        return Rail(count: marked.count, height: view.bounds.height).mark(at: point.y).map { marked[$0] }
    }

    @objc private func tapRail(_ tap: UITapGestureRecognizer) {
        if let id = mark(at: tap.location(in: view)) { selection.show(id) }
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        mark(at: touch.location(in: view)) != nil
    }

    /// A tap on the rail isn't one on the page under it. A drag there still moves the page.
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                           shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        !(other is UIPanGestureRecognizer)
    }
}

/// Takes a drag up or down unless what's under the finger can still scroll that way, which then keeps the whole drag.
private final class PagingScrollView: UIScrollView, UIGestureRecognizerDelegate {
    override func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        guard gestureRecognizer === panGestureRecognizer else { return super.gestureRecognizerShouldBegin(gestureRecognizer) }
        let drag = panGestureRecognizer.translation(in: self), now = panGestureRecognizer.location(in: self)
        guard abs(drag.y) > abs(drag.x) * 1.2 else { return false }
        var under = hitTest(CGPoint(x: now.x - drag.x, y: now.y - drag.y), with: nil)
        while let view = under, view !== self {
            if let list = view as? UIScrollView, list.canScroll(drag.y) { return false }
            under = view.superview
        }
        return super.gestureRecognizerShouldBegin(gestureRecognizer)
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                           shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        gestureRecognizer === panGestureRecognizer && other.view !== self
            && (other.view as? UIScrollView)?.panGestureRecognizer === other
            && other.view?.isDescendant(of: self) == true
    }
}

private extension UIScrollView {
    /// Something is left to see when a finger moves by `drag`, down being more.
    func canScroll(_ drag: CGFloat) -> Bool {
        guard isScrollEnabled else { return false }
        return drag > 0 ? contentOffset.y > 1 - adjustedContentInset.top
            : contentOffset.y + bounds.height < contentSize.height + adjustedContentInset.bottom - 1
    }
}
