// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// The sample plan, history and a conflict, driven from feature_map.json. No one's real training data.
final class SampleFlowTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testSampleDataOpensOnToday() {
        driver.launch("fresh")
        driver.tap("welcome.sample", timeout: 30)
        let name = driver.find("today.session_name")
        XCTAssertTrue(name.waitForExistence(timeout: 30))
        XCTAssertEqual(name.label, "Lower body")
        let start = driver.find("today.start")
        XCTAssertTrue(start.exists)
        driver.shot("01 today")
        let tab = driver.app.tabBars.buttons["Today"].frame
        XCTAssertEqual(tab.minY - start.frame.maxY, driver.app.frame.maxY - tab.maxY, accuracy: 2,
                       "as far above the tab bar as the bar is above the bottom: \(start.frame), \(tab), \(driver.app.frame)")
    }

    func testLoggingASetAndFinishingTheSession() throws {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        XCTAssertTrue(driver.find("workout.warmup").waitForExistence(timeout: 15))
        driver.shot("02 overview")
        XCTAssertTrue(driver.app.staticTexts["00"].exists, "the first warmup drill's number")
        XCTAssertTrue(driver.app.staticTexts["01"].exists, "the first exercise's number")
        for id in ["workout.swap.demo_lower_goblet", "workout.swap.barbell_back_squat"] {
            let swap = driver.find(id)
            XCTAssertTrue(swap.waitForExistence(timeout: 5), id)
            XCTAssertGreaterThanOrEqual(swap.frame.width, 44, id)
            XCTAssertGreaterThanOrEqual(swap.frame.height, 44, id)
            let arrows = try Pixels(swap.frame.insetBy(dx: 2, dy: 2)).inkSize
            XCTAssertGreaterThan(arrows.width, 9, "\(id): \(arrows)")
            XCTAssertLessThan(arrows.width, 16, "\(id): \(arrows)")
            XCTAssertGreaterThan(arrows.height, 11, "\(id): \(arrows)")
            XCTAssertLessThan(arrows.height, 18.5, "\(id): \(arrows)")
        }
        driver.tap("workout.continue")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Warmup"), "the warmup comes first")
        driver.shot("03 warmup")
        driver.tapShowing("workout.timer")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"),
                        "the next exercise once the warmup is done")
        driver.shot("04 exercise")
        driver.tapShowing("workout.log_set")
        driver.shot("05 effort")
        driver.tapShowing("workout.effort.solid")
        XCTAssertTrue(driver.find("workout.rest").waitForExistence(timeout: 10))
        driver.shot("06 rest")
        driver.tap("workout.rest_skip")
        driver.gone("workout.rest")
        let dot = driver.find("workout.rail.finish")
        driver.shot("06 the last page's dot, at \(Int(dot.frame.midX)) by \(Int(dot.frame.midY)) of \(driver.app.frame.size)")
        dot.tap()
        XCTAssertNotNil(driver.showing("workout.finish"), "the dot at the right edge opens the last page")
        let totals = driver.find("recap.totals").label
        XCTAssertTrue(totals.contains("400 kg · 1 of 9 sets"), totals)
        XCTAssertTrue(driver.find("recap.headline").label.hasSuffix(" so far."), driver.find("recap.headline").label)
        XCTAssertTrue(driver.find("recap.item.barbell_back_squat").label.contains("2 sets left"))
        XCTAssertEqual(driver.find("recap.next").label, "Barbell Back Squat")
        driver.shot("07 finish page, sets left")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        driver.gone("workout.finish")
        driver.openTab("progress")
        let today = driver.scroll(to: "progress.session.lower_body").label
        XCTAssertTrue(today.contains("Today") && today.contains("1 set"), "the squat set, and not the warmup: \(today)")
        driver.shot("09 progress, warmup left out")
    }

    func testSwipeMovesBetweenExercisePages() {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Warmup"), "the warmup comes first")
        driver.app.swipeUp()
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"),
                        "a swipe up lands on the next exercise")
        driver.shot("20 swipe to the squat")
        driver.app.swipeDown()
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Warmup"),
                        "a swipe down lands on the page before")
        driver.shot("21 swipe back to the warmup")
        driver.tapShowing("workout.next")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"),
                        "the next page's name still moves the pager")
    }

    func testATapOnTheRailScrollsToItsExercise() throws {
        continueAfterFailure = true
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        let title = "workout.page_title", squat = "Barbell Back Squat", deadlift = "Barbell Romanian Deadlift"
        XCTAssertNotNil(driver.showing(title, label: "Warmup"))
        driver.shot("56 the rail")
        let marks = try ["warmup", "main", "more"].map { id in
            let mark = driver.find("workout.rail.demo_lower_\(id)")
            XCTAssertTrue(mark.exists, id)
            XCTAssertGreaterThanOrEqual(mark.frame.width, 32, id)
            XCTAssertGreaterThanOrEqual(mark.frame.height, id == "warmup" ? 20 : 34, id)
            XCTAssertEqual(mark.frame.maxX, driver.app.frame.maxX, accuracy: 1, id)
            return try XCTUnwrap(mark.exists ? mark.frame : nil, id)
        }
        let finish = driver.find("workout.rail.finish")
        XCTAssertTrue(finish.exists, "finish")
        XCTAssertEqual(marks[0].height, finish.frame.height, accuracy: 1, "warmup is a dot like the finish page")
        XCTAssertLessThan(marks[0].height, marks[1].height, "dots take less room than exercise pills")
        let tap = { [driver] (x: CGFloat, y: CGFloat) in
            driver!.app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y)).tap()
        }
        tap(marks[2].minX + 3, marks[2].midY + 10)
        let top = driver.restingTop(title, label: deadlift)
        XCTAssertFalse(top.isNaN, "two pages on, from the edge of its strip")
        driver.shot("57 jumped to the superset")
        tap(marks[0].midX, marks[0].midY)
        tap(marks[2].midX, marks[2].midY)
        XCTAssertEqual(driver.restingTop(title, label: deadlift), top, accuracy: 1, "a tap while it still scrolls")
        tap(marks[1].midX, marks[1].midY)
        XCTAssertEqual(driver.restingTop(title, label: squat), top, accuracy: 1)
        let edge = driver.app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: marks[1].midX, dy: marks[1].midY))
        edge.press(forDuration: 0.05, thenDragTo: edge.withOffset(CGVector(dx: 0, dy: 440)))
        XCTAssertNotNil(driver.showing(title, label: "Warmup"), "a swipe that starts on the rail")
    }

    func testReduceMotionStillGoesFromPageToPage() throws {
        try driver.set(.reduceMotion)
        defer { try? driver.set(.allowMotion) }
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Warmup"))
        driver.tapShowing("workout.next")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"))
        driver.app.swipeUp()
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Romanian Deadlift"))
    }

    func testTheSetCardKeepsClearOfTheSetList() throws {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        XCTAssertTrue(driver.find("workout.warmup").waitForExistence(timeout: 15))
        driver.tap("workout.continue")
        driver.tapShowing("workout.timer")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"),
                        "the squat page once the warmup is done")
        driver.shot("04 card above the set list")
        try assertCardClear(below: setRow(2))
        logSet()
        skipRest()
        driver.shot("04 card between logged and remaining sets")
        try assertCardClear(above: setRow(1, logged: true), below: setRow(3))
        XCTAssertTrue(try hasHairline(under: setRow(1, logged: true)), "between sets")
        logSet()
        driver.shot("04 rest between logged and remaining sets")
        XCTAssertFalse(try hasHairline(under: setRow(1, logged: true)), "above the rest")
        skipRest()
        driver.shot("04 card above + Set")
        XCTAssertTrue(try hasHairline(under: setRow(1, logged: true)), "once the rest is over")
        let add = try XCTUnwrap(driver.showing("workout.add_set")).frame
        try assertCardClear(above: setRow(2, logged: true), below: add)
    }

    private func logSet() {
        driver.tapShowing("workout.log_set")
        driver.tapShowing("workout.effort.solid")
        XCTAssertTrue(driver.find("workout.rest").waitForExistence(timeout: 10))
    }

    private func skipRest() {
        driver.tap("workout.rest_skip")
        driver.gone("workout.rest")
    }

    /// The squat's row for `set`. Only its text can be found, which sits in the middle of the row.
    private func setRow(_ set: Int, logged: Bool = false) throws -> CGRect {
        let text = try XCTUnwrap(driver.showing("workout.set_row.demo_lower_squat_\(set)"), "set \(set)").frame
        let height: CGFloat = logged ? 36 : 42
        return CGRect(x: text.minX, y: text.midY - height / 2, width: text.width, height: height)
    }

    /// The set card keeps `Space.m` from the row above it and the one below.
    private func assertCardClear(above: CGRect? = nil, below: CGRect) throws {
        let card = try XCTUnwrap(driver.showing("workout.set_card")).frame
        if let above {
            XCTAssertGreaterThanOrEqual(card.minY - above.maxY, 11.5, "\(above) to the card: \(card)")
        }
        XCTAssertGreaterThanOrEqual(below.minY - card.maxY, 11.5, "the card to \(below): \(card)")
    }

    /// Whether the row ends in a line, against the empty space just above it.
    private func hasHairline(under row: CGRect) throws -> Bool {
        let line = try Pixels(CGRect(x: row.minX + 1, y: row.maxY - 1, width: 10, height: 1)).brightness
        let space = try Pixels(CGRect(x: row.minX + 1, y: row.maxY - 5, width: 10, height: 1)).brightness
        return abs(line - space) > 4
    }

    func testLoggingASetKeepsTheCardAndButtonsInPlace() throws {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        driver.tapShowing("workout.timer")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Barbell Back Squat"))
        let title = try XCTUnwrap(driver.showing("workout.page_title", label: "Barbell Back Squat")).frame
        let label = try XCTUnwrap(driver.showing("workout.set_label")).frame
        let weight = try XCTUnwrap(driver.showing("workout.weight")).frame
        let log = try XCTUnwrap(driver.showing("workout.log_set")).frame
        let next = try XCTUnwrap(driver.showing("workout.next")).frame
        let card = try XCTUnwrap(driver.showing("workout.set_card")).frame
        XCTAssertEqual(log.minX, card.minX, accuracy: 1, "Log set starts with the card")
        XCTAssertEqual(log.maxX, card.maxX, accuracy: 1, "Log set ends with the card")
        XCTAssertEqual(driver.find("workout.elapsed").frame.maxX, card.maxX, accuracy: 1, "the clock ends with the card")
        driver.shot("60 before log set: the card and Log set run from \(Int(card.minX)) to \(Int(card.maxX)) of "
            + "\(Int(driver.app.frame.width))")
        driver.tapShowing("workout.log_set")
        XCTAssertNotNil(driver.showing("workout.effort.solid"))
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.set_label")).frame.minY, label.minY, accuracy: 1,
                       "the card after Log set")
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.weight")).frame.minY, weight.minY, accuracy: 1,
                       "the weight after Log set")
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.effort.solid")).frame.minY, log.minY, accuracy: 1,
                       "the effort choices where Log set was")
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.effort.solid")).frame.height, log.height, accuracy: 1)
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.next")).frame.minY, next.minY, accuracy: 1)
        driver.shot("61 effort, same place")
        driver.tapShowing("workout.effort.solid")
        XCTAssertTrue(driver.find("workout.rest").waitForExistence(timeout: 10))
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        let rest = try XCTUnwrap(driver.showing("workout.rest")).frame
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.page_title", label: "Barbell Back Squat")).frame.minY,
                       title.minY, accuracy: 1, "the title while resting")
        XCTAssertLessThanOrEqual(rest.minY, label.minY, "the rest covers the card")
        XCTAssertGreaterThan(rest.minY, title.maxY, "the rest stays under the title")
        XCTAssertGreaterThan(rest.height, 150, "the rest fills the card")
        XCTAssertLessThan(rest.height, 250, "the rest keeps the card's height")
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.rest_skip")).frame.minY, log.minY, accuracy: 1,
                       "Skip rest where Log set was")
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.rest_skip")).frame.height, log.height, accuracy: 1)
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.next")).frame.minY, next.minY, accuracy: 1)
        driver.shot("62 rest, same place")
        driver.tap("workout.rest_skip")
        driver.gone("workout.rest")
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        XCTAssertNotNil(driver.showing("workout.log_set"))
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.log_set")).frame.minY, log.minY, accuracy: 1,
                       "Log set after the rest")
        XCTAssertEqual(try XCTUnwrap(driver.showing("workout.next")).frame.minY, next.minY, accuracy: 1)
        driver.shot("63 next set, buttons in place")
    }

    func testEachPageComesToRestWhereASwipeLeavesIt() throws {
        continueAfterFailure = true
        driver.launch("sample", dark: true)
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        driver.tapShowing("workout.timer")
        let title = "workout.page_title", squat = "Barbell Back Squat"
        let moved = driver.restingTop(title, label: squat)
        driver.shot("50 the next exercise, by itself")
        driver.app.swipeDown()
        XCTAssertNotNil(driver.showing(title, label: "Warmup"))
        driver.app.swipeUp()
        let swiped = driver.restingTop(title, label: squat)
        XCTAssertEqual(moved, swiped, accuracy: 1, "the page the app moved to by itself")
        let row = "workout.set_row.demo_lower_squat_3", numbers = "80 × 5"
        let later = try XCTUnwrap(driver.showing(row, label: numbers))
        XCTAssertFalse(try Pixels(later.frame).hasWhite(), "a set to come")
        later.tap()
        XCTAssertNotNil(driver.showing("workout.done_editing"))
        driver.shot("50 a set to come, being changed")
        let changing = try XCTUnwrap(driver.showing(row, label: numbers))
        XCTAssertTrue(try Pixels(changing.frame).hasWhite(), "the set being changed is in the text color")
        driver.tapShowing("workout.done_editing")
        for set in 1...3 {
            driver.tapShowing("workout.log_set")
            driver.tapShowing("workout.effort.solid")
            XCTAssertTrue(driver.find("workout.rest").waitForExistence(timeout: 10))
            let page = set < 3 ? squat : "Barbell Romanian Deadlift"
            XCTAssertEqual(driver.restingTop(title, label: page), swiped, accuracy: 1, "\(page), resting after set \(set)")
            driver.shot("51 resting after set \(set)")
            driver.tap("workout.rest_skip")
            driver.gone("workout.rest")
        }
        driver.shot("52 superset")
        let current = try XCTUnwrap(driver.showing("workout.set_row.demo_lower_rdl_1"))
        XCTAssertTrue(try Pixels(current.frame).hasWhite(), "the superset's current set is in the text color")
        driver.tapShowing("workout.next")
        let finish = driver.restingTop("workout.finish")
        driver.shot("53 the last page, tapped to")
        driver.app.swipeDown()
        XCTAssertNotNil(driver.showing(title, label: "Barbell Romanian Deadlift"))
        driver.app.swipeUp()
        XCTAssertEqual(finish, driver.restingTop("workout.finish"), accuracy: 1, "the page tapped to at the bottom")
        driver.tap("workout.overview")
        let long = driver.find("workout.continue")
        XCTAssertTrue(long.waitForExistence(timeout: 10))
        driver.shot("54 overview, a long name on its button")
        let button = try Pixels(long.frame)
        XCTAssertTrue(button.hasWhite(), long.label)
        XCTAssertFalse(button.hasWhite(within: 12), "a long name keeps clear of the button's edges")
        driver.tap("workout.swap.walking_lunge")
        let cancel = driver.find("swap.cancel")
        XCTAssertTrue(cancel.waitForExistence(timeout: 15))
        XCTAssertTrue(driver.find("swap.alternative.barbell_front_squat").waitForExistence(timeout: 15),
                      "a swap that isn't already in the workout")
        XCTAssertFalse(driver.find("swap.alternative.barbell_back_squat").exists,
                       "Barbell Back Squat is already in the workout")
        XCTAssertFalse(driver.find("swap.alternative.goblet_squat").exists, "Goblet Squat is already a warmup drill")
        driver.shot("55 swaps")
        let pixels = try Pixels(cancel.frame)
        XCTAssertTrue(pixels.hasWhite() && !pixels.hasPink, "Cancel is in the text color")
        driver.tap("swap.cancel")
        driver.tap("workout.continue")
        driver.page(to: "workout.finish")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        driver.gone("workout.finish")
    }

    func testAFinishedWorkoutSaysWhatItCameTo() throws {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        driver.tapShowing("workout.timer")
        for _ in 1...9 {
            driver.tapShowing("workout.log_set")
            driver.tapShowing("workout.effort.solid")
            if driver.find("workout.rest_skip").waitForExistence(timeout: 5) { driver.tap("workout.rest_skip") }
        }
        XCTAssertNotNil(driver.showing("workout.finish"), "the last page, by itself")
        XCTAssertFalse(driver.find("recap.next").exists)
        let headline = driver.find("recap.headline").label
        XCTAssertTrue(headline.hasPrefix("You lifted ") && headline.hasSuffix("."), headline)
        XCTAssertTrue(driver.find("recap.totals").label.hasPrefix("3,360 kg · 9 sets · "), driver.find("recap.totals").label)
        XCTAssertTrue(driver.find("recap.item.barbell_back_squat").label.contains("80 kg × 5, 5, 5"),
                      driver.find("recap.item.barbell_back_squat").label)
        let story = driver.find("recap.totals").frame.maxY + 40
        let margin = try Pixels(CGRect(x: 1, y: story, width: 16, height: 100)).share(of: 0xF2F3F7)
        let card = try Pixels(CGRect(x: 26, y: story, width: 6, height: 100)).share(of: 0xFFFFFF)
        driver.shot("80 finish page: \(headline) The page is \(Int(100 * margin))% bare beside the card, which is "
            + "\(Int(100 * card))% white at its edge")
        XCTAssertFalse(try Pixels(CGRect(x: 60, y: story, width: 240, height: 100)).isPlain, "the story, under the totals")
        XCTAssertTrue(try Pixels(CGRect(x: 1, y: story, width: 16, height: 100)).isPlain, "it's on a card, not across the page")
        RunLoop.current.run(until: Date().addingTimeInterval(5))
        driver.shot("81 finish page, later in its story")
        driver.app.swipeUp()
        XCTAssertNotNil(driver.showing("recap.all_time"), "everything ever lifted, under the exercises")
        driver.shot("82 finish page, scrolled down")
        driver.tap("recap.share")
        RunLoop.current.run(until: Date().addingTimeInterval(4))
        driver.shot("83 sharing its picture")
    }

    func testFinishingEarlyAsksThenKeepsGoingOrEnds() {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        driver.page(to: "workout.finish")
        driver.tapShowing("workout.finish")
        let question = driver.find("finish.question")
        XCTAssertTrue(question.waitForExistence(timeout: 10), "sets still to do")
        XCTAssertTrue(driver.find("finish.unfinished").label.contains("sets are still unfinished"),
                      driver.find("finish.unfinished").label)
        driver.assertSheetFits("finish.sheet", title: "finish.question", text: "finish.unfinished",
                               button: "finish.keep_going")
        driver.shot("17 unfinished warning")
        driver.tap("finish.keep_going")
        driver.gone("finish.question")
        XCTAssertNotNil(driver.showing("workout.finish"), "Keep going stays in the workout")
        driver.tapShowing("workout.finish")
        XCTAssertTrue(driver.find("finish.anyway").waitForExistence(timeout: 10))
        driver.tap("finish.anyway")
        XCTAssertTrue(driver.find("settings.open").waitForExistence(timeout: 15), "back on Today")
        driver.shot("18 finished anyway")
    }

    func testASwapShowsWhatItTookThePlaceOf() {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.swap.barbell_back_squat")
        let alternative = driver.app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@", "swap.alternative.")).firstMatch
        XCTAssertTrue(alternative.waitForExistence(timeout: 15))
        driver.shot("14 swaps")
        alternative.tap()
        let swapped = driver.app.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS %@", "swapped")).firstMatch
        XCTAssertTrue(swapped.waitForExistence(timeout: 15), "the swap, read back from the logbook")
        driver.shot("15 swapped")
        driver.tap("workout.continue")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Warmup"))
        driver.tapShowing("workout.skip_warmup")
        let page = driver.showing("workout.page_title", timeout: 15)
        XCTAssertNotEqual(page?.label, "Barbell Back Squat", "the swapped exercise's page")
        let instead = driver.app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "(for Barbell Back Squat)"))
        XCTAssertTrue(instead.firstMatch.waitForExistence(timeout: 10), "what it took the place of")
        driver.shot("16 swapped page")
    }

    func testASwapPartwayKeepsTheSetsDone() {
        driver.launch("sample")
        driver.tap("today.start", timeout: 30)
        driver.tap("workout.continue")
        driver.tapShowing("workout.timer")
        let title = "workout.page_title"
        let top = driver.restingTop(title, label: "Barbell Back Squat")
        logSet()
        driver.shot("70 one set done")
        driver.tapShowing("workout.swap")
        driver.tap("swap.alternative.barbell_front_squat")
        XCTAssertEqual(driver.restingTop(title, label: "Barbell Front Squat"), top, accuracy: 1,
                       "the page you're on is the new exercise's, not \(driver.showing(title)?.label ?? "any") "
                           + "with \(driver.showing("workout.next")?.label ?? "nothing") next")
        XCTAssertEqual(driver.showing("workout.page_meta")?.label, "2 sets · 5 reps (for Barbell Back Squat)")
        XCTAssertNil(driver.showing("workout.set_row.demo_lower_squat_1", timeout: 1), "the back squat isn't a front squat")
        XCTAssertTrue(driver.find("workout.rest").exists, "the rest goes on")
        driver.shot("71 swapped after a set")
        skipRest()
        XCTAssertEqual(driver.showing("workout.set_label")?.label.lowercased(), "set 1 of 2")
        logSet()
        skipRest()
        driver.app.swipeDown()
        XCTAssertNotNil(driver.showing(title, label: "Barbell Back Squat"), "the page before has the set done before the swap")
        XCTAssertNotNil(driver.showing("workout.set_row.demo_lower_squat_1"))
        XCTAssertNil(driver.showing("workout.swap", timeout: 1), "nothing left to swap")
        XCTAssertNil(driver.showing("workout.add_set", timeout: 1))
        driver.shot("72 the set done before the swap")
        driver.tap("workout.overview")
        let before = driver.find("workout.exercise.demo_lower_main_barbell_back_squat")
        XCTAssertTrue(before.waitForExistence(timeout: 10))
        XCTAssertTrue(before.label.contains("1 set · 5 reps"), before.label)
        let after = driver.find("workout.exercise.demo_lower_main")
        XCTAssertTrue(after.label.contains("Barbell Front Squat") && after.label.contains("2 sets · 5 reps"), after.label)
        driver.shot("73 overview after the swap")
        driver.tap("workout.continue")
        driver.page(to: "workout.finish")
        XCTAssertTrue(driver.find("recap.item.barbell_back_squat").waitForExistence(timeout: 15))
        XCTAssertTrue(driver.find("recap.item.barbell_front_squat").label.contains("1 set left"))
        driver.shot("74 finish page after the swap")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        driver.tap("save_changes.once")
    }

    func testSetsWithDifferentRepsReadInOrder() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.upper_body")
        let curls = driver.find("workout.exercise.demo_upper_curls")
        XCTAssertTrue(curls.waitForExistence(timeout: 15))
        XCTAssertTrue(curls.label.contains("3 sets · 10, 8, 6 reps"), curls.label)
        driver.shot("19 reps of each set")
    }

    func testTheWeekAndProgressShowTheSample() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        let lower = driver.find("week.session.lower_body")
        let upper = driver.find("week.session.upper_body")
        XCTAssertTrue(lower.waitForExistence(timeout: 10))
        XCTAssertTrue(lower.label.contains("Lower body"))
        XCTAssertTrue(upper.exists)
        XCTAssertTrue(upper.label.contains("Upper body"))
        driver.shot("06 week")
    }

    func testStrengthProgressOverEachLookback() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("progress")
        let map = driver.find("progress.body_map"), lookback = driver.find("progress.lookback")
        XCTAssertTrue(map.waitForExistence(timeout: 15))
        XCTAssertTrue(map.label.contains("quads"), map.label)
        driver.shot("07 progress")
        let bar = driver.app.tabBars.firstMatch.frame
        XCTAssertLessThanOrEqual(map.frame.maxY + 18, bar.minY, "the body's card ends above the tab bar: \(map.frame), \(bar)")
        XCTAssertEqual(lookback.label, "Last 3 months")
        let squat = "progress.exercise.barbell_back_squat"
        XCTAssertTrue(driver.scroll(to: squat).label.contains("15 kg up"), driver.find(squat).label)
        driver.shot("07 progress, exercises")
        driver.tap(squat)
        XCTAssertTrue(driver.find("progress.chart").waitForExistence(timeout: 15))
        XCTAssertEqual(driver.find("progress.title").label, "Barbell Back Squat")
        driver.shot("07 one exercise")
        pick("4 weeks")
        XCTAssertTrue(driver.waitFor("progress.chart", label: "of 4 workouts"), driver.find("progress.chart").label)
        driver.shot("07 one exercise, 4 weeks")
        back()
        XCTAssertEqual(lookback.label, "Last 4 weeks", "the lookback you pick holds everywhere")
        driver.tap("progress.all_exercises")
        let field = driver.app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 15))
        XCTAssertTrue(driver.scroll(to: "progress.exercise.barbell_standing_overhead_press").label.contains("Last done"))
        driver.shot("07 all exercises")
        field.tap()
        field.typeText("curl")
        driver.gone(squat)
        XCTAssertTrue(driver.find("progress.exercise.barbell_curl").exists)
    }

    func testAPastWorkoutShowsWhatItCameTo() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("progress")
        XCTAssertTrue(driver.scroll(to: "progress.session.lower_body").label.contains("Lower body"))
        driver.tap("progress.session.lower_body")
        XCTAssertTrue(driver.find("recap.headline").waitForExistence(timeout: 10))
        XCTAssertTrue(driver.find("recap.totals").label.hasPrefix("1,235 kg · 3 sets · 50 min"), driver.find("recap.totals").label)
        XCTAssertTrue(driver.find("recap.share").exists)
        driver.shot("07 past workout")
        driver.tap("progress.edit")
        XCTAssertTrue(driver.find("progress.edit_done").waitForExistence(timeout: 10))
        driver.shot("07 past workout, its sets")
        driver.tap("progress.edit_done")
        driver.app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(driver.find("progress.lookback").waitForExistence(timeout: 10))
    }

    func testCardioProgressOverEachLookback() throws {
        driver.launch("sample", dark: true)
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("progress")
        driver.app.buttons["Cardio"].tap()
        let run = driver.find("progress.kind.outdoor_run"), intervals = driver.find("progress.kind.outdoor_run_800_m")
        XCTAssertTrue(run.waitForExistence(timeout: 15))
        XCTAssertTrue(run.isSelected, "what you do most")
        XCTAssertTrue(run.label.contains("faster"), run.label)
        driver.shot("07 cardio, runs")
        intervals.tap()
        XCTAssertTrue(driver.waitFor("progress.latest", label: "6 intervals"), driver.find("progress.latest").label)
        XCTAssertTrue(intervals.label.contains("800 m"), intervals.label)
        XCTAssertTrue(try Pixels(driver.find("progress.chart").frame).hasPink, "the latest time, drawn")
        driver.shot("07 cardio, intervals")
        let weeks = driver.scroll(to: "progress.weeks").frame
        let strip = { (y: CGFloat) in try Pixels(CGRect(x: weeks.minX, y: weeks.minY + y, width: weeks.width * 0.8, height: 2)).brightness }
        XCTAssertGreaterThan(try strip(40) - strip(1), 20, "a bar for each week, under the space above them")
        driver.shot("07 cardio, weeks")
        driver.tap("progress.lookback")
        XCTAssertTrue(driver.app.buttons["1 year"].waitForExistence(timeout: 10))
        driver.shot("07 lookbacks")
        driver.app.buttons["1 year"].tap()
        XCTAssertEqual(driver.find("progress.lookback").label, "Last year")
        driver.shot("07 cardio, a year")
        XCTAssertTrue(driver.scroll(to: "progress.weekly").exists)
        driver.scroll(to: "progress.all_workouts")
        driver.shot("07 cardio, workouts")
        driver.tap("progress.all_cardio")
        let ride = driver.find("progress.kind.outdoor_ride")
        XCTAssertTrue(ride.waitForExistence(timeout: 15))
        XCTAssertTrue(ride.label.contains("Last done"), ride.label)
        driver.shot("07 all cardio")
        ride.tap()
        XCTAssertTrue(driver.find("progress.chart").waitForExistence(timeout: 15))
        driver.shot("07 one kind of cardio")
    }

    private func pick(_ lookback: String) {
        driver.tap("progress.lookback")
        let choice = driver.app.buttons[lookback]
        XCTAssertTrue(choice.waitForExistence(timeout: 10))
        choice.tap()
    }

    private func back() {
        driver.app.navigationBars.buttons.firstMatch.tap()
    }

    func testSettingsLeavesTheSample() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openSettings()
        XCTAssertTrue(driver.find("settings.leave_demo").waitForExistence(timeout: 10))
        driver.shot("08 settings")
        driver.app.buttons["Dark"].tap()
        driver.app.buttons["Woman"].tap()
        driver.closeSettings()
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 10))
        driver.shot("08 today, dark")
        driver.openTab("progress")
        XCTAssertTrue(driver.find("progress.body_map").waitForExistence(timeout: 10))
        driver.shot("08 progress, dark")
        driver.openSettings()
        driver.app.buttons["Auto"].tap()
        driver.app.buttons["Man"].tap()
        driver.tap("settings.leave_demo")
        XCTAssertTrue(driver.find("welcome.sample").waitForExistence(timeout: 10))
        driver.shot("09 welcome")
    }

    func testAGymListsItsEquipmentAndANewOneStartsWithEverything() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openSettings()
        XCTAssertTrue(driver.find("gyms.here").waitForExistence(timeout: 15))
        XCTAssertTrue(driver.find("gyms.here").isSelected)
        driver.shot("12 gyms")
        driver.tap("gyms.gym.example_gym")
        let barbell = driver.find("gym.equipment.barbell")
        XCTAssertTrue(barbell.waitForExistence(timeout: 15))
        XCTAssertTrue(barbell.isSelected)
        XCTAssertFalse(driver.find("gym.equipment.kettlebell").isSelected)
        driver.shot("13 a gym")
        barbell.tap()
        waitFor("gym.equipment.barbell", selected: false)
        driver.back(from: "Example Gym")
        driver.tap("gyms.gym.example_gym")
        waitFor("gym.equipment.barbell", selected: false)
        driver.back(from: "Example Gym")

        driver.tap("gyms.add")
        let name = driver.find("gym.name")
        XCTAssertTrue(name.waitForExistence(timeout: 15))
        name.tap()
        name.typeText("Example Hotel\n")
        XCTAssertTrue(driver.find("gym.equipment.barbell").isSelected, "a new gym has everything")
        driver.shot("14 new gym")
        driver.app.buttons["Hotel"].tap()
        waitFor("gym.equipment.barbell", selected: false)
        XCTAssertTrue(driver.find("gym.equipment.dumbbell").isSelected)
        let find = driver.find("gym.find")
        find.tap()
        find.typeText("leg press\n")
        driver.tap("gym.equipment.leg_press")
        waitFor("gym.equipment.leg_press", selected: true)
        driver.shot("15 found and checked")
        driver.tap("gym.find_clear")
        find.tap()
        find.typeText("belt squat\n")
        driver.shot("16 not found")
        driver.tap("gym.add_found")
        waitFor("gym.equipment.belt_squat", selected: true)
        driver.shot("17 added")
        driver.tap("gym.save")
        XCTAssertTrue(driver.app.staticTexts["Example Hotel"].waitForExistence(timeout: 15))
        driver.shot("18 the new gym in the list")
        driver.tap("gyms.train.example_gym")
        XCTAssertTrue(driver.find("gyms.train.example_hotel").waitForExistence(timeout: 15), "the check moved off the new gym")
        XCTAssertTrue(driver.find("gyms.gym.example_gym").label.contains("Training here"))
        driver.shot("18 back at the first gym")

        driver.tap("gyms.gym.example_hotel")
        waitFor("gym.equipment.belt_squat", selected: true)
        driver.tap("gym.add_own")
        let own = driver.app.alerts.textFields.firstMatch
        XCTAssertTrue(own.waitForExistence(timeout: 15))
        own.typeText("Climbing rope")
        driver.tap("gym.own_confirm")
        waitFor("gym.equipment.climbing_rope", selected: true)
        driver.tap("gym.equipment.climbing_rope")
        waitFor("gym.equipment.climbing_rope", selected: false)
        driver.shot("19 your own equipment")
    }

    private func waitFor(_ id: String, selected: Bool) {
        let state = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isSelected == %@", NSNumber(value: selected)),
                                              object: driver.find(id))
        wait(for: [state], timeout: 15)
    }

    func testAConflictCanBeSettled() {
        driver.launch("conflict")
        driver.openSettings()
        driver.tap("settings.conflict")
        XCTAssertTrue(driver.find("conflict.keep").waitForExistence(timeout: 15))
        let names = driver.app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == %@", "conflict.field.name"))
        XCTAssertEqual(names.count, 2)
        let labels = names.allElementsBoundByIndex.map(\.label)
        XCTAssertTrue(labels.contains { $0.contains("Example Gym North") }, "\(labels)")
        XCTAssertTrue(labels.contains { $0.contains("Example Gym South") }, "\(labels)")
        driver.shot("10 conflict")
        driver.tap("conflict.keep")
        driver.gone("settings.conflict")
        driver.shot("11 settled")
    }
}
