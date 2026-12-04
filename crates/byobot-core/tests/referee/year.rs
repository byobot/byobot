//! The synthetic persona, and what playing it shows: S11 travel and daylight time, S21 a year checked against the
//! model and after a rebuild.

use serde_json::{Value, json};

use crate::scenarios::whoop_workout;
use crate::synth::{Op, Persona, persona, play, settle};
use crate::world::{Intent, World, rid};

const DAY: i64 = 86_400_000;

fn digest(p: &Persona) -> String {
    format!("{:?}", p.steps)
}

#[test]
fn same_seed_same_steps() {
    assert_eq!(digest(&persona(7, 60)), digest(&persona(7, 60)));
    assert_ne!(digest(&persona(7, 60)), digest(&persona(8, 60)));
}

#[test]
fn the_year_has_travel_daylight_time_skew_a_new_phone_and_weeks_offline() {
    let year = persona(1, 365);
    let offsets: std::collections::BTreeSet<String> = year
        .steps
        .iter()
        .filter_map(|s| match &s.op {
            Op::Author(_, Intent::Log(rs), _) if rs[0].0 == "session" => {
                Some(rs[0].2["time"]["start"].as_str().unwrap()[23..].to_string())
            }
            _ => None,
        })
        .collect();
    assert!(offsets.contains("-05:00") && offsets.contains("-04:00") && offsets.len() > 2, "{offsets:?}");
    assert!(year.steps.iter().any(|s| matches!(s.op, Op::Clock(_, h) if h != 0)));
    let devices: Vec<&Op> = year.steps.iter().filter(|s| matches!(s.op, Op::Device(_))).map(|s| &s.op).collect();
    assert!(matches!(devices[..], [Op::Device(n)] if n == "phone2"));
    let syncs: Vec<i64> =
        year.steps.iter().filter(|s| matches!(&s.op, Op::Sync(a, _) if a.starts_with("phone"))).map(|s| s.at).collect();
    let gap = syncs.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    assert!(gap >= 21 * DAY, "{}", gap / DAY);
    assert!(!year.revised.is_empty());
    let sessions: std::collections::BTreeSet<String> = year
        .steps
        .iter()
        .filter_map(|s| match &s.op {
            Op::Author(_, Intent::Log(rs), _) if rs[0].0 == "effort" => {
                Some(rs[0].2["links"]["part_of"]["id"].to_string())
            }
            _ => None,
        })
        .collect();
    assert!((180..=215).contains(&sessions.len()), "{}", sessions.len());
    assert!(year.steps.iter().any(|s| matches!(s.op, Op::Undo(..))));
    assert!(year.steps.iter().any(|s| matches!(s.op, Op::Author(_, Intent::Replan(..), _))));
}

#[test]
fn a_fortnight_lands_whole() {
    let mut w = World::new();
    play(&mut w, &persona(5, 14));
    assert!(w.changes.iter().all(|c| !c.refused));
    for name in settle(&mut w) {
        w.check(&name);
    }
}

#[test]
fn a_fortnight_abroad_dates_every_set_where_it_happened() {
    let p = persona(3, 14);
    let mut w = World::new();
    play(&mut w, &p);
    w.check("phone");
    let dates = w.replicas["phone"].shadow.local_dates();
    assert!(dates.len() > 50);
    for (k, date) in &dates {
        assert_eq!(Some(date), p.local_dates.get(k), "{k}");
    }
}

#[test]
fn local_dates_come_from_the_written_offset() {
    let mut w = World::new();
    w.replica("phone");
    let effort = |id: &str, at: &str| {
        Intent::Log(vec![("effort".into(), rid("effort", id), json!({"activity_id": "x.row", "time": {"start": at}}))])
    };
    w.author("phone", effort("e1", "2026-11-21T00:30:00.000+05:00"));
    w.author("phone", effort("e2", "2026-11-20T21:00:00.000Z"));
    let s = json!({"time": {"start": "2026-03-02T23:30:00.000-05:00", "end": "2026-03-03T00:40:00.000-05:00"}});
    w.author("phone", Intent::Log(vec![("session".into(), rid("session", "s1"), s)]));
    w.check("phone");
    let derived = &w.snapshot("phone")["derived"];
    let dates: Vec<&Value> = [("effort", "e1"), ("effort", "e2"), ("session", "s1")]
        .iter()
        .map(|(k, i)| &derived[format!("{k}/{}", rid(k, i))]["local_date"])
        .collect();
    assert_eq!(dates, [&json!("2026-11-21"), &json!("2026-11-20"), &json!("2026-03-02")]);
}

#[test]
fn a_workout_across_a_clock_change_lasts_its_real_length() {
    for (start, end, seconds) in [
        ("2026-03-08T01:30:00.000-05:00", "2026-03-08T03:30:00.000-04:00", "3600"),
        ("2026-11-01T01:10:00.000-04:00", "2026-11-01T01:20:00.000-05:00", "4200"),
    ] {
        let mut w = World::new();
        w.replica("laptop");
        let id = "9a1b0000-0000-4000-8000-000000000005";
        let mut raw = whoop_workout(id, start, end, "2026-11-02T08:00:00.000Z", 12.0, None);
        raw["timezone_offset"] = end[23..].into();
        w.ingest("laptop", "whoop", &[("workout", id, raw)], &[]);
        w.check("laptop");
        assert_eq!(w.expected("laptop")["workouts"][0]["metrics"]["duration_s"], seconds);
    }
}

fn a_year(p: &Persona) -> World {
    let mut w = World::new();
    play(&mut w, p);
    settle(&mut w);
    w
}

#[test]
fn every_workout_counts_once() {
    let p = persona(2, 120);
    let w = a_year(&p);
    w.check("laptop");
    assert_eq!(w.expected("laptop")["workouts"].as_array().unwrap().len(), p.workouts);
}

/// S21: a year of use matches the model everywhere, and again after each store rebuilds.
#[test]
#[ignore = "a year takes minutes in a debug build; CI runs it in release"]
fn a_year_matches_the_model_and_survives_a_rebuild() {
    let p = persona(1, 365);
    let mut w = a_year(&p);
    assert!(w.changes.iter().all(|c| !c.refused));
    for name in settle(&mut w) {
        w.check(&name);
        let before = w.tables(&name);
        w.rebuild(&name);
        assert_eq!(before, w.tables(&name), "{name}");
    }
    assert_eq!(w.expected("laptop")["workouts"].as_array().unwrap().len(), p.workouts);
}
