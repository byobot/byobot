//! The weight and reps to do next, from the last time you did the exercise for those reps at that gym. More weight once
//! it's earned, one more rep on a set that felt easy, a tenth less after two misses, and otherwise the same.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use jiff::civil::Date;
use rusqlite::types::Value as SqlValue;
use serde_json::{Map, Value, json};

use crate::contract::text;
use crate::error::Result;
use crate::plans::{self, DAY};
use crate::reads::{json as number, objects};
use crate::store::Store;
use crate::time;

/// How far back a last time is looked for, and how long away before nothing goes up.
const A_YEAR: i64 = 366;
const AWAY: i64 = 28;
/// A weight someone set, which stands, and one that isn't a weight at all.
const SET: [&str; 3] = ["load", "assistance", "pct_of_1rm"];
/// Loads whose numbers mean the same in every gym.
const CARRIED: [&str; 4] = ["barbell", "dumbbell", "kettlebell", "bodyweight"];

/// How a set felt, or should.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Feel {
    Failure,
    Solid,
    Easy,
}

/// The reps left, from a target or a logged set: what it says of them, or 10 less its RPE.
fn left(metrics: &Value) -> Option<f64> {
    let given = |code: &str| {
        let m = &metrics[code];
        [&m["value"], &m["min"], &m["max"]].into_iter().find_map(Value::as_f64)
    };
    given("rir").or_else(|| given("rpe").map(|rpe| 10.0 - rpe))
}

impl Feel {
    /// Solid when nothing says how it felt.
    fn of(left: Option<f64>) -> Feel {
        match left {
            Some(left) if left >= 3.0 => Feel::Easy,
            Some(left) if left < 1.0 => Feel::Failure,
            _ => Feel::Solid,
        }
    }
}

/// What a planned set asks for. Sets that ask for the same compare.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Asked {
    low: Option<f64>,
    high: Option<f64>,
    feel: Feel,
}

impl Asked {
    fn of(effort: &Value) -> Asked {
        let metrics = &effort["metrics"];
        let reps = |bound: &str| metrics["reps"][bound].as_f64();
        let value = reps("value");
        Asked { low: value.or(reps("min")), high: value.or(reps("max")), feel: Feel::of(left(metrics)) }
    }

    fn takes(&self, reps: Option<f64>) -> bool {
        reps.is_none_or(|r| self.low.is_none_or(|low| r >= low) && self.high.is_none_or(|high| r <= high))
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Load {
    /// `load`, or `assistance`, where less is harder.
    code: &'static str,
    value: f64,
    unit: String,
}

impl Load {
    fn step(&self) -> f64 {
        if self.unit == "kg" { 2.5 } else { 5.0 }
    }

    fn harder(&self) -> Load {
        let value = if self.code == "load" { self.value + self.step() } else { self.value - self.step() };
        Load { value: value.max(0.0), ..self.clone() }
    }

    /// A tenth easier, and at least one step.
    fn easier(&self) -> Load {
        let step = self.step();
        let round = |v: f64| (v / step).round() * step;
        let value = if self.code == "load" {
            let down = round(self.value * 0.9).min(self.value - step);
            if down > 0.0 { down } else { self.value }
        } else {
            round(self.value * 1.1).max(self.value + step)
        };
        Load { value, ..self.clone() }
    }

    fn measure(&self) -> Value {
        json!({"value": number(SqlValue::Real(self.value)), "unit": self.unit})
    }
}

#[derive(Clone)]
struct Set {
    reps: Option<f64>,
    load: Option<Load>,
    left: Option<f64>,
    warmup: bool,
    /// The day and the planned effort it carried out.
    answers: Option<(String, String)>,
}

impl Set {
    fn shown(&self) -> Value {
        let mut out = Map::new();
        out.extend(self.reps.map(|r| ("reps".to_string(), number(SqlValue::Real(r)))));
        out.extend(self.load.as_ref().map(|l| (l.code.to_string(), l.measure())));
        out.extend(self.left.map(|l| ("rir".to_string(), number(SqlValue::Real(l)))));
        out.into()
    }
}

/// One time an activity was done: a session's sets, or a set logged without one.
struct Time {
    date: Option<Date>,
    location: Option<String>,
    at: i64,
    sets: Vec<Set>,
}

/// One set to do: the planned effort's id, in the round it comes up.
struct ToDo {
    effort: String,
    set: Set,
}

/// The sets to do of an activity that ask for the same, in order.
struct Group {
    activity: String,
    warmup: bool,
    asked: Asked,
    efforts: Vec<String>,
}

fn groups(blocks: &Value) -> Vec<Group> {
    let mut out: Vec<Group> = vec![];
    for block in blocks.as_array().into_iter().flatten() {
        for _ in 0..block["rounds"].as_i64().unwrap_or(1) {
            for e in block["efforts"].as_array().into_iter().flatten() {
                let (activity, warmup) = (text(&e["activity_id"]), e["warmup"] == true);
                let asked = Asked::of(e);
                let same =
                    |g: &&mut Group| g.activity == activity && g.warmup == warmup && (warmup || g.asked == asked);
                match out.iter_mut().find(same) {
                    Some(group) => group.efforts.push(text(&e["id"])),
                    None => out.push(Group { activity, warmup, asked, efforts: vec![text(&e["id"])] }),
                }
            }
        }
    }
    out
}

/// What a set to do comes to, why, and the last time it's from.
struct Next<'a> {
    why: &'static str,
    sets: Vec<Set>,
    last: Option<(&'a Time, Vec<Set>)>,
}

/// When and where a workout is done, and what its plan does with weights.
pub(crate) struct Occasion<'a> {
    pub on: Date,
    /// Only what was done before this counts, for a workout already started.
    pub before: Option<i64>,
    pub location: Option<&'a str>,
    pub repeat: bool,
}

pub(crate) struct Weights<'a> {
    store: &'a Store,
    load_types: BTreeMap<String, String>,
    here: Option<String>,
    times: RefCell<BTreeMap<String, Rc<Vec<Time>>>>,
    days: RefCell<BTreeMap<String, Rc<Value>>>,
}

impl<'a> Weights<'a> {
    pub(crate) fn new(store: &'a Store) -> Result<Weights<'a>> {
        let rows = objects(store, "SELECT id, load_type FROM activities WHERE load_type IS NOT NULL", &[])?;
        let load_types = rows.into_iter().map(|r| (text(&r["id"]), text(&r["load_type"]))).collect();
        let here = store.current("setting", "current_location")?;
        let here = here.and_then(|e| e["payload"]["value"].as_str().map(String::from));
        Ok(Weights { store, load_types, here, times: RefCell::default(), days: RefCell::default() })
    }

    /// Every time `activity` was done, newest first.
    fn times(&self, activity: &str) -> Result<Rc<Vec<Time>>> {
        if let Some(held) = self.times.borrow().get(activity) {
            return Ok(held.clone());
        }
        let sql = "SELECT e.id, coalesce(e.session_id, e.id) AS time, coalesce(e.location_id, s.location_id) AS location_id, \
                   e.local_date, e.start_ms, e.warmup, e.planned_session_id, e.planned_effort_id, m.code, m.value, m.unit \
                   FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id LEFT JOIN metrics m ON m.owner_kind = 'effort' \
                   AND m.owner_id = e.id AND m.code IN ('reps', 'load', 'assistance', 'rir', 'rpe') \
                   WHERE e.activity_id = ? AND e.status IS NOT 'skipped' ORDER BY e.start_ms, e.id";
        let mut times: BTreeMap<String, Time> = BTreeMap::new();
        let mut last = String::new();
        for r in objects(self.store, sql, &[SqlValue::Text(activity.into())])? {
            let time = times.entry(text(&r["time"])).or_insert_with(|| Time {
                date: r["local_date"].as_str().and_then(time::date),
                location: r["location_id"].as_str().map(String::from),
                at: 0,
                sets: vec![],
            });
            time.at = r["start_ms"].as_i64().unwrap_or_default();
            let id = text(&r["id"]);
            if id != last {
                last = id;
                let answers = r["planned_session_id"].as_str().zip(r["planned_effort_id"].as_str());
                time.sets.push(Set {
                    reps: None,
                    load: None,
                    left: None,
                    warmup: !r["warmup"].is_null(),
                    answers: answers.map(|(day, effort)| (day.into(), effort.into())),
                });
            }
            let (Some(set), Some(value)) = (time.sets.last_mut(), r["value"].as_f64()) else { continue };
            let load = |code| Load { code, value, unit: text(&r["unit"]) };
            match r["code"].as_str() {
                Some("reps") => set.reps = Some(value),
                Some("load") => set.load = Some(load("load")),
                Some("assistance") if set.load.is_none() => set.load = Some(load("assistance")),
                Some("rir") => set.left = Some(value),
                Some("rpe") => set.left = set.left.or(Some(10.0 - value)),
                _ => {}
            }
        }
        let mut times: Vec<Time> = times.into_values().collect();
        times.sort_by_key(|t| std::cmp::Reverse(t.at));
        let times = Rc::new(times);
        self.times.borrow_mut().insert(activity.into(), times.clone());
        Ok(times)
    }

    /// The blocks of the planned session `id`, as it was done.
    fn blocks_of(&self, id: &str) -> Result<Rc<Value>> {
        if let Some(held) = self.days.borrow().get(id) {
            return Ok(held.clone());
        }
        let found = self.store.current(DAY, id)?.map(|e| e["payload"]["blocks"].clone()).unwrap_or_default();
        let found = Rc::new(found);
        self.days.borrow_mut().insert(id.into(), found.clone());
        Ok(found)
    }

    /// The sets of `time` that asked for what `group` does, and whether all of them were done. Without any, those whose
    /// reps it asks for.
    fn asked_there(&self, group: &Group, time: &Time) -> Result<(Vec<Set>, bool)> {
        let mut same = vec![];
        let mut wanted: BTreeMap<String, usize> = BTreeMap::new();
        for set in time.sets.iter().filter(|s| !s.warmup) {
            let Some((day, effort)) = &set.answers else { continue };
            let blocks = self.blocks_of(day)?;
            let there = groups(&blocks).into_iter().find(|g| g.efforts.contains(effort));
            if let Some(there) = there.filter(|g| g.asked == group.asked) {
                wanted.insert(day.clone(), there.efforts.len());
                same.push(set.clone());
            }
        }
        let all = same.len() >= wanted.values().sum();
        Ok((same, all))
    }

    /// The last times `group` was done at `location`, newest first, two at most: the sets, and whether it was all done.
    fn last_times<'t>(&self, group: &Group, times: &[&'t Time]) -> Result<Vec<(&'t Time, Vec<Set>, bool)>> {
        let mut out = vec![];
        for time in times {
            let (sets, all) = self.asked_there(group, time)?;
            if !sets.is_empty() {
                out.push((*time, sets, all));
            }
            if out.len() == 2 {
                return Ok(out);
            }
        }
        if out.is_empty() {
            for time in times {
                let sets: Vec<Set> =
                    time.sets.iter().filter(|s| !s.warmup && group.asked.takes(s.reps)).cloned().collect();
                if !sets.is_empty() {
                    return Ok(vec![(*time, sets, true)]);
                }
            }
        }
        Ok(out)
    }

    fn next<'t>(&self, group: &Group, times: &'t [Time], occasion: &Occasion) -> Result<Next<'t>> {
        let recent = |t: &&Time| {
            occasion.before.is_none_or(|before| t.at < before)
                && t.date.is_none_or(|d| d >= plans::plus(occasion.on, -A_YEAR))
        };
        let all: Vec<&Time> = times.iter().filter(recent).collect();
        let location = occasion.location.or(self.here.as_deref());
        let here: Vec<&Time> =
            all.iter().copied().filter(|t| location.is_none() || t.location.as_deref() == location).collect();
        if group.warmup {
            return Ok(self.warmed_up(group, &here));
        }
        let mut found = self.last_times(group, &here)?;
        let mut elsewhere = false;
        if found.is_empty() && self.carries(&group.activity) {
            found = self.last_times(group, &all)?;
            elsewhere = !found.is_empty();
        }
        let mut found = found.into_iter();
        let Some((time, last, done)) = found.next() else { return Ok(Next { why: "first", sets: vec![], last: None }) };
        let before = found.next().map(|(_, sets, _)| sets);
        let away = time.date.is_some_and(|d| d < plans::plus(occasion.on, -AWAY));
        let steady = occasion.repeat || away || elsewhere;
        let (why, sets) = progressed(&group.asked, group.efforts.len(), &last, done, before.as_deref(), steady);
        Ok(Next { why: if elsewhere { "elsewhere" } else { why }, sets, last: Some((time, last)) })
    }

    /// A weight from another gym is a place to start for a load that means the same there.
    fn carries(&self, activity: &str) -> bool {
        self.load_types.get(activity).is_some_and(|l| CARRIED.contains(&l.as_str()))
    }

    /// The warmup sets of last time.
    fn warmed_up<'t>(&self, group: &Group, here: &[&'t Time]) -> Next<'t> {
        let warmups = |t: &&'t Time| -> Option<(&'t Time, Vec<Set>)> {
            let sets: Vec<Set> = t.sets.iter().filter(|s| s.warmup).cloned().collect();
            Some((*t, sets)).filter(|(_, sets)| !sets.is_empty())
        };
        match here.iter().find_map(warmups) {
            Some((time, last)) => {
                let sets = last.iter().take(group.efforts.len()).cloned().collect();
                Next { why: "same", sets, last: Some((time, last)) }
            }
            None => Next { why: "first", sets: vec![], last: None },
        }
    }

    /// Fill in the weight of each planned effort of `payload` that has none, and say for each why it's that and what was
    /// done last time. One someone set stands.
    pub(crate) fn fill(&self, payload: &mut Value, occasion: &Occasion) -> Result<BTreeMap<String, Value>> {
        let mut to_do: Vec<ToDo> = vec![];
        let mut said: BTreeMap<String, Value> = BTreeMap::new();
        for group in groups(&payload["blocks"]) {
            let weighed = self.load_types.contains_key(&group.activity);
            if !weighed && group.asked.low.or(group.asked.high).is_none() {
                continue;
            }
            let times = self.times(&group.activity)?;
            let next = self.next(&group, &times, occasion)?;
            for effort in &group.efforts {
                let from = next.last.as_ref().map(|(time, sets)| {
                    json!({"date": time.date.map(|d| d.to_string()), "location_id": time.location,
                        "sets": sets.iter().map(Set::shown).collect::<Vec<_>>()})
                });
                let mut out = json!({"why": next.why});
                if let Some(from) = from {
                    out["last"] = from;
                }
                said.entry(effort.clone()).or_insert(out);
            }
            let efforts = group.efforts.into_iter();
            to_do.extend(efforts.zip(next.sets).map(|(effort, set)| ToDo { effort, set }));
        }
        for e in crate::live::efforts_mut(payload) {
            let id = text(&e["id"]);
            let sets: Vec<&Set> = to_do.iter().filter(|t| t.effort == id).map(|t| &t.set).collect();
            let Some(out) = said.get_mut(&id) else { continue };
            let load = together(&sets);
            let set = SET.into_iter().find(|code| e["metrics"].get(code).is_some());
            match (set, &load) {
                (Some(code), Some((ours, measure))) if *ours == code && e["metrics"][code] == *measure => {}
                (Some(_), _) => {
                    out["why"] = "set".into();
                    continue;
                }
                (None, Some((code, measure))) => {
                    if e["metrics"].is_null() {
                        e["metrics"] = json!({});
                    }
                    e["metrics"][*code] = measure.clone();
                }
                (None, None) => {}
            }
            if !sets.is_empty() {
                out["sets"] = sets.iter().map(|s| s.shown()).collect();
            }
        }
        Ok(said)
    }
}

/// The one weight the rounds of a planned effort share, or their range.
fn together(sets: &[&Set]) -> Option<(&'static str, Value)> {
    let loads: Vec<&Load> = sets.iter().filter_map(|s| s.load.as_ref()).collect();
    let first = loads.first()?;
    let values = || loads.iter().map(|l| l.value);
    let (low, high) = (values().fold(f64::MAX, f64::min), values().fold(f64::MIN, f64::max));
    if low == high {
        return Some((first.code, first.measure()));
    }
    let ends = [low, high].map(|v| number(SqlValue::Real(v)));
    Some((first.code, json!({"min": ends[0], "max": ends[1], "unit": first.unit})))
}

/// What `count` sets that ask for `asked` come to after `last`, and why. `done` says all of last time's sets were, and
/// `before` is the time before it. Nothing goes up or down while `steady`.
fn progressed(
    asked: &Asked,
    count: usize,
    last: &[Set],
    done: bool,
    before: Option<&[Set]>,
    steady: bool,
) -> (&'static str, Vec<Set>) {
    let felt = |s: &Set| Feel::of(s.left);
    let reached = |s: &Set, reps: Option<f64>| reps.is_some_and(|r| s.reps.is_some_and(|did| did >= r));
    let missed = |sets: &[Set]| sets.first().is_some_and(|s| asked.low.is_some() && !reached(s, asked.low));
    let easier = |s: &Set| felt(s) > asked.feel && (asked.low.is_none() || reached(s, asked.low));
    let topped = last.iter().all(|s| reached(s, asked.high) && felt(s) >= asked.feel);
    let heavy_step = last.iter().filter_map(|s| s.load.as_ref()).any(|l| l.step() > 0.1 * l.value);
    let earned = if heavy_step {
        topped && last.iter().all(|s| easier(s) || felt(s) == Feel::Easy)
    } else {
        topped || last.iter().all(easier)
    };
    let loaded = last.iter().all(|s| s.load.is_some()) && asked.low.or(asked.high).is_some();
    let all = |change: fn(&Load) -> Load| -> Vec<Set> {
        let next = |i: usize| last.get(i).or(last.last()).cloned();
        let next = (0..count).filter_map(next);
        next.map(|s| Set { reps: asked.low.or(asked.high), load: s.load.as_ref().map(change), left: None, ..s })
            .collect()
    };
    if !steady && loaded && done && earned {
        return ("raised", all(Load::harder));
    }
    if !steady && loaded && missed(last) && before.is_some_and(missed) {
        return ("lowered", all(Load::easier));
    }
    let mut more = false;
    let sets = (0..count)
        .filter_map(|i| {
            let set = last.get(i).or(last.last())?;
            let kept = set.reps.map(|r| asked.low.map_or(r, |low| r.max(low)));
            let kept = kept.map(|r| asked.high.map_or(r, |high| r.min(high)));
            let up = !steady && i < last.len() && easier(set) && kept.is_some_and(|r| asked.high.is_none_or(|h| r < h));
            more |= up;
            Some(Set { reps: kept.map(|r| if up { r + 1.0 } else { r }), left: None, ..set.clone() })
        })
        .collect();
    (if more { "more_reps" } else { "same" }, sets)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANGE: Asked = Asked { low: Some(5.0), high: Some(8.0), feel: Feel::Solid };

    /// Sets of `(reps, reps left)` at `lb`.
    fn sets(lb: f64, did: &[(f64, f64)]) -> Vec<Set> {
        let load = Load { code: "load", value: lb, unit: "[lb_av]".into() };
        let set = |(reps, left): &(f64, f64)| Set {
            reps: Some(*reps),
            load: Some(load.clone()),
            left: Some(*left),
            warmup: false,
            answers: None,
        };
        did.iter().map(set).collect()
    }

    fn next(asked: Asked, last: &[Set], before: Option<&[Set]>) -> (&'static str, Vec<(f64, f64)>) {
        let (why, next) = progressed(&asked, last.len(), last, true, before, false);
        (why, next.iter().map(|s| (s.load.as_ref().unwrap().value, s.reps.unwrap())).collect())
    }

    #[test]
    fn a_weight_goes_up_once_it_is_earned() {
        const E: f64 = 3.0;
        const S: f64 = 1.0;
        const F: f64 = 0.0;
        let easy = Asked { feel: Feel::Easy, ..RANGE };
        let fives = Asked { high: Some(5.0), ..RANGE };
        let raise = Asked { low: Some(12.0), high: Some(15.0), ..RANGE };
        let up = |lb| ("raised", vec![(lb, 5.0); 3]);
        let same = |lb, reps: [f64; 3]| ("same", reps.map(|r| (lb, r)).to_vec());
        let more = |lb, reps: [f64; 3]| ("more_reps", reps.map(|r| (lb, r)).to_vec());
        let cases = [
            ("the top of the range, none a failure", RANGE, 185.0, [(8.0, S); 3], up(190.0)),
            ("the top, the last a failure", RANGE, 185.0, [(8.0, S), (8.0, S), (8.0, F)], same(185.0, [8.0; 3])),
            ("every set easy", RANGE, 185.0, [(6.0, E); 3], up(190.0)),
            ("one set easy", RANGE, 185.0, [(6.0, E), (6.0, S), (6.0, S)], more(185.0, [7.0, 6.0, 6.0])),
            ("easy below the range", RANGE, 185.0, [(4.0, E); 3], same(185.0, [5.0; 3])),
            ("short of the top", RANGE, 185.0, [(8.0, S), (7.0, S), (6.0, S)], same(185.0, [8.0, 7.0, 6.0])),
            ("one bad day", RANGE, 185.0, [(4.0, F), (4.0, F), (3.0, F)], same(185.0, [5.0; 3])),
            ("over the top", RANGE, 185.0, [(10.0, S), (8.0, S), (7.0, S)], same(185.0, [8.0, 8.0, 7.0])),
            ("planned easy and easy", easy, 185.0, [(6.0, E); 3], same(185.0, [6.0; 3])),
            ("planned easy at the top", easy, 185.0, [(8.0, E); 3], up(190.0)),
            ("planned easy but solid", easy, 185.0, [(8.0, S); 3], same(185.0, [8.0; 3])),
            ("fixed reps, all done", fives, 185.0, [(5.0, S); 3], up(190.0)),
            ("a big step at the top", raise, 15.0, [(15.0, S); 3], same(15.0, [15.0; 3])),
            ("a big step at the top and easy", raise, 15.0, [(15.0, E); 3], ("raised", vec![(20.0, 12.0); 3])),
        ];
        for (what, asked, lb, did, wanted) in cases {
            assert_eq!(next(asked, &sets(lb, &did), None), wanted, "{what}");
        }
    }

    #[test]
    fn two_misses_running_take_a_tenth_off() {
        let missed = |lb| sets(lb, &[(4.0, 0.0), (3.0, 0.0)]);
        assert_eq!(next(RANGE, &missed(185.0), Some(&missed(185.0))), ("lowered", vec![(165.0, 5.0); 2]));
        let fine = sets(185.0, &[(5.0, 0.0), (4.0, 0.0)]);
        assert_eq!(next(RANGE, &missed(185.0), Some(&fine)).0, "same", "the time before was fine");
        assert_eq!(next(RANGE, &fine, Some(&missed(185.0))).0, "same", "only the first set counts");
        assert_eq!(next(RANGE, &missed(10.0), Some(&missed(10.0))).1[0].0, 5.0, "at least one step");
        assert_eq!(next(RANGE, &missed(5.0), Some(&missed(5.0))).1[0].0, 5.0, "never to nothing");
    }

    #[test]
    fn less_assistance_is_harder() {
        let helped = |kg, reps| {
            let mut out = sets(kg, &[(reps, 1.0); 2]);
            for s in &mut out {
                s.load = Some(Load { code: "assistance", value: kg, unit: "kg".into() });
            }
            out
        };
        assert_eq!(next(RANGE, &helped(30.0, 8.0), None), ("raised", vec![(27.5, 5.0); 2]));
        assert_eq!(next(RANGE, &helped(30.0, 4.0), Some(&helped(30.0, 4.0))), ("lowered", vec![(32.5, 5.0); 2]));
    }

    #[test]
    fn nothing_moves_while_steady_or_before_every_set_is_done() {
        let top = sets(185.0, &[(8.0, 3.0); 2]);
        let weight = |done, steady| progressed(&RANGE, 3, &top, done, None, steady);
        assert_eq!((weight(true, true).0, weight(false, false).0), ("same", "same"));
        assert_eq!(weight(true, false).0, "raised");
        assert_eq!(weight(true, true).1.len(), 3, "a set more than last time takes the last one's");
    }
}
