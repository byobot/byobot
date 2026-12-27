//! The tables each kind of record projects to, rewritten from its current payload whenever it changes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Map, Value};

use crate::canonical::jcs;
use crate::contract::{Contract, Read, Unreadable, items, moment, truthy};
use crate::library::Library;
use crate::mappers::{self, dict, get, hashable, need};
use crate::store::text;
use crate::{views, workouts};

const TABLES_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS activities (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, movement_type TEXT, fatigue INTEGER, tags TEXT, load_type TEXT,
  equipment TEXT, targets TEXT, default_metrics TEXT, resistance_curve TEXT, library INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS locations (id TEXT PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings (id TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS plans (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, goal TEXT, weights TEXT);
CREATE TABLE IF NOT EXISTS plan_workouts (
  plan_id TEXT NOT NULL, id TEXT NOT NULL, position INTEGER NOT NULL, name TEXT NOT NULL, days TEXT NOT NULL,
  location_id TEXT, PRIMARY KEY (plan_id, id));
CREATE TABLE IF NOT EXISTS plan_blocks (
  plan_id TEXT NOT NULL, workout_id TEXT NOT NULL, id TEXT NOT NULL, position INTEGER NOT NULL, name TEXT,
  rounds INTEGER, PRIMARY KEY (plan_id, id));
CREATE TABLE IF NOT EXISTS plan_efforts (
  plan_id TEXT NOT NULL, workout_id TEXT NOT NULL, block_id TEXT NOT NULL, id TEXT NOT NULL,
  position INTEGER NOT NULL, activity_id TEXT NOT NULL, side TEXT, warmup INTEGER, PRIMARY KEY (plan_id, id));
CREATE TABLE IF NOT EXISTS planned_sessions (
  id TEXT PRIMARY KEY, plan_id TEXT, workout_id TEXT, name TEXT NOT NULL, location_id TEXT, started_at TEXT NOT NULL,
  ended_at TEXT, start_ms INTEGER NOT NULL, end_ms INTEGER, offset_min INTEGER NOT NULL, local_date TEXT NOT NULL,
  zone TEXT, status TEXT);
CREATE INDEX IF NOT EXISTS planned_sessions_day ON planned_sessions (local_date);
CREATE TABLE IF NOT EXISTS planned_blocks (
  planned_session_id TEXT NOT NULL, id TEXT NOT NULL, position INTEGER NOT NULL, name TEXT, rounds INTEGER,
  PRIMARY KEY (planned_session_id, id));
CREATE TABLE IF NOT EXISTS planned_efforts (
  planned_session_id TEXT NOT NULL, block_id TEXT NOT NULL, id TEXT NOT NULL, position INTEGER NOT NULL,
  activity_id TEXT NOT NULL, side TEXT, warmup INTEGER, PRIMARY KEY (planned_session_id, id));
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY, plan_id TEXT, planned_session_id TEXT, name TEXT, location_id TEXT,
  started_at TEXT NOT NULL, ended_at TEXT, start_ms INTEGER NOT NULL, end_ms INTEGER, offset_min INTEGER NOT NULL,
  local_date TEXT NOT NULL, zone TEXT, status TEXT);
CREATE INDEX IF NOT EXISTS sessions_start ON sessions (start_ms);
CREATE INDEX IF NOT EXISTS sessions_planned ON sessions (planned_session_id) WHERE planned_session_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS sessions_day ON sessions (local_date);
CREATE TABLE IF NOT EXISTS efforts (
  id TEXT PRIMARY KEY, session_id TEXT, activity_id TEXT NOT NULL, planned_session_id TEXT,
  planned_effort_id TEXT, round INTEGER, side TEXT, warmup INTEGER, location_id TEXT, started_at TEXT NOT NULL,
  ended_at TEXT,
  start_ms INTEGER NOT NULL, end_ms INTEGER, offset_min INTEGER NOT NULL, local_date TEXT NOT NULL, zone TEXT,
  status TEXT);
CREATE INDEX IF NOT EXISTS efforts_start ON efforts (start_ms);
CREATE INDEX IF NOT EXISTS efforts_day ON efforts (local_date);
CREATE INDEX IF NOT EXISTS efforts_session ON efforts (session_id);
CREATE INDEX IF NOT EXISTS efforts_activity ON efforts (activity_id, start_ms);
CREATE INDEX IF NOT EXISTS efforts_planned ON efforts (planned_session_id, planned_effort_id);
CREATE TABLE IF NOT EXISTS observations (
  id TEXT PRIMARY KEY, code TEXT NOT NULL, value REAL, min REAL, max REAL, text TEXT, unit TEXT,
  started_at TEXT NOT NULL, ended_at TEXT, start_ms INTEGER NOT NULL, end_ms INTEGER, offset_min INTEGER NOT NULL,
  local_date TEXT NOT NULL, zone TEXT, modality TEXT NOT NULL, std_value REAL, std_min REAL, std_max REAL,
  std_unit TEXT, reference TEXT, source TEXT, source_record_id TEXT, overlay_id TEXT);
CREATE INDEX IF NOT EXISTS observations_code ON observations (code, start_ms);
CREATE INDEX IF NOT EXISTS observations_day ON observations (local_date);
CREATE INDEX IF NOT EXISTS observations_source ON observations (source_record_id) WHERE source_record_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS metrics (
  owner_kind TEXT NOT NULL, owner_id TEXT NOT NULL, part_id TEXT NOT NULL DEFAULT '', code TEXT NOT NULL,
  value REAL, min REAL, max REAL, text TEXT, unit TEXT, std_value REAL, std_min REAL, std_max REAL, std_unit TEXT,
  overlay_id TEXT, PRIMARY KEY (owner_kind, owner_id, part_id, code));
CREATE TABLE IF NOT EXISTS source_records (
  id TEXT PRIMARY KEY, source TEXT NOT NULL, source_type TEXT NOT NULL, source_id TEXT NOT NULL,
  revised_at TEXT NOT NULL, excluded INTEGER NOT NULL, raw TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS source_records_key ON source_records (source, source_type, source_id);
CREATE TABLE IF NOT EXISTS source_links (id TEXT NOT NULL, related_id TEXT NOT NULL, PRIMARY KEY (id, related_id));
CREATE INDEX IF NOT EXISTS source_links_related ON source_links (related_id);
CREATE TABLE IF NOT EXISTS source_sessions (
  id TEXT PRIMARY KEY, source TEXT NOT NULL, name TEXT, started_at TEXT NOT NULL, ended_at TEXT,
  start_ms INTEGER NOT NULL, end_ms INTEGER, offset_min INTEGER NOT NULL, local_date TEXT NOT NULL, zone TEXT,
  overlay_id TEXT);
CREATE INDEX IF NOT EXISTS source_sessions_start ON source_sessions (start_ms);
CREATE TABLE IF NOT EXISTS overlays (
  id TEXT PRIMARY KEY, effect TEXT NOT NULL, target_kind TEXT NOT NULL, target_id TEXT NOT NULL, with_kind TEXT,
  with_id TEXT, fields TEXT);
CREATE INDEX IF NOT EXISTS overlays_target ON overlays (target_kind, target_id);
CREATE INDEX IF NOT EXISTS overlays_with ON overlays (with_kind, with_id) WHERE with_id IS NOT NULL;
"#;

/// Raise when records are derived differently, so stores rebuild on open.
pub(crate) const RULES: u32 = 2;
/// The tables each kind writes; its rows are those whose owner column (`id` unless named here) is the record's id.
const TABLES: [(&str, &[&str]); 10] = [
    ("activity", &["activities"]),
    ("location", &["locations"]),
    ("setting", &["settings"]),
    ("plan", &["plans", "plan_workouts", "plan_blocks", "plan_efforts"]),
    ("planned_session", &["planned_sessions", "planned_blocks", "planned_efforts"]),
    ("session", &["sessions"]),
    ("effort", &["efforts"]),
    ("observation", &["observations"]),
    ("source_record", &["source_records", "source_links", "source_sessions", "observations"]),
    ("overlay", &["overlays"]),
];
const OWNER_COLUMN: [(&str, &str, &str); 6] = [
    ("plan", "plan_workouts", "plan_id"),
    ("plan", "plan_blocks", "plan_id"),
    ("plan", "plan_efforts", "plan_id"),
    ("planned_session", "planned_blocks", "planned_session_id"),
    ("planned_session", "planned_efforts", "planned_session_id"),
    ("source_record", "observations", "source_record_id"),
];

/// Why a record's rows couldn't be written: a payload its reducer can't read, or the database.
#[derive(Debug)]
pub(crate) enum Fault {
    Unreadable,
    Sqlite(rusqlite::Error),
}

impl From<Unreadable> for Fault {
    fn from(_: Unreadable) -> Fault {
        Fault::Unreadable
    }
}

impl From<rusqlite::Error> for Fault {
    fn from(e: rusqlite::Error) -> Fault {
        Fault::Sqlite(e)
    }
}

type Out = Result<(), Fault>;

/// Every derived table, index and view.
pub(crate) fn ddl() -> &'static str {
    static DDL: OnceLock<String> = OnceLock::new();
    DDL.get_or_init(|| {
        let views: String = views::VIEWS.map(|(_, view)| view).concat();
        format!("{TABLES_DDL}{}{views}\n", workouts::DDL)
    })
}

fn derived() -> BTreeSet<&'static str> {
    let tables = TABLES.iter().flat_map(|(_, tables)| tables.iter().copied());
    tables.chain(["metrics"]).chain(workouts::TABLES).collect()
}

/// Rewrite one record's rows from its payload, or remove them when it has none.
pub(crate) fn project(
    conn: &Connection,
    c: &Contract,
    library: &Library,
    kind: &str,
    rid: &str,
    payload: Option<&Value>,
) -> Out {
    for table in TABLES.iter().filter(|(k, _)| *k == kind).flat_map(|(_, tables)| tables.iter()) {
        let owner = OWNER_COLUMN.iter().find(|(k, t, _)| *k == kind && t == table).map_or("id", |(.., column)| column);
        conn.execute(&format!("DELETE FROM {table} WHERE {owner} = ?"), [rid])?;
    }
    conn.execute("DELETE FROM metrics WHERE owner_kind = ? AND owner_id = ?", [kind, rid])?;
    match payload.filter(|p| !p.is_null()) {
        Some(p) => match kind {
            "activity" => activity(conn, rid, p, false),
            "location" => insert(conn, "locations", [text(rid), sql(need(p, "name")?)?]),
            "setting" => {
                let value = jcs(need(p, "value")?).map_err(Unreadable::from)?;
                insert(conn, "settings", [text(rid), Sql::Text(value)])
            }
            "plan" => plan(conn, c, rid, p),
            "planned_session" => planned_session(conn, c, rid, p),
            "session" => session(conn, c, rid, p),
            "effort" => effort(conn, c, rid, p),
            "observation" => observation(conn, c, rid, p, [Sql::Null, Sql::Null, Sql::Null]),
            "source_record" => source_record(conn, c, rid, p),
            "overlay" => overlay(conn, rid, p),
            _ => Ok(()),
        },
        None => match library.by_id().get(rid) {
            Some(p) if kind == "activity" => activity(conn, rid, p, true),
            _ => Ok(()),
        },
    }
}

/// Empty every derived table but the library's activities.
pub(crate) fn clear(conn: &Connection, library: &Library) -> Out {
    for table in derived() {
        conn.execute(&format!("DELETE FROM {table}"), [])?;
    }
    seed_library(conn, library)
}

/// The library's activities, less those you've written yourself.
pub(crate) fn seed_library(conn: &Connection, library: &Library) -> Out {
    conn.execute("DELETE FROM activities WHERE library = 1", [])?;
    let mut stmt = conn.prepare("SELECT id FROM activities")?;
    let mine: HashSet<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for (rid, p) in library.by_id().iter().filter(|(rid, _)| !mine.contains(*rid)) {
        activity(conn, rid, p, true)?;
    }
    Ok(())
}

pub(crate) fn drop(conn: &Connection) -> rusqlite::Result<()> {
    for (view, _) in views::VIEWS {
        conn.execute(&format!("DROP VIEW IF EXISTS {view}"), [])?;
    }
    for table in derived() {
        conn.execute(&format!("DROP TABLE IF EXISTS {table}"), [])?;
    }
    Ok(())
}

fn insert<const N: usize>(conn: &Connection, table: &str, row: [Sql; N]) -> Out {
    let sql = format!("INSERT INTO {table} VALUES ({})", vec!["?"; N].join(", "));
    conn.prepare_cached(&sql)?.execute(params_from_iter(row))?;
    Ok(())
}

/// A JSON scalar as SQLite holds it.
fn sql(v: &Value) -> Read<Sql> {
    Ok(match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n.as_i64().map_or(Sql::Real(n.as_f64().ok_or(Unreadable)?), Sql::Integer),
        Value::String(s) => Sql::Text(s.clone()),
        Value::Array(_) | Value::Object(_) => return Err(Unreadable),
    })
}

/// A value kept as JSON text.
fn json(v: &Value) -> Read<Sql> {
    if v.is_null() { Ok(Sql::Null) } else { Ok(Sql::Text(jcs(v)?)) }
}

/// A value split into its number column and its text column.
fn split(v: &Value) -> Read<[Sql; 2]> {
    Ok(match v {
        Value::String(s) => [Sql::Null, Sql::Text(s.clone())],
        _ => [sql(v)?, Sql::Null],
    })
}

fn opt(s: Option<&str>) -> Sql {
    s.map_or(Sql::Null, text)
}

/// The value at `key` of an object, null if the value is empty.
fn field<'a>(v: &'a Value, key: &str) -> Read<&'a Value> {
    if truthy(v) { get(v, key) } else { Ok(&Value::Null) }
}

/// A key of one of the record's links.
fn link<'a>(p: &'a Value, name: &str, key: &str) -> Read<&'a Value> {
    field(field(get(p, "links")?, name)?, key)
}

/// The id of the record's parent if it is of `kind`.
fn parent<'a>(p: &'a Value, kind: &str) -> Read<&'a Value> {
    if link(p, "part_of", "kind")? == kind { link(p, "part_of", "id") } else { Ok(&Value::Null) }
}

/// The list at `key` of an object, empty if it has none.
fn each<'a>(v: &'a Value, key: &str) -> Read<&'a [Value]> {
    v.as_object().ok_or(Unreadable)?.get(key).map_or(Ok(&[]), items)
}

/// started_at, ended_at, start_ms, end_ms, offset_min, local_date, zone
fn when(t: &Value) -> Read<[Sql; 7]> {
    let (start, end) = (need(t, "start")?, get(t, "end")?);
    let at = moment(start)?;
    let end_ms = if end.is_null() { Sql::Null } else { Sql::Integer(moment(end)?.millis()) };
    Ok([
        sql(start)?,
        sql(end)?,
        Sql::Integer(at.millis()),
        end_ms,
        Sql::Integer(at.offset_minutes.into()),
        Sql::Text(at.date().ok_or(Unreadable)?.to_string()),
        sql(get(t, "zone")?)?,
    ])
}

/// value, min and max in the code's own unit, and that unit.
fn std(c: &Contract, code: Option<&str>, m: &Value) -> Read<[Sql; 4]> {
    let m = m.as_object().ok_or(Unreadable)?;
    let Some(code) = code else { return Ok([Sql::Null, Sql::Null, Sql::Null, Sql::Null]) };
    let [value, min, max] = ["value", "min", "max"].map(|k| c.canonical(code, m, k));
    let (value, min, max) = (value?, min?, max?);
    let unit = if [&value, &min, &max].iter().any(|v| v.is_some()) {
        sql(&c.registry()["codes"][code]["unit"])?
    } else {
        Sql::Null
    };
    let num = |n: Option<f64>| n.map_or(Sql::Null, Sql::Real);
    Ok([num(value), num(min), num(max), unit])
}

/// A metrics map's rows, `corrected` naming the overlay that gave each corrected code.
fn metrics(
    conn: &Connection,
    c: &Contract,
    owner: [&str; 2],
    metrics: &Value,
    part: Sql,
    corrected: &BTreeMap<&str, &str>,
) -> Out {
    for (code, m) in dict(metrics)?.into_iter().flatten() {
        let [value, text_value] = split(get(m, "value")?)?;
        let [std_value, std_min, std_max, std_unit] = std(c, Some(code), m)?;
        insert(
            conn,
            "metrics",
            [
                text(owner[0]),
                text(owner[1]),
                part.clone(),
                text(code),
                value,
                sql(get(m, "min")?)?,
                sql(get(m, "max")?)?,
                text_value,
                sql(get(m, "unit")?)?,
                std_value,
                std_min,
                std_max,
                std_unit,
                opt(corrected.get(code.as_str()).copied()),
            ],
        )?;
    }
    Ok(())
}

fn activity(conn: &Connection, rid: &str, p: &Value, library: bool) -> Out {
    let as_json = |key| json(get(p, key)?);
    insert(
        conn,
        "activities",
        [
            text(rid),
            sql(need(p, "name")?)?,
            sql(get(p, "movement_type")?)?,
            sql(get(p, "fatigue")?)?,
            as_json("tags")?,
            sql(get(p, "load_type")?)?,
            as_json("equipment")?,
            as_json("targets")?,
            as_json("default_metrics")?,
            as_json("resistance_curve")?,
            Sql::Integer(library.into()),
        ],
    )
}

fn plan(conn: &Connection, c: &Contract, rid: &str, p: &Value) -> Out {
    let row = [text(rid), sql(need(p, "name")?)?, sql(get(p, "goal")?)?, sql(get(p, "weights")?)?];
    insert(conn, "plans", row)?;
    for (at, workout) in each(p, "workouts")?.iter().enumerate() {
        let id = sql(need(workout, "id")?)?;
        insert(
            conn,
            "plan_workouts",
            [
                text(rid),
                id.clone(),
                Sql::Integer(at as i64),
                sql(need(workout, "name")?)?,
                json(need(workout, "days")?)?,
                sql(get(workout, "location_id")?)?,
            ],
        )?;
        blocks(conn, c, ["plan", rid], &[text(rid), id], workout)?;
    }
    Ok(())
}

/// The blocks and planned efforts of a planned session or a plan's workout, whose rows start with `within`.
fn blocks(conn: &Connection, c: &Contract, owner: [&str; 2], within: &[Sql], holder: &Value) -> Out {
    let row = |table: &str, columns: Vec<Sql>| -> Out {
        let row = [within.to_vec(), columns].concat();
        let sql = format!("INSERT INTO {table} VALUES ({})", vec!["?"; row.len()].join(", "));
        conn.prepare_cached(&sql)?.execute(params_from_iter(row))?;
        Ok(())
    };
    let [block_table, effort_table] =
        if owner[0] == "plan" { ["plan_blocks", "plan_efforts"] } else { ["planned_blocks", "planned_efforts"] };
    for (bi, block) in each(holder, "blocks")?.iter().enumerate() {
        let id = sql(need(block, "id")?)?;
        let columns = vec![id.clone(), Sql::Integer(bi as i64), sql(get(block, "name")?)?, sql(get(block, "rounds")?)?];
        row(block_table, columns)?;
        metrics(conn, c, owner, get(block, "metrics")?, id.clone(), &BTreeMap::new())?;
        for (ei, effort) in each(block, "efforts")?.iter().enumerate() {
            let effort_id = sql(need(effort, "id")?)?;
            let columns = vec![
                id.clone(),
                effort_id.clone(),
                Sql::Integer(ei as i64),
                sql(need(effort, "activity_id")?)?,
                sql(get(effort, "side")?)?,
                sql(get(effort, "warmup")?)?,
            ];
            row(effort_table, columns)?;
            metrics(conn, c, owner, get(effort, "metrics")?, effort_id, &BTreeMap::new())?;
        }
    }
    Ok(())
}

fn planned_session(conn: &Connection, c: &Contract, rid: &str, p: &Value) -> Out {
    let [start, end, start_ms, end_ms, offset, day, zone] = when(need(p, "time")?)?;
    insert(
        conn,
        "planned_sessions",
        [
            text(rid),
            sql(parent(p, "plan")?)?,
            sql(if link(p, "part_of", "kind")? == "plan" { link(p, "part_of", "part")? } else { &Value::Null })?,
            sql(need(p, "name")?)?,
            sql(get(p, "location_id")?)?,
            start,
            end,
            start_ms,
            end_ms,
            offset,
            day,
            zone,
            sql(get(p, "status")?)?,
        ],
    )?;
    let owner = ["planned_session", rid];
    metrics(conn, c, owner, get(p, "metrics")?, text(""), &BTreeMap::new())?;
    blocks(conn, c, owner, &[text(rid)], p)
}

fn session(conn: &Connection, c: &Contract, rid: &str, p: &Value) -> Out {
    let [start, end, start_ms, end_ms, offset, day, zone] = when(need(p, "time")?)?;
    insert(
        conn,
        "sessions",
        [
            text(rid),
            sql(parent(p, "plan")?)?,
            sql(link(p, "answers", "id")?)?,
            sql(get(p, "name")?)?,
            sql(get(p, "location_id")?)?,
            start,
            end,
            start_ms,
            end_ms,
            offset,
            day,
            zone,
            sql(get(p, "status")?)?,
        ],
    )?;
    metrics(conn, c, ["session", rid], get(p, "metrics")?, text(""), &BTreeMap::new())
}

fn effort(conn: &Connection, c: &Contract, rid: &str, p: &Value) -> Out {
    let [start, end, start_ms, end_ms, offset, day, zone] = when(need(p, "time")?)?;
    insert(
        conn,
        "efforts",
        [
            text(rid),
            sql(parent(p, "session")?)?,
            sql(need(p, "activity_id")?)?,
            sql(link(p, "answers", "id")?)?,
            sql(link(p, "answers", "part")?)?,
            sql(get(p, "round")?)?,
            sql(get(p, "side")?)?,
            sql(get(p, "warmup")?)?,
            sql(get(p, "location_id")?)?,
            start,
            end,
            start_ms,
            end_ms,
            offset,
            day,
            zone,
            sql(get(p, "status")?)?,
        ],
    )?;
    metrics(conn, c, ["effort", rid], get(p, "metrics")?, text(""), &BTreeMap::new())
}

/// An observation's row; `from` is the source, source record and overlay it was read from, if any.
fn observation(conn: &Connection, c: &Contract, rid: &str, p: &Value, from: [Sql; 3]) -> Out {
    let code = need(p, "code")?;
    let [value, text_value] = split(get(p, "value")?)?;
    let [start, end, start_ms, end_ms, offset, day, zone] = when(need(p, "time")?)?;
    let [std_value, std_min, std_max, std_unit] = std(c, hashable(code)?, p)?;
    let [source, source_record, overlay] = from;
    insert(
        conn,
        "observations",
        [
            text(rid),
            sql(code)?,
            value,
            sql(get(p, "min")?)?,
            sql(get(p, "max")?)?,
            text_value,
            sql(get(p, "unit")?)?,
            start,
            end,
            start_ms,
            end_ms,
            offset,
            day,
            zone,
            sql(need(p, "modality")?)?,
            std_value,
            std_min,
            std_max,
            std_unit,
            json(get(p, "reference")?)?,
            source,
            source_record,
            overlay,
        ],
    )
}

/// A source's revision, and what it reads as with your overlays on it applied.
fn source_record(conn: &Connection, c: &Contract, rid: &str, p: &Value) -> Out {
    let mut overlays: HashMap<String, (String, Value)> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT id, effect, fields FROM overlays WHERE target_kind = 'source_record' AND target_id = ?",
    )?;
    for row in stmt.query_map([rid], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<String>>(2)?)))? {
        let (id, effect, fields) = row?;
        let fields =
            fields.filter(|f| !f.is_empty()).map_or(Ok(Value::Object(Map::new())), |f| serde_json::from_str(&f));
        overlays.insert(effect, (id, fields.map_err(|_| Unreadable)?));
    }
    let excluded = overlays.contains_key("exclude");
    let source = need(p, "source")?;
    insert(
        conn,
        "source_records",
        [
            text(rid),
            sql(source)?,
            sql(need(p, "source_type")?)?,
            sql(need(p, "source_id")?)?,
            Sql::Text(mappers::revised(p)),
            Sql::Integer(excluded.into()),
            json(need(p, "raw")?)?,
        ],
    )?;
    let bound = sql(source)?;
    let related = |source_type: &str, source_id: &str| {
        let sql = "SELECT raw FROM source_records WHERE source = ? AND source_type = ? AND source_id = ?";
        let raw = conn.query_row(sql, params![bound, source_type, source_id], |r| r.get::<_, String>(0));
        raw.optional().ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok())
    };
    let read = mappers::read(p, related)?;
    for (source_type, source_id) in &read.related {
        let related = c.source_record_id(source, &source_type.as_str().into(), &source_id.as_str().into())?;
        conn.execute("INSERT OR IGNORE INTO source_links VALUES (?, ?)", [rid, &related])?;
    }
    if excluded {
        return Ok(());
    }
    let empty = Value::Object(Map::new());
    let (oid, fix) = overlays.get("correct").map_or((None, &empty), |(id, fields)| (Some(id.as_str()), fields));
    let fix_metrics = match fix.as_object().ok_or(Unreadable)?.get("metrics") {
        None => &Map::new(),
        Some(m) => m.as_object().ok_or(Unreadable)?,
    };
    let fixed: BTreeMap<&str, &str> =
        oid.map(|oid| fix_metrics.keys().map(|code| (code.as_str(), oid)).collect()).unwrap_or_default();
    let mut stored = Vec::new();
    for o in &read.observations {
        if storable(c, get(o, "code")?, o)? {
            stored.push(o.as_object().ok_or(Unreadable)?);
        }
    }
    for &o in &stored {
        let code = o.get("code").and_then(Value::as_str).ok_or(Unreadable)?;
        let mut o = o.clone();
        o.insert("modality".into(), "sensed".into());
        let mine =
            if fixed.contains_key(code) || (fix.get("value").is_some() && stored.len() == 1) { oid } else { None };
        let with = if fixed.contains_key(code) { Some(&fix_metrics[code]) } else { mine.map(|_| fix) };
        if let Some(with) = with {
            let with = with.as_object().ok_or(Unreadable)?;
            for key in ["value", "unit"] {
                if let Some(v) = with.get(key) {
                    o.insert(key.into(), v.clone());
                }
            }
        }
        let id = format!("{rid}:{code}");
        observation(conn, c, &id, &Value::Object(o), [sql(source)?, text(rid), opt(mine)])?;
    }
    let Some(session) = read.session.as_ref().filter(|s| truthy(s)) else { return Ok(()) };
    let mut time = need(session, "time")?.as_object().ok_or(Unreadable)?.clone();
    if let Some(t) = fix.get("time") {
        time.extend(t.as_object().ok_or(Unreadable)?.clone());
    }
    if let Some(end) = time.get("end")
        && moment(end)?.micros < moment(time.get("start").ok_or(Unreadable)?)?.micros
    {
        time.remove("end");
    }
    let name = match fix.get("name") {
        Some(name) => name,
        None => get(session, "name")?,
    };
    let [start, end, start_ms, end_ms, offset, day, zone] = when(&Value::Object(time))?;
    let overlay = if fix.get("time").is_some() || fix.get("name").is_some() { opt(oid) } else { Sql::Null };
    let row = [text(rid), sql(source)?, sql(name)?, start, end, start_ms, end_ms, offset, day, zone, overlay];
    insert(conn, "source_sessions", row)?;
    let mut all = Map::new();
    for (code, m) in dict(get(session, "metrics")?)?.into_iter().flatten() {
        if storable(c, &Value::String(code.clone()), m)? {
            all.insert(code.clone(), m.clone());
        }
    }
    all.extend(fix_metrics.clone());
    metrics(conn, c, ["source_record", rid], &Value::Object(all), text(""), &fixed)
}

/// Whether a sensed measure can be stored: a text unit or none, values SQLite can hold, and within its code's
/// registry entry.
fn storable(c: &Contract, code: &Value, m: &Value) -> Read<bool> {
    let unit = matches!(get(m, "unit")?, Value::String(_) | Value::Null);
    let held = [get(m, "value")?, get(m, "min")?, get(m, "max")?].into_iter().all(|v| sql(v).is_ok());
    Ok(unit && held && c.code_ok(code, m.as_object().ok_or(Unreadable)?)?)
}

fn overlay(conn: &Connection, rid: &str, p: &Value) -> Out {
    let (target, other) = (need(p, "target")?, get(p, "with")?);
    insert(
        conn,
        "overlays",
        [
            text(rid),
            sql(need(p, "effect")?)?,
            sql(need(target, "kind")?)?,
            sql(need(target, "id")?)?,
            sql(field(other, "kind")?)?,
            sql(field(other, "id")?)?,
            json(get(p, "fields")?)?,
        ],
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_sensed_value_outside_its_registry_entry_is_dropped() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(ddl()).unwrap();
        let project = |rid: &str, source: &str, source_type: &str, raw: Value| {
            let p = json!({"source": source, "source_type": source_type, "source_id": rid, "raw": raw});
            super::project(
                &conn,
                &Contract::shipped().unwrap(),
                &Library::shipped().unwrap(),
                "source_record",
                rid,
                Some(&p),
            )
            .unwrap();
        };
        let score = json!({"average_heart_rate": 140, "strain": 30});
        project(
            "w1",
            "whoop",
            "workout",
            json!({"start": "2026-03-02T16:00:00Z", "end": "2026-03-02T15:00:00Z", "score_state": "SCORED", "score": score}),
        );
        let heart = |value: f64| {
            json!({"type": "HKQuantityTypeIdentifierHeartRate", "value": value, "unit": "/min",
                "start": "2026-03-02T12:00:00Z"})
        };
        project("h1", "apple_health", "quantity_sample", heart(-5.0));
        project("h2", "apple_health", "quantity_sample", heart(60.0));
        let codes = |sql: &str| -> Vec<String> {
            let mut stmt = conn.prepare(sql).unwrap();
            stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(codes("SELECT code FROM metrics"), ["heart_rate"]);
        assert_eq!(codes("SELECT source_record_id FROM observations"), ["h2"]);
    }
}
