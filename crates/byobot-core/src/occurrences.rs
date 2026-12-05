//! Workouts seen by more than one author, read as one: your sessions and each source's, merged.
//!
//! A source workout joins another workout when they overlap by at least half the shorter one (one with no end
//! joins one it falls within), or when you said it is the same as it. Two of your own sessions never merge. Each
//! value comes from the best item that has it: yours first, then sources in `source_priority` order (its `codes`
//! override `default` for those codes); the merged workout keeps which record gave each value.
//!
//! It is recomputed for the time window a change touches, widened until no workout outside it could join.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde_json::Value;

pub const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS occurrences (
  id TEXT PRIMARY KEY, started_at TEXT NOT NULL, ended_at TEXT, start_ms INTEGER NOT NULL, end_ms INTEGER,
  offset_min INTEGER NOT NULL, local_date TEXT NOT NULL, name TEXT);
CREATE INDEX IF NOT EXISTS occurrences_start ON occurrences (start_ms);
CREATE INDEX IF NOT EXISTS occurrences_day ON occurrences (local_date);
CREATE TABLE IF NOT EXISTS occurrence_items (
  occurrence_id TEXT NOT NULL, kind TEXT NOT NULL, id TEXT NOT NULL, PRIMARY KEY (kind, id));
CREATE INDEX IF NOT EXISTS occurrence_items_occurrence ON occurrence_items (occurrence_id);
CREATE TABLE IF NOT EXISTS occurrence_metrics (
  occurrence_id TEXT NOT NULL, code TEXT NOT NULL, value REAL, text TEXT, unit TEXT, std_value REAL, std_unit TEXT,
  from_kind TEXT NOT NULL, from_id TEXT NOT NULL, overlay_id TEXT, PRIMARY KEY (occurrence_id, code));
CREATE INDEX IF NOT EXISTS sessions_span ON sessions (coalesce(end_ms, start_ms) - start_ms);
CREATE INDEX IF NOT EXISTS source_sessions_span ON source_sessions (coalesce(end_ms, start_ms) - start_ms);
"#;

pub const TABLES: [&str; 3] = ["occurrences", "occurrence_items", "occurrence_metrics"];
const DEFAULT_PRIORITY: [&str; 2] = ["whoop", "apple_health"];
const SAME: f64 = 0.5;
/// Each kind with workouts: its table, and whether they're yours.
const ITEMS: [(&str, &str, bool); 2] = [("session", "sessions", true), ("source_record", "source_sessions", false)];

pub type Key = (String, String);

/// The time a record's workout covers, as it now reads.
pub fn span(conn: &Connection, kind: &str, rid: &str) -> Result<Option<(i64, i64)>> {
    let Some((_, table, _)) = ITEMS.iter().find(|(k, ..)| *k == kind) else { return Ok(None) };
    let sql = format!("SELECT start_ms, coalesce(end_ms, start_ms) FROM {table} WHERE id = ?");
    conn.query_row(&sql, [rid], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

/// Records a `same_as` ties to this one, either way round.
pub fn links(conn: &Connection, kind: &str, rid: &str) -> Result<BTreeSet<Key>> {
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
pub fn resolve(conn: &Connection, touched: BTreeSet<Key>, spans: Vec<(i64, i64)>) -> Result<()> {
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
            let mut stmt =
                conn.prepare_cached("SELECT occurrence_id FROM occurrence_items WHERE kind = ? AND id = ?")?;
            for oid in stmt.query_map([kind, rid], |r| r.get::<_, String>(0))? {
                held.insert(oid?);
            }
        }
        for oid in &held {
            let mut stmt = conn.prepare_cached("SELECT kind, id FROM occurrence_items WHERE occurrence_id = ?")?;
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
            let column = if table == "occurrences" { "id" } else { "occurrence_id" };
            conn.execute(&format!("DELETE FROM {table} WHERE {column} = ?"), [oid])?;
        }
    }
    let (default, codes) = priority(conn)?;
    let mut live = Vec::new();
    for (kind, rid) in &items {
        live.extend(item(conn, kind, rid, &default)?);
    }
    live.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    let tied = live.iter().map(|it| links(conn, &it.kind, &it.id)).collect::<Result<Vec<_>>>()?;
    let keys: BTreeSet<Key> = live.iter().map(Item::key).collect();
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    // Links first, so a linked item joins the record it was tied to, not one it overlaps.
    for by_link in [true, false] {
        for (i, it) in live.iter().enumerate() {
            if tied[i].intersection(&keys).next().is_some() != by_link {
                continue;
            }
            let home = clusters.iter().position(|c| {
                if it.you && c.iter().any(|&x| live[x].you) {
                    return false;
                }
                if by_link {
                    c.iter().any(|&x| tied[i].contains(&live[x].key()))
                } else {
                    c.iter().any(|&x| overlap(it, &live[x]))
                }
            });
            match home {
                Some(h) => clusters[h].push(i),
                None => clusters.push(vec![i]),
            }
        }
    }
    for mut c in clusters {
        c.sort_by(|&a, &b| {
            let key = |x: &Item| (x.order.clone(), x.start, x.id.clone());
            key(&live[a]).cmp(&key(&live[b]))
        });
        write(conn, &c.iter().map(|&i| &live[i]).collect::<Vec<_>>(), &codes)?;
    }
    Ok(())
}

fn write(conn: &Connection, ranked: &[&Item], codes: &BTreeMap<String, Vec<String>>) -> Result<()> {
    let best = ranked[0];
    let r = &best.row;
    conn.execute(
        "INSERT INTO occurrences VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![best.id, r[0], r[1], r[2], best.end, r[4], r[5], r[6]],
    )?;
    for it in ranked {
        conn.execute("INSERT INTO occurrence_items VALUES (?, ?, ?)", params![best.id, it.kind, it.id])?;
    }
    let all: BTreeSet<&String> = ranked.iter().flat_map(|it| it.metrics.keys()).collect();
    for code in all {
        let mut by = ranked.to_vec();
        if let Some(order) = codes.get(code).filter(|o| !o.is_empty()) {
            by.sort_by_key(|x| (rank(x.source.as_deref(), order), x.start, x.id.clone()));
        }
        let it = by.iter().find(|x| x.metrics.contains_key(code)).expect("some item has each code");
        let m = &it.metrics[code];
        conn.execute(
            "INSERT INTO occurrence_metrics VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![best.id, code, m[0], m[1], m[2], m[3], m[4], it.kind, it.id, m[5]],
        )?;
    }
    Ok(())
}

/// Recompute every merged workout.
pub fn rebuild(conn: &Connection) -> Result<()> {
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
}
