# The activity library

The exercises and gym equipment byobot ships. The app uses them to list what a gym has, suggest swaps and count sets for each muscle. If you define an exercise with the same id as one here, yours replaces it for you.

If something you train with is missing, add it for everyone. You don't need to write any code. You need [Rust](https://rustup.rs) to run the checks. If you'd rather not send a pull request, [open an issue](https://github.com/byobot/byobot/issues/new) that names what's missing.

The library doesn't hold classes such as yoga or spin yet.

## Add an exercise

Add one file to `activities/` named `<id>.json`. The id is lowercase words joined by underscores. It never changes or goes away once it's in because plans and logged sets point at it. This is `example_curl.json`:

```json
{
  "name": "Example Curl",
  "load_type": "dumbbell",
  "movement_type": "isolation",
  "fatigue": 1,
  "resistance_curve": { "stretch": 1, "middle": 3, "contract": 1 },
  "targets": { "main": ["biceps"] }
}
```

Every exercise has a `name` and a `load_type`. Leave out any other field that has nothing in it.

| Field | What goes in it |
|---|---|
| `name` | What the app shows. No two exercises share one. |
| `load_type` | How it's loaded, from `load_types` in `vocabulary.json`. `machine` has a weight stack. `plate_loaded_machine` takes plates. |
| `equipment` | What it needs besides its load, from `equipment` in `vocabulary.json`. An exercise on a machine always names the machine. |
| `movement_type` | `compound` or `isolation`. |
| `fatigue` | How much it tires you, from 1 (a curl) to 4 (a deadlift). |
| `resistance_curve` | How hard it is with the muscle long (`stretch`), in the `middle` and short (`contract`), from 1 to 3. |
| `targets` | The muscles it works, from `muscles` in `vocabulary.json`. `main` ones do most of the work and `synergists` help. A muscle goes in one list only. Add a missing one in alphabetical order. |
| `tags` | `mobility` for warmup drills and stretches. `cardio` for runs, rides, rows and other endurance work. `unilateral` for one done a side at a time. Its reps are each side's. `one_weight` for one that uses a single dumbbell or kettlebell. |
| `default_metrics` | What to log, such as `duration` for a hold or `reps` for a drill. Lifts leave it out. |

Cardio has no `movement_type`, `fatigue`, `resistance_curve` or `targets`. Copy `activities/rower.json` to start one.

Ratings and notes must be your own work. Don't copy them from another app or site.

## Add equipment

1. Add it to the group it belongs to in `vocabulary.json`, with the name the app shows:

   ```json
   { "id": "example_curl_machine", "name": "Example curl machine" }
   ```

2. Add an exercise that uses it or change one that's here. Equipment that no exercise needs fails the checks.

   ```json
   "load_type": "machine",
   "equipment": ["example_curl_machine"],
   ```

## Check it and send it

```bash
cargo test -p byobot-core --test referee library
```

Then look at your exercise as byobot lists it. `--home` keeps this apart from your own logbook:

```bash
cargo run -p byobot -- list activity --muscle biceps --detail brief --home /tmp/byobot-example
```

Paste its entry under **Proof** in your pull request. [`CONTRIBUTING.md`](../CONTRIBUTING.md) says how to send one.
