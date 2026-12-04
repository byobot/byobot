//! The byobot logbook in SQLite: an append-only log of events and a record index over it, in the same file
//! layout as the Python store, and the tables derived from it.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Map, Value, json};

use crate::canonical::jcs;
use crate::contract::{Contract, SLUG_KINDS, later, truthy};
use crate::hlc::Reading;
use crate::ids::{mac, sha256_hex, uuid7};
use crate::index::Index;
use crate::library::Library;
use crate::occurrences::{self, Key};
use crate::reducers::{self, Fault};
use crate::wall::Moment;

pub const EXPORT_VERSION: i64 = 1;
/// Above every v0 store, so v0 refuses to open a v1 file.
pub const STORE_VERSION: i64 = 6;
pub const MAX_PREV: usize = 64;
/// Per device, newest kept.
pub const MAX_REJECTIONS: i64 = 1000;
const BUSY_MS: u32 = 5000;
/// Drive sync's tables, which held its keys; a store that had them drops them on open.
const RETIRED: [&str; 4] = ["cloud_meta", "cloud_keys", "cloud_read", "cloud_refused"];
const SELECT_EVENTS: &str = "SELECT header, payload, redacted_by FROM events";
const COUNTED: [&str; 12] = [
    "events",
    "records",
    "activities",
    "locations",
    "plans",
    "planned_sessions",
    "sessions",
    "efforts",
    "observations",
    "source_records",
    "overlays",
    "occurrences",
];
const PEER_COLUMNS: &str = "id AS device_id, name, paired_at, last_seen_at, revoked_at";

/// Each event is kept once: `header` is the event as received less its payload; the other columns are read from it.
pub const DDL: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS events (
  seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE,
  kind TEXT AS (json_extract(header, '$.record.kind')), record_id TEXT AS (json_extract(header, '$.record.id')),
  op TEXT AS (json_extract(header, '$.op')), kind_version INTEGER AS (json_extract(header, '$.kind_version')),
  hlc TEXT AS (json_extract(header, '$.hlc')), ts TEXT AS (json_extract(header, '$.ts')),
  device_id TEXT AS (json_extract(header, '$.device_id')),
  actor_kind TEXT AS (json_extract(header, '$.actor.kind')), actor_id TEXT AS (json_extract(header, '$.actor.id')),
  actor_model TEXT AS (json_extract(header, '$.actor.model')), prev TEXT AS (json_extract(header, '$.prev')),
  batch TEXT AS (json_extract(header, '$.batch')), reverts TEXT AS (json_extract(header, '$.reverts')),
  redacted_by TEXT, payload TEXT NOT NULL, header TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS events_record ON events (kind, record_id);
CREATE INDEX IF NOT EXISTS events_batch ON events (batch) WHERE batch IS NOT NULL;
CREATE INDEX IF NOT EXISTS events_device ON events (device_id, hlc);
CREATE INDEX IF NOT EXISTS events_erase ON events (kind, record_id) WHERE op = 'erase';
CREATE TRIGGER IF NOT EXISTS events_redact_only BEFORE UPDATE ON events
  WHEN OLD.op = 'erase' OR NEW.payload != '{}' OR NEW.redacted_by IS NULL OR NEW.seq IS NOT OLD.seq
    OR NEW.id IS NOT OLD.id OR NEW.header IS NOT OLD.header
  BEGIN SELECT RAISE(ABORT, 'events are append-only; erase only blanks payloads'); END;
CREATE TRIGGER IF NOT EXISTS events_append_only_delete BEFORE DELETE ON events
  BEGIN SELECT RAISE(ABORT, 'events are append-only'); END;
CREATE TABLE IF NOT EXISTS records (
  kind TEXT NOT NULL, id TEXT NOT NULL, current TEXT, live INTEGER NOT NULL DEFAULT 0,
  conflict INTEGER NOT NULL DEFAULT 0, erased INTEGER NOT NULL DEFAULT 0,
  heads TEXT NOT NULL DEFAULT '[]', tips TEXT NOT NULL DEFAULT '[]', PRIMARY KEY (kind, id));
CREATE INDEX IF NOT EXISTS records_conflict ON records (conflict) WHERE conflict = 1;
CREATE TABLE IF NOT EXISTS unprojected (event_id TEXT PRIMARY KEY, kind TEXT NOT NULL, record_id TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS clocks (device_id TEXT PRIMARY KEY, hlc TEXT NOT NULL, seen_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS devices (
  id TEXT PRIMARY KEY, name TEXT, last_seen_at TEXT,
  token_sha256 TEXT UNIQUE, paired_at TEXT, revoked_at TEXT);
CREATE TABLE IF NOT EXISTS rejections (
  device_id TEXT NOT NULL, event_id TEXT NOT NULL, reason TEXT NOT NULL, at TEXT NOT NULL,
  PRIMARY KEY (device_id, event_id));
";

#[derive(Debug)]
pub enum Error {
    Sqlite(rusqlite::Error),
    /// The store can't be used, such as one written by a newer byobot.
    Store(String),
    Conflict(String),
    NotFound(String),
    Invalid(String),
    /// Invalid, with details for the caller, such as the names closest to one that doesn't exist.
    Hinted(String, Value),
    /// Another connection held the write lock too long; what was settled before it stopped.
    Busy(Vec<Value>),
}

impl Error {
    /// Whether a call failed only because another connection held the write lock past the busy timeout.
    pub fn busy(&self) -> bool {
        matches!(self, Error::Busy(_))
            || matches!(self, Error::Sqlite(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy))
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Sqlite(e) => e.fmt(f),
            Error::Store(m) | Error::Conflict(m) | Error::NotFound(m) | Error::Invalid(m) | Error::Hinted(m, _) => {
                f.write_str(m)
            }
            Error::Busy(_) => f.write_str("the store is busy"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Error {
        Error::Sqlite(e)
    }
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Error {
        match f {
            Fault::Sqlite(e) => Error::Sqlite(e),
            Fault::Unreadable => Error::Invalid("payload can't be read".into()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// What became of an event offered to the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    StoredUnprojected,
    Duplicate,
    Rejected,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Accepted => "accepted",
            Outcome::StoredUnprojected => "stored_unprojected",
            Outcome::Duplicate => "duplicate",
            Outcome::Rejected => "rejected",
        }
    }
}

/// One record's index row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub kind: String,
    pub id: String,
    pub current: Option<String>,
    pub live: bool,
    pub conflict: bool,
    pub erased: bool,
    pub heads: Vec<String>,
    pub tips: Vec<String>,
}

/// An event to write: {kind, id, op, payload?, reverts?, prev?, create?}.
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub kind: String,
    pub id: String,
    pub op: String,
    pub payload: Option<Value>,
    pub reverts: Option<Value>,
    pub prev: Option<Vec<String>>,
    /// Refused if the record is live or erased by the time it is written.
    pub create: bool,
    pub event_id: Option<String>,
    pub kind_version: Option<i64>,
}

/// What sees each statement's SQL as it starts.
pub type Trace = Box<dyn FnMut(&str) + Send>;

pub struct Store {
    conn: Connection,
    pub contract: Arc<Contract>,
    pub library: Arc<Library>,
    wall: Box<dyn FnMut() -> Moment>,
    new_id: Box<dyn FnMut() -> String>,
}

impl Store {
    /// Open the store at `path`, making it if there is none. With `migrate` false, a store already made opens as it
    /// is, its derived tables left to whoever opens it with migration. `trace` gets each statement's SQL as it
    /// starts, as the tests that stop byobot mid-write need.
    pub fn open(
        path: &Path,
        contract: Arc<Contract>,
        library: Arc<Library>,
        device_id: Option<&str>,
        migrate: bool,
        wall: Box<dyn FnMut() -> Moment>,
        trace: Option<Trace>,
    ) -> Result<Store> {
        private(path).map_err(|e| Error::Store(format!("{}: {e}", path.display())))?;
        let mut conn = Connection::open(path)?;
        if let Some(mut f) = trace {
            let each = move |event: TraceEvent<'_>| {
                if let TraceEvent::Stmt(_, sql) = event {
                    f(sql)
                }
            };
            conn.trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(each))?;
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // A write acknowledged to a phone must survive power loss, so every commit is flushed; on macOS only
        // fullfsync reaches the disk itself.
        conn.pragma_update(None, "synchronous", "FULL")?;
        if cfg!(target_os = "macos") {
            conn.pragma_update(None, "fullfsync", "ON")?;
        }
        conn.pragma_update(None, "busy_timeout", BUSY_MS)?;
        // Erase must leave nothing behind, so deleted and overwritten content is zeroed, not just unlinked.
        conn.pragma_update(None, "secure_delete", "ON")?;
        let mut store = Store { conn, contract, library, wall, new_id: Box::new(uuid7) };
        store.migrate(path, device_id, migrate)?;
        store.compact()?;
        Ok(store)
    }

    /// Make new ids with `new_id` instead of UUIDv7, as tests do.
    pub fn with_ids(mut self, new_id: Box<dyn FnMut() -> String>) -> Store {
        self.new_id = new_id;
        self
    }

    fn user_version(&self) -> Result<i64> {
        Ok(self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    fn migrate(&mut self, path: &Path, device_id: Option<&str>, migrate: bool) -> Result<()> {
        let mut version = self.user_version()?;
        let has_header =
            self.conn.prepare("SELECT 1 FROM pragma_table_info('events') WHERE name = 'header'")?.exists([])?;
        if version == STORE_VERSION && !has_header {
            version = STORE_VERSION - 1; // written at version 6 before events kept their header (#156)
        }
        if version != 0 && version != STORE_VERSION {
            return Err(Error::Store(if version < STORE_VERSION {
                format!(
                    "{} was written by an older byobot that this one can't read; move it aside to start a new \
                         store, and import your sources again",
                    path.display()
                )
            } else {
                format!("{} was written by a newer byobot (store version {version}); upgrade byobot", path.display())
            }));
        }
        let retired = self.retired()?;
        // A store already at this version and shape opens without the write lock, so a read never waits on a writer.
        if version != 0
            && (!migrate || (!self.reshaped()? && retired.is_empty()))
            && device_id.is_none_or(|d| Some(d.to_string()) == self.get("device_id").ok().flatten())
        {
            return self.repair_clock();
        }
        self.transaction(|s| {
            // Another process may have created the store while this one waited for the write lock.
            let version = s.user_version()?;
            let reshaped = version != 0 && s.reshaped()?;
            if reshaped {
                reducers::drop(&s.conn)?;
            }
            for table in &retired {
                s.conn.execute(&format!("DROP TABLE IF EXISTS {table}"), [])?;
            }
            if !retired.is_empty() {
                s.set("compact_pending", "1")?;
            }
            s.conn.execute_batch(DDL)?;
            s.conn.execute_batch(reducers::ddl())?;
            if reshaped {
                // In the same transaction, so no reader sees the tables empty.
                s.use_contract(s.contract.clone())?;
            }
            if version == 0 {
                s.set("store_id", &uuid7())?;
                s.set("store_key", &hex(&random::<32>()))?;
                let device = device_id.map_or_else(|| format!("device-{}", hex(&random::<4>())), String::from);
                s.set("device_id", &device)?;
                s.set("hlc", &Reading::new(0, 0).format().expect("zero is in range"))?;
                s.set("shape", &shape(&s.contract, &s.library))?;
                reducers::seed_library(&s.conn, &s.library)?;
                s.conn.pragma_update(None, "user_version", STORE_VERSION)?;
            } else if let Some(device) = device_id {
                s.set("device_id", device)?;
            }
            Ok(())
        })?;
        self.repair_clock()
    }

    fn reshaped(&self) -> Result<bool> {
        Ok(self.get("shape")? != Some(shape(&self.contract, &self.library)))
    }

    fn retired(&self) -> Result<Vec<String>> {
        let mut stmt =
            self.conn.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name IN (?, ?, ?, ?)")?;
        let names = stmt.query_map(RETIRED, |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(names)
    }

    /// A store that took a clock reading past the ceiling before such events were refused writes after the
    /// latest one that isn't.
    fn repair_clock(&mut self) -> Result<()> {
        if !self.clock().out_of_range() {
            return Ok(());
        }
        let mut stmt = self.conn.prepare("SELECT hlc FROM events")?;
        let held: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        let latest = held.iter().filter_map(|h| Reading::parse(h).ok()).filter(|r| !r.out_of_range()).max();
        let latest = latest.unwrap_or(Reading::new(0, 0)).format().expect("below the ceiling");
        self.transaction(|s| s.set("hlc", &latest))
    }

    /// Writes inside commit together; nested, they roll back on their own.
    pub fn transaction<T>(&mut self, f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        let owner = self.conn.is_autocommit();
        self.conn.execute_batch(if owner { "BEGIN IMMEDIATE" } else { "SAVEPOINT tx" })?;
        match f(self) {
            Ok(out) => {
                self.conn.execute_batch(if owner { "COMMIT" } else { "RELEASE tx" })?;
                Ok(out)
            }
            Err(e) => {
                self.conn.execute_batch(if owner { "ROLLBACK" } else { "ROLLBACK TO tx; RELEASE tx" })?;
                Err(e)
            }
        }
    }

    /// Reads inside see one version of the store, whatever commits meanwhile.
    pub fn snapshot<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        let own = self.conn.is_autocommit();
        if own {
            self.conn.execute_batch("BEGIN")?;
        }
        let out = f(self);
        let done = if own { self.conn.execute_batch("COMMIT") } else { Ok(()) };
        let out = out?;
        done?;
        Ok(out)
    }

    /// Statements inside fail at once, rather than wait, while another connection holds the lock.
    fn no_wait<T>(&mut self, f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        self.conn.pragma_update(None, "busy_timeout", 0)?;
        let out = f(self);
        self.conn.pragma_update(None, "busy_timeout", BUSY_MS)?;
        out
    }

    // -- meta -------------------------------------------------------------------

    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?", [key], |r| r.get(0)).optional()?)
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    fn meta(&self, key: &str) -> String {
        self.get(key).ok().flatten().unwrap_or_default()
    }

    pub fn store_id(&self) -> String {
        self.meta("store_id")
    }

    pub fn device_id(&self) -> String {
        self.meta("device_id")
    }

    pub fn store_key(&self) -> Vec<u8> {
        unhex(&self.meta("store_key"))
    }

    /// The highest clock reading this store has written or seen.
    pub fn hlc(&self) -> String {
        self.meta("hlc")
    }

    fn clock(&self) -> Reading {
        Reading::parse(&self.hlc()).unwrap_or(Reading::new(0, 0))
    }

    // -- the logbook ----------------------------------------------------------------

    pub fn event(&self, event_id: &str) -> Result<Option<Value>> {
        let sql = format!("{SELECT_EVENTS} WHERE id = ?");
        Ok(self.conn.query_row(&sql, [event_id], envelope).optional()?)
    }

    fn select(&self, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Value>> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map(args, envelope)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Every event after arrival position `since`, in arrival order.
    pub fn events(&self, since: i64) -> Result<Vec<Value>> {
        self.select(&format!("{SELECT_EVENTS} WHERE seq > ? ORDER BY seq"), [since])
    }

    /// One record's events, in arrival order.
    pub fn history(&self, kind: &str, rid: &str) -> Result<Vec<Value>> {
        self.select(&format!("{SELECT_EVENTS} WHERE kind = ? AND record_id = ? ORDER BY seq"), [kind, rid])
    }

    pub fn batch(&self, batch_id: &str) -> Result<Vec<Value>> {
        self.select(&format!("{SELECT_EVENTS} WHERE batch = ? ORDER BY seq"), [batch_id])
    }

    pub fn position(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT coalesce(max(seq), 0) FROM events", [], |r| r.get(0))?)
    }

    pub fn is_empty(&self) -> Result<bool> {
        Ok(!self.conn.prepare("SELECT 1 FROM events LIMIT 1")?.exists([])?)
    }

    /// Take in one event from anywhere. Never fails for bad input.
    pub fn accept(&mut self, event: &Value) -> Result<(Outcome, String)> {
        Ok(self.accept_many(std::slice::from_ref(event))?.remove(0))
    }

    pub fn accept_many(&mut self, events: &[Value]) -> Result<Vec<(Outcome, String)>> {
        let out = self.transaction(|s| events.iter().map(|e| s.transaction(|s| s.take(e))).collect())?;
        self.compact()?;
        Ok(out)
    }

    /// After an erase: rewrite the file and empty the WAL, so no page still holds what was erased. While another
    /// connection reads that can't finish, so it's tried again after each later write and on open.
    fn compact(&mut self) -> Result<()> {
        if !self.conn.is_autocommit() || !self.compact_pending()? {
            return Ok(());
        }
        let checkpoint = |s: &mut Store| -> Result<i64> {
            Ok(s.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?)
        };
        let busy = self.no_wait(|s| {
            if checkpoint(s)? != 0 {
                return Ok(true); // a reader holds an older snapshot; a rewrite now would only grow the WAL
            }
            s.conn.execute_batch("VACUUM")?;
            Ok(checkpoint(s)? != 0)
        });
        match busy {
            Ok(false) => {
                self.conn.execute("DELETE FROM meta WHERE key = 'compact_pending'", [])?;
                Ok(())
            }
            Ok(true) | Err(Error::Sqlite(rusqlite::Error::SqliteFailure(_, _))) => Ok(()), // another connection is reading
            Err(e) => Err(e),
        }
    }

    /// An erase whose content may still be on disk.
    pub fn compact_pending(&self) -> Result<bool> {
        Ok(self.get("compact_pending")?.is_some())
    }

    fn take(&mut self, event: &Value) -> Result<(Outcome, String)> {
        let rejected = |reason: &str| Ok((Outcome::Rejected, reason.to_string()));
        let Some(id) = event.as_object().and(event["id"].as_str()) else { return rejected("not an event") };
        let Ok(canonical) = jcs(event) else { return rejected("not JSON") };
        if let Some(held) = self.event(id)? {
            let blank = held.get("redacted_by").is_some() || event.get("redacted_by").is_some();
            let same = if held["record"]["kind"] == "source_record" {
                content(&held, blank) == content(event, blank)
            } else if blank {
                header(&held) == header(event)
            } else {
                jcs(&held).ok() == Some(canonical)
            };
            return if same {
                Ok((Outcome::Duplicate, String::new()))
            } else {
                rejected("id reused with other content")
            };
        }
        if let Err(e) = self.contract.check(event) {
            return Ok((Outcome::Rejected, e.0));
        }
        if Reading::parse(event["hlc"].as_str().unwrap_or_default()).is_ok_and(Reading::out_of_range) {
            return rejected("clock reading past 2200");
        }
        let (kind, rid) =
            (event["record"]["kind"].as_str().unwrap_or_default(), event["record"]["id"].as_str().unwrap_or_default());
        if kind == "source_record"
            && event["op"] != "erase"
            && event.get("redacted_by").is_none()
            && !later(event)
            && self.source_event_id(event).as_deref() != Some(id)
        {
            return rejected("broken rule: derived_id");
        }
        self.insert(event)?;
        if let Some(erase) = self.erase_of(kind, rid)? {
            self.redact(kind, rid, &erase)?;
        }
        let understood = self.contract.understands(event);
        if !understood {
            self.conn.execute("INSERT INTO unprojected VALUES (?, ?, ?)", [id, kind, rid])?;
        }
        self.reindex(kind, rid)?;
        Ok((if understood { Outcome::Accepted } else { Outcome::StoredUnprojected }, String::new()))
    }

    /// The record's erase event, the earliest if several replicas erased it, so every replica names the same.
    fn erase_of(&self, kind: &str, rid: &str) -> Result<Option<String>> {
        let sql = "SELECT id FROM events WHERE kind = ? AND record_id = ? AND op = 'erase' ORDER BY hlc, id LIMIT 1";
        Ok(self.conn.query_row(sql, [kind, rid], |r| r.get(0)).optional()?)
    }

    /// Blank every other event of an erased record, keeping ids and order so the logbook still replays.
    fn redact(&self, kind: &str, rid: &str, erase: &str) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE events SET payload = '{}', redacted_by = ? WHERE kind = ? AND record_id = ? AND op != 'erase' \
             AND (redacted_by IS NULL OR redacted_by != ?)",
            [erase, kind, rid, erase],
        )?;
        if changed > 0 {
            self.set("compact_pending", erase)?;
        }
        Ok(())
    }

    /// A source event's id: derived from its content with the store key, so two devices importing the same
    /// revision write one event, and nothing else can pass for it.
    fn source_event_id(&self, event: &Value) -> Option<String> {
        let (rid, prev) = (&event["record"]["id"], event["prev"].as_array()?);
        match event["op"].as_str()? {
            "put" if prev.is_empty() => {
                let mac = mac(&self.store_key(), &event["payload"]).ok()?;
                self.contract.derived("source_revision", &json!([rid, mac])).ok()
            }
            "retract" => {
                let parts: Vec<&Value> = std::iter::once(rid).chain(prev.first()).collect();
                self.contract.derived("source_deletion", &json!(parts)).ok()
            }
            _ => None,
        }
    }

    fn insert(&mut self, e: &Value) -> Result<()> {
        let redacted_by = e["redacted_by"].as_str();
        let payload = jcs(&e["payload"]).map_err(|_| Error::Invalid("not JSON".into()))?;
        self.conn.execute(
            "INSERT INTO events (id, redacted_by, payload, header) VALUES (?, ?, ?, ?)",
            params![e["id"].as_str(), redacted_by, payload, header(e)],
        )?;
        let hlc = e["hlc"].as_str().unwrap_or_default();
        let seen = Reading::parse(hlc).unwrap_or(Reading::new(0, 0));
        if seen > self.clock() {
            self.set("hlc", hlc)?;
        }
        let wall = (self.wall)();
        if seen.runaway(u64::try_from(wall.millis()).unwrap_or(0)) {
            self.conn.execute(
                "INSERT INTO clocks VALUES (?, ?, ?) ON CONFLICT (device_id) DO UPDATE SET \
                 hlc = max(hlc, excluded.hlc), seen_at = excluded.seen_at",
                params![e["device_id"].as_str().unwrap_or_default(), hlc, wall.stamp()],
            )?;
        }
        Ok(())
    }

    // -- the record index -----------------------------------------------------------

    fn reindex(&self, kind: &str, rid: &str) -> Result<()> {
        let events = self.select(&format!("{SELECT_EVENTS} WHERE kind = ? AND record_id = ?"), [kind, rid])?;
        let index = Index::of(kind, &events, |e| self.contract.understands(e))
            .map_err(|_| Error::Invalid("not JSON".into()))?;
        let ids = |v: &[String]| Value::from(v.to_vec()).to_string();
        self.conn.execute(
            "INSERT INTO records VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (kind, id) DO UPDATE SET \
             current = excluded.current, live = excluded.live, conflict = excluded.conflict, \
             erased = excluded.erased, heads = excluded.heads, tips = excluded.tips",
            params![
                kind,
                rid,
                index.current,
                index.live,
                index.conflict,
                index.erased,
                ids(&index.heads),
                ids(&index.tips)
            ],
        )?;
        if self.contract.version(kind).is_some() {
            let current = index.current.filter(|_| index.live);
            let payload = events.iter().find(|e| current.as_deref() == e["id"].as_str()).map(|e| &e["payload"]);
            self.project(kind, rid, payload)?;
        }
        Ok(())
    }

    /// Rewrite one record's rows, then what reads it: the source records it feeds and the merged workouts
    /// around it.
    fn project(&self, kind: &str, rid: &str, payload: Option<&Value>) -> Result<()> {
        let conn = &self.conn;
        let mut touched = occurrences::links(conn, kind, rid)?;
        touched.insert((kind.into(), rid.into()));
        let before = self.overlay_targets(kind, rid)?;
        let mut spans = self.spans(touched.union(&before))?;
        conn.execute_batch("SAVEPOINT project")?;
        let projected = reducers::project(conn, &self.contract, &self.library, kind, rid, payload);
        if projected.is_err() {
            conn.execute_batch("ROLLBACK TO project")?;
        }
        conn.execute_batch("RELEASE project")?;
        match projected {
            // a version its reducer can't read
            Err(Fault::Unreadable) => reducers::project(conn, &self.contract, &self.library, kind, rid, None)?,
            other => other?,
        }
        let after = self.overlay_targets(kind, rid)?;
        let this = (kind.to_string(), rid.to_string());
        for (k, i) in before.union(&after) {
            if k == "source_record" && (k, i) != (&this.0, &this.1) {
                self.reproject(i)?;
            }
        }
        if kind == "source_record" {
            let mut stmt = conn.prepare("SELECT id FROM source_links WHERE related_id = ?")?;
            let dependents: Vec<String> = stmt.query_map([rid], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            for dependent in dependents.iter().filter(|d| *d != rid) {
                self.reproject(dependent)?;
            }
        }
        touched.extend(before.into_iter().chain(after).chain(occurrences::links(conn, kind, rid)?));
        spans.extend(self.spans(touched.iter())?);
        if ["session", "source_record", "overlay"].contains(&kind) {
            occurrences::resolve(conn, touched, spans)?;
        } else if kind == "setting" && rid == "source_priority" {
            occurrences::rebuild(conn)?;
        }
        Ok(())
    }

    fn spans<'a>(&self, keys: impl Iterator<Item = &'a Key>) -> Result<Vec<(i64, i64)>> {
        let spans = keys.map(|(k, i)| occurrences::span(&self.conn, k, i));
        Ok(spans.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().flatten().collect())
    }

    /// The records an overlay is about.
    fn overlay_targets(&self, kind: &str, rid: &str) -> Result<BTreeSet<Key>> {
        if kind != "overlay" {
            return Ok(BTreeSet::new());
        }
        let sql = "SELECT target_kind, target_id, with_kind, with_id FROM overlays WHERE id = ?";
        let row =
            |r: &Row| -> rusqlite::Result<[Option<String>; 4]> { Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]) };
        let Some([kind, id, with_kind, with_id]) = self.conn.query_row(sql, [rid], row).optional()? else {
            return Ok(BTreeSet::new());
        };
        let with = with_id.filter(|i| !i.is_empty()).map(|i| (with_kind.unwrap_or_default(), i));
        Ok([(kind.unwrap_or_default(), id.unwrap_or_default())].into_iter().chain(with).collect())
    }

    fn reproject(&self, rid: &str) -> Result<()> {
        match self.record("source_record", rid)? {
            Some(found) if found.live => {
                let current = self.event(found.current.as_deref().unwrap_or_default())?;
                self.project("source_record", rid, current.as_ref().map(|e| &e["payload"]))
            }
            _ => Ok(()),
        }
    }

    /// Switch to another contract (an upgrade or a downgrade) and re-derive every record. The new shape is
    /// recorded with the rebuild, so one cut short runs again on the next open.
    pub fn use_contract(&mut self, contract: Arc<Contract>) -> Result<()> {
        self.contract = contract;
        self.transaction(|s| {
            s.conn.execute("DELETE FROM unprojected", [])?;
            let mut stmt = s.conn.prepare("SELECT header FROM events")?;
            let headers: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            drop(stmt);
            for header in headers {
                let event: Value = serde_json::from_str(&header).map_err(|_| Error::Invalid("not JSON".into()))?;
                if !s.contract.understands(&event) {
                    let row = [&event["id"], &event["record"]["kind"], &event["record"]["id"]].map(|v| v.as_str());
                    s.conn.execute("INSERT INTO unprojected VALUES (?, ?, ?)", row)?;
                }
            }
            s.rebuild()?;
            s.set("shape", &shape(&s.contract, &s.library))
        })
    }

    /// Re-derive every record from the logbook. A repair tool: accepting never needs it.
    pub fn rebuild(&mut self) -> Result<()> {
        self.transaction(|s| {
            s.conn.execute("DELETE FROM records", [])?;
            reducers::clear(&s.conn, &s.library)?;
            let mut stmt = s.conn.prepare("SELECT DISTINCT kind, record_id FROM events")?;
            let records: Vec<(String, String)> =
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            drop(stmt);
            for (kind, rid) in records {
                s.reindex(&kind, &rid)?;
            }
            Ok(occurrences::rebuild(&s.conn)?)
        })
    }

    /// Become a replica of another store: take its id and key. Only an empty store can, since events made with
    /// the old key no longer verify.
    pub fn adopt(&mut self, store_id: &str, store_key: &str) -> Result<()> {
        if !self.is_empty()? {
            return Err(Error::Conflict("only an empty store can join another".into()));
        }
        self.transaction(|s| {
            s.set("store_id", store_id)?;
            s.set("store_key", store_key)
        })
    }

    // -- reads ---------------------------------------------------------------------

    /// The record's index row: current event, whether it's live, conflicted or erased, and its heads.
    pub fn record(&self, kind: &str, rid: &str) -> Result<Option<Record>> {
        let sql =
            "SELECT kind, id, current, live, conflict, erased, heads, tips FROM records WHERE kind = ? AND id = ?";
        Ok(self.conn.query_row(sql, [kind, rid], record).optional()?)
    }

    /// The live record's current version.
    pub fn current(&self, kind: &str, rid: &str) -> Result<Option<Value>> {
        match self.record(kind, rid)? {
            Some(Record { live: true, current: Some(current), .. }) => self.event(&current),
            _ => Ok(None),
        }
    }

    /// Records of `kind` (every kind when empty) that also hold a version written by a newer byobot.
    pub fn newer(&self, kind: &str) -> Result<Vec<(String, String)>> {
        let sql = "SELECT kind, id FROM records WHERE tips != heads AND (?1 = '' OR kind = ?1) ORDER BY kind, id";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([kind], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Every live record of `kind` (every kind when empty) with its current version, in kind then id order.
    pub fn records(&self, kind: &str) -> Result<Vec<(Record, Value)>> {
        let sql = "SELECT e.header, e.payload, e.redacted_by, r.kind, r.id, r.current, r.live, r.conflict, r.erased, \
                   r.heads, r.tips FROM records r JOIN events e ON e.id = r.current \
                   WHERE r.live = 1 AND (?1 = '' OR r.kind = ?1) ORDER BY r.kind, r.id";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([kind], |r| Ok((record_at(r, 3)?, envelope(r)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records with more than one current version, each version as held; an empty `kind` or `rid` matches any.
    pub fn conflicts(&self, kind: &str, rid: &str) -> Result<Vec<(Record, Vec<Value>)>> {
        let sql = "SELECT kind, id, current, live, conflict, erased, heads, tips FROM records WHERE conflict = 1 \
                   AND (?1 = '' OR kind = ?1) AND (?2 = '' OR id = ?2) ORDER BY kind, id";
        let mut stmt = self.conn.prepare(sql)?;
        let found: Vec<Record> = stmt.query_map([kind, rid], record)?.collect::<rusqlite::Result<_>>()?;
        found
            .into_iter()
            .map(|r| {
                let versions = r.heads.iter().filter_map(|h| self.event(h).transpose()).collect::<Result<_>>()?;
                Ok((r, versions))
            })
            .collect()
    }

    pub fn erased(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT kind, id FROM records WHERE erased = 1 ORDER BY kind, id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Devices whose clocks run far ahead of this one's: (device id, reading, when seen).
    pub fn clock_warnings(&self) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.conn.prepare("SELECT device_id, hlc, seen_at FROM clocks ORDER BY device_id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// How many rows each main table holds, then how many records are in conflict or hold a newer version.
    pub fn counts(&self) -> Result<Vec<(&'static str, i64)>> {
        let count = |sql: &str| -> Result<i64> { Ok(self.conn.query_row(sql, [], |r| r.get(0))?) };
        let mut out = COUNTED
            .iter()
            .map(|t| Ok((*t, count(&format!("SELECT count(*) FROM {t}"))?)))
            .collect::<Result<Vec<_>>>()?;
        out.push(("conflicts", count("SELECT count(*) FROM records WHERE conflict")?));
        out.push(("newer", count("SELECT count(*) FROM records WHERE tips != heads")?));
        Ok(out)
    }

    /// The rows a statement on this store's connection gives, each as (column, value) in column order.
    pub fn rows(&self, sql: &str, args: &[SqlValue]) -> Result<Vec<Vec<(String, SqlValue)>>> {
        let mut stmt = self.conn.prepare(sql)?;
        let names: Vec<String> = stmt.column_names().map(String::from).collect();
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
            names.iter().enumerate().map(|(i, n)| Ok((n.clone(), r.get(i)?))).collect()
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stop statements on this store's connection that run past `seconds` from now, checking every `steps` SQLite
    /// steps.
    pub fn limit_time(&mut self, seconds: f64, steps: i32) -> Result<()> {
        Ok(crate::query::limit_time(&mut self.conn, seconds, steps)?)
    }

    // -- backup ------------------------------------------------------------------------

    /// The whole logbook as JSON lines: a header with the store's id and key, then every event in arrival order.
    /// Paired devices stay behind; they pair again with the restored store.
    pub fn export(&mut self) -> Result<Vec<String>> {
        // in one read transaction, so a write meanwhile can't make the count disagree
        let own = self.conn.is_autocommit();
        if own {
            self.conn.execute_batch("BEGIN")?;
        }
        let read = self.events(0).map(|events| (events, self.meta("store_key")));
        if own {
            self.conn.execute_batch("COMMIT")?;
        }
        let (events, key) = read?;
        let at = (self.wall)().stamp();
        let head = json!({"byobot_export": EXPORT_VERSION, "schema_version": 1, "store_id": self.store_id(),
            "store_key": key, "exported_at": at, "events": events.len()});
        let lines = std::iter::once(head).chain(events).map(|v| jcs(&v).map(|t| t + "\n"));
        lines.collect::<std::result::Result<_, _>>().map_err(|_| Error::Invalid("not JSON".into()))
    }

    /// Become the store an export came from: its id, its key and every event. Only an empty store can.
    pub fn restore<'a>(&mut self, mut lines: impl Iterator<Item = &'a str>) -> Result<Map<String, Value>> {
        let invalid = |m: &str| Error::Invalid(m.into());
        let head: Value =
            lines.next().and_then(|l| serde_json::from_str(l).ok()).ok_or_else(|| invalid("not a byobot export"))?;
        if head.get("byobot_export") != Some(&json!(EXPORT_VERSION)) {
            return Err(invalid("not a byobot export this version can read"));
        }
        let (Some(store_id), Some(store_key)) = (head["store_id"].as_str(), head["store_key"].as_str()) else {
            return Err(invalid("not a byobot export: the header has no store_id or store_key"));
        };
        let outcomes = self.transaction(|s| {
            s.adopt(store_id, store_key)?;
            let mut outcomes = Map::new();
            for line in lines.filter(|l| !l.trim().is_empty()) {
                let event = serde_json::from_str(line).unwrap_or(Value::Null);
                let (outcome, _) = s.take(&event)?;
                let n = outcomes.get(outcome.as_str()).and_then(Value::as_i64).unwrap_or(0);
                outcomes.insert(outcome.as_str().into(), (n + 1).into());
            }
            if let Some(n) = outcomes.get("rejected") {
                return Err(invalid(&format!("{n} events in the export were refused; nothing restored")));
            }
            let total: i64 = outcomes.values().filter_map(Value::as_i64).sum();
            if Some(&json!(total)) != head.get("events") {
                let expected = head.get("events").map_or("None".into(), Value::to_string);
                return Err(invalid(&format!("the export is cut short: {total} of {expected} events")));
            }
            Ok(outcomes)
        })?;
        self.compact()?;
        let mut out = Map::new();
        out.insert("store_id".into(), self.store_id().into());
        out.insert("events".into(), outcomes.into());
        Ok(out)
    }

    // -- paired devices: local to this store, never in the logbook ---------------------

    /// Pair a device, or pair it again with a new token (which also lifts an earlier unpair).
    pub fn pair(&mut self, device_id: &str, name: &str, token_sha256: &str) -> Result<Option<Value>> {
        let at = (self.wall)().stamp();
        self.transaction(|s| {
            s.conn.execute(
                "INSERT INTO devices (id, name, token_sha256, paired_at, last_seen_at) VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT (id) DO UPDATE SET name = excluded.name, token_sha256 = excluded.token_sha256, \
                 paired_at = excluded.paired_at, last_seen_at = excluded.last_seen_at, revoked_at = NULL",
                [device_id, name, token_sha256, &at, &at],
            )?;
            Ok(())
        })?;
        self.peer(device_id)
    }

    pub fn peer(&self, device_id: &str) -> Result<Option<Value>> {
        let sql = format!("SELECT {PEER_COLUMNS} FROM devices WHERE id = ? AND token_sha256 IS NOT NULL");
        Ok(self.conn.query_row(&sql, [device_id], peer).optional()?)
    }

    /// The paired device a token belongs to, if it is still paired, marked as seen. Every live hash is compared in
    /// constant time, so the check doesn't stop at the first byte that differs or the first peer that fits.
    pub fn peer_for_token(&mut self, token_sha256: &str) -> Result<Option<Value>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, token_sha256 FROM devices WHERE token_sha256 IS NOT NULL AND revoked_at IS NULL")?;
        let live: Vec<(String, String)> =
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        let mut found = None;
        for (device_id, stored) in live {
            if same_secret(stored.as_bytes(), token_sha256.as_bytes()) {
                found = Some(device_id);
            }
        }
        let Some(found) = found else { return Ok(None) };
        let at = (self.wall)().stamp();
        let seen = self.no_wait(|s| {
            s.transaction(|s| Ok(s.conn.execute("UPDATE devices SET last_seen_at = ? WHERE id = ?", [&at, &found])?))
        });
        match seen {
            Ok(_) | Err(Error::Sqlite(rusqlite::Error::SqliteFailure(_, _))) => {} // last seen can wait for the next request
            Err(e) => return Err(e),
        }
        self.peer(&found)
    }

    pub fn peers(&self) -> Result<Vec<Value>> {
        let sql = format!("SELECT {PEER_COLUMNS} FROM devices WHERE token_sha256 IS NOT NULL ORDER BY paired_at DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], peer)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// The clock reading of the latest event this store holds from a device.
    pub fn received(&self, device_id: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT max(hlc) FROM events WHERE device_id = ?", [device_id], |r| r.get(0))?)
    }

    /// Keep what a device sent and was refused ((event id, reason), reason None once accepted), so a device that
    /// can't hear a push's answer still learns of it.
    pub fn note_rejections(&mut self, device_id: &str, results: &[(String, Option<String>)]) -> Result<()> {
        let at = (self.wall)().stamp();
        self.transaction(|s| {
            for (event_id, reason) in results {
                match reason {
                    None => s.conn.execute(
                        "DELETE FROM rejections WHERE device_id = ? AND event_id = ?",
                        [device_id, event_id],
                    )?,
                    Some(reason) => s.conn.execute(
                        "INSERT INTO rejections VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET \
                         reason = excluded.reason, at = excluded.at",
                        [device_id, event_id, reason, &at],
                    )?,
                };
            }
            s.conn.execute(
                "DELETE FROM rejections WHERE device_id = ? AND event_id NOT IN (SELECT event_id FROM rejections \
                 WHERE device_id = ? ORDER BY at DESC, event_id LIMIT ?)",
                params![device_id, device_id, MAX_REJECTIONS],
            )?;
            Ok(())
        })
    }

    /// A device's refused events, newest first: (event id, reason).
    pub fn rejections(&self, device_id: &str, limit: i64) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT event_id, reason FROM rejections WHERE device_id = ? ORDER BY at DESC, event_id LIMIT ?",
        )?;
        let rows = stmt
            .query_map(params![device_id, limit], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn unpair(&mut self, device_id: &str) -> Result<Option<Value>> {
        if self.peer(device_id)?.is_none() {
            return Err(Error::NotFound(format!("no paired device {device_id}")));
        }
        let at = (self.wall)().stamp();
        self.transaction(|s| {
            s.conn.execute("UPDATE devices SET revoked_at = coalesce(revoked_at, ?) WHERE id = ?", [&at, device_id])?;
            s.conn.execute("DELETE FROM rejections WHERE device_id = ?", [device_id])?;
            Ok(())
        })?;
        self.peer(device_id)
    }

    // -- writing ---------------------------------------------------------------------

    /// Author events, all or none, as `actor` ({kind, id, model?}).
    pub fn write(&mut self, actor: &Value, changes: &[Change]) -> Result<Vec<Value>> {
        let batch = (changes.len() > 1).then(|| (self.new_id)());
        let written = self.transaction(|s| {
            let mut written = vec![];
            for change in changes {
                let event = s.event_for(actor, change, batch.as_deref())?;
                let (outcome, reason) = s.take(&event)?;
                if outcome == Outcome::Duplicate && change.kind == "source_record" && change.event_id.is_some() {
                    continue; // another import wrote the same revision first
                }
                if outcome != Outcome::Accepted {
                    let why = if reason.is_empty() { outcome.as_str().to_string() } else { reason };
                    return Err(Error::Invalid(format!("{} {}: {why}", change.kind, change.id)));
                }
                written.push(event);
            }
            Ok(written)
        })?;
        self.compact()?;
        Ok(written)
    }

    fn event_for(&mut self, actor: &Value, change: &Change, batch: Option<&str>) -> Result<Value> {
        let Change { kind, id: rid, op, .. } = change;
        let found = self.record(kind, rid)?;
        if let Some(f) = found.as_ref().filter(|f| change.create && (f.live || f.erased)) {
            let why = if f.erased { "was erased" } else { "already exists" };
            return Err(Error::Conflict(format!("{kind} {rid} {why}")));
        }
        if found
            .as_ref()
            .is_some_and(|f| kind != "source_record" && op != "erase" && !f.tips.iter().all(|t| f.heads.contains(t)))
        {
            return Err(Error::Conflict(format!(
                "{kind} {rid} holds a version written by a newer byobot; upgrade to change it"
            )));
        }
        // a write names the version it was made from, so a concurrent one stays a conflict
        let prev = change.prev.clone().unwrap_or_else(|| found.and_then(|f| f.current).into_iter().collect());
        if prev.len() > MAX_PREV {
            return Err(Error::Conflict(format!(
                "{kind} {rid} has more than {MAX_PREV} current versions; resolve some first"
            )));
        }
        let wall = (self.wall)();
        let reading = self.clock().tick(u64::try_from(wall.millis()).unwrap_or(0));
        let hlc = reading.format().map_err(|e| Error::Invalid(e.to_string()))?;
        let actor: Map<String, Value> = actor
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| ["kind", "id", "model"].contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let payload = if op == "erase" { json!({}) } else { change.payload.clone().unwrap_or_else(|| json!({})) };
        let id = change.event_id.clone().unwrap_or_else(|| (self.new_id)());
        let mut event = json!({"id": id, "schema_version": 1, "record": {"kind": kind, "id": rid}, "op": op,
            "hlc": hlc, "ts": wall.stamp(), "device_id": self.device_id(), "actor": actor, "prev": prev,
            "payload": payload});
        if op == "put" {
            let shipped = self.contract.version(kind).and_then(|v| v.to_value().as_i64());
            event["kind_version"] = change.kind_version.or(shipped).unwrap_or(1).into();
        }
        if let Some(reverts) = change.reverts.as_ref().filter(|r| truthy(r)) {
            event["reverts"] = reverts.clone();
        }
        if let Some(batch) = batch {
            event["batch"] = batch.into();
        }
        Ok(event)
    }

    /// The wall clock's reading, for a time a command fills in.
    pub fn now(&mut self) -> Moment {
        (self.wall)()
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn new_record_id(&mut self, kind: &str) -> Result<String> {
        if SLUG_KINDS.contains(&kind) {
            return Err(Error::Invalid(format!("a {kind} needs an id")));
        }
        Ok((self.new_id)())
    }
}

/// An event without what erase blanks.
/// Everything derived tables are computed from besides the logbook: their DDL and rules, the contract and the
/// library, plus the store's own DDL so a new table is made. Any change rebuilds them.
fn shape(contract: &Contract, library: &Library) -> String {
    let parts = json!([DDL, reducers::shape(), contract.fingerprint(), library.fingerprint()]);
    sha256_hex(&jcs(&parts).expect("text is finite"))
}

fn header(event: &Value) -> String {
    let mut out = event.as_object().cloned().unwrap_or_default();
    out.shift_remove("payload");
    out.shift_remove("redacted_by");
    jcs(&Value::Object(out)).unwrap_or_default()
}

/// What makes two deliveries of a source event the same; `blank` leaves out what erase blanks.
fn content(event: &Value, blank: bool) -> Option<String> {
    let at = |k: &str| event.get(k).cloned().unwrap_or(Value::Null);
    let payload = if blank { json!({}) } else { at("payload") };
    jcs(&json!([at("record"), at("op"), at("kind_version"), at("prev"), payload])).ok()
}

fn envelope(row: &Row) -> rusqlite::Result<Value> {
    let parse = |i: usize| -> rusqlite::Result<Value> {
        let text: String = row.get(i)?;
        serde_json::from_str(&text)
            .map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into()))
    };
    let mut event = parse(0)?;
    event["payload"] = parse(1)?;
    if let Some(by) = row.get::<_, Option<String>>(2)? {
        event["redacted_by"] = by.into();
    }
    Ok(event)
}

fn record(row: &Row) -> rusqlite::Result<Record> {
    record_at(row, 0)
}

/// A record's index row from the eight columns starting at `at`.
fn record_at(row: &Row, at: usize) -> rusqlite::Result<Record> {
    let ids = |i: usize| -> rusqlite::Result<Vec<String>> {
        Ok(serde_json::from_str(&row.get::<_, String>(at + i)?).unwrap_or_default())
    };
    Ok(Record {
        kind: row.get(at)?,
        id: row.get(at + 1)?,
        current: row.get(at + 2)?,
        live: row.get(at + 3)?,
        conflict: row.get(at + 4)?,
        erased: row.get(at + 5)?,
        heads: ids(6)?,
        tips: ids(7)?,
    })
}

fn peer(row: &Row) -> rusqlite::Result<Value> {
    let text =
        |i: usize| -> rusqlite::Result<Value> { Ok(row.get::<_, Option<String>>(i)?.map_or(Value::Null, Value::from)) };
    Ok(json!({"device_id": text(0)?, "name": text(1)?, "paired_at": text(2)?, "last_seen_at": text(3)?,
        "revoked_at": text(4)?}))
}

fn same_secret(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// Health data: the folder and the files are the owner's alone. SQLite gives its -wal and -shm files the
/// database file's mode.
fn private(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path)?;
        for f in
            [path.to_path_buf(), format!("{}-wal", path.display()).into(), format!("{}-shm", path.display()).into()]
        {
            match std::fs::metadata(&f) {
                Ok(m) if m.permissions().mode() & 0o077 != 0 => {
                    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600))?
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has randomness");
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).filter_map(|i| u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(path: &Path) -> Store {
        let mut at = Moment { micros: 1_772_463_600_000_000, offset_minutes: -300 };
        let wall = Box::new(move || {
            at.micros += 1_000_000;
            at
        });
        Store::open(
            path,
            Arc::new(Contract::new(Contract::shipped().registry().clone()).unwrap()),
            Library::shipped(),
            Some("example-laptop"),
            true,
            wall,
            None,
        )
        .unwrap()
    }

    #[test]
    fn a_write_is_kept_and_taken_once() {
        let path = std::env::temp_dir().join(uuid7()).join("byobot.db");
        let mut store = open(&path);
        let change = Change {
            kind: "setting".into(),
            id: "home_zone".into(),
            op: "put".into(),
            payload: Some(json!({"value": "Europe/Paris"})),
            ..Change::default()
        };
        let written = store.write(&json!({"kind": "human", "id": "me"}), &[change]).unwrap();
        assert_eq!(store.accept(&written[0]).unwrap().0, Outcome::Duplicate);
        let (store_id, current) = (store.store_id(), store.record("setting", "home_zone").unwrap().unwrap().current);
        drop(store);
        let store = open(&path);
        assert_eq!(store.store_id(), store_id);
        assert_eq!(current.as_deref(), written[0]["id"].as_str());
        assert_eq!(store.events(0).unwrap(), written);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
