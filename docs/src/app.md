# Use the iPhone app

The byobot app is a workout tracker. Open today's session, log each set against the plan, swap an exercise for another that works the same muscles, and see what you lifted last time at the same gym. Plans your agent writes appear in the app with its notes, and each set you log goes back to your server, where your agent can see it.

The app isn't on the App Store yet. Until it is, you can build it yourself with Xcode, as [the app's README](https://github.com/byobot/byobot/tree/main/apps/ios) describes.

## Sign in

The app keeps your logbook on a byobot server, so you need one to sign in to: [your own](self-host.md), or one someone runs for you. Type the server's address, such as `byobot.example.com`, and sign in with your username and password. The phone then downloads a copy of your logbook.

To try the app before you sign in, choose **Look around with sample data**. It opens a sample plan and history, kept separate from your own. **Leave the demo** in Settings closes it.

## Logging and sync

Once you're signed in, you can log offline. The app syncs over HTTPS when you open it, a few seconds after you log something, and from time to time in the background. **Sync now** in Settings syncs right away.

The app compares a load only with sets at the same gym, because the same weight can feel different on different equipment. Pick your gym and its equipment in Settings, and swaps that use equipment you have are listed first.

If two devices, or you and your agent, change the same thing at once, the app shows both versions under **Conflicts** in Settings, and you pick the one to keep.

## Apple Health

**Read from Apple Health** in Settings imports body measurements, heart, activity, mobility, vitals, sleep and workouts. byobot never reads nutrition or cycle tracking. If byobot also imports a device directly, such as WHOOP, it uses that import instead of the device's copy in Apple Health.

## Server settings

- **Connect WHOOP** links your WHOOP account, if your server is set up for it. Your server then imports from WHOOP every hour.
- **Invite someone**, for the server's admin, makes an account for another person and gives you a link to send them.
- **Export logbook** shares your whole logbook as a file. It holds the key that protects your logbook, so keep it private.
- **Sign out** removes the phone's copy of your logbook and ends the app's access to your server. If some changes haven't reached the server yet, the app tells you first.

The phone's backups don't include the app's copy of your logbook. The copy that lasts is the one on your server.
