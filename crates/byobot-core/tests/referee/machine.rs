//! Random histories on the logbook, checked against the model at every step.
//!
//! Three replicas author every command the core has, import source revisions and deletions, write as a newer
//! install, upgrade, and sync random subsets in shuffled order with duplicates. After each step every replica matches
//! the model; a rebuild, a shuffled replay of its log into a fresh store and an erase are checked as they happen; at
//! the end everything is delivered everywhere, every conflict is resolved, overlays' too, and all replicas agree.

use std::collections::{BTreeMap, BTreeSet};

use byobot_model::{Choice, Op as WriteOp, Source, ZONES, time};
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::scenarios::{Rng, health_workout, whoop_workout};
use crate::world::{AGENT, HUMAN, Intent, World, assert_same, day, ms, rid, snapshot};

const REPLICAS: [&str; 3] = ["laptop", "phone", "tablet"];
const ACTIVITIES: [&str; 2] = ["x.row", "x.squat"];
const EFFORTS: [&str; 3] = ["e1", "e2", "e3"];
const SESSIONS: [&str; 2] = ["s1", "s2"];
const WORKOUTS: [&str; 2] = ["9a1b0000-0000-4000-8000-0000000000a1", "9a1b0000-0000-4000-8000-0000000000a2"];
const HEALTH: [&str; 2] = ["h1", "h2"];
const OBSERVATIONS: [&str; 2] = ["o1", "o2"];
/// Records the machine edits, removes and erases.
const EDITABLE: [(&str, &str); 12] = [
    ("effort", "e1"),
    ("effort", "e2"),
    ("effort", "e3"),
    ("session", "s1"),
    ("session", "s2"),
    ("activity", "x.row"),
    ("location", "example_gym"),
    ("plan", "p1"),
    ("planned_session", "ps1"),
    ("observation", "o1"),
    ("setting", "home_zone"),
    ("setting", "source_priority"),
];
/// The orders sources win in, as a person might set them.
const PRIORITIES: [&str; 4] = [
    r#"{"default": ["apple_health", "whoop"]}"#,
    r#"{"default": ["whoop"], "codes": {"distance": ["apple_health"]}}"#,
    r#"{"default": ["whoop", "apple_health"], "codes": {"heart_rate": ["apple_health"], "duration": ["apple_health"]}}"#,
    r#"{"default": ["garmin"]}"#,
];
/// Weeks a plan has: each workout's name, its first exercise and its gym.
const WEEKS: [&[(&str, &str, Option<&str>)]; 5] = [
    &[],
    &[("Lower", "x.squat", None)],
    &[("Upper", "x.row", None), ("Lower", "x.squat", None)],
    &[("Lower", "x.row", Some("example_gym")), ("Upper", "x.row", None)],
    &[("Lower", "x.squat", None), ("Lower", "x.row", None), ("Legs", "x.squat", None)],
];
/// UTC offsets devices are in, in minutes.
const OFFSETS: [i32; 5] = [0, -300, 330, 540, -420];
/// Years a clock jumps ahead; the last lands in 2199, below the 2200 ceiling.
const JUMPS: [i64; 3] = [1, 60, 173];
const VARIANTS: [&str; 3] = ["unknown_kind", "newer_version", "extra_field"];

#[derive(Debug, Clone)]
pub enum Step {
    LogEffort {
        r: usize,
        e: usize,
        reps: i64,
        activity: usize,
        session: Option<usize>,
        at: i64,
    },
    LogSession {
        r: usize,
        s: usize,
        at: i64,
        inline: bool,
        planned: bool,
        open: bool,
    },
    LogObservation {
        r: usize,
        o: usize,
        value: i64,
        pounds: bool,
        at: i64,
    },
    /// Set the home zone, which times written without an offset, or in UTC, are written in.
    HomeZone {
        r: usize,
        zone: usize,
    },
    SourcePriority {
        r: usize,
        pick: usize,
    },
    DefineLocation {
        r: usize,
        gym: bool,
    },
    DefinePlan {
        r: usize,
        week: usize,
        again: bool,
    },
    PlanSession {
        r: usize,
        swap: bool,
        rounds: i64,
        again: bool,
    },
    /// Change a field, also write a note, or take fields away with nulls.
    Edit {
        r: usize,
        which: usize,
        reps: i64,
        how: usize,
    },
    Remove {
        r: usize,
        which: usize,
    },
    Undo {
        r: usize,
        pick: usize,
    },
    /// The same record edited on two or three replicas before they hear of each other.
    EditOnSeveral {
        which: usize,
        sides: usize,
        reps: i64,
    },
    Resolve {
        r: usize,
        pick: usize,
        choice: usize,
    },
    Erase {
        r: usize,
        pick: usize,
    },
    ImportWhoop {
        r: usize,
        w: usize,
        revision: i64,
        at: i64,
    },
    ImportHealth {
        r: usize,
        h: usize,
        distance: i64,
        at: i64,
        delete: bool,
        stamped: bool,
    },
    CorrectImport {
        r: usize,
        w: usize,
        distance: Option<i64>,
    },
    ExcludeImport {
        r: usize,
        w: usize,
    },
    /// Two replicas holding one workout correct (by a distance) or exclude it before they hear of each other.
    OverlayOnTwo {
        w: usize,
        sides: [Option<i64>; 2],
    },
    SameAs {
        r: usize,
        w: usize,
        s: usize,
    },
    EraseSource {
        r: usize,
        w: usize,
    },
    WriteAsNewer {
        r: usize,
        variant: usize,
        pick: usize,
    },
    Upgrade {
        r: usize,
    },
    Sync {
        src: usize,
        dst: usize,
        seed: u64,
        share: usize,
        dupes: usize,
    },
    /// Set the replica's clock hours off or years ahead, in a UTC offset, and whether its person writes times
    /// without one.
    Skew {
        r: usize,
        hours: i64,
        years: Option<usize>,
        offset: usize,
        local: bool,
    },
    Rebuild {
        r: usize,
    },
    Replay {
        r: usize,
        seed: u64,
    },
}

use Step::*;

fn step() -> impl Strategy<Value = Step> {
    let r = || 0..3usize;
    prop_oneof![
        (r(), 0..3usize, 1..10i64, 0..2usize, prop::option::of(0..2usize), 0..7i64)
            .prop_map(|(r, e, reps, activity, session, at)| LogEffort { r, e, reps, activity, session, at }),
        (r(), 0..2usize, 0..7i64, any::<bool>(), any::<bool>(), prop::bool::weighted(0.2))
            .prop_map(|(r, s, at, inline, planned, open)| LogSession { r, s, at, inline, planned, open }),
        (r(), 0..2usize, 40..120i64, any::<bool>(), 0..7i64).prop_map(|(r, o, value, pounds, at)| LogObservation {
            r,
            o,
            value,
            pounds,
            at
        }),
        (r(), 0..ZONES.len()).prop_map(|(r, zone)| HomeZone { r, zone }),
        (r(), 0..PRIORITIES.len()).prop_map(|(r, pick)| SourcePriority { r, pick }),
        (r(), any::<bool>()).prop_map(|(r, gym)| DefineLocation { r, gym }),
        (r(), 0..WEEKS.len(), any::<bool>()).prop_map(|(r, week, again)| DefinePlan { r, week, again }),
        (r(), any::<bool>(), 1..5i64, any::<bool>()).prop_map(|(r, swap, rounds, again)| PlanSession {
            r,
            swap,
            rounds,
            again
        }),
        (r(), 0..EDITABLE.len(), 1..10i64, 0..3usize).prop_map(|(r, which, reps, how)| Edit { r, which, reps, how }),
        (r(), 0..EDITABLE.len()).prop_map(|(r, which)| Remove { r, which }),
        (r(), 0..51usize).prop_map(|(r, pick)| Undo { r, pick }),
        (0..5usize, 2..4usize, 1..10i64).prop_map(|(which, sides, reps)| EditOnSeveral { which, sides, reps }),
        (r(), 0..51usize, 0..5usize).prop_map(|(r, pick, choice)| Resolve { r, pick, choice }),
        (r(), 0..51usize).prop_map(|(r, pick)| Erase { r, pick }),
        (r(), 0..2usize, 0..4i64, 0..7i64).prop_map(|(r, w, revision, at)| ImportWhoop { r, w, revision, at }),
        (r(), 0..2usize, 1..10i64, 0..7i64, any::<bool>(), any::<bool>())
            .prop_map(|(r, h, distance, at, delete, stamped)| ImportHealth { r, h, distance, at, delete, stamped }),
        (r(), 0..2usize, prop::option::of(1..21i64)).prop_map(|(r, w, distance)| CorrectImport { r, w, distance }),
        (r(), 0..2usize).prop_map(|(r, w)| ExcludeImport { r, w }),
        (0..2usize, [prop::option::weighted(0.8, 1..4i64), prop::option::weighted(0.8, 1..4i64)])
            .prop_map(|(w, sides)| OverlayOnTwo { w, sides }),
        (r(), 0..2usize, 0..2usize).prop_map(|(r, w, s)| SameAs { r, w, s }),
        (r(), 0..2usize).prop_map(|(r, w)| EraseSource { r, w }),
        (r(), 0..3usize, 0..51usize).prop_map(|(r, variant, pick)| WriteAsNewer { r, variant, pick }),
        r().prop_map(|r| Upgrade { r }),
        (r(), r(), any::<u64>(), 1..5usize, 0..4usize).prop_map(|(src, dst, seed, share, dupes)| Sync {
            src,
            dst,
            seed,
            share,
            dupes
        }),
        (r(), -72..73i64, prop::option::weighted(0.1, 0..JUMPS.len()), 0..OFFSETS.len(), any::<bool>())
            .prop_map(|(r, hours, years, offset, local)| Skew { r, hours, years, offset, local }),
        r().prop_map(|r| Rebuild { r }),
        (r(), any::<u64>()).prop_map(|(r, seed)| Replay { r, seed }),
    ]
}

fn key(kind: &str, id: &str) -> String {
    format!("{kind}/{}", rid(kind, id))
}

fn link(kind: &str, id: &str) -> Value {
    json!({"kind": kind, "id": rid(kind, id)})
}

fn log(kind: &str, id: &str, payload: Value) -> (String, String, Value) {
    (kind.into(), rid(kind, id), payload)
}

fn priority(pick: usize) -> Value {
    serde_json::from_str(PRIORITIES[pick % PRIORITIES.len()]).unwrap()
}

pub struct Machine {
    pub w: World,
    /// Text written into each record, to look for once it is erased.
    marks: BTreeMap<String, BTreeSet<String>>,
    /// Which replicas' people write times without an offset.
    local: [bool; 3],
}

impl Default for Machine {
    fn default() -> Self {
        Machine::new()
    }
}

impl Machine {
    pub fn new() -> Machine {
        let mut w = World::new();
        for name in REPLICAS {
            w.replica(name);
        }
        for a in ACTIVITIES {
            w.author("laptop", Intent::Log(vec![log("activity", a, json!({"name": a}))]));
        }
        for name in &REPLICAS[1..] {
            w.sync("laptop", name);
        }
        Machine { w, marks: BTreeMap::new(), local: [false; 3] }
    }

    fn mark(&mut self, record: &str) -> String {
        let mark = format!("zq-mark-{}-zq", self.marks.values().map(BTreeSet::len).sum::<usize>());
        self.marks.entry(record.into()).or_default().insert(mark.clone());
        mark
    }

    /// `day(n, hour, minute)` as replica `r`'s person writes it: in its clock's offset, or without an offset where
    /// they do and the replica has a home zone to read it in.
    fn when(&self, r: usize, n: i64, hour: i64, minute: i64) -> String {
        let (rep, utc) = (&self.w.replicas[REPLICAS[r]], day(n, hour, minute));
        if self.local[r] && rep.shadow.fields(&key("setting", "home_zone")).is_some() {
            return utc.trim_end_matches('Z').to_string();
        }
        time::format(ms(&utc) * 1000, rep.clock.offset_minutes)
    }

    fn author(&mut self, r: usize, intent: Intent) -> usize {
        self.author_as(r, intent, HUMAN)
    }

    fn author_as(&mut self, r: usize, intent: Intent, actor: &str) -> usize {
        self.w.tick(60);
        self.w.author_as(REPLICAS[r], intent, actor)
    }

    fn deliver(&mut self, name: &str, changes: &[usize]) {
        let outcomes = self.w.deliver(name, changes);
        assert!(!outcomes.contains(&"rejected"), "{name} rejected a delivery: {outcomes:?}");
    }

    pub fn check(&self) {
        self.w.check_all();
    }

    fn no_erased_bytes(&mut self, name: &str) {
        let gone = self.w.replicas[name].shadow.gone().clone();
        let kept: BTreeSet<&String> =
            self.marks.iter().filter(|(r, _)| !gone.contains(*r)).flat_map(|(_, m)| m).collect();
        let marks: Vec<String> = gone
            .iter()
            .flat_map(|r| self.marks.get(r).into_iter().flatten())
            .filter(|m| !kept.contains(m))
            .cloned()
            .collect();
        if marks.is_empty() {
            return;
        }
        let found = String::from_utf8_lossy(&self.w.held_bytes(name)).into_owned();
        let left: Vec<&String> = marks.iter().filter(|m| found.contains(m.as_str())).collect();
        assert!(left.is_empty(), "{name} still holds erased text: {left:?}");
    }

    /// Erases a held record, and erases again to take an overlay the first erase had not seen.
    fn erasable(&self, r: usize, record: &str) -> bool {
        let shadow = &self.w.replicas[REPLICAS[r]].shadow;
        if shadow.held(record).next().is_none() {
            return false;
        }
        if !shadow.gone().contains(record) {
            return true;
        }
        let Some(("source_record", target)) = record.split_once('/') else { return false };
        shadow.writes().any(|w| {
            w.kind == "overlay"
                && w.content["target"] == target
                && !shadow.gone().contains(&format!("overlay/{}", w.rid))
        })
    }

    /// The conflicts on records this machine names, overlays included; a newer install's copies are left alone.
    fn resolvable(&self, name: &str) -> Vec<(String, usize)> {
        let shadow = &self.w.replicas[name].shadow;
        let overlays = WORKOUTS.iter().flat_map(|w| {
            let target = Source::new("whoop", "workout", w).rid();
            ["correct", "exclude", "same_as"].map(|effect| format!("overlay/{effect}:{target}"))
        });
        let named = EDITABLE.iter().map(|(k, i)| key(k, i)).chain(overlays);
        named.map(|r| (shadow.versions(&r).len(), r)).filter(|(n, _)| *n > 1).map(|(n, r)| (r, n)).collect()
    }

    /// Log the setting, or edit it if the replica has it.
    fn set(&mut self, r: usize, id: &str, value: Value) {
        let value = json!({"value": value});
        let intent = if self.w.replicas[REPLICAS[r]].shadow.fields(&key("setting", id)).is_some() {
            Intent::Edit("setting".into(), id.into(), value)
        } else {
            Intent::Log(vec![log("setting", id, value)])
        };
        self.author(r, intent);
    }

    fn resolve(&mut self, r: usize, record: &str, choice: Choice) {
        let (kind, id) = record.split_once('/').unwrap();
        self.author(r, Intent::Resolve(kind.into(), id.into(), choice));
    }

    /// A version of the conflict written anew, as a person combining them would: with new notes, a plan's or planned
    /// session's parts left without ids and a planned session's first exercise swapped.
    fn combined(&mut self, r: usize, record: &str) -> Choice {
        let versions = self.w.replicas[REPLICAS[r]].shadow.versions(record);
        let Some(mut p) = versions.into_iter().find(|v| v.get("_removed").is_none()) else { return Choice::Remove };
        let kind = record.split('/').next().unwrap();
        fn without_ids(part: &mut Value) {
            part.as_object_mut().unwrap().remove("id");
            for list in ["workouts", "blocks", "efforts"] {
                part.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten().for_each(without_ids);
            }
        }
        if kind == "plan" || kind == "planned_session" {
            without_ids(&mut p);
        }
        if let Some(a) = p.pointer_mut("/blocks/0/efforts/0/activity_id") {
            *a = if a == "x.row" { "x.squat" } else { "x.row" }.into();
        }
        if kind != "setting" {
            p["notes"] = self.mark(record).into();
        }
        Choice::Payload(p)
    }

    fn exchange(&mut self, from: &[&str], to: &[&str]) {
        for src in from {
            for dst in to {
                if src != dst {
                    let missing = self.w.missing(src, dst);
                    self.deliver(dst, &missing);
                }
            }
        }
    }

    fn settle(&mut self, rng: &mut Rng) {
        for name in REPLICAS {
            let mut todo: Vec<usize> =
                (0..self.w.changes.len()).filter(|c| !self.w.replicas[name].held.contains(c)).collect();
            rng.shuffle(&mut todo);
            self.deliver(name, &todo);
        }
    }

    fn agree(&mut self) {
        let (first, tables) = (self.w.snapshot(REPLICAS[0]), self.w.derived(REPLICAS[0]));
        for name in REPLICAS {
            self.w.check(name);
            assert_same(&self.w.snapshot(name), &first, name);
            assert_eq!(self.w.derived(name), tables, "{name} and {} derive different tables", REPLICAS[0]);
            self.no_erased_bytes(name);
        }
    }

    /// Deliver everything everywhere, upgrade, resolve every conflict left, and agree.
    pub fn finish(&mut self) {
        self.settle(&mut Rng(0));
        for name in REPLICAS {
            self.w.upgrade(name, 2);
        }
        self.agree();
        let mut rng = Rng(1);
        for (record, n) in self.resolvable(REPLICAS[0]) {
            let pick = rng.below(n + 1);
            let r = rng.below(REPLICAS.len());
            self.resolve(r, &record, if pick == n { Choice::Remove } else { Choice::Version(pick) });
            self.w.check(REPLICAS[r]);
        }
        self.settle(&mut Rng(2));
        self.agree();
    }

    pub fn run(&mut self, s: &Step) {
        match *s {
            LogEffort { r, e, reps, activity, session, at } => {
                let notes = self.mark(&key("effort", EFFORTS[e]));
                let mut payload = json!({"activity_id": ACTIVITIES[activity], "time": {"start": self.when(r, at, 10, 0)},
                    "metrics": {"reps": {"value": reps}}, "notes": notes});
                if let Some(s) = session {
                    payload["links"] = json!({"part_of": link("session", SESSIONS[s])});
                }
                self.author(r, Intent::Log(vec![log("effort", EFFORTS[e], payload)]));
            }
            LogSession { r, s, at, inline, planned, open } => {
                let (id, minute) = (SESSIONS[s], s as i64 * 5);
                let notes = self.mark(&key("session", id));
                let start = self.when(r, at, 10, minute);
                let mut payload =
                    json!({"time": {"start": start, "end": self.when(r, at, 11, minute)}, "notes": notes});
                if open {
                    payload["time"].as_object_mut().unwrap().remove("end");
                }
                if planned {
                    payload["links"] = json!({"answers": link("planned_session", "ps1")});
                }
                let mut records = vec![log("session", id, payload)];
                if inline {
                    let e = format!("{id}x");
                    let notes = self.mark(&key("effort", &e));
                    records.push(log(
                        "effort",
                        &e,
                        json!({"activity_id": "x.row", "time": {"start": start},
                        "notes": notes, "links": {"part_of": link("session", id)}}),
                    ));
                }
                self.author(r, Intent::Log(records));
            }
            LogObservation { r, o, value, pounds, at } => {
                let id = OBSERVATIONS[o];
                let notes = self.mark(&key("observation", id));
                let unit = if pounds { "[lb_av]" } else { "kg" };
                let payload = json!({"code": "body_mass", "value": value, "unit": unit, "modality": "self_reported",
                    "time": {"start": self.when(r, at, 7, 0)}, "notes": notes});
                self.author(r, Intent::Log(vec![log("observation", id, payload)]));
            }
            HomeZone { r, zone } => self.set(r, "home_zone", json!(ZONES[zone].0)),
            SourcePriority { r, pick } => self.set(r, "source_priority", priority(pick)),
            DefineLocation { r, gym } => {
                let name = if gym { "Gym" } else { "Home" };
                self.author(r, Intent::Log(vec![log("location", "example_gym", json!({"name": name}))]));
            }
            DefinePlan { r, week, again } => {
                let notes = self.mark(&key("plan", "p1"));
                let workouts: Vec<Value> = WEEKS[week]
                    .iter()
                    .map(|(name, activity, location)| {
                        let mut workout = json!({"name": name, "days": ["monday"],
                            "blocks": [{"efforts": [{"activity_id": activity}]}, {"efforts": [{"activity_id": "x.row"}]}]});
                        if let Some(location) = location {
                            workout["location_id"] = rid("location", location).into();
                        }
                        if week % 2 == 1 && !again {
                            workout["id"] = format!("w.{name}").into();
                        }
                        workout
                    })
                    .collect();
                let payload = json!({"name": "Strength", "notes": notes, "workouts": workouts});
                let intent = if again {
                    Intent::Edit("plan".into(), rid("plan", "p1"), payload)
                } else {
                    Intent::Log(vec![log("plan", "p1", payload)])
                };
                self.author_as(r, intent, AGENT);
            }
            PlanSession { r, swap, rounds, again } => {
                let first = if swap { "x.squat" } else { "x.row" };
                let blocks = [(rounds, first), (3, "x.row")];
                let ids = !again;
                let blocks: Vec<Value> = blocks
                    .iter()
                    .enumerate()
                    .map(|(i, (rounds, activity))| {
                        let mut effort = json!({"activity_id": activity});
                        let mut block = json!({"rounds": rounds});
                        if ids {
                            effort["id"] = format!("pe{i}").into();
                            block["id"] = format!("b{i}").into();
                        }
                        block["efforts"] = json!([effort]);
                        block
                    })
                    .collect();
                let payload = json!({"time": {"start": self.when(r, 3, 0, 0), "end": self.when(r, 4, 0, 0)}, "name": "Legs", "blocks": blocks,
                    "links": {"part_of": link("plan", "p1")}});
                let intent = if again {
                    Intent::Replan(rid("planned_session", "ps1"), payload)
                } else {
                    Intent::Log(vec![log("planned_session", "ps1", payload)])
                };
                self.author_as(r, intent, AGENT);
            }
            Edit { r, which, reps, how: 2 } => {
                let (kind, id) = EDITABLE[which];
                let patch = match kind {
                    "effort" => json!({"links": null, "notes": null}),
                    "session" => json!({"time": {"end": null}, "notes": null}),
                    "planned_session" => json!({"links": null}),
                    "setting" if id == "home_zone" => json!({"value": ZONES[reps as usize % ZONES.len()].0}),
                    "setting" => json!({"value": {"codes": null}}),
                    _ => json!({"notes": null}),
                };
                self.author(r, Intent::Edit(kind.into(), rid(kind, id), patch));
            }
            Edit { r, which, reps, how } => {
                let (kind, id) = EDITABLE[which];
                let mut patch = match kind {
                    "effort" => json!({"metrics": {"reps": {"value": reps}}}),
                    "activity" | "location" | "planned_session" => json!({"name": format!("name {reps}")}),
                    "observation" => json!({"value": reps * 10}),
                    "setting" if id == "home_zone" => json!({"value": ZONES[reps as usize % ZONES.len()].0}),
                    "setting" => json!({"value": priority(reps as usize)}),
                    _ => json!({}),
                };
                if kind != "setting" && (how == 1 || patch == json!({})) {
                    patch["notes"] = self.mark(&key(kind, id)).into();
                }
                self.author(r, Intent::Edit(kind.into(), rid(kind, id), patch));
            }
            Remove { r, which } => {
                let (kind, id) = EDITABLE[which];
                self.author(r, Intent::Remove(kind.into(), rid(kind, id)));
            }
            Undo { r, pick } => {
                let name = REPLICAS[r];
                let held: Vec<usize> = self.w.replicas[name]
                    .held
                    .iter()
                    .copied()
                    .filter(|&c| {
                        let c = &self.w.changes[c];
                        !c.events.is_empty()
                            && c.writes.len() == c.events.len()
                            && c.writes
                                .iter()
                                .all(|w| w.kind != "source_record" && matches!(w.op, WriteOp::Put | WriteOp::Retract))
                            && c.events.iter().all(|e| e["record"]["kind"] != "meal")
                    })
                    .collect();
                if !held.is_empty() {
                    let target = held[held.len() - 1 - pick % held.len().min(6)];
                    self.author(r, Intent::Undo(target));
                }
            }
            EditOnSeveral { which, sides, reps } => {
                let (kind, id) = EDITABLE[which];
                let notes = self.mark(&key(kind, id));
                let payload = if kind == "effort" {
                    json!({"activity_id": "x.row", "time": {"start": self.when(0, 1, 10, 0)}, "notes": notes})
                } else {
                    json!({"time": {"start": self.when(0, 1, 10, 30), "end": self.when(0, 1, 11, 30)}, "notes": notes})
                };
                self.author(0, Intent::Log(vec![log(kind, id, payload)]));
                let names = &REPLICAS[..sides];
                self.exchange(&names[..1], names);
                for i in 0..sides {
                    let mut patch = json!({"notes": self.mark(&key(kind, id))});
                    if kind == "effort" {
                        patch["metrics"] = json!({"reps": {"value": reps + i as i64}});
                    }
                    self.author(i, Intent::Edit(kind.into(), rid(kind, id), patch));
                }
                self.exchange(names, names);
            }
            Resolve { r, pick, choice } => {
                let shown = self.resolvable(REPLICAS[r]);
                if shown.is_empty() {
                    return;
                }
                let (record, n) = shown[pick % shown.len()].clone();
                let choice = match choice {
                    3 => Choice::Remove,
                    4 => self.combined(r, &record),
                    c => Choice::Version(c % n),
                };
                self.resolve(r, &record, choice);
            }
            Erase { r, pick } => {
                let held: Vec<(&str, &str)> =
                    EDITABLE.iter().copied().filter(|(k, i)| self.erasable(r, &key(k, i))).collect();
                if held.is_empty() {
                    return;
                }
                let (kind, id) = held[pick % held.len()];
                self.author(r, Intent::Erase(kind.into(), rid(kind, id)));
                self.no_erased_bytes(REPLICAS[r]);
            }
            ImportWhoop { r, w, revision, at } => {
                let minute = w as i64 * 2;
                let (start, end) = (day(at, 10, 2 + minute), day(at, 10, 58 + minute));
                let workout =
                    whoop_workout(WORKOUTS[w], &start, &end, &day(at, 12, revision), 10.0 + revision as f64, None);
                self.w.tick(60);
                self.w.ingest(REPLICAS[r], "whoop", &[("workout", WORKOUTS[w], workout)], &[]);
            }
            ImportHealth { r, h, distance, at, delete, stamped } => {
                self.w.tick(60);
                let id = HEALTH[h];
                if delete {
                    self.w.ingest(REPLICAS[r], "apple_health", &[], &[("workout", id)]);
                    return;
                }
                let minute = (h as i64 + 1) * 2;
                let mut sample =
                    health_workout(id, &day(at, 10, minute - 1), &day(at, 10, 57 + minute), distance as f64 * 1000.0);
                if stamped {
                    // A changed sample says when; one that doesn't is ordered by what it says.
                    sample["raw"]["modified_at"] = day(at, 12, distance).into();
                }
                self.w.ingest(REPLICAS[r], "apple_health", &[("workout", id, sample)], &[]);
            }
            CorrectImport { r, w, distance } => {
                let distance = distance.map_or(Value::Null, |d| json!({"value": d * 1000, "unit": "m"}));
                let s = Source::new("whoop", "workout", WORKOUTS[w]);
                self.author(r, Intent::Correct(s, json!({"metrics": {"distance": distance}})));
            }
            ExcludeImport { r, w } => {
                self.author(r, Intent::Exclude(Source::new("whoop", "workout", WORKOUTS[w])));
            }
            OverlayOnTwo { w, sides } => {
                let s = Source::new("whoop", "workout", WORKOUTS[w]);
                if self.w.replicas[REPLICAS[0]].shadow.held(&format!("source_record/{}", s.rid())).next().is_none() {
                    self.run(&ImportWhoop { r: 0, w, revision: 0, at: 0 });
                }
                let names = &REPLICAS[..2];
                self.exchange(&names[..1], names);
                for (r, side) in sides.into_iter().enumerate() {
                    self.run(&match side {
                        Some(distance) => CorrectImport { r, w, distance: Some(distance) },
                        None => ExcludeImport { r, w },
                    });
                }
                self.exchange(names, names);
            }
            SameAs { r, w, s } => {
                let source = Source::new("whoop", "workout", WORKOUTS[w]);
                self.author(r, Intent::SameAs(source, rid("session", SESSIONS[s])));
            }
            EraseSource { r, w } => {
                let s = Source::new("whoop", "workout", WORKOUTS[w]);
                if self.erasable(r, &format!("source_record/{}", s.rid())) {
                    self.author(r, Intent::EraseSource(s));
                }
            }
            WriteAsNewer { r, variant, pick } => {
                let name = REPLICAS[r];
                let made: BTreeSet<&str> = self
                    .w
                    .changes
                    .iter()
                    .filter_map(|c| c.writes.first())
                    .filter(|w| w.id.contains('~'))
                    .map(|w| w.id.as_str())
                    .collect();
                let logs: Vec<usize> = self.w.replicas[name]
                    .held
                    .iter()
                    .copied()
                    .filter(|&c| {
                        let c = &self.w.changes[c];
                        let [event] = c.events.as_slice() else { return false };
                        let Some(w) = c.writes.first() else { return false };
                        w.kind == "effort"
                            && w.op == WriteOp::Put
                            && !w.id.contains('~')
                            && event["record"]["kind"] == "effort"
                            && !made.iter().any(|m| m.starts_with(&format!("{}~", w.id)))
                    })
                    .collect();
                if logs.is_empty() {
                    return;
                }
                let change = self.w.newer(logs[pick % logs.len()], VARIANTS[variant]);
                if VARIANTS[variant] == "unknown_kind" {
                    // The copy is another record holding the same notes.
                    let rid = self.w.changes[change].writes[0].rid.clone();
                    let same = self.marks.get(&format!("effort/{rid}")).cloned().unwrap_or_default();
                    self.marks.entry(format!("meal/{rid}")).or_default().extend(same);
                }
                self.deliver(name, &[change]);
            }
            Upgrade { r } => self.w.upgrade(REPLICAS[r], 2),
            Sync { src, dst, seed, share, dupes } => {
                if src == dst {
                    return;
                }
                let mut rng = Rng(seed);
                let mut missing = self.w.missing(REPLICAS[src], REPLICAS[dst]);
                rng.shuffle(&mut missing);
                missing.truncate(if share < 4 { missing.len() * share / 4 } else { missing.len() });
                let held: Vec<usize> = self.w.replicas[REPLICAS[dst]].held.iter().copied().collect();
                if !held.is_empty() {
                    missing.extend((0..dupes).map(|_| held[rng.below(held.len())]));
                }
                rng.shuffle(&mut missing);
                self.deliver(REPLICAS[dst], &missing);
                self.no_erased_bytes(REPLICAS[dst]);
            }
            Skew { r, hours, years, offset, local } => {
                let clock = self.w.clock(REPLICAS[r]);
                clock.skew_ms = years.map_or(hours * 3_600_000, |y| JUMPS[y] * 365 * 86_400_000);
                clock.offset_minutes = OFFSETS[offset];
                self.local[r] = local;
            }
            Rebuild { r } => {
                let name = REPLICAS[r];
                let before = self.w.tables(name);
                self.w.rebuild(name);
                assert_eq!(before, self.w.tables(name), "{name}: a rebuild changed the derived tables");
            }
            Replay { r, seed } => {
                let name = REPLICAS[r];
                let mut events = self.w.store(name).events(0).unwrap();
                let mut rng = Rng(seed);
                if !events.is_empty() {
                    let again: Vec<Value> =
                        (0..events.len().min(3)).map(|_| events[rng.below(events.len())].clone()).collect();
                    events.extend(again);
                }
                rng.shuffle(&mut events);
                events.sort_by_key(|e| e["op"] != "erase"); // as any sender does, so blank copies can be taken
                let version = self.w.replicas[name].shadow.version;
                let mut fresh =
                    if version > 1 { self.w.fresh_upgraded("replay", version) } else { self.w.fresh("replay") };
                let outcomes = fresh.accept_many(&events).unwrap();
                assert!(outcomes.iter().all(|(o, _)| o.as_str() != "rejected"), "a replay was rejected");
                assert_same(&snapshot(&fresh), &self.w.snapshot(name), "a shuffled replay");
            }
        }
    }
}

pub fn steps() -> impl Strategy<Value = Vec<Step>> {
    prop::collection::vec(step(), 1..31)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(crate::scenarios::cases(32)))]

    #[test]
    fn the_logbook_matches_the_model_at_every_step(steps in steps()) {
        let mut m = Machine::new();
        for s in &steps {
            m.run(s);
            m.check();
        }
        m.finish();
    }
}

#[test]
fn a_sample_without_a_revision_time_imported_on_two_devices_reads_the_same_on_both() {
    let mut m = Machine::new();
    for (r, at) in [(0, 1), (0, 0), (1, 1)] {
        m.run(&ImportHealth { r, h: 0, distance: 1, at, delete: false, stamped: false });
    }
    m.finish();
}

#[test]
fn first_imports_without_a_revision_time_on_three_devices_read_the_same_on_all() {
    let mut m = Machine::new();
    for (r, at) in [(0, 1), (1, 0), (2, 1)] {
        m.run(&ImportHealth { r, h: 0, distance: 1, at, delete: false, stamped: false });
    }
    m.finish();
}

#[test]
fn deletions_two_devices_wrote_before_holding_the_sample_read_the_same_everywhere() {
    let mut m = Machine::new();
    m.run(&ImportHealth { r: 0, h: 0, distance: 1, at: 1, delete: false, stamped: true });
    m.run(&Skew { r: 1, hours: 3, years: None, offset: 0, local: false });
    for r in [1, 2] {
        m.run(&ImportHealth { r, h: 0, distance: 1, at: 0, delete: true, stamped: false });
    }
    m.finish();
}

#[test]
fn an_erased_workout_takes_no_correction_or_same_as() {
    let mut m = Machine::new();
    m.run(&ImportWhoop { r: 0, w: 0, revision: 0, at: 0 });
    m.run(&EraseSource { r: 0, w: 0 });
    m.run(&SameAs { r: 0, w: 0, s: 0 });
    m.run(&CorrectImport { r: 0, w: 0, distance: Some(5) });
    m.check();
    m.finish();
}

#[test]
fn a_workout_not_imported_takes_no_overlay_nor_a_same_as_with_no_session() {
    let mut m = Machine::new();
    let refused = |m: &Machine| m.w.changes.last().unwrap().refused;
    m.run(&CorrectImport { r: 0, w: 0, distance: Some(5) });
    assert!(refused(&m));
    m.run(&ExcludeImport { r: 0, w: 0 });
    assert!(refused(&m));
    m.run(&ImportWhoop { r: 0, w: 0, revision: 0, at: 0 });
    m.run(&SameAs { r: 0, w: 0, s: 0 });
    assert!(refused(&m));
    m.check();
    m.finish();
}

#[test]
fn a_planned_session_keeps_what_it_names_and_a_combined_one_is_planned_alike() {
    let mut m = Machine::new();
    let refused = |m: &Machine| m.w.changes.last().unwrap().refused;
    m.run(&DefinePlan { r: 0, week: 0, again: false });
    m.run(&PlanSession { r: 0, swap: false, rounds: 2, again: false });
    m.run(&Remove { r: 0, which: 5 });
    m.run(&Edit { r: 0, which: 8, reps: 3, how: 0 });
    assert!(!refused(&m), "a rename keeps the removed activity it already named");
    m.run(&Sync { src: 0, dst: 1, seed: 0, share: 4, dupes: 0 });
    m.run(&Edit { r: 1, which: 8, reps: 4, how: 0 });
    m.run(&Edit { r: 0, which: 8, reps: 5, how: 0 });
    m.run(&Sync { src: 1, dst: 0, seed: 0, share: 4, dupes: 0 });
    let ps = key("planned_session", "ps1");
    assert!(m.w.expected(REPLICAS[0])["conflicts"].get(&ps).is_some());
    m.run(&Resolve { r: 0, pick: 0, choice: 4 });
    assert!(!refused(&m), "a combined version that swaps in an activity that exists");
    assert!(m.w.expected(REPLICAS[0])["conflicts"].get(&ps).is_none());
    assert_eq!(m.w.expected(REPLICAS[0])["records"][&ps]["fields"]["blocks"][0]["id"], "b0");
    m.check();
    m.finish();
}

#[test]
fn a_plan_written_over_keeps_its_workouts_ids_as_the_model_does() {
    for (from, to) in (0..WEEKS.len()).flat_map(|from| (0..WEEKS.len()).map(move |to| (from, to))) {
        let mut m = Machine::new();
        m.run(&DefineLocation { r: 0, gym: true });
        m.run(&DefinePlan { r: 0, week: from, again: false });
        for week in [to, from] {
            m.run(&DefinePlan { r: 0, week, again: true });
            assert!(!m.w.changes.last().unwrap().refused, "{from} to {week}");
        }
        m.check();
        m.finish();
    }
}

#[test]
fn an_overlay_conflict_is_resolved_by_a_version_never_a_combined_one() {
    for choice in [0, 1, 3] {
        let mut m = Machine::new();
        m.run(&OverlayOnTwo { w: 0, sides: [Some(1), Some(2)] });
        assert_eq!(m.w.expected(REPLICAS[0])["overlay_conflicts"], 1);
        m.run(&Resolve { r: 0, pick: 0, choice: 4 });
        assert!(m.w.changes.last().unwrap().refused);
        m.run(&Resolve { r: 0, pick: 0, choice });
        assert_eq!(m.w.expected(REPLICAS[0])["overlay_conflicts"], 0);
        m.check();
        m.finish();
    }
}

#[test]
fn a_planned_day_keeps_its_times_when_the_home_zone_changes() {
    let mut m = Machine::new();
    m.run(&DefinePlan { r: 0, week: 0, again: false });
    m.run(&PlanSession { r: 0, swap: false, rounds: 1, again: false });
    m.run(&HomeZone { r: 0, zone: 1 });
    m.run(&PlanSession { r: 0, swap: false, rounds: 2, again: true });
    m.check();
    m.run(&Edit { r: 0, which: 8, reps: 3, how: 0 });
    m.check();
    let planned = &m.w.expected(REPLICAS[0])["records"][&key("planned_session", "ps1")]["fields"];
    assert_eq!(planned["time"], json!({"start": day(3, 0, 0), "end": day(4, 0, 0)}));
    m.finish();
}
