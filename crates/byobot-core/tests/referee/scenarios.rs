//! Small builders the scenarios share: intents and source records, example values only.

use serde_json::{Value, json};

use crate::world::{Intent, World, rid};

pub const ROW: &str = "x.row";

/// Generated cases per property; `BYOBOT_SOAK` runs fifty times as many.
pub fn cases(n: u32) -> u32 {
    if std::env::var("BYOBOT_SOAK").is_ok() { n * 50 } else { n }
}

/// 2026-03-02 at ten past `minute` minutes, UTC.
pub fn at(minute: i64) -> String {
    format!("2026-03-02T10:{minute:02}:00.000Z")
}

pub fn key(kind: &str, id: &str) -> String {
    format!("{kind}/{}", rid(kind, id))
}

pub fn effort(id: &str, reps: i64, start: &str) -> Intent {
    let payload = json!({"activity_id": ROW, "time": {"start": start}, "metrics": {"reps": {"value": reps}}});
    Intent::Log(vec![("effort".into(), rid("effort", id), payload)])
}

pub fn edit(id: &str, reps: i64) -> Intent {
    Intent::Edit("effort".into(), rid("effort", id), json!({"metrics": {"reps": {"value": reps}}}))
}

pub fn remove(id: &str) -> Intent {
    Intent::Remove("effort".into(), rid("effort", id))
}

pub fn erase(id: &str) -> Intent {
    Intent::Erase("effort".into(), rid("effort", id))
}

pub fn session(id: &str, start: &str, end: &str) -> Intent {
    let payload = json!({"name": "run", "time": {"start": start, "end": end}});
    Intent::Log(vec![("session".into(), rid("session", id), payload)])
}

/// The reps the model says an effort shows on a replica.
pub fn reps(w: &World, name: &str, id: &str) -> Option<i64> {
    w.expected(name)["records"]
        .get(key("effort", id))
        .map(|r| r["fields"]["metrics"]["reps"]["value"].as_i64().unwrap())
}

pub fn whoop_workout(id: &str, start: &str, end: &str, updated: &str, strain: f64, distance: Option<f64>) -> Value {
    let zones: serde_json::Map<String, Value> = ["zero", "one", "two", "three", "four", "five"]
        .iter()
        .map(|n| (format!("zone_{n}_milli"), json!(300_000)))
        .collect();
    let mut score = json!({"strain": strain, "average_heart_rate": 150, "max_heart_rate": 172, "kilojoule": 2000.0,
        "percent_recorded": 100.0, "zone_durations": zones});
    if let Some(d) = distance {
        score["distance_meter"] = d.into();
    }
    json!({"id": id, "user_id": 1, "created_at": updated, "updated_at": updated, "start": start, "end": end,
        "timezone_offset": "+00:00", "sport_name": "running", "score_state": "SCORED", "score": score})
}

pub fn whoop_sleep(id: &str, cycle: i64, start: &str, end: &str, updated: &str, performance: i64) -> Value {
    let summary = json!({"total_in_bed_time_milli": 28_800_000, "total_awake_time_milli": 1_800_000,
        "total_no_data_time_milli": 0, "total_light_sleep_time_milli": 14_000_000,
        "total_slow_wave_sleep_time_milli": 6_000_000, "total_rem_sleep_time_milli": 7_000_000,
        "sleep_cycle_count": 4, "disturbance_count": 8});
    let need = json!({"baseline_milli": 27_000_000, "need_from_sleep_debt_milli": 0,
        "need_from_recent_strain_milli": 0, "need_from_recent_nap_milli": 0});
    json!({"id": id, "cycle_id": cycle, "user_id": 1, "created_at": end, "updated_at": updated, "start": start,
        "end": end, "timezone_offset": "+00:00", "nap": false, "score_state": "SCORED",
        "score": {"stage_summary": summary, "sleep_needed": need, "respiratory_rate": 15.0,
            "sleep_performance_percentage": performance}})
}

pub fn health_workout(id: &str, start: &str, end: &str, distance: f64) -> Value {
    json!({"source": "apple_health", "source_id": id, "type": "HKWorkoutTypeIdentifier", "start": start,
        "end": end, "value": "running", "raw": {"distance_m": distance, "heart_rate_avg_bpm": 148}})
}

pub fn weight(id: &str, at: &str, kg: f64, modified: Option<&str>) -> Value {
    let mut sample = json!({"source": "apple_health", "source_id": id, "type": "HKQuantityTypeIdentifierBodyMass",
        "start": at, "end": at, "value": kg, "unit": "kg"});
    if let Some(m) = modified {
        sample["raw"] = json!({"modified_at": m});
    }
    sample
}

/// A small seeded generator, so a failing delivery order replays.
pub struct Rng(pub u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}
