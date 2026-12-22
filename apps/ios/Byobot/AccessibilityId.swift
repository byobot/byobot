// Copyright The byobot Authors. Licensed under Apache-2.0.

import SwiftUI

/// Names for the controls and the lines a UI test or an agent looks up. Views use these; they don't write the strings.
enum AccessibilityId: String {
    case welcomeSample = "welcome.sample"
    case welcomeSignedIn = "welcome.signed_in"
    case welcomeTryAgain = "welcome.try_again"
    case welcomeSignOut = "welcome.sign_out"
    case welcomeProblem = "welcome.problem"
    case signInAddress = "sign_in.address"
    case signInButton = "sign_in.button"
    case signInProblem = "sign_in.problem"

    case todaySessionName = "today.session_name"
    case todayProgress = "today.progress"
    case todayNext = "today.next"
    case todayStart = "today.start"
    case todaySeeFirst = "today.see_first"
    case todayContinue = "today.continue"
    case todayContinueUnplanned = "today.continue_unplanned"
    case todayUnplanned = "today.unplanned"
    case todaySample = "today.sample"
    case todayEmpty = "today.empty"
    case todayPlanLine = "today.plan_line"

    case weekContinue = "week.continue"
    case weekEmpty = "week.empty"
    case weekSession = "week.session"
    case weekUnplanned = "week.unplanned"

    case progressMode = "progress.mode"
    case progressSide = "progress.side"
    case progressBodyMap = "progress.body_map"
    case progressEmpty = "progress.empty"
    case progressSession = "progress.session"
    case progressEffort = "progress.effort"
    case progressNotes = "progress.notes"
    case progressCardioEmpty = "progress.cardio_empty"

    case sessionLogged = "session.logged"
    case sessionUndo = "session.undo"
    case sessionLogElse = "session.log_else"
    case sessionFinish = "session.finish"
    case sessionFinishConfirm = "session.finish_confirm"
    case sessionStart = "session.start"
    case sessionBlocked = "session.blocked"

    case workoutCounts = "workout.counts"
    case workoutStart = "workout.start"
    case workoutExercise = "workout.exercise"
    case workoutSwap = "workout.swap"
    case workoutUndo = "workout.undo"
    case workoutFinish = "workout.finish"
    case workoutFocusName = "workout.focus_name"
    case workoutLastTime = "workout.last_time"
    case nudgeMinus = "workout.nudge.minus"
    case nudgePlus = "workout.nudge.plus"
    case workoutClock = "workout.clock"
    case workoutLogSet = "workout.log_set"
    case workoutRest = "workout.rest"
    case workoutRestAdd = "workout.rest_add"
    case workoutRestSkip = "workout.rest_skip"
    case workoutClockPhase = "workout.clock_phase"
    case workoutClockRemaining = "workout.clock_remaining"
    case workoutClockStop = "workout.clock_stop"
    case workoutMissing = "workout.missing"
    case workoutContinue = "workout.continue"
    case workoutAddExercise = "workout.add_exercise"
    case workoutAddDrill = "workout.add_drill"
    case workoutWarmUp = "workout.warm_up"
    case workoutDrill = "workout.drill"
    case workoutClockTotal = "workout.clock_total"
    case workoutOverview = "workout.overview"
    case workoutElapsed = "workout.elapsed"
    case workoutNext = "workout.next"
    case workoutPageTitle = "workout.page_title"
    case workoutSetRow = "workout.set_row"
    case workoutSetLabel = "workout.set_label"
    case workoutWeight = "workout.weight"
    case workoutReps = "workout.reps"
    case workoutTarget = "workout.target"
    case workoutEffort = "workout.effort"
    case workoutEffortInfo = "workout.effort_info"
    case workoutDoneEditing = "workout.done_editing"
    case workoutAddSet = "workout.add_set"
    case workoutAddWarmUpSet = "workout.add_warm_up_set"
    case workoutSkipWarmUp = "workout.skip_warm_up"
    case workoutTimer = "workout.timer"
    case workoutWarmUpSets = "workout.warm_up_sets"
    case swapAlternative = "swap.alternative"
    case swapBack = "swap.back"
    case swapNone = "swap.none"
    case swapCancel = "swap.cancel"
    case keypadKey = "keypad.key"
    case keypadDone = "keypad.done"
    case keypadCancel = "keypad.cancel"

    case addItem = "add.item"
    case addCancel = "add.cancel"
    case saveChangesQuestion = "save_changes.question"
    case saveChangesOnce = "save_changes.once"
    case saveChangesSave = "save_changes.save"


    case logActivity = "log.activity"
    case logActivityField = "log.activity_field"
    case logRound = "log.round"
    case logField = "log.field"
    case logAddMeasure = "log.add_measure"
    case logCustom = "log.custom"
    case logCustomAdd = "log.custom_add"
    case logSide = "log.side"
    case logNotes = "log.notes"
    case logWhen = "log.when"
    case logError = "log.error"
    case logCancel = "log.cancel"
    case logSave = "log.save"

    case summarySets = "summary.sets"
    case summaryTime = "summary.time"
    case summaryClose = "summary.close"
    case summarySkipped = "summary.skipped"
    case summaryExercise = "summary.exercise"

    case settingsOpen = "settings.open"
    case settingsAppearance = "settings.appearance"
    case settingsFigure = "settings.figure"
    case settingsEffortScale = "settings.effort_scale"
    case settingsSample = "settings.sample"
    case settingsLeaveDemo = "settings.leave_demo"
    case settingsConflict = "settings.conflict"
    case settingsEquipment = "settings.equipment"
    case settingsEquipmentEmpty = "settings.equipment_empty"
    case settingsHealth = "settings.health"
    case settingsHealthRead = "settings.health_read"
    case settingsSignedIn = "settings.signed_in"
    case settingsLastSynced = "settings.last_synced"
    case settingsSync = "settings.sync"
    case settingsProblem = "settings.problem"
    case settingsExport = "settings.export"
    case settingsSignOut = "settings.sign_out"
    case settingsSignOutConfirm = "settings.sign_out_confirm"
    case settingsExportUnsent = "settings.export_unsent"
    case settingsWhoop = "settings.whoop"
    case settingsWhoopConnected = "settings.whoop_connected"
    case settingsInvite = "settings.invite"

    case inviteName = "invite.name"
    case inviteSend = "invite.send"
    case inviteLink = "invite.link"
    case inviteShare = "invite.share"
    case inviteProblem = "invite.problem"
    case inviteDone = "invite.done"

    case conflictField = "conflict.field"
    case conflictKeep = "conflict.keep"
    case conflictRemoved = "conflict.removed"

    case gymMenu = "gym.menu"
    case gymAdd = "gym.add"
    case gymName = "gym.name"
    case gymAddConfirm = "gym.add_confirm"
    case gymCancel = "gym.cancel"

    case alertOk = "alert.ok"
    case alertMessage = "alert.message"
    case loadingLabel = "loading.label"

    /// `prefix.suffix`, with the suffix in lowercase and anything else turned into `_`.
    static func child(_ id: AccessibilityId, _ suffix: String) -> String {
        let cleaned = suffix.lowercased().map { ch -> Character in
            ch.isASCII && (ch.isLetter || ch.isNumber) ? ch : "_"
        }
        return "\(id.rawValue).\(String(cleaned))"
    }
}

extension View {
    func identifier(_ id: AccessibilityId) -> some View {
        accessibilityIdentifier(id.rawValue)
    }

    func identifier(_ id: String) -> some View {
        accessibilityIdentifier(id)
    }
}
