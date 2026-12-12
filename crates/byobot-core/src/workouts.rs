//! Workouts seen by more than one author, read as one: your sessions and each source's, merged.
//!
//! The rule is in schema/v1/README.md ("Merged workouts"). Each value comes from the best item that has it: yours
//! first, then sources in `source_priority` order (its `codes` override `default` for those codes); the merged
//! workout keeps which record gave each value.
//!
//! It is recomputed for the time window a change touches, widened until no workout outside it could join.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde_json::Value;

pub(crate) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS workouts (
  id TEXT PRIMARY KEY, started_at TEXT NOT NULL, ended_at TEXT, start_ms INTEGER NOT NULL, end_ms INTEGER,
  offset_min INTEGER NOT NULL, local_date TEXT NOT NULL, name TEXT);
CREATE INDEX IF NOT EXISTS workouts_start ON workouts (start_ms);
CREATE INDEX IF NOT EXISTS workouts_day ON workouts (local_date);
CREATE TABLE IF NOT EXISTS workout_items (
  workout_id TEXT NOT NULL, kind TEXT NOT NULL, id TEXT NOT NULL, PRIMARY KEY (kind, id));
CREATE INDEX IF NOT EXISTS workout_items_workout ON workout_items (workout_id);
CREATE TABLE IF NOT EXISTS workout_metrics (
  workout_id TEXT NOT NULL, code TEXT NOT NULL, value REAL, text TEXT, unit TEXT, std_value REAL, std_unit TEXT,
  from_kind TEXT NOT NULL, from_id TEXT NOT NULL, overlay_id TEXT, PRIMARY KEY (workout_id, code));
CREATE INDEX IF NOT EXISTS sessions_span ON sessions (coalesce(end_ms, start_ms) - start_ms);
CREATE INDEX IF NOT EXISTS source_sessions_span ON source_sessions (coalesce(end_ms, start_ms) - start_ms);
"#;

pub(crate) const TABLES: [&str; 3] = ["workouts", "workout_items", "workout_metrics"];
const DEFAULT_PRIORITY: [&str; 2] = ["whoop", "apple_health"];
const SAME: f64 = 0.5;
/// Each kind with workouts: its table, and whether they're yours.
const ITEMS: [(&str, &str, bool); 2] = [("session", "sessions", true), ("source_record", "source_sessions", false)];

pub(crate) type Key = (String, String);

/// The time a record's workout covers, as it now reads.
pub(crate) fn span(conn: &Connection, kind: &str, rid: &str) -> Result<Option<(i64, i64)>> {
    let Some((_, table, _)) = ITEMS.iter().find(|(k, ..)| *k == kind) else { return Ok(None) };
    let sql = format!("SELECT start_ms, coalesce(end_ms, start_ms) FROM {table} WHERE id = ?");
    conn.query_row(&sql, [rid], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

/// Records a `same_as` ties to this one, either way round.
pub(crate) fn links(conn: &Connection, kind: &str, rid: &str) -> Result<BTreeSet<Key>> {
    let mut stmt = conn.prepare_cached(
        "SELECT target_kind, target_id FROM overlays WHERE effect = 'same_as' AND with_kind = ? AND with_id = ? \
         UNION SELECT with_kind, with_id FROM overlays WHERE effect = 'same_as' AND target_kind = ? AND target_id = ?",
    )?;
    stmt.query_map([kind, rid, kind, rid], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

fn items_in(conn: &Connection, lo: i64, hi: i64) -> Result<BTreeSet<Key>> {
    let mut out = BTreeSet::new();
    for (kind, table, _) in ITEMS {
        // The longest span bounds the scan from below, so it doesn't read every earlier workout.
        let longest: Option<i64> =
            conn.query_row(&format!("SELECT max(coalesce(end_ms, start_ms) - start_ms) FROM {table}"), [], |r| {
                r.get(0)
            })?;
        let sql = format!("SELECT id FROM {table} WHERE start_ms BETWEEN ? AND ? AND coalesce(end_ms, start_ms) >= ?");
        let mut stmt = conn.prepare_cached(&sql)?;
        let ids = stmt.query_map(params![lo - longest.unwrap_or(0), hi, lo], |r| r.get::<_, String>(0))?;
        for id in ids {
            out.insert((kind.to_string(), id?));
        }
    }
    Ok(out)
}

/// Yours first, then sources in `order`, then any other source by name.
fn rank(source: Option<&str>, order: &[String]) -> Option<(usize, String)> {
    source.map(|s| (order.iter().position(|o| o == s).unwrap_or(order.len()), s.to_string()))
}

struct Item {
    kind: String,
    id: String,
    you: bool,
    source: Option<String>,
    order: Option<(usize, String)>,
    /// started_at, ended_at, start_ms, the end or the start, offset_min, local_date, name
    row: Vec<Sql>,
    start: i64,
    end: i64,
    /// value, text, unit, std_value, std_unit, overlay_id
    metrics: BTreeMap<String, Vec<Sql>>,
}

impl Item {
    fn key(&self) -> Key {
        (self.kind.clone(), self.id.clone())
    }
}

fn item(conn: &Connection, kind: &str, rid: &str, priority: &[String]) -> Result<Option<Item>> {
    let Some(&(_, table, you)) = ITEMS.iter().find(|(k, ..)| *k == kind) else { return Ok(None) };
    let cols = "started_at, ended_at, start_ms, coalesce(end_ms, start_ms), offset_min, local_date, name";
    let sql = format!("SELECT {cols}{} FROM {table} WHERE id = ?", if you { "" } else { ", source" });
    let found = conn
        .query_row(&sql, [rid], |r| {
            let row = (0..7).map(|i| r.get::<_, Sql>(i)).collect::<Result<Vec<_>>>()?;
            Ok((row, if you { None } else { Some(r.get::<_, String>(7)?) }))
        })
        .optional()?;
    let Some((row, source)) = found else { return Ok(None) };
    let mut stmt = conn.prepare_cached(
        "SELECT code, value, text, unit, std_value, std_unit, overlay_id FROM metrics \
         WHERE owner_kind = ? AND owner_id = ? AND part_id = ''",
    )?;
    let metrics = stmt
        .query_map([kind, rid], |r| Ok((r.get(0)?, (1..7).map(|i| r.get(i)).collect::<Result<Vec<Sql>>>()?)))?
        .collect::<Result<_>>()?;
    let int = |v: &Sql| if let Sql::Integer(i) = v { *i } else { 0 };
    Ok(Some(Item {
        kind: kind.to_string(),
        id: rid.to_string(),
        you,
        order: rank(source.as_deref(), priority),
        source,
        start: int(&row[2]),
        end: int(&row[3]),
        row,
        metrics,
    }))
}

/// Source names, best first.
type Order = Vec<String>;

/// The `default` order of sources and each code's own, from the `source_priority` setting.
fn priority(conn: &Connection) -> Result<(Order, BTreeMap<String, Order>)> {
    let found: Option<String> =
        conn.query_row("SELECT value FROM settings WHERE id = 'source_priority'", [], |r| r.get(0)).optional()?;
    let found = found.and_then(|v| serde_json::from_str::<Value>(&v).ok()).unwrap_or_default();
    let names = |v: &Value| -> Order {
        v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
    };
    let default = names(&found["default"]);
    let default = if default.is_empty() { DEFAULT_PRIORITY.map(String::from).to_vec() } else { default };
    let codes = found["codes"].as_object().into_iter().flatten().map(|(code, order)| (code.clone(), names(order)));
    Ok((default, codes.collect()))
}

fn overlap(a: &Item, b: &Item) -> bool {
    let (point, other) = if a.end == a.start { (a, b) } else { (b, a) };
    if point.end == point.start {
        return other.start <= point.start && point.start < other.end;
    }
    let shared = a.end.min(b.end) - a.start.max(b.start);
    shared as f64 >= SAME * (a.end - a.start).min(b.end - b.start) as f64
}

/// Recompute the merged workouts around `touched` records and the `spans` they covered or cover now.
pub(crate) fn resolve(conn: &Connection, touched: BTreeSet<Key>, spans: Vec<(i64, i64)>) -> Result<()> {
    let mut items = touched;
    let mut windows = spans;
    let held = loop {
        let mut grown = items.clone();
        for &(lo, hi) in &windows {
            grown.extend(items_in(conn, lo, hi)?);
        }
        for (kind, rid) in grown.clone() {
            grown.extend(links(conn, &kind, &rid)?);
        }
        let mut held = BTreeSet::new();
        for (kind, rid) in &grown {
            let mut stmt = conn.prepare_cached("SELECT workout_id FROM workout_items WHERE kind = ? AND id = ?")?;
            for oid in stmt.query_map([kind, rid], |r| r.get::<_, String>(0))? {
                held.insert(oid?);
            }
        }
        for oid in &held {
            let mut stmt = conn.prepare_cached("SELECT kind, id FROM workout_items WHERE workout_id = ?")?;
            for key in stmt.query_map([oid], |r| Ok((r.get(0)?, r.get(1)?)))? {
                grown.insert(key?);
            }
        }
        for (kind, rid) in &grown {
            windows.extend(span(conn, kind, rid)?);
        }
        if grown == items {
            break held;
        }
        items = grown;
    };
    for oid in &held {
        for table in TABLES {
            let column = if table == "workouts" { "id" } else { "workout_id" };
            conn.execute(&format!("DELETE FROM {table} WHERE {column} = ?"), [oid])?;
        }
    }
    let (default, codes) = priority(conn)?;
    let mut live = Vec::new();
    for (kind, rid) in &items {
        live.extend(item(conn, kind, rid, &default)?);
    }
    live.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    for mut c in clusters(conn, &live)? {
        c.sort_by(|&a, &b| {
            let key = |x: &Item| (x.order.clone(), x.start, x.id.clone());
            key(&live[a]).cmp(&key(&live[b]))
        });
        write(conn, &c.iter().map(|&i| &live[i]).collect::<Vec<_>>(), &codes)?;
    }
    Ok(())
}

/// The workouts `live` (sorted by start, then id) make, as indexes into it.
fn clusters(conn: &Connection, live: &[Item]) -> Result<Vec<Vec<usize>>> {
    let index: BTreeMap<Key, usize> = live.iter().enumerate().map(|(i, it)| (it.key(), i)).collect();
    let mut group: Vec<usize> = (0..live.len()).collect();
    let mut tied_to = vec![BTreeSet::new(); live.len()];
    let mut overlaps = vec![BTreeSet::new(); live.len()];
    for (i, a) in live.iter().enumerate() {
        let later = (i + 1..live.len()).take_while(|&j| live[j].start <= a.end);
        let near = later.filter(|&j| overlap(a, &live[j]));
        let tied = links(conn, &a.kind, &a.id)?.into_iter().filter_map(|k| index.get(&k).copied());
        for (j, by_link) in near.map(|j| (j, false)).chain(tied.map(|j| (j, true))) {
            match (a.you, live[j].you) {
                (false, false) => join(&mut group, i, j),
                (true, true) => {}
                (yours, _) => {
                    let (source, session) = if yours { (j, i) } else { (i, j) };
                    (if by_link { &mut tied_to } else { &mut overlaps })[source].insert(session);
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in (0..live.len()).filter(|&i| !live[i].you) {
        groups.entry(root(&mut group, i)).or_default().push(i);
    }
    let mut clusters: BTreeMap<usize, Vec<usize>> =
        (0..live.len()).filter(|&i| live[i].you).map(|i| (i, vec![i])).collect();
    for (first, members) in groups {
        let tied: BTreeSet<usize> = members.iter().flat_map(|&m| tied_to[m].iter().copied()).collect();
        let near = members.iter().flat_map(|&m| overlaps[m].iter().copied()).collect();
        let candidates: BTreeSet<usize> = if tied.is_empty() { near } else { tied };
        let shared = |s: usize| -> i64 {
            members.iter().map(|&m| (live[m].end.min(live[s].end) - live[m].start.max(live[s].start)).max(0)).sum()
        };
        // Sessions are sorted by start, then id, so the first of the most shared time wins a tie.
        let home = candidates.into_iter().min_by_key(|&s| (std::cmp::Reverse(shared(s)), s));
        clusters.entry(home.unwrap_or(first)).or_default().extend(members);
    }
    Ok(clusters.into_values().collect())
}

/// The group `i` is in, as its first member.
fn root(group: &mut [usize], mut i: usize) -> usize {
    while group[i] != i {
        group[i] = group[group[i]];
        i = group[i];
    }
    i
}

fn join(group: &mut [usize], a: usize, b: usize) {
    let (a, b) = (root(group, a), root(group, b));
    group[a.max(b)] = a.min(b);
}

fn write(conn: &Connection, ranked: &[&Item], codes: &BTreeMap<String, Vec<String>>) -> Result<()> {
    let best = ranked[0];
    let r = &best.row;
    conn.execute(
        "INSERT INTO workouts VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![best.id, r[0], r[1], r[2], best.end, r[4], r[5], r[6]],
    )?;
    for it in ranked {
        conn.execute("INSERT INTO workout_items VALUES (?, ?, ?)", params![best.id, it.kind, it.id])?;
    }
    let all: BTreeSet<&String> = ranked.iter().flat_map(|it| it.metrics.keys()).collect();
    for code in all {
        let mut by = ranked.to_vec();
        if let Some(order) = codes.get(code).filter(|o| !o.is_empty()) {
            by.sort_by_key(|x| (rank(x.source.as_deref(), order), x.start, x.id.clone()));
        }
        let Some(it) = by.iter().find(|x| x.metrics.contains_key(code)) else {
            let missing = std::io::Error::new(std::io::ErrorKind::InvalidData, format!("no workout item has {code}"));
            return Err(rusqlite::Error::ToSqlConversionFailure(missing.into()));
        };
        let m = &it.metrics[code];
        conn.execute(
            "INSERT INTO workout_metrics VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![best.id, code, m[0], m[1], m[2], m[3], m[4], it.kind, it.id, m[5]],
        )?;
    }
    Ok(())
}

/// Recompute every merged workout.
pub(crate) fn rebuild(conn: &Connection) -> Result<()> {
    for table in TABLES {
        conn.execute(&format!("DELETE FROM {table}"), [])?;
    }
    let mut everything = BTreeSet::new();
    for (kind, table, _) in ITEMS {
        let mut stmt = conn.prepare(&format!("SELECT id FROM {table}"))?;
        for id in stmt.query_map([], |r| r.get::<_, String>(0))? {
            everything.insert((kind.to_string(), id?));
        }
    }
    resolve(conn, everything, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: i64, end: i64) -> Item {
        Item {
            kind: String::new(),
            id: String::new(),
            you: false,
            source: None,
            order: None,
            row: Vec::new(),
            start,
            end,
            metrics: BTreeMap::new(),
        }
    }

    #[test]
    fn workouts_overlap_by_half_the_shorter_and_a_point_joins_what_it_falls_within() {
        let joins = |a: (i64, i64), b: (i64, i64)| {
            let (a, b) = (at(a.0, a.1), at(b.0, b.1));
            let one = overlap(&a, &b);
            assert_eq!(one, overlap(&b, &a));
            one
        };
        assert!(joins((50, 50), (50, 150)) && joins((100, 100), (50, 150)));
        assert!(!joins((40, 40), (50, 150)) && !joins((150, 150), (50, 150)) && !joins((5, 5), (5, 5)));
        assert!(
            joins((1000, 1100), (1050, 1300))
                && !joins((1000, 1100), (1051, 1300))
                && !joins((1000, 1100), (1100, 1200))
        );
    }

    #[test]
    fn a_point_joins_a_workout_that_starts_with_it() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE overlays (effect, with_kind, with_id, target_kind, target_id)").unwrap();
        let point = Item { id: "a".into(), ..at(100, 100) };
        let session = Item { id: "b".into(), you: true, ..at(100, 200) };
        assert_eq!(clusters(&conn, &[point, session]).unwrap(), [vec![1, 0]]);
    }
}
