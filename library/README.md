# The activity library

The exercises byobot ships. Every store sees them as activities; an activity a user defines with the same id replaces the library's for them.

## Adding or fixing an exercise

One file per activity in `activities/`, named `<id>.json`, holding its activity payload (see `schema/v1/records.schema.json`). `example_curl.json`:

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

- Ids are lowercase with underscores, and never change or go away: plans and logged sets point at them.
- Muscles, load types, equipment and `movement_type` (`compound` or `isolation`) come from `vocabulary.json`. Add a new muscle there in sorted order. Add new equipment to its group, with the name the app shows.
- An exercise on a machine names it in `equipment`, such as `leg_press`. `machine` and `plate_loaded_machine` only say how it's loaded.
- No muscle is both main and synergist, no two exercises share a name, and empty lists are left out.
- Tag warmup drills and stretches `mobility`, so they're only swapped for each other. An exercise with no such tag is strength. Tag runs, rides, rows and other machine or outdoor endurance work `cardio`, with no `targets`: it adds no sets to any muscle. Tag one done a side at a time `unilateral`: its reps are each side's. Tag one that uses a single dumbbell or kettlebell, not a pair, `one_weight`.
- Only add ratings and notes that are your own work.

`cargo test -p byobot-core --test referee library` checks all of this. Then run `cargo xtask gen`, so the iPhone app ships the change.
