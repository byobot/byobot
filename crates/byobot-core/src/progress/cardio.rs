//! Cardio: what you logged with what your sources measured of it, each workout once.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::{IS_CARDIO, Lookback, RECENT, Row, YEAR, date, day_of, names, place, round, string, within};
use crate::error::Result;
use crate::reads::objects;
use crate::store::{Store, text};
use crate::time;

/// The library's activity for each sport sources name.
const SPORTS: [(&str, &str); 11] = [
    ("running", "outdoor_run"),
    ("track and field", "outdoor_run"),
    ("cycling", "outdoor_ride"),
    ("spin", "exercise_bike"),
    ("assault bike", "exercise_bike"),
    ("walking", "outdoor_walk"),
    ("rowing", "rower"),
    ("rowing machine", "rower"),
    ("elliptical", "elliptical"),
    ("stairs", "stair_climber"),
    ("stairmaster", "stair_climber"),
];
/// Sports that are cardio with no activity in the library.
const OTHER_SPORTS: [&str; 8] =
    ["cardio", "cross country skiing", "duathlon", "hiking", "HIIT", "jump rope", "swimming", "triathlon"];

/// One cardio effort: a run, a ride, an interval, a warmup.
struct Step {
    id: String,
    activity: String,
    /// The planned effort it's a round of.
    planned: Option<String>,
    warmup: bool,
    seconds: Option<f64>,
    rest: f64,
    /// In meters.
    distance: Option<f64>,
    /// As written, with its unit.
    written: Value,
    heart_rate: Option<f64>,
    /// The time planned to cover its distance in, in seconds.
    target: Option<(f64, f64)>,
}

/// A workout with cardio in it, from your logbook, your sources or both.
#[derive(Default)]
struct Workout {
    id: String,
    session: Option<String>,
    /// Its name, else the sport's.
    name: Value,
    started_at: Value,
    start_ms: i64,
    day: i64,
    steps: Vec<Step>,
    /// Nothing in it but cardio.
    only_cardio: bool,
    /// What a source calls it, when nothing was logged in it.
    sport: Option<String>,
    /// Seconds and meters from the source that measured the distance.
    measured: Option<(f64, f64)>,
    seconds: Option<f64>,
    heart_rate: Option<f64>,
}

/// One time you did a kind of cardio: what to compare it by, and what to show.
struct Time {
    day: i64,
    /// Seconds, and what they cover: meters for a pace, else one.
    seconds: f64,
    per: f64,
    heart_rate: Option<f64>,
    shown: Row,
}

#[derive(Default)]
struct Kind {
    activity: Option<String>,
    name: Option<String>,
    /// The distance each interval covers, as written.
    distance: Value,
    /// Intervals by time, over no distance.
    timed: bool,
    times: Vec<Time>,
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values.fold((0.0, 0), |(sum, n), v| (sum + v, n + 1));
    (n > 0).then(|| sum / f64::from(n))
}

impl Workout {
    /// How long its cardio took, with the rests between.
    fn time(&self) -> Option<f64> {
        let logged: f64 = self.steps.iter().filter_map(|s| s.seconds.map(|t| t + s.rest)).sum();
        if logged > 0.0 { Some(logged) } else { self.seconds.filter(|_| self.only_cardio) }
    }

    fn meters(&self) -> Option<f64> {
        let logged: f64 = self.steps.iter().filter_map(|s| s.distance).sum();
        self.measured.filter(|_| self.only_cardio).map(|m| m.1).or((logged > 0.0).then_some(logged))
    }

    fn beats(&self) -> Option<f64> {
        let logged = || average_beats(&self.steps.iter().collect::<Vec<_>>());
        self.heart_rate.filter(|_| self.only_cardio).or_else(logged)
    }

    fn main(&self) -> impl Iterator<Item = &Step> {
        self.steps.iter().filter(|s| !s.warmup)
    }

    /// Its intervals: the steps over a distance done more than once, by activity and distance.
    fn intervals(&self) -> BTreeMap<(&str, i64), Vec<&Step>> {
        let mut by: BTreeMap<(&str, i64), Vec<&Step>> = BTreeMap::new();
        for step in self.main().filter(|s| s.seconds.is_some()) {
            if let Some(meters) = step.distance {
                by.entry((&step.activity, meters.round() as i64)).or_default().push(step);
            }
        }
        by.retain(|_, steps| steps.len() > 1);
        by
    }

    /// Its intervals by time: the rounds of one planned effort with no distance, by activity.
    fn timed(&self) -> BTreeMap<&str, Vec<&Step>> {
        let mut rounds: BTreeMap<&str, Vec<&Step>> = BTreeMap::new();
        for step in self.main().filter(|s| s.seconds.is_some() && s.distance.is_none()) {
            if let Some(planned) = &step.planned {
                rounds.entry(planned).or_default().push(step);
            }
        }
        let mut by: BTreeMap<&str, Vec<&Step>> = BTreeMap::new();
        for step in rounds.into_values().filter(|r| r.len() > 1).flatten() {
            by.entry(&step.activity).or_default().push(step);
        }
        by
    }

    /// The steps that aren't intervals, by activity.
    fn steady(&self) -> BTreeMap<&str, Vec<&Step>> {
        let (intervals, timed) = (self.intervals(), self.timed());
        let mut by: BTreeMap<&str, Vec<&Step>> = BTreeMap::new();
        for step in self.main() {
            let repeats = step.distance.is_some_and(|m| intervals.contains_key(&(&*step.activity, m.round() as i64)));
            if !repeats && !timed.values().flatten().any(|s| s.id == step.id) {
                by.entry(&step.activity).or_default().push(step);
            }
        }
        by
    }

    /// What you did once and steadily with nothing else, so what a source measured is that.
    fn one_steady(&self) -> bool {
        self.only_cardio && self.intervals().is_empty() && self.timed().is_empty() && self.steady().len() <= 1
    }

    fn shown(&self) -> Row {
        let mut out = Map::from_iter([("id".to_string(), self.id.as_str().into())]);
        let mut put = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                out.insert(key.into(), value);
            }
        };
        put("session_id", self.session.as_deref().map(Value::from));
        put("started_at", Some(self.started_at.clone()));
        put("name", Some(self.name.clone()).filter(|n| !n.is_null()));
        let sport = self.sport.as_deref().and_then(activity_for);
        put("activity_id", self.main().next().map(|s| s.activity.as_str()).or(sport).map(Value::from));
        put("duration", self.time().map(|t| json!(t.round())));
        put("distance", self.meters().map(|m| json!(m.round())));
        put("heart_rate", self.beats().map(|b| json!(b.round())));
        let most = self.intervals().into_values().max_by_key(Vec::len);
        let far = most.map(|steps| json!({"count": steps.len(), "distance": steps[0].written}));
        let long = || {
            let steps = self.timed().into_values().max_by_key(Vec::len)?;
            let each = steps[0].target.map(|t| t.1).or(steps[0].seconds)?;
            Some(json!({"count": steps.len(), "duration": each.round()}))
        };
        put("intervals", far.or_else(long));
        if self.one_steady() {
            put("pace", self.pace().map(|(s, m)| json!(round(s / m * 1000.0))));
            let one: Vec<&Step> = self.main().collect();
            let lacks = one.len() == 1 && one[0].seconds.is_some() && self.meters().is_none();
            put("lacks_distance", lacks.then(|| one[0].id.as_str().into()));
        }
        out
    }

    /// The seconds and meters of its one steady stretch: logged, else measured by a source.
    fn pace(&self) -> Option<(f64, f64)> {
        self.steady().into_values().next().and_then(|steps| covered(&steps)).or(self.measured)
    }
}

/// The seconds and meters of `steps`, where each has both.
fn covered(steps: &[&Step]) -> Option<(f64, f64)> {
    let pairs: Option<Vec<(f64, f64)>> = steps.iter().map(|s| Some((s.seconds?, s.distance?))).collect();
    pairs.map(|p| p.iter().fold((0.0, 0.0), |sum, s| (sum.0 + s.0, sum.1 + s.1))).filter(|p| p.1 > 0.0)
}

/// Their average heart rate, by how long each took.
fn average_beats(steps: &[&Step]) -> Option<f64> {
    let read = steps.iter().filter_map(|s| Some((s.heart_rate?, s.seconds?)));
    let (beats, seconds) = read.fold((0.0, 0.0), |(b, t), (bpm, s)| (b + bpm * s, t + s));
    (seconds > 0.0).then(|| beats / seconds)
}

fn activity_for(sport: &str) -> Option<&'static str> {
    SPORTS.iter().find(|(name, _)| *name == sport).map(|(_, id)| *id)
}

fn is_cardio(sport: &str) -> bool {
    activity_for(sport).is_some() || OTHER_SPORTS.contains(&sport)
}

/// The cardio logged up to today, by session, or by itself without one.
fn steps(store: &Store, today: i64) -> Result<Vec<Workout>> {
    let sql = format!(
        "SELECT e.id, e.session_id, e.activity_id, e.planned_effort_id, e.warmup, e.started_at, e.start_ms, e.local_date, s.name, \
         s.started_at AS session_start, s.start_ms AS session_ms, s.local_date AS session_date, \
         t.std_min AS target_min, t.std_max AS target_max, t.std_value AS target, m.code, m.value, m.unit, m.std_value, \
         NOT EXISTS (SELECT 1 FROM efforts o WHERE o.session_id = e.session_id \
           AND NOT EXISTS (SELECT 1 FROM activities a, json_each(a.tags) c WHERE a.id = o.activity_id AND c.value = 'cardio') \
         ) AS only_cardio \
         FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id \
         LEFT JOIN metrics m ON m.owner_kind = 'effort' AND m.owner_id = e.id AND m.part_id = '' AND m.value IS NOT NULL \
         LEFT JOIN metrics t ON t.owner_kind = 'planned_session' AND t.owner_id = e.planned_session_id \
           AND t.part_id = e.planned_effort_id AND t.code = 'duration' \
         WHERE e.status IS NOT 'skipped' AND e.status IS NOT 'cancelled' AND s.status IS NOT 'in_progress' \
           AND {IS_CARDIO} AND e.local_date <= ? ORDER BY coalesce(s.start_ms, e.start_ms), coalesce(s.id, e.id), e.start_ms, e.id"
    );
    let mut out: Vec<Workout> = vec![];
    for r in objects(store, &sql, &[text(&date(today)?)])? {
        let (id, session) = (string(&r, "id"), r["session_id"].as_str().map(String::from));
        let of = session.clone().unwrap_or_else(|| id.clone());
        if out.last().is_none_or(|w| w.id != of) {
            let at = |own: &str, session: &str| if r[session].is_null() { r[own].clone() } else { r[session].clone() };
            let day = at("local_date", "session_date").as_str().and_then(time::date).map(time::days);
            out.push(Workout {
                id: of,
                session,
                name: r["name"].clone(),
                started_at: at("started_at", "session_start"),
                start_ms: at("start_ms", "session_ms").as_i64().unwrap_or_default(),
                day: day.unwrap_or_default(),
                only_cardio: r["only_cardio"] == 1,
                ..Workout::default()
            });
        }
        let Some(workout) = out.last_mut() else { continue };
        if workout.steps.last().is_none_or(|s| s.id != id) {
            let exact = r["target"].as_f64();
            let target = r["target_min"].as_f64().or(exact).zip(r["target_max"].as_f64().or(exact));
            workout.steps.push(Step {
                id,
                activity: string(&r, "activity_id"),
                planned: r["planned_effort_id"].as_str().map(String::from),
                warmup: !r["warmup"].is_null(),
                seconds: None,
                rest: 0.0,
                distance: None,
                written: Value::Null,
                heart_rate: None,
                target,
            });
        }
        let (Some(step), Some(value)) = (workout.steps.last_mut(), r["value"].as_f64()) else { continue };
        let own = r["std_value"].as_f64().unwrap_or(value);
        match r["code"].as_str() {
            Some("duration") if own > 0.0 => step.seconds = Some(own),
            Some("rest") => step.rest = own,
            Some("distance") if own > 0.0 => {
                step.distance = Some(own);
                step.written = json!({"value": value, "unit": r["unit"]});
            }
            Some("heart_rate") => step.heart_rate = Some(own),
            _ => {}
        }
    }
    Ok(out)
}

/// Every workout with cardio up to today, each once, in the order done: what you logged, with what your sources
/// measured of it, and what only a source saw.
fn cardio_workouts(store: &Store, today: i64) -> Result<Vec<Workout>> {
    let mut out = steps(store, today)?;
    let by_session: BTreeMap<String, usize> = out.iter().enumerate().map(|(i, w)| (w.id.clone(), i)).collect();
    let sql = "SELECT w.id, w.name, w.started_at, w.start_ms, w.local_date, \
        (SELECT id FROM workout_items WHERE workout_id = w.id AND kind = 'session') AS session_id, \
        (SELECT group_concat(ss.name, char(10)) FROM workout_items i JOIN source_sessions ss ON ss.id = i.id \
           WHERE i.workout_id = w.id AND i.kind = 'source_record') AS sports, \
        EXISTS (SELECT 1 FROM workout_items i JOIN efforts e ON e.session_id = i.id \
           WHERE i.workout_id = w.id AND i.kind = 'session') AS logged, \
        (SELECT std_value FROM workout_metrics WHERE workout_id = w.id AND code = 'duration') AS seconds, \
        (SELECT std_value FROM workout_metrics WHERE workout_id = w.id AND code = 'heart_rate') AS heart_rate, \
        d.std_value AS meters, (SELECT std_value FROM metrics WHERE owner_kind = d.from_kind AND owner_id = d.from_id \
           AND part_id = '' AND code = 'duration') AS measured \
        FROM workouts w LEFT JOIN workout_metrics d ON d.workout_id = w.id AND d.code = 'distance' \
        WHERE w.local_date <= ? ORDER BY w.start_ms, w.id";
    for r in objects(store, sql, &[text(&date(today)?)])? {
        let positive = |key: &str| r[key].as_f64().filter(|v| *v > 0.0);
        let measured = positive("measured").zip(positive("meters"));
        let session = r["session_id"].as_str();
        if let Some(&at) = session.and_then(|s| by_session.get(s)) {
            let workout = &mut out[at];
            (workout.measured, workout.seconds, workout.heart_rate) =
                (measured, positive("seconds"), positive("heart_rate"));
            continue;
        }
        let sports = r["sports"].as_str().unwrap_or_default();
        let Some(sport) = sports.lines().find(|s| is_cardio(s)).filter(|_| r["logged"] == 0) else { continue };
        out.push(Workout {
            id: string(&r, "id"),
            session: session.map(String::from),
            name: r["name"].clone(),
            started_at: r["started_at"].clone(),
            start_ms: r["start_ms"].as_i64().unwrap_or_default(),
            day: day_of(&r),
            only_cardio: true,
            sport: Some(sport.into()),
            measured,
            seconds: positive("seconds"),
            heart_rate: positive("heart_rate"),
            ..Workout::default()
        });
    }
    out.sort_by(|a, b| (a.start_ms, &a.id).cmp(&(b.start_ms, &b.id)));
    Ok(out)
}

/// What you did of each kind of cardio: an activity done steadily, intervals of one distance, or intervals by time.
fn kinds(workouts: &[Workout]) -> BTreeMap<String, Kind> {
    let mut out: BTreeMap<String, Kind> = BTreeMap::new();
    for w in workouts {
        let shown = || {
            Map::from_iter([
                ("workout_id".to_string(), w.id.as_str().into()),
                ("started_at".into(), w.started_at.clone()),
            ])
        };
        for ((activity, meters), steps) in w.intervals() {
            let times: Vec<f64> = steps.iter().filter_map(|s| s.seconds).collect();
            let mut time = shown();
            time.insert("count".into(), times.len().into());
            time.insert("fastest".into(), times.iter().copied().fold(f64::INFINITY, f64::min).round().into());
            time.insert("slowest".into(), times.iter().copied().fold(0.0, f64::max).round().into());
            time.insert("each".into(), times.iter().map(|t| t.round()).collect());
            if let Some((low, high)) = steps[0].target {
                time.insert("target".into(), json!({"min": low, "max": high}));
                let hit = times.iter().filter(|t| (low..=high).contains(&t.round())).count();
                time.insert("on_target".into(), hit.into());
            }
            let kind = out.entry(format!("{activity} {meters}")).or_default();
            kind.activity = Some(activity.into());
            kind.distance = steps[0].written.clone();
            kind.times.push(Time {
                day: w.day,
                seconds: times.iter().sum(),
                per: times.len() as f64,
                heart_rate: average_beats(&steps),
                shown: time,
            });
        }
        for (activity, steps) in w.timed() {
            let mut time = shown();
            time.insert("count".into(), steps.len().into());
            let kind = out.entry(format!("{activity} intervals")).or_default();
            (kind.activity, kind.timed) = (Some(activity.into()), true);
            let (seconds, heart_rate) = (steps.iter().filter_map(|s| s.seconds).sum(), average_beats(&steps));
            kind.times.push(Time { day: w.day, seconds, per: 0.0, heart_rate, shown: time });
        }
        let steady = w.steady();
        let activity = match (steady.len(), &w.sport) {
            (0, Some(sport)) => vec![(activity_for(sport), sport.as_str(), None)],
            _ => steady.into_iter().map(|(id, steps)| (Some(id), id, Some(steps))).collect(),
        };
        for (activity, name, steps) in activity {
            let its = steps.as_deref();
            let pace = its.and_then(covered).or_else(|| w.pace().filter(|_| w.one_steady()));
            let logged: f64 = steps.iter().flatten().filter_map(|s| s.seconds).sum();
            let seconds = if logged > 0.0 { Some(logged) } else { w.time() };
            let Some((seconds, per)) = pace.map(|(s, m)| (s, m / 1000.0)).or(seconds.map(|s| (s, 0.0))) else {
                continue;
            };
            let kind = out.entry(activity.unwrap_or(name).to_string()).or_default();
            kind.activity = activity.map(String::from);
            kind.name = activity.is_none().then(|| name.into());
            let heart_rate = w.beats().filter(|_| w.one_steady()).or_else(|| its.and_then(average_beats));
            kind.times.push(Time { day: w.day, seconds, per, heart_rate, shown: shown() });
        }
    }
    out
}

impl Kind {
    /// The kind over the lookback: what it is now, how that differs from then, and each time. By pace once a time has
    /// a distance, and then only the times that do.
    fn over(mut self, over: Lookback, newest: i64) -> Option<Value> {
        let last = self.times.last()?.day;
        let workouts = self.times.iter().filter(|t| t.day > over.today - YEAR).count();
        let paced = self.times.iter().any(|t| t.per > 0.0);
        if paced {
            self.times.retain(|t| t.per > 0.0);
        } else {
            self.times.iter_mut().for_each(|t| t.per = 1.0);
        }
        let interval = !self.distance.is_null();
        let measure = if interval {
            "interval"
        } else if paced {
            "pace"
        } else {
            "duration"
        };
        let precise = |v: f64| if interval || !paced { v.round() } else { round(v) };
        let days: Vec<i64> = self.times.iter().map(|t| t.day).collect();
        let average = |window: (i64, i64)| {
            let found = self.times.iter().filter(|t| within(t.day, window));
            let (seconds, per) = found.fold((0.0, 0.0), |(s, p), t| (s + t.seconds, p + t.per));
            (per > 0.0).then(|| seconds / per)
        };
        let beats =
            |window: (i64, i64)| mean(self.times.iter().filter(|t| within(t.day, window)).filter_map(|t| t.heart_rate));
        let latest = *days.last()?;
        let current = last > newest - RECENT;
        let window = over.now(&days).unwrap_or((latest - RECENT, latest));
        let then = over.now(&days).filter(|_| current && self.times.len() > 1).and_then(|_| over.then(&days));
        let from_the_first = then.is_some_and(|t| t.0 >= over.before());
        let compared = if from_the_first { (latest - 1, latest) } else { window };
        let change = then.and_then(average).zip(average(compared)).map(|(then, now)| precise(now) - precise(then));
        let mut out = json!({"measure": measure, "workouts": workouts, "last_on": date(last).ok()?, "current": current,
            "now": precise(average(window)?), "change": change.map(round)});
        for (key, value) in [
            ("activity_id", json!(self.activity)),
            ("name", json!(self.name)),
            ("distance", self.distance.clone()),
            ("timed", self.timed.then_some(true).into()),
            ("heart_rate", json!(beats(window).map(f64::round))),
        ] {
            if !value.is_null() {
                out[key] = value;
            }
        }
        let times = self.times.into_iter().filter(|t| over.holds(t.day)).map(|t| {
            let mut shown = t.shown;
            shown.insert("value".into(), precise(t.seconds / t.per).into());
            if let Some(bpm) = t.heart_rate {
                shown.insert("heart_rate".into(), bpm.round().into());
            }
            Value::Object(shown)
        });
        out["times"] = times.collect();
        Some(out)
    }
}

/// The Monday of `day`'s week. 1970 began on a Thursday.
fn monday(day: i64) -> i64 {
    day - (day + 3).rem_euclid(7)
}

/// Cardio over the last `days`.
pub(crate) fn cardio(store: &mut Store, days: i64) -> Result<Value> {
    let over = Lookback::of(store, days)?;
    let mut out = over.bounds()?;
    let all = cardio_workouts(store, over.today)?;
    let names = names(store)?;
    let newest = all.last().map_or(over.today, |w| w.day);
    let mut found: Vec<Value> = kinds(&all).into_values().filter_map(|k| k.over(over, newest)).collect();
    found.sort_by_cached_key(|k| place(k, &names));
    let recent: Vec<&Workout> = all.iter().filter(|w| over.holds(w.day)).collect();
    let spent = |of: &[&Workout]| {
        of.iter().fold((0.0, 0.0), |(s, m), w| (s + w.time().unwrap_or(0.0), m + w.meters().unwrap_or(0.0)))
    };
    let trained = over.weeks_since(all.first().map_or(over.today, |w| w.day));
    let (seconds, meters) = spent(&recent);
    out.insert(
        "per_week".into(),
        json!({"duration": (seconds / trained).round(), "distance": (meters / trained).round()}),
    );
    let count = (days as f64 / 7.0).round().max(1.0) as i64;
    let weeks: Vec<Value> = (0..count)
        .rev()
        .map(|back| {
            let start = monday(over.today) - 7 * back;
            let its: Vec<&Workout> = all.iter().filter(|w| within(w.day, (start - 1, start + 6))).collect();
            let (seconds, meters) = spent(&its);
            Ok(json!({"starts_on": date(start)?, "duration": seconds.round(), "distance": meters.round()}))
        })
        .collect::<Result<_>>()?;
    out.insert("weeks".into(), weeks.into());
    out.insert("kinds".into(), found.into());
    out.insert("workouts".into(), recent.iter().rev().map(|w| Value::Object(w.shown())).collect());
    Ok(out.into())
}
