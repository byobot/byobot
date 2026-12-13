//! A seeded synthetic persona: training, wearables, a scale, travel, daylight time, a skewed clock, weeks offline
//! and a replaced phone. Every value comes from a plausible distribution, never from anyone's data.

use std::collections::BTreeMap;

use byobot_core::sources::sample_type;
use byobot_model::time;
use serde_json::{Value, json};

use crate::scenarios::Rng;
use crate::world::{AGENT, HUMAN, Intent, World, ms, rid};

const DAY: i64 = 86_400_000;
const HOUR: i64 = 3_600_000;
/// Offsets of the trips, in minutes.
const TRIPS: [i32; 3] = [0, 60, 540];
const LIFTS: [(&str, f64); 10] = [
    ("x.barbell_back_squat", 100.0),
    ("x.bench_press", 80.0),
    ("x.deadlift", 140.0),
    ("x.overhead_press", 50.0),
    ("x.barbell_row", 70.0),
    ("x.pull_up", 0.0),
    ("x.romanian_deadlift", 90.0),
    ("x.lunge", 30.0),
    ("x.dip", 0.0),
    ("x.plank", 0.0),
];
const SWAPS: [(&str, &str); 3] =
    [("x.barbell_back_squat", "x.lunge"), ("x.bench_press", "x.dip"), ("x.barbell_row", "x.pull_up")];

#[derive(Debug, Clone)]
pub enum Op {
    Author(String, Intent, &'static str),
    /// Undo the replica's last change to this record.
    Undo(String, String),
    Ingest(String, &'static str, Vec<(String, String, Value)>),
    Sync(String, String),
    /// Set the replica's clock this far off.
    Clock(String, i64),
    /// A new install, such as a replaced phone.
    Device(String),
}

#[derive(Debug, Clone)]
pub struct Step {
    pub at: i64,
    pub op: Op,
}

#[derive(Default)]
pub struct Persona {
    pub steps: Vec<Step>,
    /// One per real workout.
    pub workouts: usize,
    /// Each authored timed record's date where it happened.
    pub local_dates: BTreeMap<String, String>,
    pub revised: Vec<String>,
}

struct Gen {
    rng: Rng,
    p: Persona,
    n: usize,
    epoch: i64,
    trips: Vec<(i64, i64, i32)>,
    skewed: Vec<(i64, i64)>,
    offline: Vec<(i64, i64)>,
    replaced: Option<i64>,
}

fn dst(date: &str) -> bool {
    ("2026-03-08".."2026-11-01").contains(&date) || ("2027-03-14".."2027-11-07").contains(&date)
}

fn stamp(at: i64, offset: i32) -> String {
    time::format(at * 1000, offset)
}

fn offset_text(offset: i32) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    format!("{sign}{:02}:{:02}", offset.abs() / 60, offset.abs() % 60)
}

impl Gen {
    fn new(seed: u64, days: i64) -> Gen {
        let mut g = Gen {
            rng: Rng(seed),
            p: Persona::default(),
            n: 0,
            epoch: ms("2026-01-05T00:00:00Z"),
            trips: vec![],
            skewed: vec![],
            offline: vec![],
            replaced: (days >= 60).then_some(days / 2),
        };
        let trips = g.windows(days, 3 * (days / 365).max(1), 6);
        g.trips = trips.into_iter().map(|(s, e)| (s, e, TRIPS[g.rng.below(3)])).collect();
        g.skewed = g.windows(days, 2, 3);
        g.offline = g.windows(days, (days / 365).max(1), (days / 4).clamp(1, 30));
        g
    }

    fn windows(&mut self, days: i64, count: i64, length: i64) -> Vec<(i64, i64)> {
        let mut starts: Vec<i64> = (0..count).map(|_| self.rng.below((days - length).max(1) as usize) as i64).collect();
        starts.sort();
        starts.into_iter().map(|s| (s, s + length)).collect()
    }

    fn date(&self, d: i64) -> String {
        stamp(self.epoch + d * DAY, 0)[..10].to_string()
    }

    fn home(&self, d: i64) -> i32 {
        if dst(&self.date(d)) { -240 } else { -300 }
    }

    fn offset(&self, d: i64) -> i32 {
        self.trips.iter().find(|(s, e, _)| (*s..*e).contains(&d)).map_or_else(|| self.home(d), |t| t.2)
    }

    /// Local `hours` on day `d`, in true time.
    fn at(&self, d: i64, hours: f64) -> i64 {
        self.epoch + d * DAY + (hours * HOUR as f64) as i64 - self.offset(d) as i64 * 60_000
    }

    fn local_date(&self, at: i64, d: i64) -> String {
        stamp(at, self.offset(d))[..10].to_string()
    }

    fn phone(&self, d: i64) -> &'static str {
        if self.replaced.is_some_and(|r| d >= r) { "phone2" } else { "phone" }
    }

    fn id(&mut self, prefix: &str) -> String {
        self.n += 1;
        format!("{prefix}{}", self.n)
    }

    fn uuid(&mut self) -> String {
        let bits = [(); 4].map(|_| (self.rng.unit() * f64::from(u32::MAX)) as u32);
        let b: Vec<u8> = bits.iter().flat_map(|x| x.to_be_bytes()).collect();
        uuid::Builder::from_random_bytes(b.try_into().unwrap()).into_uuid().to_string()
    }

    fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.rng.unit()
    }

    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.rng.below((hi - lo + 1) as usize) as i64
    }

    fn add(&mut self, at: i64, op: Op) {
        self.p.steps.push(Step { at, op });
    }

    fn author(&mut self, at: i64, replica: &str, intent: Intent, actor: &'static str) {
        self.add(at, Op::Author(replica.into(), intent, actor));
    }

    fn log(&mut self, at: i64, replica: &str, kind: &str, id: &str, payload: Value, actor: &'static str) {
        let rid = if kind == "activity" || kind == "location" { id.to_string() } else { rid(kind, id) };
        self.author(at, replica, Intent::Log(vec![(kind.into(), rid, payload)]), actor);
    }

    fn run(mut self, days: i64) -> Persona {
        let start = self.at(-1, 6.0);
        for (a, _) in LIFTS {
            self.log(start, "laptop", "activity", a, json!({"name": a}), HUMAN);
        }
        self.log(start, "laptop", "location", "example_gym", json!({"name": "Example gym"}), HUMAN);
        let plan = json!({"name": "Strength block", "starts_on": self.date(0)});
        self.log(start, "laptop", "plan", "plan1", plan, AGENT);
        self.add(start, Op::Sync("laptop".into(), "phone".into()));
        for d in 0..days {
            self.day(d);
        }
        self.p.steps.sort_by_key(|s| s.at);
        self.p
    }

    fn day(&mut self, d: i64) {
        let phone = self.phone(d);
        if Some(d) == self.replaced {
            self.add(self.at(d, 0.4), Op::Sync("phone".into(), "laptop".into()));
            self.add(self.at(d, 0.5), Op::Device(phone.into()));
            self.add(self.at(d, 0.5), Op::Sync("laptop".into(), phone.into()));
        }
        for (s, e) in self.skewed.clone() {
            if d == s || d == e {
                let hours = if d == s { [-3, 3, 26][self.rng.below(3)] } else { 0 };
                self.add(self.at(d, 6.5), Op::Clock(phone.into(), hours * HOUR));
            }
        }
        if [0, 1, 3, 4].contains(&(d % 7)) {
            self.strength(d, phone);
        } else if self.rng.unit() < 0.7 {
            self.other(d, phone);
        }
        self.night(d);
        self.weigh_in(d);
        if !self.offline.iter().any(|(s, e)| (*s..*e).contains(&d)) {
            self.add(self.at(d, 21.0), Op::Sync(phone.into(), "laptop".into()));
            self.add(self.at(d, 21.5), Op::Sync("laptop".into(), phone.into()));
        }
    }

    fn strength(&mut self, d: i64, phone: &str) {
        let (planned, session) = (self.id("ps"), self.id("s"));
        let mut lifts: Vec<usize> = (0..9).collect();
        self.rng.shuffle(&mut lifts);
        let blocks: Vec<Value> = lifts[..6]
            .iter()
            .enumerate()
            .map(|(i, &l)| {
                let rounds = [3, 4, 5][self.rng.below(3)];
                json!({"id": format!("b{i}"), "rounds": rounds, "efforts": [{"id": format!("pe{i}"),
                    "activity_id": LIFTS[l].0, "metrics": {"reps": {"min": 5, "max": 8}}}]})
            })
            .collect();
        let day = json!({"start": stamp(self.at(d, 0.0), self.offset(d)), "end": stamp(self.at(d + 1, 0.0), self.offset(d + 1))});
        let plan = |blocks: &[Value]| {
            json!({"time": day, "name": "Strength", "location_id": "example_gym", "blocks": blocks,
                "links": {"part_of": {"kind": "plan", "id": rid("plan", "plan1")}}})
        };
        let first = plan(&blocks);
        let eve = self.at(d - 1, 20.0);
        self.log(eve, "laptop", "planned_session", &planned, first, AGENT);
        if self.rng.unit() < 0.1 {
            let more: Vec<Value> = blocks
                .iter()
                .map(|b| {
                    let mut b = b.clone();
                    b["rounds"] = (b["rounds"].as_i64().unwrap() + 1).into();
                    b
                })
                .collect();
            let again = plan(&more);
            self.author(self.at(d, 6.0), "laptop", Intent::Replan(rid("planned_session", &planned), again), AGENT);
        }
        let hour = if self.offset(d) == self.home(d) {
            [6.5, 7.0, 17.5, 18.0, 23.5][self.rng.below(5)]
        } else {
            [7.0, 18.0][self.rng.below(2)]
        };
        let (began, off) = (self.at(d, hour), self.offset(d));
        let answers = json!({"kind": "planned_session", "id": rid("planned_session", &planned)});
        let logged =
            json!({"time": {"start": stamp(began, off)}, "location_id": "example_gym", "links": {"answers": answers}});
        self.log(began, phone, "session", &session, logged, HUMAN);
        self.p.local_dates.insert(format!("session/{}", rid("session", &session)), self.local_date(began, d));
        let mut minute = 0;
        let mut done = vec![];
        for (i, block) in blocks.iter().enumerate() {
            let planned_activity = block["efforts"][0]["activity_id"].as_str().unwrap();
            let mut activity = planned_activity;
            if let Some((_, swap)) = SWAPS.iter().find(|(a, _)| *a == activity)
                && self.rng.unit() < 0.05
            {
                activity = swap;
            }
            let load = LIFTS.iter().find(|(a, _)| *a == planned_activity).unwrap().1;
            for round in 1..=block["rounds"].as_i64().unwrap() {
                minute += self.int(2, 4);
                if self.rng.unit() < 0.03 {
                    continue;
                }
                let when = began + minute * 60_000;
                let effort = self.id("e");
                let mut metrics = json!({"reps": {"value": self.int(4, 9)}});
                if load > 0.0 {
                    metrics["load"] = json!({"value": load + 2.5 * self.int(-2, 4) as f64, "unit": "kg"});
                }
                let payload = json!({"activity_id": activity, "round": round, "time": {"start": stamp(when, off)},
                    "metrics": metrics, "links": {"part_of": {"kind": "session", "id": rid("session", &session)},
                    "answers": {"kind": "planned_session", "id": rid("planned_session", &planned), "part": format!("pe{i}")}}});
                self.log(when, phone, "effort", &effort, payload, HUMAN);
                let k = format!("effort/{}", rid("effort", &effort));
                self.p.local_dates.insert(k.clone(), self.local_date(when, d));
                if self.rng.unit() < 0.02 {
                    self.add(when + 20_000, Op::Undo(phone.into(), k));
                    continue;
                }
                done.push((when, effort, metrics));
            }
        }
        self.rng.shuffle(&mut done);
        let fixes = [0, 0, 1, 2][self.rng.below(4)].min(done.len());
        for (when, effort, metrics) in done.drain(..fixes) {
            let mut fixed = metrics;
            fixed["reps"]["value"] = (fixed["reps"]["value"].as_i64().unwrap() + 1).into();
            let edit = Intent::Edit("effort".into(), rid("effort", &effort), json!({"metrics": fixed}));
            self.author(when + 60_000, phone, edit, HUMAN);
        }
        let ended = began + (minute + 3) * 60_000;
        let end = Intent::Edit(
            "session".into(),
            rid("session", &session),
            json!({"time": {"start": stamp(began, off), "end": stamp(ended, off)}}),
        );
        self.author(ended, phone, end, HUMAN);
        self.workout(d, began, ended, "weightlifting_msk", true);
    }

    fn other(&mut self, d: i64, phone: &str) {
        let u = self.rng.unit();
        let sport = if u < 0.55 {
            "running"
        } else if u < 0.85 {
            "cycling"
        } else {
            "yoga"
        };
        let hour = [6.5, 12.0, 17.5][self.rng.below(3)];
        let began = self.at(d, hour);
        let minutes = self.int(25, 75);
        let ended = began + minutes * 60_000;
        let mut logged = false;
        if self.rng.unit() < 0.4 {
            let (session, off) = (self.id("s"), self.offset(d));
            let payload = json!({"name": sport, "time": {"start": stamp(began, off), "end": stamp(ended, off)},
                "metrics": {"duration": {"value": minutes, "unit": "min"}}});
            self.log(ended, phone, "session", &session, payload, HUMAN);
            self.p.local_dates.insert(format!("session/{}", rid("session", &session)), self.local_date(began, d));
            logged = true;
        }
        self.workout(d, began, ended, sport, logged);
    }

    /// One real workout, seen by WHOOP (mostly), copied to Apple Health (often) and maybe logged by hand.
    fn workout(&mut self, d: i64, began: i64, ended: i64, sport: &str, logged: bool) {
        let off = self.offset(d);
        let distance =
            ["running", "cycling"].contains(&sport).then(|| (self.uniform(4000.0, 14000.0) * 10.0).round() / 10.0);
        let mut seen = logged;
        if self.rng.unit() < 0.9 {
            let id = self.uuid();
            let scored = self.rng.unit() > 0.03;
            let partial = if self.rng.unit() < 0.3 { distance } else { None };
            let score = if scored { self.workout_score(partial) } else { Value::Null };
            let (start, end) = (began + self.int(0, 3) * 60_000, ended - self.int(0, 3) * 60_000);
            let record = json!({"id": id, "user_id": 1, "created_at": stamp(ended, off), "updated_at": stamp(ended, off),
                "start": stamp(start, off), "end": stamp(end, off), "timezone_offset": offset_text(off),
                "sport_name": sport, "score_state": if scored { "SCORED" } else { "PENDING_SCORE" }, "score": score});
            self.add(
                ended + HOUR,
                Op::Ingest("laptop".into(), "whoop", vec![("workout".into(), id.clone(), record.clone())]),
            );
            if self.rng.unit() < 0.05 {
                let later = ended + self.int(1, 4) * DAY;
                let mut rescored = record;
                rescored["updated_at"] = stamp(later, off).into();
                rescored["score_state"] = "SCORED".into();
                rescored["score"] = self.workout_score(distance);
                self.add(later, Op::Ingest("laptop".into(), "whoop", vec![("workout".into(), id.clone(), rescored)]));
                self.p.revised.push(format!("whoop:workout:{id}"));
            }
            seen = true;
        }
        if self.rng.unit() < 0.6 {
            let id = self.id("h");
            let mut raw = json!({"duration_s": (ended - began) / 1000, "heart_rate_avg_bpm": self.int(110, 160)});
            if let Some(m) = distance {
                raw["distance_m"] = m.into();
            }
            let sample = json!({"source": "apple_health", "source_id": id, "type": "HKWorkoutTypeIdentifier",
                "start": stamp(began, 0), "end": stamp(ended, 0), "value": sport, "raw": raw});
            self.add(
                ended + 2 * HOUR,
                Op::Ingest(self.phone(d).into(), "apple_health", vec![("workout".into(), id, sample)]),
            );
            seen = true;
        }
        if seen {
            self.p.workouts += 1;
        }
    }

    fn workout_score(&mut self, distance: Option<f64>) -> Value {
        let zones: serde_json::Map<String, Value> = ["zero", "one", "two", "three", "four", "five"]
            .iter()
            .map(|n| (format!("zone_{n}_milli"), self.int(0, 900_000).into()))
            .collect();
        let mut score = json!({"strain": (self.uniform(5.0, 16.0) * 10.0).round() / 10.0,
            "average_heart_rate": self.int(110, 160), "max_heart_rate": self.int(160, 190),
            "kilojoule": (self.uniform(800.0, 3500.0) * 10.0).round() / 10.0, "percent_recorded": 100.0,
            "zone_durations": zones});
        if let Some(m) = distance {
            score["distance_meter"] = m.into();
        }
        score
    }

    fn sleep_score(&mut self, millis: i64) -> Value {
        let (light, deep, rem) = (millis / 2, millis / 5, millis * 22 / 100);
        json!({"stage_summary": {"total_in_bed_time_milli": millis, "total_awake_time_milli": millis - light - deep - rem,
                "total_no_data_time_milli": 0, "total_light_sleep_time_milli": light,
                "total_slow_wave_sleep_time_milli": deep, "total_rem_sleep_time_milli": rem,
                "sleep_cycle_count": self.int(3, 6), "disturbance_count": self.int(2, 15)},
            "sleep_needed": {"baseline_milli": 27_000_000, "need_from_sleep_debt_milli": 0,
                "need_from_recent_strain_milli": 0, "need_from_recent_nap_milli": 0},
            "respiratory_rate": (self.uniform(13.0, 17.0) * 10.0).round() / 10.0,
            "sleep_performance_percentage": self.int(60, 100)})
    }

    fn night(&mut self, d: i64) {
        let off = self.offset(d);
        let hour = 23.0 + self.uniform(-1.0, 1.0);
        let fell = self.at(d, hour);
        let woke = fell + (self.uniform(6.0, 8.5) * HOUR as f64) as i64;
        let (cycle, sleep) = (10_000 + d, self.uuid());
        let score = self.sleep_score(woke - fell);
        let sleep_record = json!({"id": sleep, "cycle_id": cycle, "user_id": 1, "created_at": stamp(woke, off),
            "updated_at": stamp(woke, off), "start": stamp(fell, off), "end": stamp(woke, off),
            "timezone_offset": offset_text(off), "nap": false, "score_state": "SCORED", "score": score});
        let recovery = json!({"cycle_id": cycle, "sleep_id": sleep, "user_id": 1, "created_at": stamp(woke, off),
            "updated_at": stamp(woke, off), "score_state": "SCORED", "score": {"user_calibrating": false,
            "recovery_score": self.int(20, 95), "resting_heart_rate": self.int(45, 60),
            "hrv_rmssd_milli": (self.uniform(40.0, 110.0) * 10.0).round() / 10.0}});
        let cycle_record = json!({"id": cycle, "user_id": 1, "created_at": stamp(fell, off), "updated_at": stamp(woke, off),
            "start": stamp(fell, off), "end": null, "timezone_offset": offset_text(off), "score_state": "SCORED",
            "score": {"strain": (self.uniform(4.0, 18.0) * 10.0).round() / 10.0,
                "kilojoule": (self.uniform(7000.0, 14000.0) * 10.0).round() / 10.0,
                "average_heart_rate": self.int(60, 80), "max_heart_rate": self.int(140, 185)}});
        let batch = vec![
            ("sleep".into(), sleep.clone(), sleep_record.clone()),
            ("recovery".into(), cycle.to_string(), recovery),
            ("cycle".into(), cycle.to_string(), cycle_record),
        ];
        self.add(woke + HOUR, Op::Ingest("laptop".into(), "whoop", batch));
        if self.rng.unit() < 0.05 {
            let later = woke + self.int(1, 4) * DAY;
            let mut rescored = sleep_record;
            rescored["updated_at"] = stamp(later, off).into();
            rescored["score"] = self.sleep_score(woke - fell);
            self.add(later, Op::Ingest("laptop".into(), "whoop", vec![("sleep".into(), sleep.clone(), rescored)]));
            self.p.revised.push(format!("whoop:sleep:{sleep}"));
        }
    }

    fn weigh_in(&mut self, d: i64) {
        let at = self.at(d, 7.2);
        let gauss = (0..12).map(|_| self.rng.unit()).sum::<f64>() - 6.0;
        let weight = ((80.0 + 2.0 * gauss - d as f64 * 0.002) * 10.0).round() / 10.0;
        let fat = (self.uniform(14.0, 19.0) * 10.0).round() / 10.0;
        let samples = [
            ("HKQuantityTypeIdentifierBodyMass", weight, "kg"),
            ("HKQuantityTypeIdentifierBodyFatPercentage", fat, "%"),
        ]
        .iter()
        .map(|(t, v, u)| {
            let id = format!("weigh-{d}-{t}");
            let sample = json!({"source": "apple_health", "source_id": id, "type": t, "start": stamp(at, 0),
                    "end": stamp(at, 0), "value": v, "unit": u});
            (sample_type(t).unwrap().to_string(), id, sample)
        })
        .collect();
        self.add(at, Op::Ingest(self.phone(d).into(), "apple_health", samples));
    }
}

pub fn persona(seed: u64, days: i64) -> Persona {
    Gen::new(seed, days).run(days)
}

/// Drive a world through the persona's steps, true time following each step.
pub fn play(w: &mut World, p: &Persona) {
    for name in ["laptop", "phone"] {
        if !w.replicas.contains_key(name) {
            w.replica(name);
        }
    }
    for step in &p.steps {
        w.now_ms = w.now_ms.max(step.at);
        match &step.op {
            Op::Author(r, intent, actor) => _ = w.author_as(r, intent.clone(), actor),
            Op::Ingest(r, source, records) => {
                let records: Vec<(&str, &str, Value)> =
                    records.iter().map(|(t, i, v)| (t.as_str(), i.as_str(), v.clone())).collect();
                w.ingest(r, source, &records, &[]);
            }
            Op::Sync(a, b) => _ = w.sync(a, b),
            Op::Clock(r, skew) => w.clock(r).skew_ms = *skew,
            Op::Undo(r, record) => {
                let target = (0..w.changes.len())
                    .rev()
                    .find(|&c| w.changes[c].replica == *r && w.changes[c].writes.iter().any(|x| x.record() == *record))
                    .unwrap();
                w.author(r, Intent::Undo(target));
            }
            Op::Device(r) => _ = w.replica(r),
        }
    }
}

/// Sync every live install with every other.
pub fn settle(w: &mut World) -> Vec<String> {
    let live: Vec<String> =
        w.replicas.keys().filter(|n| *n != "phone" || !w.replicas.contains_key("phone2")).cloned().collect();
    for a in &live {
        for b in &live {
            if a != b {
                w.sync(a, b);
            }
        }
    }
    live
}
