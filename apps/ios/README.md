# byobot for iPhone

The SwiftUI app. It logs workouts against your plan in the byobot core's store on the phone, and reads body measurements, heart, activity, mobility, vitals, sleep and workouts from Apple Health, but not nutrition or cycle tracking. The store is kept out of device backups. The app logs nothing until you sign in to a `byobot host` server and the phone takes a copy of its logbook. From then on it logs offline too and syncs over HTTPS: when you open the app, a few seconds after you log, and now and then in the background. Signing out ends the app's approval on the server, when it can reach it, and removes the phone's copy; it warns first when changes haven't reached the server. The account is in the phone's Keychain. After a reinstall the app forgets it, so you sign in again. Export logbook, under Server, shares the phone's whole logbook as a `byobot export` file.

`ByobotKit` is a thin Swift package over the core: one actor owns the store, off the main thread. `Byobot/` is the UI. `ByobotWidgets/` is the workout on the Lock Screen and in the Dynamic Island. Its buttons run in the app. It shares the package's `ByobotGlance` with the app and doesn't carry the core.

## Build and test

On a Mac with Xcode (the app targets iOS 17), once:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust; the repo pins its version
brew install xcodegen
```

Then, from the repository root:

```bash
cargo xtask ios                                 # builds the core for iPhone, the simulator and the Mac
(cd apps/ios/ByobotKit && swift test)
(cd apps/ios && xcodegen generate && open Byobot.xcodeproj)
```

Xcode rebuilds the core before each build. To run on a device, put your Apple developer team, and an app id of your own unless you publish byobot's, in `Support/Local.xcconfig`, which git ignores and `xcodegen generate` keeps:

```
DEVELOPMENT_TEAM = ABCDE12345
BYOBOT_BUNDLE_ID = com.example.byobot
```

A build for the people of one byobot server names it there too. The app then signs in to it without asking for an address, saves sign-in keys in the phone's password manager and opens its invites by itself. This needs a paid Apple developer account, and `BYOBOT_APP_ID` in that server's settings:

```
BYOBOT_SERVER = byobot.example.com
BYOBOT_ENTITLEMENTS = Support/Hosted.entitlements
```

HealthKit works with a free or paid Apple developer account. Xcode signs the widget with the same team, under your app id with `.widgets` after it.

## TestFlight

Build from a commit on main whose iPhone workflow run passed. With a paid account, pick Any iOS Device, then Product > Archive. In the Organizer, Distribute App > App Store Connect uploads it. A build uploaded as TestFlight Internal Only can never go to testers outside your team. `Byobot/PrivacyInfo.xcprivacy` declares what the app sends to your server and the system APIs it and its SQLite use. App Store Connect checks it on upload.

**Look around** on the first screen, or **Look around with sample data** in Settings, opens a sample plan and history in a store of its own, for App Review or a first look. **Leave** at the top of Settings closes it.

`feature_map.json` lists each screen, how to open it and the accessibility identifiers the views share with the UI tests (`Byobot/AccessibilityId.swift`). A debug build also accepts the launch arguments in that file, so a test or an agent can open signed out (`-byobot-fresh`), on the sample (`-byobot-sample`) or on a record two writers changed (`-byobot-sample-conflict`), and can add a made-up heart rate strap (`-byobot-sample-strap`). A release build ignores them.
