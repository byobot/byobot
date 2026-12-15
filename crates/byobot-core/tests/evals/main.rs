//! Questions an agent is asked, each with SQL over the views that answers it, checked against a fixed store. Add a
//! case to cases.json; `build` says what the store holds. A real agent answers them through `byobot mcp`
//! (`.github/workflows/agent.yml`), and `an_agent_answers_every_question` grades it.
//!
//! Nov 2 to 20, 2026, in UTC-05:00. Squat, bench press and row on Mondays, Wednesdays and Fridays, all at
//! example_gym but Wednesday Nov 11 at home. A plan for every one of those days; Friday Nov 20 was missed. Apple
//! Health gives resting heart rate, steps, sleep and weekly weight; WHOOP gives Nov 18's sleep and recovery and a
//! workout that is the same as that day's session.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::dbg_macro,
    clippy::todo,
    clippy::unimplemented,
    reason = "clippy.toml's test allowances only reach paths starting with tests/, and this crate lives under crates/"
)]

use std::path::Path;

use byobot_core::store::{Options, Store};
use byobot_core::time::Moment;
use byobot_core::writes::{self, New};
use byobot_core::{query, sources};
use serde_json::{Value, json};

const OFFSET: &str = "-05:00";
const TRAINING: [u32; 9] = [2, 4, 6, 9, 11, 13, 16, 18, 20];
const HOME_DAY: u32 = 11;

fn uid(n: u32) -> String {
    format!("01a2147e-0000-7000-8000-{n:012x}")
}

fn at(day: u32, time: &str) -> String {
    format!("2026-11-{day:02}T{time}{OFFSET}")
}

fn new(kind: &str, id: Option<String>, payload: Value) -> New {
    New { kind: kind.into(), id, payload }
}

/// (activity, reps, kg, rpe) for the i-th session.
fn sets(i: usize, day: u32) -> Vec<(&'static str, i64, f64, Option<f64>)> {
    let squat = if day == HOME_DAY { 60.0 } else { 100.0 + 2.5 * i as f64 };
    let bench = 60.0 + 1.25 * i as f64;
    let row = 50.0 + 2.5 * (i / 2) as f64;
    let mut out: Vec<_> = (0..3).map(|n| ("x.squat", 5, squat, (n == 2).then_some(7.0 + (i % 2) as f64))).collect();
    out.extend((0..3).map(|n| ("x.bench_press", if i == 6 && n == 2 { 6 } else { 8 }, bench, None)));
    out.extend((0..3).map(|_| ("x.row", 10, row, None)));
    out
}

fn sample(
    kind: &str,
    id: &str,
    start: &str,
    end: &str,
    value: Value,
    unit: Option<&str>,
    device: Option<&str>,
) -> Value {
    let mut s = json!({"source": "apple_health", "source_id": id, "type": format!("HK{kind}"), "start": start,
        "end": end, "value": value});
    if let Some(u) = unit {
        s["unit"] = u.into();
    }
    if let Some(d) = device {
        s["device"] = d.into();
    }
    s
}

fn build(path: &Path) {
    let me = json!({"kind": "human", "id": "me"});
    let wall = Box::new(|| Moment { micros: 1_795_500_000_000_000, offset_minutes: 0 });
    let mut s = Store::open(path, Options { wall, ..Options::new().unwrap() }).unwrap();
    let plan = uid(1);
    let mut records = vec![
        new("activity", Some("x.squat".into()), json!({"name": "Squat", "targets": {"main": ["quads", "glutes"]}})),
        new(
            "activity",
            Some("x.bench_press".into()),
            json!({"name": "Bench Press", "targets": {"main": ["chest"], "synergists": ["triceps", "front_delts"]}}),
        ),
        new(
            "activity",
            Some("x.row".into()),
            json!({"name": "Row", "targets": {"main": ["lats"], "synergists": ["biceps"]}}),
        ),
        new("location", Some("example_gym".into()), json!({"name": "Example gym"})),
        new("location", Some("home".into()), json!({"name": "Home"})),
        new("plan", Some(plan.clone()), json!({"name": "Base block", "starts_on": "2026-11-02"})),
    ];
    for day in TRAINING {
        records.push(new(
            "planned_session",
            Some(uid(100 + day)),
            json!({"time": {"start": format!("2026-11-{day:02}T00:00:00"), "end": format!("2026-11-{:02}T00:00:00", day + 1)},
            "name": "Full body", "location_id": "example_gym", "links": {"part_of": {"kind": "plan", "id": plan}},
            "blocks": [{"id": "b", "efforts": [
                {"id": "squat", "activity_id": "x.squat", "metrics": {"reps": {"value": 5}}},
                {"id": "bench", "activity_id": "x.bench_press", "metrics": {"reps": {"min": 8, "max": 10}}},
                {"id": "row", "activity_id": "x.row", "metrics": {"reps": {"value": 10}}}]}]}),
        ));
    }
    writes::log(&mut s, &me, &records).unwrap();
    for (i, &day) in TRAINING[..TRAINING.len() - 1].iter().enumerate() {
        let sid = uid(200 + day);
        let planned = json!({"kind": "planned_session", "id": uid(100 + day)});
        let location = if day == HOME_DAY { "home" } else { "example_gym" };
        let mut batch = vec![new(
            "session",
            Some(sid.clone()),
            json!({"name": "Full body", "location_id": location,
            "time": {"start": at(day, "10:00:00"), "end": at(day, "11:00:00")},
            "links": {"answers": planned, "part_of": {"kind": "plan", "id": plan}}}),
        )];
        for (n, (activity, reps, kg, rpe)) in sets(i, day).into_iter().enumerate() {
            let mut metrics = json!({"reps": {"value": reps}, "load": {"value": kg, "unit": "kg"}});
            if let Some(r) = rpe {
                metrics["rpe"] = json!({"value": r});
            }
            let part = &activity[2..activity.find('_').unwrap_or(activity.len())];
            let mut answers = planned.clone();
            answers["part"] = part.into();
            batch.push(new(
                "effort",
                None,
                json!({"activity_id": activity, "round": n % 3 + 1,
                "time": {"start": at(day, &format!("10:{:02}:00", n * 5))}, "metrics": metrics,
                "links": {"part_of": {"kind": "session", "id": sid}, "answers": answers}}),
            ));
        }
        writes::log(&mut s, &me, &batch).unwrap();
    }
    let mut health = vec![];
    for (d, day) in (2..=20u32).enumerate() {
        let d = d as u32;
        let (morning, monday) = (at(day, "08:00:00"), (day - 2) % 7 == 0);
        health.push(sample(
            "QuantityTypeIdentifierRestingHeartRate",
            &format!("rhr{d}"),
            &morning,
            &morning,
            json!(52 + d % 3),
            Some("/min"),
            None,
        ));
        health.push(sample(
            "QuantityTypeIdentifierStepCount",
            &format!("steps{d}"),
            &at(day, "00:00:00"),
            &at(day, "23:59:00"),
            json!(8000 + 500 * (d % 4)),
            None,
            None,
        ));
        let watch = Some("Example Watch");
        if day == 10 {
            health.push(sample(
                "CategoryTypeIdentifierSleepAnalysis",
                &format!("core{d}"),
                &at(day, "00:00:00"),
                &at(day, "05:00:00"),
                json!("asleep_core"),
                None,
                watch,
            ));
        } else {
            let night = if day == 2 { "2026-11-01T23:00:00-05:00".to_string() } else { at(day - 1, "23:00:00") };
            health.push(sample(
                "CategoryTypeIdentifierSleepAnalysis",
                &format!("core{d}"),
                &night,
                &at(day, "03:00:00"),
                json!("asleep_core"),
                None,
                watch,
            ));
            health.push(sample(
                "CategoryTypeIdentifierSleepAnalysis",
                &format!("rem{d}"),
                &at(day, "03:00:00"),
                &at(day, "06:30:00"),
                json!("asleep_rem"),
                None,
                watch,
            ));
        }
        if monday {
            let kg = 82.0 - 0.4 * (d / 7) as f64;
            health.push(sample(
                "QuantityTypeIdentifierBodyMass",
                &format!("mass{d}"),
                &at(day, "07:00:00"),
                &at(day, "07:00:00"),
                json!(kg),
                Some("kg"),
                None,
            ));
        }
    }
    sources::ingest_samples(&mut s, &health, &[]).unwrap();
    let observed = json!({"code": "body_mass", "value": 80.9, "unit": "kg", "time": {"start": at(20, "07:30:00")},
        "modality": "self_reported"});
    writes::log(&mut s, &me, &[new("observation", None, observed)]).unwrap();
    let scored = |mut v: Value| {
        v["updated_at"] = "2026-11-18T14:00:00Z".into();
        v["score_state"] = "SCORED".into();
        v
    };
    let whoop = [
        (
            "sleep",
            "n18",
            scored(json!({"id": "n18", "start": "2026-11-18T04:00:00Z", "end": "2026-11-18T11:00:00Z",
            "timezone_offset": OFFSET, "score": {"stage_summary": {"total_light_sleep_time_milli": 10_800_000,
                "total_slow_wave_sleep_time_milli": 5_400_000, "total_rem_sleep_time_milli": 7_200_000}}})),
        ),
        (
            "recovery",
            "18",
            scored(json!({"cycle_id": 18, "sleep_id": "n18", "created_at": "2026-11-18T12:00:00Z",
            "score": {"recovery_score": 35, "resting_heart_rate": 49, "hrv_rmssd_milli": 40}})),
        ),
        (
            "workout",
            "w18",
            scored(json!({"id": "w18", "start": "2026-11-18T15:05:00Z", "end": "2026-11-18T15:55:00Z",
            "timezone_offset": OFFSET, "sport_name": "weightlifting", "score": {"strain": 9.5}})),
        ),
    ];
    let whoop: Vec<(String, String, Value)> = whoop.into_iter().map(|(t, i, v)| (t.into(), i.into(), v)).collect();
    sources::ingest(&mut s, "whoop", &whoop, &[]).unwrap();
}

/// Equal as an agent reads them: 6 and 6.0 are one number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        _ => a == b,
    }
}

#[test]
fn every_question_gets_its_answer() {
    let dir = std::env::temp_dir().join(format!("byobot-evals-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("byobot.db");
    build(&path);
    let cases: Vec<Value> = serde_json::from_str(include_str!("cases.json")).unwrap();
    let mut wrong = vec![];
    for case in &cases {
        let got = query::query(&path, case["sql"].as_str().unwrap(), 1000, 10.0).unwrap();
        let rows: Vec<Value> = got["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Value::Array(r.as_object().unwrap().values().cloned().collect()))
            .collect();
        if !same(&Value::Array(rows.clone()), &case["answer"]) {
            wrong.push(format!("{}\n  got {rows:?}\n  want {}", case["question"], case["answer"]));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every value in `want`'s rows found in the agent's answer: a number to within 0.05 or half a percent, written with
/// or without thousands separators and a unit or in words up to ninety-nine, and a string as a whole word or phrase
/// ignoring case, with `_` and a hyphen between letters read as spaces. The answer may show its working, up to ten other
/// numbers in digits for each one asked for, counting a repeated number once, but not list every number it saw.
fn holds(answer: &str, want: &Value) -> bool {
    let want: Vec<&Value> = want.as_array().unwrap().iter().flat_map(|row| row.as_array().unwrap()).collect();
    let tokens = || answer.split(|c: char| !(c.is_alphanumeric() || ".,-%".contains(c)));
    let mut digits: Vec<f64> = tokens()
        .filter_map(|t| {
            t.trim_end_matches(['.', ','])
                .trim_end_matches(|c: char| c.is_alphabetic() || c == '%')
                .replace(',', "")
                .parse()
                .ok()
        })
        .collect();
    let numbers: Vec<f64> = digits.iter().copied().chain(tokens().filter_map(spelled)).collect();
    digits.sort_by(f64::total_cmp);
    digits.dedup();
    let words = |s: &str| {
        let c: Vec<char> = s.to_lowercase().chars().collect();
        let spaced = |i: usize| i > 0 && i + 1 < c.len() && c[i - 1].is_alphabetic() && c[i + 1].is_alphabetic();
        c.iter()
            .enumerate()
            .map(|(i, &ch)| if ch == '_' || (ch == '-' && spaced(i)) { ' ' } else { ch })
            .collect::<String>()
    };
    let text = words(answer);
    let edge = |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric() || c == '-');
    let found = |w: &&Value| match w.as_f64() {
        Some(w) => numbers.iter().any(|n| (n - w).abs() <= 0.05_f64.max(w.abs() * 0.005)),
        None => {
            let phrase = words(w.as_str().unwrap());
            text.match_indices(&phrase)
                .any(|(i, _)| edge(text[..i].chars().last()) && edge(text[i + phrase.len()..].chars().next()))
        }
    };
    digits.len() <= 11 * want.iter().filter(|w| w.is_number()).count().max(1) && want.iter().all(found)
}

fn spelled(token: &str) -> Option<f64> {
    const UNITS: &str = "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen \
        sixteen seventeen eighteen nineteen";
    const TENS: &str = "twenty thirty forty fifty sixty seventy eighty ninety";
    let token = token.trim_end_matches(['.', ',']).to_lowercase();
    let unit = |w: &str| UNITS.split_whitespace().position(|u| u == w);
    let ten = |w: &str| TENS.split_whitespace().position(|t| t == w).map(|i| 20 + 10 * i);
    let n = match token.split_once('-') {
        Some((t, u)) => ten(t)? + unit(u).filter(|u| (1..10).contains(u))?,
        None => unit(&token).or_else(|| ten(&token))?,
    };
    Some(n as f64)
}

#[test]
fn a_wrong_or_partial_answer_fails() {
    let want = json!([["2026-11-02", 4612.5], ["2026-11-09", 4200.0]]);
    assert!(holds("2026-11-09: 4,200 kg, and 2026-11-02: about 4612.48 kg.", &want));
    assert!(!holds("2026-11-02: 4612.5 kg, and nothing on 2026-11-09.", &want), "a value missing");
    assert!(!holds("2026-11-02: 4612.5 kg, and 2026-11-09: 4250 kg.", &want), "a wrong value");
    let numbers = |n: i32| (0..=n).map(|n| (4612.5 + n as f64).to_string()).collect::<Vec<_>>().join(", ");
    assert!(holds(&numbers(10), &json!([[4612.5]])), "ten numbers beyond the answer");
    assert!(!holds(&numbers(11), &json!([[4612.5]])), "a dump");
    assert!(holds("Your recovery was 35%.", &json!([[35.0]])), "a unit");
    assert!(!holds("You did 9 sets on 2026-11-11.", &json!([[11]])), "a date's day is no number");
    assert!(holds("49 per minute, from WHOOP.", &json!([[49.0, "whoop"]])));
    assert!(holds("It was self-reported.", &json!([["self_reported"]])), "a hyphen for an underscore");
    assert!(!holds("You trained in a homemade gym.", &json!([["home"]])), "part of a word");
    assert!(holds("Four days.", &json!([[4]])), "a number in words");
    assert!(holds("On twenty-one days.", &json!([[21]])), "a compound number in words");
    assert!(!holds("Five days.", &json!([[4]])), "a wrong number in words");
    assert!(!holds("Someone walked.", &json!([[1]])), "a number word inside a word");
    let working = "Nov 9 to 15: 53, 54, 52, 53, 54, 52 and 53 bpm, which sum to 371 and average 53.0, so 53 in 2026.";
    assert!(holds(working, &json!([[53.0]])), "a repeated number counts once");
    let table = "| 2026-11-02 | 9 | 4,612.5 | 100, 102.5, 105 |\n| 2026-11-09 | 9 | 4,200 | 107.5, 60, 112.5 |\n\
        | 2026-11-16 | 6 | 3,487.5 | 115, 117.5 |, all 3 sets of 5.";
    assert!(holds(table, &json!([["2026-11-02", 4612.5], ["2026-11-09", 4200.0], ["2026-11-16", 3487.5]])), "a table");
    let words = ["one"; 12].join(", ");
    assert!(holds(&format!("{words}: 4612.5 kg."), &json!([[4612.5]])), "number words are not a dump");
}

/// The store the agent is asked about, written as the `example` profile of the byobot home `BYOBOT_EVALS_HOME`.
#[test]
#[ignore]
fn the_store_agents_are_asked_about() {
    let home = std::env::var("BYOBOT_EVALS_HOME").expect("BYOBOT_EVALS_HOME");
    let profile = Path::new(&home).join("profiles/example");
    std::fs::create_dir_all(&profile).unwrap();
    build(&profile.join("byobot.db"));
}

/// The agent's answers in `BYOBOT_EVALS_ANSWERS`: a list of {question, answer}, one per case.
#[test]
#[ignore]
fn an_agent_answers_every_question() {
    let answers: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(std::env::var("BYOBOT_EVALS_ANSWERS").unwrap()).unwrap())
            .unwrap();
    let cases: Vec<Value> = serde_json::from_str(include_str!("cases.json")).unwrap();
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let answer = answers.iter().find(|a| a["question"] == case["question"]);
            let text = answer.and_then(|a| a["answer"].as_str()).unwrap_or_default();
            (!holds(text, &case["answer"])).then(|| {
                format!("{}\n  got {}\n  want {}", case["question"], answer.unwrap_or(&Value::Null), case["answer"])
            })
        })
        .collect();
    assert!(wrong.is_empty(), "{} of {} wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}
