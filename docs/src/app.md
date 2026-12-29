# Use the iPhone app

The byobot app is a workout tracker. Open today's session and log each set against the plan. During a workout you can swap an exercise for another that works the same muscles or change the order. You can also see what you lifted last time at the same gym. You can make a plan in the app or have your agent write one. Each set you log goes back to your server where your agent can see it.

The app isn't on the App Store yet. For now you can build it yourself with Xcode as [the app's README](https://github.com/byobot/byobot/tree/main/apps/ios) describes.

## Join from an invite

Whoever runs your server sends you an invite. Its page has a button that takes you to the app and copies the invite on the way. Open the app and tap **Accept invite**. Your iPhone asks if byobot may paste it. You can also tap the link again once you have the app, or paste it yourself from **I have an invite**.

Pick a username. A green check means it's yours. Then tell the app what to call you, or skip it. A server that asks for your email uses it to reach you and never to sign you in.

Then you get your sign-in key. **Save key** puts it in your password manager. Where the app can't do that you copy the key and fill it back in, which shows that you have it. You need it to sign in on a new phone. Nobody can look it up for you.

The last page has what to set up first: your AI, the code from your email, Apple Health and WHOOP. Each is also in Settings. **Make your plan** goes on to [your first plan](#make-a-plan). **Later** goes to Today.

## Make a plan

**Make your plan** is on Today and on the Plan tab until you have a plan. **New plan** in the list of your plans makes another one the same way.

With [your AI connected](agents.md#through-your-server) the app first asks if you want to make the plan with it. **Make it with Claude** opens Claude with a message ready to send. The button names the AI you use. For an AI that the app can't hand a message to it copies the message for you to paste. Your AI asks what it needs to know and writes the plan. The plan opens in byobot by itself.

To make it yourself tap the days you train. Then tap a workout for each day. The app moves on to the next day by itself. It offers the workouts of the plan you follow and the ones you did lately. Before you have any there are a few simple ones. **Build your own** opens an empty workout to fill with exercises and cardio. The same workout can go on several days. Your AI stays one tap away at the bottom.

The plan then opens on its own page. The pencil beside its name renames it. **Start this plan** starts a first plan today. When you already follow a plan it asks when to start: today, next Monday or for next week alone.

## Sign in

The app keeps your logbook on a byobot server. Tap **Sign in** and fill in your username and sign-in key. For [a server of your own](self-host.md) type its address too (such as `byobot.example.com`). The phone then downloads a copy of your logbook.

To try the app before you sign in, tap **Look around**. It opens a sample plan and history that are kept separate from your own. **Leave** at the top of Settings closes it.

## Tabs

**Today** shows the session you're in or the next one planned. Each exercise is numbered. Exercises done as a superset share a pink band behind their numbers. **Start** at the bottom begins it. **Change** opens it to edit first. With nothing planned Today has a card for each workout you did in the last few weeks. The one you did longest ago is in front. Swipe for the next. Before you have your own there are a few simple ones to begin with.

**This Week** runs from Monday to Sunday. It counts the workouts and sets you've done against the plan and lists each day with what's planned. Hold a day to start it now, move it or skip it. That changes this week alone. **Back to plan** undoes it.

**Plan** shows the plan you follow and each day of its week. You do the same week [again and again](how-it-works.md#your-plan) until you change the plan or follow another one. Under it is the body with its sets per week. Tap a workout to change its exercises, sets, reps, effort and rest. There are no weights here because those change from week to week. Tap the days above its name to move it to others.

Tap the plan's name to see all your plans: the one you follow, the one that comes next and the rest. A plan opens on its own page, where you can change it before you start it. A plan you start for next week alone gives way to the one you had after that week.

**Progress** has a switch for strength and cardio. The line above the title picks how far back to look: 4 weeks, 3 months, 6 months or 1 year. Every number and chart on the page follows it.

Strength starts with the body, front and back. Each muscle is colored by its sets per week. A set counts in full for the muscles it mainly works and as half for the ones that help. Warmups don't count. Below it are the exercises you do most, each with your best set of the last four weeks and how that differs from where you were when the lookback began. Weights are only compared within one gym. **All exercises** has the rest, and tapping one shows its best set in every workout.

Cardio shows the three kinds you do most. A run, a ride or a row is one kind. So is each interval distance, like 800 m. Tap one to chart it. Intervals are drawn against the target you planned. Your time per week and your workouts are below. A run you logged without a distance has **Add distance** beside it.

Tap a workout to see what it came to. **Edit** on its page fixes a set.

Settings opens from the gear at the top right of each tab. **Gyms** lists your gyms. **Appearance** picks light, dark or auto. Auto follows your phone. **Body map** picks a man's or a woman's figure. **Effort** picks how you rate a set when you log it. **Connections** and **Account** are under them.

## The overview

Tap a workout to open its overview. The warmup drills come first, then each exercise and the cardio. Each exercise shows the weight to use. byobot works it out from [last time](how-it-works.md#your-plan), and an arrow marks one that goes up. Tap an exercise before you start to see its numbers and what you did last time. Tap a number to type a new one. The exercise's note is under its numbers. Drag an exercise to move it or swipe it to delete it. The arrows beside it swap it for another. **Exercise** and **Drill** add more. All of this works before you start and during the workout.

**Start** begins the workout. The clock at the top starts with the warmup. A session of only cardio goes straight to its first step. A cardio-only session started from Today opens on that step, and the overview stays a tap away. The workout clock sits at the right of the top bar.

One session can hold a run and lifts. The run is a page among the exercises. Drag it to do it first or last. After **Start**, a mixed session stays on the overview with the warmup clock until you start the first exercise.

## Start something else

**Start something else** on Today or This Week lists the workouts you can start. The ones your plan has in the week ahead are first, by day. Then come the ones you've done, newest first. Below them are cardio and every exercise, grouped by the muscles it works. The search finds a workout by its name or by an exercise in it. It also finds an exercise by its name. Search for **quads**, **legs** or **abs** to go to that group.

Tap a workout to see what's in it. **Start** opens it just like a planned session, with your last weights at that gym. Starting one of your plan's early counts for its day.

A workout your agent starts opens the same way, with the sets it has logged already in it.

**Build your own** lists only the exercises. Pick the ones you want and byobot names the workout by the muscles it works. The clock waits until you tap **Start**.

## Lifting

**Continue** opens a page for each exercise. Swipe up for the next one and down for the one before. Tap the marks at the right edge to jump to one. The grid button at the top goes back to the overview. A superset shares one page with a row for each round.

The set to do sits on a card. Tap the weight or the reps to type them, or use the buttons under them. A change carries to the sets after it. **Log set** then asks how the set felt: **Easy**, **Solid** or **Failure**. These save reps in reserve. Settings can switch them to RIR or RPE numbers. The rest starts by itself on that card, and **+30s** and **Skip rest** take the place of the effort choices. The app saves the rest you actually took.

Tap a logged set to fix it. Swipe a set to delete it. **Swap** lists exercises that work the same muscles, with the ones your gym has the equipment for first, and leaves out any already in the workout. The sets you've done stay the exercise you did them as. They keep a page of their own before the new one. **Warmup set** adds one before the working sets.

The button beside **Swap** opens the exercise's note. It's pink when there is one. You and your agent share the note. Your agent can say there how to do the exercise. You can change what it wrote or write your own. The note is there every week. If you both write one before the app syncs, the button turns amber and you pick the note to keep.

A set done one side at a time shows which side to do. The left and the right count as one set.

The last page shows what the workout came to. It comes by itself after the last set. The turtle acts out the total weight as something you can picture, such as an elephant or 10,000 basketballs. Both dumbbells of a pair count. A run goes past Titanics. The page lists each exercise beside the last time you did it and says what went up. It adds up everything you've ever lifted. The button at the top right shares a picture. With something left to do the page says how far you are and leads you back to it.

**Finish** ends the workout. If sets or cardio are still unfinished the app asks first: keep going, or finish anyway. If you did something your plan doesn't have, such as another exercise or one more set, the app lists it and asks whether to change the plan too. Weights are never part of that.

## Cardio

A run, a ride, a row or time on a machine has one page. Each step runs on a clock. A timed step counts down and ends by itself. A distance interval counts up until you tap **End interval**, and the app says whether you came in on target. The targets to hold sit under the clock. The steps you've done leave at the top until the last one to come is on screen. The step you're on then moves down to it. Scroll back to see any of them. The list returns when the next step or rest begins. The button beside the name opens the note for that step. The rest between intervals drains like a lifting rest, with **+30s** and **Skip rest** at the bottom. You can swipe to another page while the clock runs. A bar at the bottom shows the time and takes you back. Once the cardio is done, the button starts the next exercise. Pause and **Finish** goes to the last page.

The step also shows on your Lock Screen and in the Dynamic Island. You can pause, end an interval or skip a rest there without unlocking the phone. Lifting shows the set to do and the rest timer.

The app guides you and keeps time. It doesn't track distance or pace by GPS. Those come in afterward from Apple Health and WHOOP. The rest you take is saved as the time you actually rested.

A cardio is one exercise in the overview, with its warmup, its work and its cooldown under it. Tap a part for its numbers. A switch over them makes it a warmup, steady, intervals or a cooldown. Its length can be a time or a distance. **Part** adds another, which can be another activity, such as a walk before a run. Drag a part to move it within the cardio or swipe it to delete it.

**Swap** on the page or in the overview changes the part to another activity, or all the cardio left. The new one keeps the length but not the pace. If it's on another machine the clock waits for you to tap **Start**.

## Heart rate strap

**Heart rate strap** in Settings has **Connect a strap**. It finds a Bluetooth heart rate strap you're wearing. The app connects to it by itself when a workout starts. Your heart rate then shows at the top of each page. A run also shows your zone and the step's average. Zones are shares of the highest heart rate in your workouts of the last year. Each set and each step saves its average.

## Logging and sync

Once you're signed in you can log offline. The app syncs over HTTPS when you open it and a few seconds after you log something. It also syncs from time to time in the background. **Sync now** on the Account page in Settings syncs right away.

The app compares a load only with sets at the same gym because the same weight can feel different on different equipment. Your gyms are at the top of Settings. Tap the circle beside the one you're at.

Tap a gym to see its equipment. A check marks what it has. Tap a piece to check or uncheck it. A new gym starts with all the equipment byobot knows, so uncheck what yours doesn't have. **Hotel** and **Home** start with a few common items instead. Search for a piece byobot doesn't know and you can add it. **Add equipment** at the end of the list does the same. Swaps that use equipment your gym has are listed first. An exercise your gym lacks the equipment for is gray wherever you add one. Pick it and byobot asks whether to add the equipment to your gym.

When two devices change the same thing at once (or you and your agent do) the app shows both versions under **Conflicts** in Settings. You pick the one to keep.

## Apple Health

**Apple Health** in Settings has **Read Apple Health**. It imports body measurements, heart, activity, mobility, vitals, sleep and workouts. They go to the server you signed in to and are locked there with your sign-in key. byobot never reads nutrition or cycle tracking. Turn it off to stop reading. What was read stays in your logbook. If byobot also imports a device such as WHOOP directly, it uses that import instead of the device's copy in Apple Health.

## Your account

The **Account** row in Settings shows your username and when the app last synced. It opens the Account page.

- **Username** is what you sign in with.
- **Name** is what the app calls you. Clear it to go back to your username.
- **Email** is there if your server asks for one. Confirm it with the code the server sends you or change it.
- **Invite someone** lets the server's admin send an invite. **Send invite** opens the share sheet. They pick their own username. The page lists the invites nobody has used and who joined. **Cancel** ends one.
- **Server name** lets the admin name the server. The app then uses the name where it says "your server". Save an empty name to take it away.
- **New sign-in key** opens a page that gives you another key. Use it if you lost yours. The old key works for 7 more days. If someone else made the new one, sign in with the old key and choose **Keep this key**.
- **Sign out everywhere** signs out every phone and agent and gives you a new key. Use it if someone else may have your key or a phone of yours. It asks for your sign-in key first.
- **Export logbook** shares your whole logbook as a file. It holds the key that protects your logbook. Keep it private.
- **Sign out** removes the phone's copy of your logbook and ends the app's access to your server. The app tells you first if some changes haven't reached the server yet.
- **Delete account** deletes your account and its logbook from your server and this phone for good. You type your username first.

New sign-in key, Sign out everywhere, Restore from this phone and Delete account each ask for Face ID or Touch ID first.

If something is erased on your server the app asks before it erases the phone's copy too. If you didn't erase it choose **Restore from this phone**. Your server then takes the phone's copy of your logbook in place of its own. If another phone erased it, sign that phone out first.

**Restore from this phone** also shows on the Account page if your server's copy is damaged.

A logbook stays with one server. To use another server sign out first.

The phone's backups don't include the app's copy of your logbook. The copy that lasts is the one on your server.

## Connections

**Connections** in Settings shows what your account is connected to. Apple Health and the heart rate strap are there too.

- **WHOOP** is there if your server is set up for it. **Connect WHOOP** links your WHOOP account. Your server then imports from WHOOP when you or one of your agents connects and at most once an hour. **Disconnect WHOOP** ends that. What was imported stays in your logbook.
- **Your AI** shows the AI that reaches your logbook. It has the steps to connect Claude, ChatGPT, Gemini or another one.
- **Phones and apps** lists every phone and AI app signed in to your account. **Remove** signs one out. A phone you remove gets nothing new but the copy of your logbook on it stays there.

**Privacy policy** at the bottom of Settings opens [byobot's privacy page](privacy.md).
