# Use the iPhone app

The byobot app is a workout tracker built around your logbook. You open today's session, log each set against the plan, swap an exercise for one that works the same muscles, and see what you lifted last time at the same gym. Plans your agent writes show up in the app, with its notes, and everything you log goes back to your server for your agent to see.

The app isn't on the App Store yet. Until it is, you can build it yourself with Xcode, as [the app's README](https://github.com/byobot/byobot/tree/main/apps/ios) describes.

## Sign in

The app keeps your logbook on a byobot server, so it needs one to sign in to: [your own](self-host.md), or one someone runs for you. Type the server's address, such as `byobot.example.com`, and sign in with your account's name and password. The phone then takes a copy of your logbook.

To look around before you sign in, choose **Look around with sample data**. It opens a sample plan and history kept apart from your own, and **Leave the demo** in Settings closes it.

## Logging and sync

Once you're signed in, the app logs offline too. It syncs over HTTPS when you open it, a few seconds after you log something, and now and then in the background. **Sync now** in Settings syncs right away.

Loads compare only with sets at the same gym, since the same weight can feel different on different equipment. Pick the gym you're at in Settings, along with the equipment it has, and swaps you have the equipment for come first.

If two devices, or you and your agent, change the same thing at once, the app shows both versions under **Conflicts** in Settings and lets you pick the one to keep.

## Apple Health

**Read from Apple Health** in Settings brings in body measurements, heart, activity, mobility, vitals, sleep and workouts. byobot never reads nutrition or cycle tracking. Where byobot also imports a device directly, such as WHOOP, that import wins over its copy in Apple Health.

## Server settings

- **Connect WHOOP** links your WHOOP account, if your server is set up for it. Your server then imports it every hour.
- **Invite someone**, for the server's admin, makes an account for another person and gives you a link to send them.
- **Export logbook** shares your whole logbook as a file. It holds the key that protects your logbook, so keep it private.
- **Sign out** removes the phone's copy of your logbook and ends the app's access to your server. If some changes haven't reached the server yet, the app tells you first.

The app's copy of your logbook isn't included in the phone's backups. Your server holds the copy that lasts.
