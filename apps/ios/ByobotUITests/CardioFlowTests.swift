// Copyright The byobot Authors. Licensed under Apache-2.0.

import XCTest

/// The sample's Track 800s, then its run with lifts after it, driven from feature_map.json's cardio_workout and
/// mixed_workout flows.
final class CardioFlowTests: XCTestCase {
    private var driver: AppDriver!

    override func setUpWithError() throws {
        continueAfterFailure = false
        driver = try AppDriver(self)
    }

    func testATrackSessionFromWarmupToTheFinish() throws {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        let day = driver.find("week.session.track_800s")
        XCTAssertTrue(day.waitForExistence(timeout: 10))
        XCTAssertTrue(day.label.contains("6 intervals"), day.label)
        driver.shot("10 this week")
        driver.tap("week.session.track_800s")
        XCTAssertTrue(driver.find("cardio.part.demo_track_800s").waitForExistence(timeout: 15))
        try lineJoinsTheDots(dark: false)
        driver.tap("cardio.part.demo_track_800s")
        driver.shot("10 cardio overview")
        driver.tap("workout.planned.demo_track_800s_intervals")
        try driver.assertKeypadIsWhole()
        driver.shot("10 cardio overview, typing a number")
        driver.tap("keypad.key.5")
        driver.tap("keypad.done")
        let fewer = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", "5 × 800 m"),
                                              object: driver.find("cardio.part.demo_track_800s"))
        wait(for: [fewer], timeout: 15)
        driver.shot("10 cardio overview, changed before the start")
        driver.tap("workout.start")
        let caption = driver.find("cardio.caption")
        XCTAssertTrue(caption.waitForExistence(timeout: 15))
        XCTAssertFalse(driver.find("workout.clock_total").exists, "a cardio-only start opens on the run, not the overview")
        XCTAssertEqual(caption.label, "WARMUP")
        assertStopwatchOnTheRight()
        XCTAssertEqual(driver.find("cardio.target.pace").label, "PACE, 8:51 / mi")
        driver.shot("11 cardio warmup")
        driver.tap("cardio.end")
        let interval = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 1 OF 5 · 800 M"),
                                                 object: caption)
        wait(for: [interval], timeout: 15)
        XCTAssertEqual(driver.find("cardio.target_time").label, "Target 3:44–3:52")
        driver.shot("12 cardio interval")
        driver.tap("cardio.end")
        XCTAssertTrue(driver.find("workout.rest").waitForExistence(timeout: 15))
        driver.shot("13 cardio rest")
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        let rest = driver.find("workout.rest").frame
        let across = try Pixels(CGRect(x: rest.minX - 6, y: rest.midY, width: 12, height: 4)).columns
        let outline = try XCTUnwrap(across.min()), sides = try min(XCTUnwrap(across.first), XCTUnwrap(across.last))
        driver.shot("13 the rest's edge, across it: \(across.map { "\(Int($0))" }.joined(separator: " "))")
        XCTAssertLessThan(outline + 3, sides, "an outline around the rest: \(across)")
        driver.tap("workout.rest_add")
        XCTAssertTrue(driver.find("workout.rest").exists)
        driver.tap("workout.rest_skip")
        let second = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "INTERVAL 2 OF 5 · 800 M"),
                                               object: caption)
        wait(for: [second], timeout: 15)
        driver.tap("workout.overview")
        XCTAssertTrue(driver.find("cardio.part.demo_track_warm").waitForExistence(timeout: 10))
        XCTAssertTrue(driver.find("workout.add_exercise").exists)
        XCTAssertEqual(driver.find("workout.continue").label, "Back to Outdoor Run")
        XCTAssertTrue(driver.find("cardio.title.demo_track_warm").label.contains("1 of 5 intervals"))
        driver.shot("14 cardio overview, under way")
        let parts = driver.app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@", "cardio.part."))
        XCTAssertEqual(parts.count, 3)
        driver.tap("workout.add_part.demo_track_warm")
        XCTAssertTrue(driver.find("add.item.outdoor_run").waitForExistence(timeout: 15))
        XCTAssertTrue(driver.app.buttons.matching(NSPredicate(format: "label == 'Warmup' AND enabled == NO")).firstMatch.exists,
                      "too late for a warmup")
        driver.shot("14 add a part, with every kind of cardio")
        for cardio in ["outdoor_ride", "outdoor_walk", "treadmill_run", "rower", "exercise_bike"] {
            XCTAssertTrue(driver.find("add.item.\(cardio)").isEnabled, cardio)
        }
        driver.tap("add.item.outdoor_run")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "count == 4"), object: parts)], timeout: 15)
        let steady = parts.matching(NSPredicate(format: "label BEGINSWITH %@", "Steady")).firstMatch
        XCTAssertTrue(steady.waitForExistence(timeout: 15))
        driver.tap("cardio.swap.demo_track_cool")
        XCTAssertTrue(driver.app.buttons["Just the cooldown"].waitForExistence(timeout: 15))
        XCTAssertTrue(driver.app.buttons["All cardio left"].exists)
        driver.shot("15 swap the cooldown")
        driver.tap("swap.alternative.outdoor_walk")
        let walk = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", "Outdoor Walk"),
                                             object: driver.find("cardio.part.demo_track_cool"))
        wait(for: [walk], timeout: 15)
        driver.shot("15 a part added, the cooldown swapped")
        driver.swipeRowLeft(at: steady)
        driver.tap("workout.delete")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "count == 3"), object: parts)], timeout: 15)
        XCTAssertTrue(driver.find("workout.undo").waitForExistence(timeout: 5))
        driver.tap("workout.continue")
        driver.tap("cardio.pause")
        XCTAssertTrue(driver.find("cardio.resume").waitForExistence(timeout: 10))
        driver.shot("16 cardio paused")
        driver.tap("cardio.finish")
        XCTAssertNotNil(driver.showing("workout.finish"))
        XCTAssertTrue(driver.find("recap.next").exists, "a way back to the intervals left")
        driver.shot("17 cardio finish page")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        driver.saveChangesSheetFits()
        driver.shot("16 keep the changes?")
        driver.tap("save_changes.once")
        driver.gone("workout.finish")
        driver.openTab("progress")
        driver.app.buttons["Cardio"].tap()
        let done = driver.scroll(to: "progress.session.track_800s").label
        XCTAssertTrue(done.contains("Today"), "the session just finished: \(done)")
        driver.shot("18 progress after the track")
    }

    func testAFinishedTrackSessionSaysHowFarItWent() {
        driver.launch("sample", dark: true)
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.track_800s")
        driver.tap("workout.start")
        driver.tapShowing("cardio.end")
        for interval in 1...6 {
            let caption = XCTNSPredicateExpectation(
                predicate: NSPredicate(format: "label == %@", "INTERVAL \(interval) OF 6 · 800 M"), object: driver.find("cardio.caption"))
            wait(for: [caption], timeout: 15)
            driver.tap("cardio.end")
            if interval < 6 { driver.tap("workout.rest_skip") }
        }
        let cooldown = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "COOLDOWN"),
                                                 object: driver.find("cardio.caption"))
        wait(for: [cooldown], timeout: 15)
        driver.tap("cardio.end")
        XCTAssertNotNil(driver.showing("workout.finish"), "the finish page, by itself")
        XCTAssertEqual(driver.find("recap.headline").label, "You ran past 18 Titanics.")
        XCTAssertTrue(driver.find("recap.totals").label.hasPrefix("4,800 m · "), driver.find("recap.totals").label)
        let run = driver.first("recap.item.").label
        XCTAssertTrue(run.contains("warmup") && run.contains("cooldown"), run)
        driver.shot("28 finished track session: \(run)")
        driver.tapShowing("workout.finish")
        XCTAssertTrue(driver.find("settings.open").waitForExistence(timeout: 15), "back where it was opened from")
    }

    func testStepsDoneLeaveUntilTheEndOfTheListShows() throws {
        driver.launch("sample", dark: true)
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.track_800s")
        XCTAssertTrue(driver.find("cardio.part.demo_track_800s").waitForExistence(timeout: 15))
        try lineJoinsTheDots(dark: true)
        driver.tap("cardio.part.demo_track_800s")
        driver.tap("workout.planned.demo_track_800s_intervals")
        driver.tap("keypad.key.1")
        driver.tap("keypad.key.2")
        driver.tap("keypad.done")
        let more = NSPredicate(format: "label CONTAINS %@", "12 × 800 m")
        wait(for: [XCTNSPredicateExpectation(predicate: more, object: driver.find("cardio.part.demo_track_800s"))], timeout: 15)
        driver.tap("workout.start")
        XCTAssertTrue(driver.find("cardio.caption").waitForExistence(timeout: 15))
        driver.tap("cardio.end")
        let first = driver.find("cardio.finished.demo_track_easy_1")
        let top = driver.find("workout.page_title").frame.maxY
        let place = captionTop(interval: 1)
        XCTAssertGreaterThanOrEqual(first.frame.minY, top, "the last step done sits above the clock")
        driver.shot("80 interval 1")
        endInterval()
        XCTAssertEqual(captionTop(interval: 2), place, accuracy: 1, "the clock keeps its place")
        XCTAssertLessThanOrEqual(first.frame.maxY, top + 1, "the warmup has left at the top")
        driver.shot("81 interval 2")
        endInterval()
        XCTAssertEqual(captionTop(interval: 3), place, accuracy: 1)
        for _ in 0..<3 where first.frame.minY < top { driver.app.swipeDown() }
        XCTAssertGreaterThanOrEqual(first.frame.minY, top, "scrolled back to the warmup")
        driver.shot("82 scrolled back")
        endInterval()
        XCTAssertEqual(captionTop(interval: 4), place, accuracy: 1, "the next step brings the list back")

        let last = driver.find("cardio.upcoming.demo_track_jog_1")
        let bar = driver.find("cardio.end").frame.minY
        var drags = 0
        while last.frame.maxY > bar, drags < 8 {
            XCTAssertNotNil(driver.showing("workout.page_title", label: "Outdoor Run", timeout: 1), "a drag in the list moves only it")
            driver.app.swipeUp()
            drags += 1
        }
        XCTAssertGreaterThan(drags, 0)
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Outdoor Run"), "still the run, at its last step")
        driver.shot("82 the end of the list")
        endInterval()
        var before = captionTop(interval: 5)
        XCTAssertGreaterThanOrEqual(before, place - 1, "the next step brings the list back again")
        for interval in 6...12 {
            let ended = last.frame.maxY <= bar
            endInterval()
            let now = captionTop(interval: interval)
            XCTAssertLessThanOrEqual(before, now + 1, "interval \(interval) never moves back up")
            if ended { XCTAssertGreaterThan(now, before, "interval \(interval) makes its way down") }
            before = now
            if interval == 9 { driver.shot("83 on the way down") }
        }
        driver.tap("cardio.end")
        let caption = driver.find("cardio.caption")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == 'COOLDOWN'"), object: caption)], timeout: 15)
        XCTAssertLessThan(bar - driver.find("cardio.target.pace").frame.maxY, 60, "the last step is at the bottom")
        driver.shot("84 the last step")
    }

    /// End the interval on the clock and skip its rest.
    private func endInterval() {
        driver.tap("cardio.end")
        driver.tap("workout.rest_skip")
        driver.gone("workout.rest")
    }

    /// On the sample's track overview, a line runs from the first dot to the last, with nothing above or below it.
    private func lineJoinsTheDots(dark: Bool) throws {
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        let dots = ["warm", "800s", "cool"].map { driver.find("cardio.swap.demo_track_\($0)").frame.midY }
        let x = driver.find("cardio.part.demo_track_warm").frame.minX - Self.partInset
        let share = { (from: CGFloat, to: CGFloat, color: UInt32) in
            try Pixels(CGRect(x: x - 0.3, y: from, width: 0.6, height: to - from)).share(of: color)
        }
        let line: UInt32 = dark ? 0x2A2D35 : 0xE6E7ED, card: UInt32 = dark ? 0x212329 : 0xFFFFFF
        let above = try share(dots[0] - 24, dots[0] - 9, card), below = try share(dots[2] + 9, dots[2] + 24, card)
        let between = try [share(dots[0] + 9, dots[1] - 9, line), share(dots[1] + 9, dots[2] - 9, line)]
        let percent = ([above] + between + [below]).map { "\(Int(100 * $0))%" }
        driver.shot("10 the parts' line, \(dark ? "dark" : "light"): card above \(percent[0]), line between \(percent[1]) and "
            + "\(percent[2]), card below \(percent[3])")
        XCTAssertGreaterThan(([above, below] + between).min() ?? 0, 0.95, "from the first dot to the last: \(percent)")
    }

    /// From the middle of a part's dot to its words: half the dot's column and the space after it.
    private static let partInset: CGFloat = 15 + 12

    /// Where the clock of `interval` comes to rest.
    private func captionTop(interval: Int) -> CGFloat {
        driver.restingTop("cardio.caption", label: "INTERVAL \(interval) OF 12 · 800 M")
    }

    func testARunThenLiftsInOneWorkout() {
        driver.launch("sample", "strap")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        let day = driver.find("week.session.run_and_legs")
        XCTAssertTrue(day.waitForExistence(timeout: 10))
        XCTAssertTrue(day.label.contains("15 min cardio · 6 sets"), day.label)
        day.tap()
        XCTAssertTrue(driver.find("cardio.part.demo_mixed_run").waitForExistence(timeout: 15))
        driver.tap("workout.exercise.demo_mixed_squat")
        driver.tap("workout.planned.demo_mixed_goblet_reps")
        driver.tap("keypad.key.1")
        driver.tap("keypad.key.2")
        driver.tap("keypad.done")
        let reps = driver.find("workout.planned.demo_mixed_goblet_reps")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == '12'"), object: reps)], timeout: 15)
        driver.shot("20 mixed overview, changed before the start")
        driver.tap("workout.start")
        let started = Date()
        XCTAssertTrue(driver.find("workout.clock_total").waitForExistence(timeout: 15), "warmup clock after Start")
        XCTAssertFalse(driver.find("cardio.caption").exists, "the run waits on the overview")
        let begin = driver.find("workout.continue")
        XCTAssertTrue(begin.waitForExistence(timeout: 10))
        XCTAssertEqual(begin.label, "Start Treadmill Run")
        driver.shot("21 mixed warmup")
        driver.tap("workout.continue")
        let caption = driver.find("cardio.caption")
        XCTAssertTrue(caption.waitForExistence(timeout: 15), "the run starts when you tap Start")
        XCTAssertEqual(caption.label, "TREADMILL RUN")
        XCTAssertEqual(driver.find("workout.next").label, "Goblet Squat")
        assertStopwatchOnTheRight()
        XCTAssertEqual(driver.find("workout.overview").value as? String, "1/3")
        let sinceStart = Date().timeIntervalSince(started)
        XCTAssertGreaterThanOrEqual(seconds("workout.elapsed"), sinceStart - 1, "the clock at the top counts from Start")
        driver.shot("22 mixed run")
        driver.tap("workout.next")
        let top = driver.restingTop("workout.page_title", label: "Goblet Squat")
        XCTAssertEqual(driver.find("workout.overview").value as? String, "2/3")
        XCTAssertFalse(top.isNaN)
        let heartRate = driver.find("strap.bpm")
        XCTAssertTrue(heartRate.exists, "the heart rate on a lift's page")
        XCTAssertTrue(driver.app.frame.contains(heartRate.frame), "\(heartRate.frame)")
        driver.shot("23 mixed lift, run under way")
        driver.tap("cardio.bar")
        driver.tapShowing("cardio.end")
        driver.shot("24 mixed run done")
        XCTAssertEqual(driver.find("cardio.lifts").label, "Start Goblet Squat")
        driver.tapShowing("cardio.lifts")
        XCTAssertEqual(driver.restingTop("workout.page_title", label: "Goblet Squat"), top, accuracy: 1,
                       "the lift's page, with and without the run's bar")
        driver.tapShowing("workout.log_set")
        driver.tapShowing("workout.effort.solid")
        XCTAssertTrue(driver.find("workout.rest").waitForExistence(timeout: 10))
        XCTAssertEqual(driver.restingTop("workout.page_title", label: "Goblet Squat"), top, accuracy: 1, "resting")
        driver.tap("workout.rest_skip")
        driver.gone("workout.rest")
        driver.tap("workout.overview")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 10))
        XCTAssertGreaterThanOrEqual(seconds("workout.clock_total"), Date().timeIntervalSince(started) - 2, "as the overview's does")
        driver.shot("25 mixed overview, under way")
        driver.app.navigationBars.buttons.firstMatch.tap()
        driver.openTab("today")
        let progress = driver.find("today.progress")
        XCTAssertTrue(progress.waitForExistence(timeout: 10))
        XCTAssertEqual(progress.label, "Treadmill Run · 1 of 6 sets done")
        driver.shot("26 today, mixed workout under way")
        driver.tap("today.continue")
        driver.tap("workout.continue")
        driver.page(to: "workout.finish")
        XCTAssertTrue(driver.find("recap.totals").label.contains("1 of 6 sets"), driver.find("recap.totals").label)
        driver.shot("27 mixed finish page")
        driver.tapShowing("workout.finish")
        driver.finishAnywayIfAsked()
        driver.tap("save_changes.once")
        driver.gone("workout.finish")
    }

    func testASteadyRunBecomesIntervalsWithAWalkAsItsWarmup() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.run_and_legs")
        driver.tap("cardio.part.demo_mixed_run")
        XCTAssertTrue(driver.app.buttons["Steady"].waitForExistence(timeout: 15))
        driver.shot("40 a steady run's numbers")
        driver.app.buttons["Intervals"].tap()
        let run = driver.find("cardio.part.demo_mixed_run")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", " × "), object: run)], timeout: 15)
        driver.shot("41 the run as intervals")
        driver.tap("workout.add_part.demo_mixed_run")
        let picked = driver.app.buttons.matching(NSPredicate(format: "label == 'Warmup' AND selected == YES")).firstMatch
        XCTAssertTrue(picked.waitForExistence(timeout: 15))
        driver.shot("42 add a warmup")
        driver.tap("add.item.treadmill_walk")
        let title = driver.first("cardio.title.")
        XCTAssertTrue(title.waitForExistence(timeout: 15))
        XCTAssertTrue(title.label.contains("Treadmill Run"), title.label)
        let parts = driver.app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier BEGINSWITH %@", "cardio.part."))
        XCTAssertEqual(parts.count, 2)
        let warmup = parts.element(boundBy: 0)
        XCTAssertTrue(warmup.label.contains("Warmup") && warmup.label.contains("Treadmill Walk"), warmup.label)
        driver.shot("43 a walk, then intervals: \(title.label); \(warmup.label); \(run.label)")
        let time = driver.app.buttons
            .matching(NSPredicate(format: "identifier BEGINSWITH 'workout.planned.' AND label == 'Time'")).firstMatch
        XCTAssertTrue(time.waitForExistence(timeout: 10), "the new part's numbers show")
        time.tap()
        XCTAssertTrue(driver.find("keypad.length").waitForExistence(timeout: 10))
        driver.app.buttons["Meters"].tap()
        for key in ["4", "0", "0"] { driver.tap("keypad.key.\(key)") }
        driver.shot("44 a distance instead of a time")
        driver.tap("keypad.done")
        wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", "400 m"), object: warmup)], timeout: 15)
        driver.shot("45 a walk of 400 m, then intervals")
        driver.tap("workout.start")
        XCTAssertTrue(driver.waitFor("workout.continue", label: "Start Treadmill Run"))
        driver.tap("workout.continue")
        XCTAssertTrue(driver.waitFor("cardio.caption", label: "WARMUP · TREADMILL WALK"))
        XCTAssertEqual(driver.find("workout.page_title").label, "Treadmill Run")
        XCTAssertEqual(driver.find("workout.next").label, "Goblet Squat")
        XCTAssertEqual(driver.find("workout.overview").value as? String, "1/3")
        XCTAssertNotNil(driver.showing("workout.swap"))
        driver.shot("46 the warmup's walk on the run's page")
        driver.tapShowing("workout.swap")
        driver.tap("swap.alternative.outdoor_walk")
        XCTAssertTrue(driver.waitFor("cardio.caption", label: "WARMUP · OUTDOOR WALK"))
        driver.shot("47 swapped on the page, waiting for Start")
        XCTAssertTrue(driver.find("cardio.start").exists, "somewhere else waits for you")
    }

    func testStartFromOverviewLandsOnTheExerciseAfterLeaving() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        let day = driver.find("week.session.run_and_legs")
        XCTAssertTrue(day.waitForExistence(timeout: 10))
        day.tap()
        XCTAssertTrue(driver.find("workout.start").waitForExistence(timeout: 15))
        driver.tap("workout.start")
        driver.tap("workout.continue")
        XCTAssertTrue(driver.find("cardio.caption").waitForExistence(timeout: 15))
        driver.tap("cardio.end")
        XCTAssertTrue(driver.find("cardio.lifts").waitForExistence(timeout: 15))
        driver.tap("cardio.lifts")
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Goblet Squat"))
        driver.shot("28 mixed lift, after the run")
        driver.app.swipeUp()
        XCTAssertNotNil(driver.showing("workout.page_title", label: "Walking Lunge"))
        driver.app.swipeDown()
        let swiped = driver.restingTop("workout.page_title", label: "Goblet Squat")
        XCTAssertFalse(swiped.isNaN)
        driver.assertPageFilled("Goblet Squat", then: "Walking Lunge")
        driver.tap("workout.overview")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 10))
        driver.app.navigationBars.buttons.firstMatch.tap()
        driver.openTab("today")
        XCTAssertTrue(driver.find("today.continue").waitForExistence(timeout: 10))
        driver.shot("29 today, run done, goblet next")
        driver.tap("today.continue")
        let start = driver.find("workout.continue")
        XCTAssertTrue(start.waitForExistence(timeout: 10))
        XCTAssertEqual(start.label, "Start Goblet Squat")
        driver.shot("30 overview, start goblet squat")
        driver.tap("workout.continue")
        driver.shot("31 goblet squat, just opened from the overview")
        XCTAssertEqual(driver.restingTop("workout.page_title", label: "Goblet Squat"), swiped, accuracy: 1,
                       "Goblet Squat after leaving, returning and starting from the overview")
        driver.assertPageFilled("Goblet Squat", then: "Walking Lunge")
        driver.shot("32 goblet squat, landed from the overview")
        driver.tap("workout.overview")
        driver.tap("workout.exercise.demo_mixed_lunge")
        XCTAssertEqual(driver.restingTop("workout.page_title", label: "Walking Lunge").isNaN, false)
        driver.assertPageFilled("Walking Lunge", then: "Finish", id: "workout.finish")
        driver.shot("33 walking lunge, opened from the overview")
    }

    func testACardioOnlyWorkoutFromTodayOpensOnTheRun() {
        driver.launch("sample")
        XCTAssertTrue(driver.find("today.start").waitForExistence(timeout: 30))
        driver.openTab("week")
        driver.tap("week.session.track_800s")
        driver.tap("workout.start")
        XCTAssertTrue(driver.find("cardio.caption").waitForExistence(timeout: 15))
        driver.tap("workout.overview")
        XCTAssertTrue(driver.find("workout.continue").waitForExistence(timeout: 10))
        driver.app.navigationBars.buttons.firstMatch.tap()
        driver.openTab("today")
        XCTAssertTrue(driver.find("today.continue").waitForExistence(timeout: 10))
        driver.tap("today.continue")
        let caption = driver.find("cardio.caption")
        XCTAssertTrue(caption.waitForExistence(timeout: 10), "Continue from Today opens the run")
        XCTAssertFalse(driver.find("workout.clock_total").exists, "the overview stays closed")
        XCTAssertFalse(driver.find("workout.continue").exists)
        XCTAssertTrue(driver.find("workout.overview").exists)
        assertStopwatchOnTheRight()
        driver.shot("18 cardio-only from today")
    }

    /// What the clock with `id` says, such as 75 for `1:15`.
    private func seconds(_ id: String) -> TimeInterval {
        driver.find(id).label.split(separator: ":").reduce(0) { $0 * 60 + (TimeInterval($1) ?? .nan) }
    }

    /// The workout clock sits on the trailing edge of the top bar, with or without a count.
    private func assertStopwatchOnTheRight() {
        let elapsed = driver.find("workout.elapsed")
        XCTAssertTrue(elapsed.waitForExistence(timeout: 10))
        let overview = driver.find("workout.overview")
        XCTAssertTrue(overview.exists)
        XCTAssertGreaterThan(elapsed.frame.minX, overview.frame.maxX)
        XCTAssertGreaterThan(elapsed.frame.minX, driver.app.frame.midX, "\(elapsed.frame)")
        XCTAssertEqual(elapsed.frame.maxX, driver.app.frame.maxX - 20, accuracy: 12,
                       "the stopwatch is right-aligned: \(elapsed.frame) in \(driver.app.frame)")
    }
}
