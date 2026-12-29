//! The byobot logbook in SQLite: an append-only log of events, a record index over it, and the tables derived
//! from it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::trace::{TraceEvent, TraceEventCodes};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::canonical::jcs;
use crate::contract::{Contract, SCHEMA_VERSION, SLUG_KINDS, later, moment, truthy};
use crate::error::{Error, Result, invalid};
use crate::hlc::Reading;
use crate::ids::{hex, mac, sha256_hex, uuid7};
use crate::index::Index;
use crate::key::Place;
use crate::library::Library;
use crate::mappers::RevisionOrder;
use crate::older::as_now;
use crate::reducers::{self, Fault};
use crate::time::Moment;
use crate::workouts::{self, Key};

pub const EXPORT_VERSION: i64 = 1;
pub const STORE_VERSION: i64 = 1;
pub const MAX_PREV: usize = 64;
pub(crate) const BUSY: Duration = Duration::from_secs(5);
const SELECT_EVENTS: &str = "SELECT header, payload, erased_by FROM events";
/// Blank events whose record holds no erase.
const ORPHANS: &str = "SELECT 1 FROM events e WHERE erased_by IS NOT NULL AND NOT EXISTS \
    (SELECT 1 FROM events x WHERE x.kind = e.kind AND x.record_id = e.record_id AND x.op = 'erase')";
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
    "workouts",
];

/// Derived from the logbook like the reducers' tables, so made again with them when the shape changes; the other
/// tables are kept.
const INDEX: [&str; 2] = ["records", "unprojected"];

/// Each event is kept once: `header` is the event as received less its payload; the other columns are read from it.
/// `chain` hashes the ids in arrival order up to the event's, so a replica can tell whether another's log still
/// starts as it did.
pub(crate) const DDL: &str = "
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
  reason TEXT AS (json_extract(header, '$.reason')), erased_by TEXT, payload TEXT NOT NULL, header TEXT NOT NULL, chain TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS events_record ON events (kind, record_id);
CREATE INDEX IF NOT EXISTS events_batch ON events (batch) WHERE batch IS NOT NULL;
CREATE INDEX IF NOT EXISTS events_device ON events (device_id, hlc);
CREATE INDEX IF NOT EXISTS events_erase ON events (kind, record_id) WHERE op = 'erase';
CREATE TRIGGER IF NOT EXISTS events_erase_only BEFORE UPDATE ON events
  WHEN OLD.op = 'erase' OR NEW.payload != '{}' OR NEW.erased_by IS NULL OR NEW.seq IS NOT OLD.seq
    OR NEW.id IS NOT OLD.id OR NEW.header IS NOT json_remove(OLD.header, '$.reason') OR NEW.chain IS NOT OLD.chain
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
CREATE TABLE IF NOT EXISTS refused (event_id TEXT PRIMARY KEY, reason TEXT NOT NULL);
";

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

/// An event to write: {kind, id, op, payload?, reverts?, reason?, prev?, create?}.
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub kind: String,
    pub id: String,
    pub op: String,
    pub payload: Option<Value>,
    pub reverts: Option<Value>,
    pub reason: Option<String>,
    pub prev: Option<Vec<String>>,
    /// Refused if the record is live or erased by the time it is written.
    pub create: bool,
    pub event_id: Option<String>,
    pub kind_version: Option<u64>,
}

/// What sees each statement's SQL as it starts.
pub type Trace = Box<dyn FnMut(&str) + Send>;

/// How a store is opened. The default is what byobot ships: its contract and library, this machine's clock and
/// UUIDv7 ids; tests change the rest.
pub struct Options {
    pub contract: Arc<Contract>,
    pub library: Arc<Library>,
    /// This install's id, set on open; a new store makes one up if None.
    pub device_id: Option<String>,
    pub wall: Box<dyn FnMut() -> Moment + Send>,
    pub new_id: Box<dyn FnMut() -> String + Send>,
    /// Gets each statement's SQL as it starts, as the tests that stop byobot mid-write need.
    pub trace: Option<Trace>,
}

impl Options {
    /// The contract and library that ship with byobot, this machine's clock and UUIDv7 ids.
    pub fn new() -> Result<Options> {
        Ok(Options {
            contract: Contract::shipped().map_err(Error::Store)?,
            library: Library::shipped().map_err(Error::Store)?,
            device_id: None,
            wall: Box::new(Moment::now),
            new_id: Box::new(uuid7),
            trace: None,
        })
    }
}

pub struct Store {
    conn: Connection,
    place: Place,
    pub contract: Arc<Contract>,
    pub library: Arc<Library>,
    wall: RefCell<Box<dyn FnMut() -> Moment + Send>>,
    new_id: Box<dyn FnMut() -> String + Send>,
    most_bytes: Option<i64>,
    /// How much of the logbook may be in memory at once, and how much of that is left, if it's limited.
    most_read: Option<usize>,
    readable: Cell<Option<usize>>,
}

impl Store {
    /// Open the store `at` a place, making it if there is none, and rebuild its derived tables if their shape changed.
    pub fn open(at: impl Into<Place>, options: Options) -> Result<Store> {
        let at = at.into();
        let path = at.path.as_path();
        let Options { contract, library, device_id, wall, new_id, trace } = options;
        let unusable = |e: std::io::Error| Error::Store(format!("{}: {e}", path.display()));
        create(path).map_err(unusable)?;
        let mut conn = at.connect(OpenFlags::default(), BUSY)?;
        if let Some(mut f) = trace {
            let each = move |event: TraceEvent<'_>| {
                if let TraceEvent::Stmt(_, sql) = event {
                    f(sql)
                }
            };
            conn.trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(each))?;
        }
        let version = user_version(&conn)?;
        let tables: i64 = conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
        if version == 0 && tables > 0 {
            return Err(Error::Store(format!("{} is not a byobot store", path.display())));
        }
        if version > STORE_VERSION {
            return Err(Error::Store(format!(
                "{} was written by a newer byobot (store version {version}); upgrade byobot",
                path.display()
            )));
        }
        private(path).map_err(unusable)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // A write acknowledged to a phone must survive power loss, so every commit is flushed; on Apple systems
        // only fullfsync reaches the disk itself.
        conn.pragma_update(None, "synchronous", "FULL")?;
        if cfg!(target_vendor = "apple") {
            conn.pragma_update(None, "fullfsync", "ON")?;
        }
        // Erase must leave nothing behind, so deleted and overwritten content is zeroed, not just unlinked.
        conn.pragma_update(None, "secure_delete", "ON")?;
        let mut store = Store {
            conn,
            place: at,
            contract,
            library,
            wall: RefCell::new(wall),
            new_id,
            most_bytes: None,
            most_read: None,
            readable: Cell::new(None),
        };
        store.prepare(device_id.as_deref())?;
        store.compact()?;
        Ok(store)
    }

    /// From `bytes` on, take only erases of records held, until this store is closed.
    pub fn limit(&mut self, bytes: i64) {
        self.most_bytes = Some(bytes);
    }

    /// Read about `bytes` of memory's worth before each `read_afresh`, then refuse.
    pub fn limit_reads(&mut self, bytes: usize) {
        self.most_read = Some(bytes);
        self.read_afresh();
    }

    pub fn read_afresh(&self) {
        self.readable.set(self.most_read);
    }

    /// Count `text` against what may still be read. Parsed, each value in it takes some 64 bytes.
    fn reading(&self, text: &str) -> Result<()> {
        let Some(left) = self.readable.get() else { return Ok(()) };
        let size = text.len() + 64 * (1 + text.bytes().filter(|b| *b == b',').count());
        let left = left.checked_sub(size).ok_or_else(|| {
            invalid("this reads too much of the logbook at once; ask for fewer records or a shorter time")
        })?;
        self.readable.set(Some(left));
        Ok(())
    }

    fn json(&self, row: &Row, column: usize) -> Result<Value> {
        let text = row.get_ref(column)?.as_str().map_err(rusqlite::Error::from)?;
        self.reading(text)?;
        serde_json::from_str(text).map_err(|e| Error::Store(format!("an event isn't JSON: {e}")))
    }

    fn envelope(&self, row: &Row) -> Result<Value> {
        let mut event = self.outline(row)?;
        event["payload"] = self.json(row, 1)?;
        Ok(event)
    }

    /// An event without its payload.
    fn outline(&self, row: &Row) -> Result<Value> {
        let mut event = self.json(row, 0)?;
        if let Some(by) = row.get::<_, Option<String>>(2)? {
            event["erased_by"] = by.into();
        }
        Ok(event)
    }

    fn check_room(&self, event: &Value, kind: &str, rid: &str) -> Result<()> {
        let Some(most) = self.most_bytes else { return Ok(()) };
        let sql = "SELECT (page_count - freelist_count) * page_size \
                   FROM pragma_page_count, pragma_freelist_count, pragma_page_size";
        let used: i64 = self.conn.query_row(sql, [], |r| r.get(0))?;
        if used < most || event["op"] == "erase" && self.record(kind, rid)?.is_some_and(|r| !r.erased) {
            return Ok(());
        }
        Err(Error::Conflict(format!(
            "this logbook is full: it holds {} MiB, the most this server keeps for an account. Nothing in it is lost, \
             but it takes no new entries",
            most >> 20
        )))
    }

    fn prepare(&mut self, device_id: Option<&str>) -> Result<()> {
        let version = user_version(&self.conn)?;
        // A store already in shape opens without the write lock, so a read never waits on a writer.
        if version != 0
            && !self.reshaped()?
            && device_id.is_none_or(|d| Some(d.to_string()) == self.get("device_id").ok().flatten())
        {
            return Ok(());
        }
        self.transaction(|s| {
            // Another process may have created the store while this one waited for the write lock.
            let version = user_version(&s.conn)?;
            let reshaped = version != 0 && s.reshaped()?;
            if reshaped {
                reducers::drop(&s.conn)?;
                for table in INDEX {
                    s.conn.execute(&format!("DROP TABLE {table}"), [])?;
                }
            }
            s.conn.execute_batch(DDL)?;
            s.conn.execute_batch(reducers::ddl())?;
            if reshaped {
                // In the same transaction, so no reader sees the tables empty.
                s.rederive()?;
            }
            if version == 0 {
                s.set("store_id", &uuid7())?;
                s.set("store_key", &hex(&random::<32>()?))?;
                let device = device_id.map_or_else(uuid7, String::from);
                s.set("device_id", &device)?;
                s.set("hlc", &Reading::new(0, 0).format()?)?;
                reducers::seed_library(&s.conn, &s.library)?;
                s.conn.pragma_update(None, "user_version", STORE_VERSION)?;
            } else if let Some(device) = device_id {
                s.set("device_id", device)?;
            }
            // recorded with the rebuild, so one cut short runs again on the next open
            s.set("shape", &shape(&s.contract, &s.library)?)
        })
    }

    fn reshaped(&self) -> Result<bool> {
        Ok(self.get("shape")? != Some(shape(&self.contract, &self.library)?))
    }

    /// Writes inside commit together; nested, they roll back on their own.
    pub(crate) fn transaction<T>(&mut self, f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        let owner = self.conn.is_autocommit();
        self.conn.execute_batch(if owner { "BEGIN IMMEDIATE" } else { "SAVEPOINT tx" })?;
        let rollback = if owner { "ROLLBACK" } else { "ROLLBACK TO tx; RELEASE tx" };
        // a panic rolls back too, so a caller that catches it finds the store as it was
        let out = panic::catch_unwind(AssertUnwindSafe(|| f(self))).unwrap_or_else(|p| {
            let _ = self.conn.execute_batch(rollback);
            panic::resume_unwind(p)
        });
        let out = out.and_then(|out| {
            self.conn.execute_batch(if owner { "COMMIT" } else { "RELEASE tx" })?;
            Ok(out)
        });
        // SQLite may have rolled back already (a full disk); the first error is the one to report
        if out.is_err() {
            let _ = self.conn.execute_batch(rollback);
        }
        out
    }

    /// Reads inside see one version of the store, whatever commits meanwhile.
    pub fn snapshot<T>(&self, f: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        let own = self.conn.is_autocommit();
        if own {
            self.conn.execute_batch("BEGIN")?;
        }
        let out = panic::catch_unwind(AssertUnwindSafe(|| f(self))).unwrap_or_else(|p| {
            if own {
                let _ = self.conn.execute_batch("ROLLBACK");
            }
            panic::resume_unwind(p)
        });
        let done = if own { self.conn.execute_batch("COMMIT") } else { Ok(()) };
        let out = out?;
        done?;
        Ok(out)
    }

    /// Statements inside fail at once, rather than wait, while another connection holds the lock.
    fn no_wait<T>(&mut self, f: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        self.conn.busy_timeout(Duration::ZERO)?;
        let out = f(self);
        self.conn.busy_timeout(BUSY)?;
        out
    }

    // -- meta -------------------------------------------------------------------

    pub(crate) fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?", [key], |r| r.get(0)).optional()?)
    }

    pub(crate) fn set(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    fn meta(&self, key: &str) -> String {
        self.get(key).ok().flatten().unwrap_or_default()
    }

    /// The file the store is kept in.
    pub fn path(&self) -> &Path {
        &self.place.path
    }

    pub fn place(&self) -> &Place {
        &self.place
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
    pub(crate) fn hlc(&self) -> String {
        self.meta("hlc")
    }

    /// This store's clock at `wall`: that highest reading, followed at most a week ahead so none can use the clock up.
    /// Held back to a week ahead, it still moves past this device's own last write.
    fn clock(&self, wall: Moment) -> Result<Reading> {
        let limit = u64::try_from(wall.millis() + FOLLOWED_MS).unwrap_or(0);
        let highest = reading(&self.hlc());
        if highest.ms <= limit {
            return Ok(highest);
        }
        let sql = "SELECT coalesce(max(hlc), '') FROM events WHERE device_id = ?";
        let own = reading(&self.conn.query_row(sql, [self.device_id()], |r| r.get::<_, String>(0))?);
        Ok(if own.ms == limit { own } else { Reading::new(limit, 0) })
    }

    // -- the logbook ----------------------------------------------------------------

    pub fn event(&self, event_id: &str) -> Result<Option<Value>> {
        Ok(self.select(&format!("{SELECT_EVENTS} WHERE id = ?"), [event_id])?.pop())
    }

    fn select(&self, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Value>> {
        let mut stmt = self.conn.prepare(sql)?;
        stmt.query_and_then(args, |r| self.envelope(r))?.collect()
    }

    /// Every event after arrival position `since`, in arrival order.
    pub fn events(&self, since: i64) -> Result<Vec<Value>> {
        self.select(&format!("{SELECT_EVENTS} WHERE seq > ? ORDER BY seq"), [since])
    }

    /// One record's events, in arrival order.
    pub fn history(&self, kind: &str, rid: &str) -> Result<Vec<Value>> {
        self.select(&format!("{SELECT_EVENTS} WHERE kind = ? AND record_id = ? ORDER BY seq"), [kind, rid])
    }

    pub(crate) fn batch(&self, batch_id: &str) -> Result<Vec<Value>> {
        self.select(&format!("{SELECT_EVENTS} WHERE batch = ? ORDER BY seq"), [batch_id])
    }

    /// The last event's arrival position and chain.
    pub fn head(&self) -> Result<Option<(i64, String)>> {
        let sql = "SELECT seq, chain FROM events ORDER BY seq DESC LIMIT 1";
        Ok(self.conn.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    pub(crate) fn chain_at(&self, seq: i64) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT chain FROM events WHERE seq = ?", [seq], |r| r.get(0)).optional()?)
    }

    /// Give `f` up to `limit` events after arrival position `since`, each with its position, until it says to stop.
    pub(crate) fn after(
        &self,
        since: i64,
        limit: usize,
        mut f: impl FnMut(i64, Value) -> Result<ControlFlow<()>>,
    ) -> Result<()> {
        let sql = "SELECT header, payload, erased_by, seq FROM events WHERE seq > ? ORDER BY seq LIMIT ?";
        let mut stmt = self.conn.prepare(sql)?;
        let mut rows = stmt.query(params![since, limit as i64])?;
        while let Some(row) = rows.next()? {
            if f(row.get(3)?, self.envelope(row)?)?.is_break() {
                break;
            }
        }
        Ok(())
    }

    pub fn is_empty(&self) -> Result<bool> {
        Ok(!self.conn.prepare("SELECT 1 FROM events LIMIT 1")?.exists([])?)
    }

    /// Take in one event from anywhere. Never fails for bad input.
    pub fn accept(&mut self, event: &Value) -> Result<(Outcome, String)> {
        Ok(self.accept_many(std::slice::from_ref(event))?.remove(0))
    }

    pub fn accept_many<'a>(&mut self, events: impl IntoIterator<Item = &'a Value>) -> Result<Vec<(Outcome, String)>> {
        let out = self.transaction(|s| events.into_iter().map(|e| s.transaction(|s| s.take(e))).collect())?;
        self.compact()?;
        Ok(out)
    }

    /// After an erase: move the WAL into the file, where secure_delete zeroed what was erased, and empty it. While
    /// another connection reads that can't finish, so it's tried again after each later write and on open.
    pub(crate) fn compact(&mut self) -> Result<()> {
        if !self.conn.is_autocommit() || !self.compact_pending()? {
            return Ok(());
        }
        // a reader holding an older snapshot leaves frames behind; SQLite reports that as busy, not as an error
        let busy: i64 =
            self.no_wait(|s| Ok(s.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?))?;
        if busy == 0 {
            self.conn.execute("DELETE FROM meta WHERE key = 'compact_pending'", [])?;
        }
        Ok(())
    }

    /// An erase whose content may still be on disk.
    pub fn compact_pending(&self) -> Result<bool> {
        Ok(self.get("compact_pending")?.is_some())
    }

    /// A blank copy of an event not held is taken only with its record's erase, so nothing is blanked without one.
    /// Reads aren't counted here: taking an event in reads back one payload at a time.
    fn take(&mut self, event: &Value) -> Result<(Outcome, String)> {
        if event.get("erased_by").is_some() {
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            let (kind, rid) = (text(&event["record"]["kind"]), text(&event["record"]["id"]));
            if self.event(&text(&event["id"]))?.is_none() && self.erase_of(&kind, &rid)?.is_none() {
                return Ok((Outcome::Rejected, "a blank copy without its erase".into()));
            }
        }
        let left = self.readable.take();
        let taken = self.admit(event);
        self.readable.set(left);
        taken
    }

    fn admit(&mut self, event: &Value) -> Result<(Outcome, String)> {
        let rejected = |reason: &str| Ok((Outcome::Rejected, reason.to_string()));
        let Some(id) = event.as_object().and(event["id"].as_str()) else { return rejected("not an event") };
        let canonical = match jcs(event) {
            Ok(canonical) => canonical,
            Err(e) => return rejected(&e.to_string()),
        };
        if let Some(held) = self.event(id)? {
            let blank = held.get("erased_by").is_some() || event.get("erased_by").is_some();
            let same = if held["record"]["kind"] == "source_record" {
                content(&held, blank) == content(event, blank)
            } else if blank {
                unblanked(&held) == unblanked(event)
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
            && event.get("erased_by").is_none()
            && !later(event)
            && self.source_event_id(event).as_deref() != Some(id)
        {
            return rejected("broken rule: derived_id");
        }
        self.check_room(event, kind, rid)?;
        self.insert(event)?;
        if let Some(erase) = self.erase_of(kind, rid)? {
            self.blank(kind, rid, &erase)?;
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

    /// Blank every other event of an erased record, with its reason, keeping ids and order so the logbook still
    /// replays.
    fn blank(&self, kind: &str, rid: &str, erase: &str) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE events SET payload = '{}', erased_by = ?, header = json_remove(header, '$.reason') WHERE kind = ? \
             AND record_id = ? AND op != 'erase' AND (erased_by IS NULL OR erased_by != ?)",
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
            "put" => {
                let mac = mac(&self.store_key(), &event["payload"]).ok()?;
                self.contract.derived("source_revision", &json!([rid, mac])).ok()
            }
            "retract" => {
                let by = prev.first().unwrap_or(&event["device_id"]);
                self.contract.derived("source_deletion", &json!([rid, by])).ok()
            }
            _ => None,
        }
    }

    fn insert(&mut self, e: &Value) -> Result<()> {
        let erased_by = e["erased_by"].as_str();
        let payload = jcs(&e["payload"]).map_err(|_| invalid("not JSON"))?;
        let id = e["id"].as_str().unwrap_or_default();
        let last = self.head()?.map(|(_, chain)| chain).unwrap_or_default();
        self.conn.execute(
            "INSERT INTO events (id, erased_by, payload, header, chain) VALUES (?, ?, ?, ?, ?)",
            params![id, erased_by, payload, header(e), sha256_hex(&(last + id))],
        )?;
        let hlc = e["hlc"].as_str().unwrap_or_default();
        let seen = reading(hlc);
        let wall = self.now();
        if seen > reading(&self.hlc()) {
            self.set("hlc", hlc)?;
        }
        if runaway(&e["ts"], seen, wall) {
            self.conn.execute(
                "INSERT INTO clocks VALUES (?, ?, ?) ON CONFLICT (device_id) DO UPDATE SET \
                 hlc = max(hlc, excluded.hlc), seen_at = excluded.seen_at",
                params![
                    e["device_id"].as_str().unwrap_or_default(),
                    hlc,
                    wall.stamp().map_err(|_| invalid("the clock is out of range"))?
                ],
            )?;
        }
        Ok(())
    }

    // -- the record index -----------------------------------------------------------

    /// A record's events with what its index needs of them: the latest revision of a source record, which is all that
    /// counts of those, and any other payload's hash.
    fn versions(&self, kind: &str, rid: &str) -> Result<Vec<Value>> {
        let source = kind == "source_record";
        let mut stmt = self.conn.prepare(&format!("{SELECT_EVENTS} WHERE kind = ? AND record_id = ?"))?;
        let mut rows = stmt.query([kind, rid])?;
        let (mut events, mut latest) = (vec![], None::<(RevisionOrder, Value)>);
        while let Some(row) = rows.next()? {
            let mut event = if source { self.envelope(row)? } else { self.outline(row)? };
            if source && event["op"] == "put" {
                let counts = event.get("erased_by").is_none() && self.contract.understands(&event);
                let order = RevisionOrder::of(&event);
                if counts && latest.as_ref().is_none_or(|(o, _)| *o < order) {
                    latest = Some((order, event));
                }
                continue;
            }
            if !source {
                event["payload"] = sha256_hex(&row.get::<_, String>(1)?).into();
            }
            events.push(event);
        }
        events.extend(latest.map(|(_, event)| event));
        Ok(events)
    }

    fn reindex(&self, kind: &str, rid: &str) -> Result<()> {
        let events = self.versions(kind, rid)?;
        let index = Index::of(kind, &events, |e| self.contract.understands(e)).map_err(|_| invalid("not JSON"))?;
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
            let shown = current.map(|id| self.event(&id)).transpose()?.flatten();
            self.project(kind, rid, shown.as_ref().map(|e| &e["payload"]))?;
        }
        Ok(())
    }

    /// Rewrite one record's rows, then what reads it: the source records it feeds and the merged workouts
    /// around it.
    fn project(&self, kind: &str, rid: &str, payload: Option<&Value>) -> Result<()> {
        let conn = &self.conn;
        let mut touched = workouts::links(conn, kind, rid)?;
        touched.insert((kind.into(), rid.into()));
        let before = self.overlay_target(kind, rid)?;
        let mut spans = self.spans(touched.union(&before))?;
        conn.execute_batch("SAVEPOINT project")?;
        let projected = reducers::project(conn, &self.contract, &self.library, kind, rid, payload);
        if projected.is_ok() {
            conn.execute_batch("RELEASE project")?;
        } else {
            let undone = conn.execute_batch("ROLLBACK TO project; RELEASE project");
            if matches!(projected, Err(Fault::Unreadable)) {
                undone?;
            }
        }
        match projected {
            // a version its reducer can't read
            Err(Fault::Unreadable) => reducers::project(conn, &self.contract, &self.library, kind, rid, None)?,
            other => other?,
        }
        let after = self.overlay_target(kind, rid)?;
        for (k, i) in before.union(&after) {
            if k == "source_record" {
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
        touched.extend(before.into_iter().chain(after).chain(workouts::links(conn, kind, rid)?));
        spans.extend(self.spans(touched.iter())?);
        if ["session", "source_record", "overlay"].contains(&kind) {
            workouts::resolve(conn, touched, spans)?;
        } else if kind == "setting" && rid == "source_priority" {
            workouts::rebuild(conn)?;
        }
        Ok(())
    }

    fn spans<'a>(&self, keys: impl Iterator<Item = &'a Key>) -> Result<Vec<(i64, i64)>> {
        let spans = keys.map(|(k, i)| workouts::span(&self.conn, k, i));
        Ok(spans.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().flatten().collect())
    }

    /// The record an overlay is about.
    fn overlay_target(&self, kind: &str, rid: &str) -> Result<BTreeSet<Key>> {
        if kind != "overlay" {
            return Ok(BTreeSet::new());
        }
        let sql = "SELECT target_kind, target_id FROM overlays WHERE id = ?";
        Ok(self.conn.query_row(sql, [rid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.into_iter().collect())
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

    /// After the contract changed (an upgrade or a downgrade): note again which events it can't read, and
    /// re-derive every record.
    fn rederive(&mut self) -> Result<()> {
        let mut stmt = self.conn.prepare("SELECT header FROM events")?;
        let headers: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        for header in headers {
            let event: Value = serde_json::from_str(&header).map_err(|_| invalid("not JSON"))?;
            if !self.contract.understands(&event) {
                let row = [&event["id"], &event["record"]["kind"], &event["record"]["id"]].map(|v| v.as_str());
                self.conn.execute("INSERT INTO unprojected VALUES (?, ?, ?)", row)?;
            }
        }
        self.rebuild()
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
            Ok(workouts::rebuild(&s.conn)?)
        })
    }

    /// Become a replica of another store: take its id and key. Only an empty store can, since events made with
    /// the old key no longer verify.
    pub fn adopt(&mut self, store_id: &str, store_key: &str) -> Result<()> {
        identity(store_id, store_key)?;
        self.transaction(|s| {
            if !s.is_empty()? {
                return Err(Error::Conflict("only an empty store can take another's id and key".into()));
            }
            s.set("store_id", store_id)?;
            s.set("store_key", store_key)
        })
    }

    /// Copy the whole store `to` a place that mustn't exist yet, checked against this one before it counts.
    pub fn copy(&self, to: &Place) -> Result<()> {
        let failed = |why: &str| Error::Store(format!("{}: {why}", to.path.display()));
        create(&to.path).and_then(|()| private(&to.path)).map_err(|e| failed(&e.to_string()))?;
        to.fill(&self.conn)?;
        let copy = to.connect(OpenFlags::SQLITE_OPEN_READ_ONLY, BUSY)?;
        let whole: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if whole != "ok" || digest(&copy)? != digest(&self.conn)? {
            return Err(failed("the copy isn't whole"));
        }
        std::fs::File::open(&to.path).and_then(|f| f.sync_all()).map_err(|e| failed(&e.to_string()))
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
            Some(Record { live: true, current: Some(current), .. }) => Ok(self.event(&current)?.map(as_now)),
            _ => Ok(None),
        }
    }

    /// The ids of records of `kind` that also hold a version written by a newer byobot.
    pub(crate) fn newer(&self, kind: &str) -> Result<BTreeSet<String>> {
        let sql = "SELECT id FROM records WHERE tips != heads AND kind = ?";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([kind], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Every live record of `kind` (every kind when empty) with its current version, in kind then id order.
    pub fn records(&self, kind: &str) -> Result<Vec<(Record, Value)>> {
        let sql = "SELECT e.header, e.payload, e.erased_by, r.kind, r.id, r.current, r.live, r.conflict, r.erased, \
                   r.heads, r.tips FROM records r JOIN events e ON e.id = r.current \
                   WHERE r.live = 1 AND (?1 = '' OR r.kind = ?1) ORDER BY r.kind, r.id";
        let mut stmt = self.conn.prepare(sql)?;
        stmt.query_and_then([kind], |r| Ok((record_at(r, 3)?, as_now(self.envelope(r)?))))?.collect()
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
        let cell = |r: &Row, i: usize, name: &String| {
            self.reading(r.get_ref(i)?.as_str().unwrap_or_default())?;
            Ok((name.clone(), r.get(i)?))
        };
        stmt.query_and_then(rusqlite::params_from_iter(args), |r| {
            names.iter().enumerate().map(|(i, name)| cell(r, i, name)).collect()
        })?
        .collect()
    }

    // -- backup ------------------------------------------------------------------------

    /// The whole logbook as JSON lines: a header with the store's id and key, then every event in arrival order.
    pub fn export(&mut self) -> Result<Vec<String>> {
        // in one read transaction, so a write meanwhile can't make the count disagree
        let (events, key) = self.snapshot(|s| Ok((s.events(0)?, s.meta("store_key"))))?;
        let at = self.now().stamp().map_err(|_| invalid("the clock is out of range"))?;
        let head = json!({"byobot_export": EXPORT_VERSION, "schema_version": SCHEMA_VERSION,
            "store_id": self.store_id(), "store_key": key, "exported_at": at, "events": events.len()});
        let lines = std::iter::once(head).chain(events).map(|v| jcs(&v).map(|t| t + "\n"));
        lines.collect::<std::result::Result<_, _>>().map_err(|_| invalid("not JSON"))
    }

    /// Become the store an export came from: its id, its key and every event, in the order they arrived, so
    /// replicas that synced with it before still know its log. Only an empty store can.
    pub fn restore<'a>(&mut self, lines: impl Iterator<Item = &'a str>) -> Result<Map<String, Value>> {
        self.take_export(lines, true)
    }

    /// Bring another logbook's events in from its export, all or none. Its source revisions are signed again with
    /// this store's key; events already held are counted as duplicates, so importing the same file twice adds nothing.
    pub fn import<'a>(&mut self, lines: impl Iterator<Item = &'a str>) -> Result<Map<String, Value>> {
        self.take_export(lines, false)
    }

    fn take_export<'a>(
        &mut self,
        mut lines: impl Iterator<Item = &'a str>,
        restore: bool,
    ) -> Result<Map<String, Value>> {
        let done = if restore { "restored" } else { "imported" };
        let head: Value =
            lines.next().and_then(|l| serde_json::from_str(l).ok()).ok_or_else(|| invalid("not a byobot export"))?;
        if head.get("byobot_export") != Some(&json!(EXPORT_VERSION)) {
            return Err(invalid("not a byobot export this version can read"));
        }
        let (Some(store_id), Some(store_key)) = (head["store_id"].as_str(), head["store_key"].as_str()) else {
            return Err(invalid("not a byobot export: the header has no store_id or store_key"));
        };
        let Some(expected) = head["events"].as_u64() else {
            return Err(invalid("not a byobot export: the header has no events count"));
        };
        let outcomes = self.transaction(|s| {
            if restore {
                s.adopt(store_id, store_key)?;
            }
            let mut renamed = BTreeMap::new();
            let mut outcomes = Map::new();
            for (n, line) in (2..).zip(lines).filter(|(_, l)| !l.trim().is_empty()) {
                let mut event = serde_json::from_str(line).unwrap_or(Value::Null);
                if !restore {
                    s.signed_here(&mut event, &mut renamed);
                }
                let why = match s.admit(&event)? {
                    (Outcome::Rejected, reason) => reason,
                    (Outcome::Duplicate, _) if restore => "the same event as an earlier line".into(),
                    (outcome, _) => {
                        let count = outcomes.entry(outcome.as_str()).or_insert(json!(0));
                        *count = (count.as_u64().unwrap_or(0) + 1).into();
                        continue;
                    }
                };
                return Err(invalid(format!("line {n} of the export was refused ({why}); nothing {done}")));
            }
            if s.conn.prepare(ORPHANS)?.exists([])? {
                return Err(invalid(format!("the export has a blank event without its erase; nothing {done}")));
            }
            let total: u64 = outcomes.values().filter_map(Value::as_u64).sum();
            if total != expected {
                return Err(invalid(format!("the export is cut short: {total} of {expected} events; nothing {done}")));
            }
            Ok(outcomes)
        })?;
        self.compact()?;
        let mut out = Map::new();
        out.insert("store_id".into(), self.store_id().into());
        out.insert("events".into(), outcomes.into());
        Ok(out)
    }

    /// A source event from another store as this one would write it: a revision signed with this store's key, and
    /// a deletion or erase naming the revisions it follows by their new ids. Blank copies keep their ids.
    fn signed_here(&self, event: &mut Value, renamed: &mut BTreeMap<String, String>) {
        if event["record"]["kind"] != "source_record" || event.get("erased_by").is_some() || later(event) {
            return;
        }
        for p in event["prev"].as_array_mut().into_iter().flatten() {
            if let Some(new) = p.as_str().and_then(|p| renamed.get(p)) {
                *p = new.clone().into();
            }
        }
        let (Some(old), Some(new)) = (event["id"].as_str().map(String::from), self.source_event_id(event)) else {
            return;
        };
        event["id"] = new.clone().into();
        renamed.insert(old, new);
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
                    return Err(invalid(format!("{} {}: {why}", change.kind, change.id)));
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
        if change.create {
            self.unused(kind, rid)?;
        }
        let found = self.record(kind, rid)?;
        let unread: Vec<String> = match &found {
            Some(f) if kind != "source_record" && op != "erase" => {
                f.tips.iter().filter(|t| !f.heads.contains(t)).cloned().collect()
            }
            _ => vec![],
        };
        if !unread.is_empty() && !replaced_whole(kind) {
            return Err(Error::Conflict(format!(
                "{kind} {rid} holds a version written by a newer byobot; upgrade to change it"
            )));
        }
        // a write names the version it was made from, so a concurrent one stays a conflict
        let mut prev = change.prev.clone().unwrap_or_else(|| found.and_then(|f| f.current).into_iter().collect());
        if prev.len() > MAX_PREV {
            return Err(Error::Conflict(format!(
                "{kind} {rid} has more than {MAX_PREV} current versions; resolve some first"
            )));
        }
        prev.extend(unread.into_iter().take(MAX_PREV - prev.len()));
        let wall = self.now();
        let reading = self.clock(wall)?.tick(u64::try_from(wall.millis()).unwrap_or(0));
        let hlc = reading.format().map_err(|e| invalid(e.to_string()))?;
        let actor: Map<String, Value> = actor
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| ["kind", "id", "model"].contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let payload = if op == "erase" { json!({}) } else { change.payload.clone().unwrap_or_else(|| json!({})) };
        let id = change.event_id.clone().unwrap_or_else(|| (self.new_id)());
        let ts = wall.stamp().map_err(|_| invalid("the clock is out of range"))?;
        let mut event = json!({"id": id, "schema_version": SCHEMA_VERSION, "record": {"kind": kind, "id": rid},
            "op": op, "hlc": hlc, "ts": ts, "device_id": self.device_id(), "actor": actor, "prev": prev,
            "payload": payload});
        if op == "put" {
            let shipped = self.contract.version(kind);
            event["kind_version"] = change.kind_version.or(shipped).unwrap_or(1).into();
        }
        if let Some(reverts) = change.reverts.as_ref().filter(|r| truthy(r)) {
            event["reverts"] = reverts.clone();
        }
        if let Some(reason) = change.reason.as_ref().filter(|r| !r.is_empty() && op != "erase") {
            event["reason"] = reason.as_str().into();
        }
        if let Some(batch) = batch {
            event["batch"] = batch.into();
        }
        Ok(event)
    }

    /// Refuse an id a record already has, live or erased, for a write that would create it.
    pub(crate) fn unused(&self, kind: &str, rid: &str) -> Result<()> {
        match self.record(kind, rid)? {
            Some(f) if f.erased => Err(Error::Conflict(format!("{kind} {rid} was erased"))),
            Some(f) if f.live => Err(Error::Conflict(format!("{kind} {rid} already exists"))),
            _ => Ok(()),
        }
    }

    /// The wall clock's reading, for a time a command fills in.
    pub(crate) fn now(&self) -> Moment {
        (self.wall.borrow_mut())()
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn new_record_id(&mut self, kind: &str) -> Result<String> {
        if SLUG_KINDS.contains(&kind) {
            return Err(invalid(format!("every {kind} needs an id")));
        }
        Ok((self.new_id)())
    }
}

/// Where an event falls in clock order: its hlc, ties broken on its id.
pub(crate) fn order_key(event: &Value) -> (Reading, String) {
    let hlc = Reading::parse(event["hlc"].as_str().unwrap_or_default()).unwrap_or(Reading::new(0, 0));
    (hlc, event["id"].as_str().unwrap_or_default().into())
}

/// Everything derived tables are computed from besides the logbook: their DDL and rules, the contract and the
/// library, plus the store's own DDL so a new table is made. Any change rebuilds them.
pub(crate) fn text(s: &str) -> SqlValue {
    SqlValue::Text(s.into())
}

fn shape(contract: &Contract, library: &Library) -> Result<String> {
    let parts = json!([DDL, reducers::ddl(), reducers::RULES, contract.fingerprint()?, library.fingerprint()]);
    Ok(sha256_hex(&jcs(&parts)?))
}

/// An event without its payload, as the events table holds it.
fn header(event: &Value) -> String {
    let mut out = event.as_object().cloned().unwrap_or_default();
    out.shift_remove("payload");
    out.shift_remove("erased_by");
    jcs(&Value::Object(out)).unwrap_or_default()
}

/// An event without what erase blanks.
fn unblanked(event: &Value) -> String {
    let mut out = event.as_object().cloned().unwrap_or_default();
    for k in ["payload", "erased_by", "reason"] {
        out.shift_remove(k);
    }
    jcs(&Value::Object(out)).unwrap_or_default()
}

/// What makes two deliveries of a source event the same; `blank` leaves out what erase blanks.
fn content(event: &Value, blank: bool) -> Option<String> {
    let at = |k: &str| event.get(k).cloned().unwrap_or(Value::Null);
    let payload = if blank { json!({}) } else { at("payload") };
    jcs(&json!([at("record"), at("op"), at("kind_version"), at("prev"), payload])).ok()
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

/// What a store holds, as one hash over every row of its kept tables.
fn digest(conn: &Connection) -> Result<String> {
    let mut hash = Sha256::new();
    for sql in [
        "SELECT seq, id, erased_by, payload, header, chain FROM events ORDER BY seq",
        "SELECT key, value, '', '', '', '' FROM meta ORDER BY key",
        "SELECT device_id, hlc, seen_at, '', '', '' FROM clocks ORDER BY device_id",
        "SELECT event_id, reason, '', '', '', '' FROM refused ORDER BY event_id",
        "SELECT kind, id, current, live, conflict, heads FROM records ORDER BY kind, id",
    ] {
        let mut stmt = conn.prepare(sql)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            for column in 0..6 {
                hash.update(format!("{:?}", row.get_ref(column)?));
            }
        }
    }
    Ok(hex(&hash.finalize()))
}

fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Health data: the folder and the file are the owner's alone from the start.
fn create(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path)?;
    }
    Ok(())
}

/// A store's files made before that, too. SQLite gives its -wal and -shm files the database file's mode.
fn private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in
            [path.to_path_buf(), format!("{}-wal", path.display()).into(), format!("{}-shm", path.display()).into()]
        {
            if f.exists() {
                std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600))?;
            }
        }
    }
    Ok(())
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
    Ok(bytes)
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).filter_map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

/// A device more than a day ahead of this one is flagged.
const RUNAWAY_MS: i64 = 24 * 3600 * 1000;

/// How far ahead of its own wall clock a store follows the readings it sees.
const FOLLOWED_MS: i64 = 7 * RUNAWAY_MS;

/// Whether a new version also replaces ones this build can't read. A setting is one value under the only id it can have,
/// so nothing else could ever clear such a version of it.
fn replaced_whole(kind: &str) -> bool {
    kind == "setting"
}

/// A stored reading, or the lowest when there is none.
fn reading(hlc: &str) -> Reading {
    Reading::parse(hlc).unwrap_or(Reading::new(0, 0))
}

/// Whether an event's author wrote it with a clock more than a day ahead of `wall`. Judged by its `ts`, its own wall
/// clock, since a runaway peer drags every later `hlc` with it, and by an `hlc` further ahead than that drag goes.
fn runaway(ts: &Value, hlc: Reading, wall: Moment) -> bool {
    let ahead = |ms: i64| ms - wall.millis();
    moment(ts).is_ok_and(|ts| ahead(ts.millis()) > RUNAWAY_MS)
        || i64::try_from(hlc.ms).is_ok_and(|ms| ahead(ms) > FOLLOWED_MS + RUNAWAY_MS)
}

/// A store id is a hyphenated UUID and its key 64 lowercase hex digits.
fn identity(store_id: &str, store_key: &str) -> Result<()> {
    let id = Uuid::try_parse(store_id).is_ok_and(|u| u.hyphenated().to_string() == store_id);
    let key = store_key.len() == 64 && store_key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if id && key { Ok(()) } else { Err(invalid("a store id is a UUID and its key 64 lowercase hex digits")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_ahead_is_a_runaway_clock() {
        let wall = Moment { micros: 1_795_100_000_000_000, offset_minutes: 0 };
        let ts = |ms: i64| json!(Moment { micros: ms * 1000, offset_minutes: 60 }.stamp().unwrap());
        let hlc = |ms: i64| Reading::new((wall.millis() + ms) as u64, 0);
        assert!(!runaway(&ts(wall.millis() + 86_400_000), hlc(0), wall));
        assert!(runaway(&ts(wall.millis() + 86_400_001), hlc(0), wall));
        assert!(!runaway(&ts(wall.millis() - 86_400_001), hlc(0), wall));
        assert!(!runaway(&ts(wall.millis()), hlc(8 * 86_400_000), wall), "a clock dragged as far as one goes");
        assert!(runaway(&ts(wall.millis()), hlc(8 * 86_400_000 + 1), wall));
    }

    #[test]
    fn a_locked_store_reads_as_busy() {
        let locked = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY), None);
        let failed = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR), None);
        assert_eq!(
            [locked, failed].map(|e| Error::from(e).to_json()["error"].clone()),
            [json!("busy"), json!("internal")]
        );
    }

    fn open(path: &Path) -> Store {
        let mut at = Moment { micros: 1_772_463_600_000_000, offset_minutes: -300 };
        let wall = Box::new(move || {
            at.micros += 1_000_000;
            at
        });
        Store::open(
            path,
            Options { device_id: Some("0193a0b0-0000-7000-8000-00000000aa01".into()), wall, ..Options::new().unwrap() },
        )
        .unwrap()
    }

    #[test]
    fn a_transaction_sqlite_rolled_back_reports_the_first_error() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let mut store = open(&path);
        let full = || Error::Store("database or disk is full".into());
        let rolled_back = |s: &mut Store| -> Result<()> {
            s.conn.execute_batch("ROLLBACK")?;
            Err(full())
        };
        assert_eq!(store.transaction(rolled_back).unwrap_err().to_string(), full().to_string());
        let nested = store.transaction(|s| s.transaction(rolled_back));
        assert_eq!(nested.unwrap_err().to_string(), full().to_string());
        assert!(store.conn.is_autocommit());
    }

    #[test]
    fn a_panic_leaves_no_transaction_open() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let mut store = open(&path);
        let mut caught = |f: &mut dyn FnMut(&mut Store)| {
            assert!(panic::catch_unwind(AssertUnwindSafe(|| f(&mut store))).is_err());
            assert!(store.conn.is_autocommit());
            assert_eq!(store.get("x").unwrap(), None);
        };
        caught(&mut |s| drop(s.snapshot(|_| -> Result<()> { panic!() })));
        caught(&mut |s| {
            drop(s.transaction(|s| -> Result<()> {
                s.set("x", "1")?;
                panic!()
            }))
        });
        caught(&mut |s| {
            drop(s.transaction(|s| {
                s.transaction(|s| -> Result<()> {
                    s.set("x", "1")?;
                    panic!()
                })
            }))
        });
    }

    #[test]
    fn every_commit_is_flushed_and_deleted_content_zeroed() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let store = open(&path);
        let pragma = |name: &str| store.conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, SqlValue>(0));
        let expected = [
            ("journal_mode", SqlValue::Text("wal".into())),
            ("synchronous", SqlValue::Integer(2)),
            ("secure_delete", SqlValue::Integer(1)),
            ("fullfsync", SqlValue::Integer(cfg!(target_vendor = "apple").into())),
        ];
        for (name, value) in expected {
            assert_eq!(pragma(name).unwrap(), value, "{name}");
        }
        drop(store);
    }

    #[test]
    fn a_reshape_makes_the_record_index_again() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let mut store = open(&path);
        let change = Change {
            kind: "setting".into(),
            id: "home_zone".into(),
            op: "put".into(),
            payload: Some(json!({"value": "Europe/Paris"})),
            ..Change::default()
        };
        store.write(&json!({"kind": "human", "id": "me"}), &[change]).unwrap();
        store
            .conn
            .execute_batch(
                "ALTER TABLE records ADD COLUMN stale; ALTER TABLE unprojected ADD COLUMN stale; \
                 UPDATE meta SET value = 'old' WHERE key = 'shape'",
            )
            .unwrap();
        drop(store);
        let store = open(&path);
        let stale = "SELECT count(*) FROM pragma_table_info(?) WHERE name = 'stale'";
        for table in INDEX {
            assert_eq!(store.conn.query_row(stale, [table], |r| r.get::<_, i64>(0)).unwrap(), 0, "{table}");
        }
        assert!(store.current("setting", "home_zone").unwrap().is_some());
        drop(store);
    }

    #[test]
    fn a_file_it_cant_use_is_refused_unchanged() {
        let scratch = crate::scratch::Scratch::new();
        let dir = &scratch.0;
        for (name, version) in [("other.db", 0), ("newer.db", STORE_VERSION + 1)] {
            let path = dir.join(name);
            let other = Connection::open(&path).unwrap();
            other.execute_batch("CREATE TABLE notes (text TEXT)").unwrap();
            other.pragma_update(None, "user_version", version).unwrap();
            drop(other);
            let open = Store::open(&path, Options::new().unwrap());
            assert!(matches!(open, Err(Error::Store(_))), "{name}");
            let other = Connection::open(&path).unwrap();
            let mode: String = other.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
            let tables: i64 = other.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0)).unwrap();
            assert_eq!((mode.as_str(), tables), ("delete", 1), "{name}");
        }
    }

    #[test]
    fn a_write_is_kept_and_taken_once() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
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
    }

    #[test]
    fn changes_made_at_once_keep_their_order_while_a_clock_far_ahead_is_followed() {
        let scratch = crate::scratch::Scratch::new();
        let at = Moment { micros: 1_772_463_600_000_000, offset_minutes: -300 };
        let mut store =
            Store::open(scratch.db(), Options { wall: Box::new(move || at), ..Options::new().unwrap() }).unwrap();
        store.set("hlc", "7226582400000-000000").unwrap();
        let change = |id: &str| Change {
            kind: "location".into(),
            id: id.into(),
            op: "put".into(),
            payload: Some(json!({"name": id})),
            ..Change::default()
        };
        let person = json!({"kind": "human", "id": "me"});
        let written = store.write(&person, &["gym", "home", "park"].map(change)).unwrap();
        let clocks: Vec<&str> = written.iter().filter_map(|e| e["hlc"].as_str()).collect();
        assert!(clocks.is_sorted_by(|a, b| a < b), "{clocks:?}");
    }

    #[test]
    fn a_reader_takes_only_as_much_of_the_logbook_as_it_may() {
        let scratch = crate::scratch::Scratch::new();
        let mut store = open(&scratch.db());
        let large = |n: usize| {
            json!({"id": format!("0193a0b0-0000-7000-8000-{n:012}"), "schema_version": SCHEMA_VERSION + 1,
                "record": {"kind": "session", "id": format!("0193a0b0-0000-7000-8000-1{n:011}")}, "op": "put",
                "hlc": format!("{}-000000", 1_772_463_600_000 + n), "prev": [], "payload": {"x": "x".repeat(900_000)}})
        };
        let events: Vec<Value> = (0..8).map(large).collect();
        let taken = store.accept_many(&events).unwrap();
        assert!(taken.iter().all(|(outcome, _)| *outcome == Outcome::StoredUnprojected), "{taken:?}");
        store.limit_reads(6 << 20);
        let sql = "SELECT payload FROM events";
        assert!(matches!(store.events(0), Err(Error::Invalid(m)) if m.contains("too much")));
        store.read_afresh();
        assert!(matches!(store.rows(sql, &[]), Err(Error::Invalid(m)) if m.contains("too much")));
        store.read_afresh();
        let ask = json!({"sync": 1, "store_id": store.store_id(), "pulled": 0, "pushed": 0, "events": []});
        let answer = crate::sync::serve(&mut store, &ask, crate::sync::BATCH).unwrap();
        assert_eq!(answer["events"].as_array().unwrap().len(), 5, "an exchange reads only what it sends");
        assert!(matches!(store.events(0), Err(Error::Invalid(_))), "what was read still counts");
    }

    #[test]
    fn a_record_with_many_large_versions_still_takes_more_and_shows_its_conflicts() {
        let scratch = crate::scratch::Scratch::new();
        let mut store = open(&scratch.db());
        let note = |n: usize, letter: &str| {
            let id = |n: usize| format!("0193a0b0-0000-7000-8000-{n:012}");
            json!({"id": id(100 + n), "device_id": id(1), "schema_version": SCHEMA_VERSION, "kind_version": 1,
                "actor": {"kind": "human", "id": "me"}, "op": "put", "ts": "2026-03-02T10:00:00-05:00",
                "record": {"kind": "location", "id": "gym"}, "hlc": format!("{}-000000", 1_772_463_600_000 + n),
                "prev": if n == 0 { json!([]) } else { json!([id(100)]) },
                "payload": {"name": "Gym", "notes": letter.repeat(4000)}})
        };
        store.limit_reads(10_000);
        for (n, letter) in ["a", "b", "b", "c", "d", "e"].into_iter().enumerate() {
            assert_eq!(store.accept(&note(n, letter)).unwrap(), (Outcome::Accepted, String::new()));
            let conflict = store.record("location", "gym").unwrap().unwrap().conflict;
            assert_eq!(conflict, n > 2, "the same content twice is one version");
        }
        store.read_afresh();
        assert_eq!(store.current("location", "gym").unwrap().unwrap()["payload"], note(5, "e")["payload"]);
    }

    #[test]
    fn a_store_in_shape_opens_while_another_connection_writes() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        drop(open(&path));
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        drop(open(&path));
        drop(writer);
    }

    #[test]
    fn a_clock_reading_from_2200_on_is_refused() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let mut store = open(&path);
        let change = Change {
            kind: "setting".into(),
            id: "home_zone".into(),
            op: "put".into(),
            payload: Some(json!({"value": "Europe/Paris"})),
            ..Change::default()
        };
        let written = store.write(&json!({"kind": "human", "id": "me"}), &[change]).unwrap();
        let at = |hlc: &str| {
            let mut event = written[0].clone();
            event["id"] = uuid7().into();
            event["hlc"] = hlc.into();
            event
        };
        assert_eq!(store.accept(&at("7258118400000-000000")).unwrap().1, "clock reading past 2200");
        assert_eq!(store.accept(&at("7258118399999-000000")).unwrap().0, Outcome::Accepted);
    }
}
