//! How your training moved over a lookback: the sets each muscle gets a week and each exercise's best set against the
//! one before it, and each kind of cardio's pace or time and how long you spend on it a week.

mod cardio;
mod strength;

pub(crate) use cardio::cardio;
pub(crate) use strength::strength;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::error::{Error, Result, invalid};
use crate::reads::objects;
use crate::store::Store;
use crate::time;
use crate::writes::here;

type Row = Map<String, Value>;

/// How long back "now" reaches, and how long you can go without an exercise before it counts as one you left.
const RECENT: i64 = 28;
/// How long back an exercise's workouts count toward the order.
const YEAR: i64 = 365;

/// An effort done that isn't a warmup.
const WORKING: &str = "e.warmup IS NULL AND e.status IS NOT 'skipped' AND e.status IS NOT 'cancelled'";
const IS_CARDIO: &str =
    "EXISTS (SELECT 1 FROM activities a, json_each(a.tags) t WHERE a.id = e.activity_id AND t.value = 'cardio')";
/// The lookback: its last day and how many days it holds, in days since 1970.
#[derive(Clone, Copy)]
struct Lookback {
    today: i64,
    days: i64,
}

impl Lookback {
    fn of(store: &mut Store, days: i64) -> Result<Lookback> {
        let today = here(store)?.date().ok_or_else(|| invalid("the clock is out of range"))?;
        Ok(Lookback { today: time::days(today), days })
    }

    /// The day before its first.
    fn before(self) -> i64 {
        self.today - self.days
    }

    fn holds(self, day: i64) -> bool {
        self.before() < day && day <= self.today
    }

    /// Its weeks since `first`, the first day you trained: at least one.
    fn weeks_since(self, first: i64) -> f64 {
        (self.today - first + 1).clamp(7.min(self.days), self.days) as f64 / 7.0
    }

    fn bounds(self) -> Result<Row> {
        Ok(Map::from_iter([
            ("from".into(), date(self.before() + 1)?.into()),
            ("to".into(), date(self.today)?.into()),
            ("days".into(), self.days.into()),
        ]))
    }

    /// Which of `days`, in order, make up now: the last four weeks up to the last of them, short of the lookback's
    /// start. None when the last is before the lookback.
    fn now(self, days: &[i64]) -> Option<(i64, i64)> {
        let last = *days.last()?;
        self.holds(last).then(|| ((last - RECENT).max(self.before()), last))
    }

    /// Which of `days` to compare now with: the four weeks up to the last of them before the lookback, else the first
    /// day in it.
    fn then(self, days: &[i64]) -> Option<(i64, i64)> {
        match days.iter().rev().find(|&&d| d <= self.before()) {
            Some(last) => Some((last - RECENT, *last)),
            None => days.first().map(|first| (first - 1, *first)),
        }
    }
}

/// `day` is after `window`'s start, up to its end.
fn within(day: i64, window: (i64, i64)) -> bool {
    window.0 < day && day <= window.1
}

fn date(day: i64) -> Result<String> {
    time::day(day).map(|d| d.to_string()).ok_or_else(|| Error::Invalid("the lookback is out of range".into()))
}

fn string(row: &Row, key: &str) -> String {
    row[key].as_str().unwrap_or_default().to_string()
}

fn day_of(row: &Row) -> i64 {
    row["local_date"].as_str().and_then(time::date).map(time::days).unwrap_or_default()
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Those you still do first, then by how many workouts of the past year had them, then by name. Those you left come
/// after, the last left first.
fn order(current: bool, workouts: usize, last: i64, name: &str) -> (bool, i64, String) {
    let rank = if current { workouts as i64 } else { last };
    (!current, -rank, name.to_lowercase())
}

/// How many of `workouts`, each a day and its session, were in the past year.
fn in_the_past_year(workouts: impl Iterator<Item = (i64, String)>, today: i64) -> usize {
    let found: BTreeSet<(i64, String)> = workouts.filter(|w| w.0 > today - YEAR).collect();
    found.len()
}

fn names(store: &Store) -> Result<BTreeMap<String, String>> {
    let rows = objects(store, "SELECT id, name FROM activities", &[])?;
    Ok(rows.iter().map(|r| (string(r, "id"), string(r, "name"))).collect())
}

/// Where `of`, an exercise or a kind of cardio, goes in its list.
fn place(of: &Value, names: &BTreeMap<String, String>) -> (bool, i64, String) {
    let name = of["activity_id"].as_str().and_then(|id| names.get(id)).map(String::as_str).or(of["name"].as_str());
    let last = of["last_on"].as_str().and_then(time::date).map(time::days).unwrap_or_default();
    order(of["current"] == true, of["workouts"].as_u64().unwrap_or_default() as usize, last, name.unwrap_or_default())
}
