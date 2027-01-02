#![warn(clippy::panic, clippy::print_stdout, clippy::print_stderr)]

//! The reference logbook: schema 1's decided semantics (`schema/v1/README.md`) written plainly over a set of
//! writes, without SQLite and sharing no code with the core, so a bug can't hide in both. Only the core's tests use
//! it.
//!
//! * Every write changes one record and names what its author had seen of that record (`prior`), with a hybrid
//!   logical clock above everything the author held, though never pulled more than a week ahead of the author's own
//!   wall clock. No clock reads 2200 or later.
//! * A record's heads are its writes no other held write had seen. More than one distinct head is a visible
//!   conflict; reads show the head with the highest clock meanwhile.
//! * Undo writes the previous content back, only while the undone writes are the record's heads. Remove is a
//!   retract. Resolving is a write that has seen every head. Logging an id already taken is refused.
//! * A plan or planned session names activities, locations and a plan that exist; a new version of one, combined in a
//!   resolve too, may keep those its current version already names, and its parts keep their ids.
//! * Erase wins over everything: the record and every write to it, earlier or later, are gone.
//! * Source revisions are writes keyed by their content; the latest is current, and a deletion hides the one it
//!   names. A workout seen by several sources is one workout, each field from the best source that has it.
//! * An overlay needs its source record there now, and a same_as its session; an erased or deleted one isn't.
//! * Commands write a time left without an offset, or in UTC, in the home zone. A planned day keeps the times it has.

pub mod json;
mod sources;
pub mod time;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

pub use json::{canonical, instant_key, merge_patch, num};

/// The kinds a person writes that reads show.
pub const AUTHORED: [&str; 8] =
    ["activity", "location", "setting", "plan", "planned_session", "session", "effort", "observation"];
/// The kinds with parts: workouts, blocks and planned efforts.
const PLANNED: [&str; 2] = ["plan", "planned_session"];
const TIMED: [&str; 3] = ["session", "effort", "observation"];
/// The zones the model knows: ones that keep one UTC offset, in minutes, all year.
pub const ZONES: [(&str, i32); 4] = [("UTC", 0), ("Asia/Tokyo", 540), ("Asia/Kolkata", 330), ("America/Phoenix", -420)];
/// A kind a newer install writes, and the version that brought it.
pub const NEW_KIND: (&str, u32) = ("meal", 2);
/// The kind whose version an upgrade raises.
pub const RAISED: &str = "effort";
/// 2200-01-01: a clock reading from then on is refused, whether written here or delivered.
pub const CEILING_MS: i64 = 7_258_118_400_000;
/// How far ahead of its wall clock a replica follows the clocks it sees.
const FOLLOWED_MS: i64 = 7 * 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Op {
    Put,
    Retract,
    Erase,
    Revision,
    Deletion,
}

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Op::Put => "put",
            Op::Retract => "retract",
            Op::Erase => "erase",
            Op::Revision => "revision",
            Op::Deletion => "deletion",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    pub id: String,
    pub replica: String,
    pub actor: String,
    pub kind: String,
    pub rid: String,
    pub op: Op,
    /// A put's payload; a revision's `{payload, revised_at}`; the revision a deletion names.
    pub content: Value,
    /// The writes to this record its author held.
    pub prior: BTreeSet<String>,
    pub hlc: (i64, u32),
    pub reverts: Option<String>,
    pub version: u32,
}

impl Write {
    pub fn record(&self) -> String {
        key(&self.kind, &self.rid)
    }

    fn order(&self) -> (i64, u32, &str) {
        (self.hlc.0, self.hlc.1, &self.id)
    }

    fn body(&self) -> (&str, &str, Op, String, u32) {
        (&self.kind, &self.rid, self.op, canonical(&self.content), self.version)
    }

    /// The version a conflict shows: the content, or a mark that the record was removed.
    pub fn shown(&self) -> Value {
        if self.op == Op::Put { self.content.clone() } else { json!({"_removed": true}) }
    }
}

pub fn key(kind: &str, rid: &str) -> String {
    format!("{kind}/{rid}")
}

/// The command layer refuses the intent: an id already taken, a record that isn't there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

type Result<T> = std::result::Result<T, Refused>;

fn refused<T>(why: impl Into<String>) -> Result<T> {
    Err(Refused(why.into()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
    StoredUnprojected,
    Duplicate,
    Rejected,
}

/// What a resolve keeps: one of the versions in canonical order, nothing, or a new payload.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Version(usize),
    Remove,
    Payload(Value),
}

/// A record a source gave: its type and id there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Source {
    pub source: String,
    pub source_type: String,
    pub source_id: String,
}

impl Source {
    pub fn new(source: &str, source_type: &str, source_id: &str) -> Source {
        Source { source: source.into(), source_type: source_type.into(), source_id: source_id.into() }
    }

    pub fn rid(&self) -> String {
        format!("{}:{}:{}", self.source, self.source_type, self.source_id)
    }
}

/// How a write names what its author had seen of the record.
enum Prior {
    /// The current version, with what nobody here can read of a setting, or every write held if there is none.
    Read,
    /// Every write held.
    All,
    These(BTreeSet<String>),
}

struct Draft {
    kind: String,
    rid: String,
    op: Op,
    content: Value,
    prior: Prior,
    reverts: Option<String>,
    id: Option<String>,
    version: Option<u32>,
}

impl Draft {
    fn new(kind: &str, rid: &str, op: Op, content: Value, prior: Prior) -> Draft {
        Draft { kind: kind.into(), rid: rid.into(), op, content, prior, reverts: None, id: None, version: None }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Replica {
    pub name: String,
    writes: BTreeMap<String, Write>,
    by_record: BTreeMap<String, Vec<String>>,
    floor: (i64, u32),
    authored: u64,
    gone: BTreeSet<String>,
    pub version: u32,
}

impl Replica {
    pub fn new(name: &str) -> Replica {
        Replica { name: name.into(), version: 1, ..Replica::default() }
    }

    /// A new install of the same device restored from `log`, counting its own ids on from where they were.
    pub fn restore(name: &str, log: &[Write]) -> Replica {
        let mut replica = Replica::new(name);
        replica.deliver(log);
        let own = log.iter().filter_map(|w| w.id.strip_prefix(&format!("{name}:"))?.parse::<u64>().ok());
        replica.authored = own.max().unwrap_or(0);
        replica
    }

    // -- the logbook ------------------------------------------------------------------------------------------

    pub fn deliver(&mut self, writes: &[Write]) -> Vec<Outcome> {
        writes
            .iter()
            .map(|w| {
                if let Some(held) = self.writes.get(&w.id) {
                    return if held.body() == w.body() { Outcome::Duplicate } else { Outcome::Rejected };
                }
                if w.hlc.0 >= CEILING_MS {
                    return Outcome::Rejected;
                }
                self.writes.insert(w.id.clone(), w.clone());
                self.by_record.entry(w.record()).or_default().push(w.id.clone());
                self.floor = self.floor.max(w.hlc);
                if w.op == Op::Erase {
                    self.gone.insert(w.record());
                }
                if self.understands(w) { Outcome::Accepted } else { Outcome::StoredUnprojected }
            })
            .collect()
    }

    pub fn writes(&self) -> impl Iterator<Item = &Write> {
        self.writes.values()
    }

    pub fn write(&self, id: &str) -> Option<&Write> {
        self.writes.get(id)
    }

    pub fn gone(&self) -> &BTreeSet<String> {
        &self.gone
    }

    fn understands(&self, w: &Write) -> bool {
        w.version <= self.version && (w.kind != NEW_KIND.0 || NEW_KIND.1 <= self.version)
    }

    fn clock(&self, at: &str) -> Result<(i64, u32)> {
        let wall = time::millis(at).ok_or_else(|| Refused(format!("{at} isn't a time")))?;
        let limit = wall + FOLLOWED_MS;
        let floor = if self.floor.0 > limit { (limit, 0) } else { self.floor };
        Ok(if wall > floor.0 { (wall, 0) } else { (floor.0, floor.1 + 1) })
    }

    pub fn held(&self, record: &str) -> impl Iterator<Item = &Write> {
        self.by_record.get(record).into_iter().flatten().map(|i| &self.writes[i])
    }

    fn commit(&mut self, at: &str, actor: &str, d: Draft) -> Result<Write> {
        Ok(self.commit_all(at, actor, vec![d])?.remove(0))
    }

    fn commit_all(&mut self, at: &str, actor: &str, drafts: Vec<Draft>) -> Result<Vec<Write>> {
        if self.clock(at)?.0 >= CEILING_MS {
            return refused("clock reading past 2200");
        }
        drafts.into_iter().map(|d| self.write_draft(at, actor, d)).collect()
    }

    fn write_draft(&mut self, at: &str, actor: &str, d: Draft) -> Result<Write> {
        let record = key(&d.kind, &d.rid);
        let prior = match d.prior {
            Prior::These(ids) => ids,
            Prior::Read => match self.current(&record) {
                Some(current) if d.kind == "setting" => {
                    self.unread(&record).into_iter().chain([current.id.clone()]).collect()
                }
                Some(current) => [current.id.clone()].into(),
                None => self.held(&record).map(|w| w.id.clone()).collect(),
            },
            Prior::All => self.held(&record).map(|w| w.id.clone()).collect(),
        };
        let id = d.id.unwrap_or_else(|| {
            self.authored += 1;
            format!("{}:{}", self.name, self.authored)
        });
        let raised = d.op == Op::Put && d.kind == RAISED;
        let w = Write {
            id,
            replica: self.name.clone(),
            actor: actor.into(),
            kind: d.kind,
            rid: d.rid,
            op: d.op,
            content: d.content,
            prior,
            hlc: self.clock(at)?,
            reverts: d.reverts,
            version: d.version.unwrap_or(if raised { self.version } else { 1 }),
        };
        self.deliver(std::slice::from_ref(&w));
        Ok(w)
    }

    // -- records ----------------------------------------------------------------------------------------------

    fn heads(&self, record: &str, among: Option<&BTreeSet<String>>) -> Vec<&Write> {
        if self.gone.contains(record) {
            return vec![];
        }
        let versions: Vec<&Write> = self
            .held(record)
            .filter(|w| among.is_none_or(|a| a.contains(&w.id)))
            .filter(|w| matches!(w.op, Op::Put | Op::Retract) && self.understands(w))
            .collect();
        let ancestors = self.ancestors(&versions);
        let mut heads: Vec<&Write> = versions.into_iter().filter(|v| !ancestors.contains(&v.id)).collect();
        heads.sort_by(|a, b| a.order().cmp(&b.order()));
        heads
    }

    /// Every write the versions were made on top of, however far back, through writes not understood too.
    fn ancestors(&self, versions: &[&Write]) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&String> = versions.iter().flat_map(|v| &v.prior).collect();
        while let Some(i) = stack.pop() {
            if seen.insert(i.clone()) {
                stack.extend(self.writes.get(i).into_iter().flat_map(|w| &w.prior));
            }
        }
        seen
    }

    /// The versions of the record written by a newer byobot that this one doesn't read and nothing replaced.
    fn unread(&self, record: &str) -> Vec<String> {
        let versions: Vec<&Write> = self.held(record).filter(|w| matches!(w.op, Op::Put | Op::Retract)).collect();
        let superseded: BTreeSet<&String> = versions.iter().flat_map(|v| &v.prior).collect();
        let unread = |v: &&&Write| !superseded.contains(&v.id) && !self.understands(v);
        if self.gone.contains(record) { vec![] } else { versions.iter().filter(unread).map(|v| v.id.clone()).collect() }
    }

    pub fn current(&self, record: &str) -> Option<&Write> {
        self.heads(record, None).pop()
    }

    pub fn fields(&self, record: &str) -> Option<&Value> {
        self.current(record).filter(|w| w.op == Op::Put).map(|w| &w.content)
    }

    /// The distinct versions a conflict shows, in canonical order.
    pub fn versions(&self, record: &str) -> Vec<Value> {
        let unique: BTreeMap<String, Value> =
            self.heads(record, None).iter().map(|h| (canonical(&h.shown()), h.shown())).collect();
        unique.into_values().collect()
    }

    pub fn snapshot(&self) -> Value {
        let shown = |kind: &str| AUTHORED.contains(&kind) || (kind == NEW_KIND.0 && NEW_KIND.1 <= self.version);
        let (mut records, mut conflicts) = (Map::new(), Map::new());
        for record in self.by_record.keys() {
            if !shown(record.split('/').next().unwrap_or_default()) {
                continue;
            }
            let heads = self.heads(record, None);
            let Some(w) = heads.last() else { continue };
            let versions = self.versions(record);
            if versions.len() > 1 {
                conflicts.insert(record.clone(), Value::Array(versions));
            }
            if w.op == Op::Put {
                records.insert(record.clone(), json!({"fields": w.content, "by": w.actor, "on": w.replica}));
            }
        }
        let erased: Vec<&String> =
            self.gone.iter().filter(|r| AUTHORED.contains(&r.split('/').next().unwrap_or_default())).collect();
        let derived: Map<String, Value> = self
            .local_dates()
            .into_iter()
            .map(|(r, day)| {
                let f = self.fields(&r).cloned().unwrap_or_default();
                let measured = if r.starts_with("observation/") {
                    json!({f["code"].as_str().unwrap_or(""): f})
                } else {
                    f["metrics"].clone()
                };
                (r, json!({"local_date": day, "metrics": standard(Some(&measured))}))
            })
            .collect();
        let overlay_conflicts =
            self.by_record.keys().filter(|r| r.starts_with("overlay/") && self.versions(r).len() > 1).count();
        json!({"records": records, "conflicts": conflicts, "overlay_conflicts": overlay_conflicts, "erased": erased,
               "derived": derived, "workouts": self.workouts()})
    }

    /// Each timed record's local date, in the offset its time was written in.
    pub fn local_dates(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for record in self.by_record.keys() {
            if !TIMED.iter().any(|k| record.starts_with(&format!("{k}/"))) {
                continue;
            }
            let start = self.fields(record).and_then(|f| f["time"]["start"].as_str());
            if let Some(start) = start.filter(|s| time::parse(s).is_some()) {
                out.insert(record.clone(), start[..10].to_string());
            }
        }
        out
    }

    /// The log without ids or arrival order, for comparing histories.
    pub fn log_digest(&self) -> Vec<String> {
        let mut out: Vec<String> =
            self.writes.values().map(|w| canonical(&json!([w.kind, w.rid, w.op.name(), w.actor, w.content]))).collect();
        out.sort();
        out
    }

    // -- the command layer ------------------------------------------------------------------------------------

    fn writable(&self, record: &str) -> Result<()> {
        if !record.starts_with("setting/") && !self.unread(record).is_empty() {
            refused(format!("{record} holds a version written by a newer byobot"))
        } else {
            Ok(())
        }
    }

    /// A plan or planned session names only activities, locations and a plan that exist here or in `pending`, or that
    /// `before` already named.
    fn references(&self, payload: &Value, pending: &BTreeSet<String>, before: Option<&Value>) -> Result<()> {
        let kept = before.map(named).unwrap_or_default();
        for (kind, rid) in named(payload).into_iter().filter(|n| !kept.contains(n)) {
            let record = key(kind, rid);
            let library = kind == "activity" && library_activity(rid);
            if !library && self.fields(&record).is_none() && !pending.contains(&record) {
                return refused(format!("no {record}"));
            }
        }
        Ok(())
    }

    /// The offset of the `home_zone` setting, if it names a zone the model knows.
    fn home(&self) -> Option<i32> {
        let name = self.fields(&key("setting", "home_zone"))?["value"].as_str()?;
        ZONES.iter().find(|(zone, _)| *zone == name).map(|(_, offset)| *offset)
    }

    /// A timed record as a command writes it: one that happens without a time, stamped with when it was written; a
    /// time without an offset, or in UTC, written in the home zone if there is one. One `before` already held stays.
    fn timed(&self, kind: &str, payload: Value, before: Option<&Value>, at: &str) -> Value {
        let Value::Object(mut p) = payload else { return payload };
        if !TIMED.contains(&kind) && kind != "planned_session" {
            return Value::Object(p);
        }
        if TIMED.contains(&kind) && p.get("time").is_none_or(Value::is_null) {
            p.insert("time".into(), json!({"start": at}));
        }
        if let (Some(home), Some(Value::Object(t))) = (self.home(), p.get_mut("time")) {
            for end in ["start", "end"] {
                if before.is_some_and(|b| b["time"].get(end) == t.get(end)) {
                    continue;
                }
                if let Some(local) = t.get(end).and_then(Value::as_str).and_then(|s| time::in_zone(s, home)) {
                    t.insert(end.into(), local.into());
                }
            }
        }
        Value::Object(p)
    }

    /// Create records, all or none; an id already live or erased is refused.
    pub fn log(&mut self, at: &str, actor: &str, records: &[(String, String, Value)]) -> Result<Vec<Write>> {
        let mut seen = BTreeSet::new();
        let mut drafts = vec![];
        for (kind, rid, payload) in records {
            let record = key(kind, rid);
            if !seen.insert(record.clone()) {
                return refused("one record twice in one log");
            }
            if self.fields(&record).is_some() || self.gone.contains(&record) {
                return refused(format!("{record} already exists or was erased"));
            }
            self.writable(&record)?;
            let mut payload = self.timed(kind, payload.clone(), None, at);
            if PLANNED.contains(&kind.as_str()) {
                payload = with_parts(kind, rid, payload, None);
            }
            drafts.push(Draft::new(kind, rid, Op::Put, payload, Prior::Read));
        }
        for d in drafts.iter().filter(|d| PLANNED.contains(&d.kind.as_str())) {
            self.references(&d.content, &seen, None)?;
        }
        self.commit_all(at, actor, drafts)
    }

    /// A planned session's new version; blocks and planned efforts without ids keep the old ones (see `parts`).
    pub fn replan(&mut self, at: &str, actor: &str, rid: &str, payload: &Value) -> Result<Write> {
        let payload = self.planned("planned_session", rid, payload, at)?;
        self.writable(&key("planned_session", rid))?;
        self.commit(at, actor, Draft::new("planned_session", rid, Op::Put, payload, Prior::Read))
    }

    /// A plan's or planned session's version made from its current one: parts keep their ids, and only what it names
    /// that the current one didn't must exist.
    fn planned(&self, kind: &str, rid: &str, payload: &Value, at: &str) -> Result<Value> {
        let current = self.fields(&key(kind, rid));
        self.references(payload, &BTreeSet::new(), current)?;
        Ok(with_parts(kind, rid, self.timed(kind, payload.clone(), current, at), current))
    }

    /// Change a live record by a merge patch over its current version.
    pub fn edit(&mut self, at: &str, actor: &str, kind: &str, rid: &str, patch: &Value) -> Result<Write> {
        let record = key(kind, rid);
        let Some(current) = self.fields(&record) else { return refused(format!("no {record}")) };
        let merged = merge_patch(current, patch);
        if kind == "planned_session" {
            return self.replan(at, actor, rid, &merged);
        }
        let merged =
            if kind == "plan" { self.planned(kind, rid, &merged, at)? } else { self.timed(kind, merged, None, at) };
        self.writable(&record)?;
        self.commit(at, actor, Draft::new(kind, rid, Op::Put, merged, Prior::Read))
    }

    pub fn remove(&mut self, at: &str, actor: &str, kind: &str, rid: &str) -> Result<Write> {
        let record = key(kind, rid);
        if self.fields(&record).is_none() {
            return refused(format!("no {record}"));
        }
        self.writable(&record)?;
        self.commit(at, actor, Draft::new(kind, rid, Op::Retract, Value::Null, Prior::Read))
    }

    /// Write back, for each record, the version before `targets`, or each version a resolve chose between.
    pub fn undo(&mut self, at: &str, actor: &str, targets: &[Write]) -> Result<Vec<Write>> {
        let mut groups: Vec<(String, Vec<&Write>)> = vec![];
        for t in targets {
            match groups.iter_mut().find(|(r, _)| *r == t.record()) {
                Some((_, ts)) => ts.push(t),
                None => groups.push((t.record(), vec![t])),
            }
        }
        let mut drafts = vec![];
        for (record, ts) in &groups {
            let target = ts[0];
            if let Some(t) = ts.iter().find(|t| !matches!(t.op, Op::Put | Op::Retract)) {
                return refused(format!("can't undo a {}", t.op.name()));
            }
            let undone: BTreeSet<String> = ts.iter().map(|t| t.id.clone()).collect();
            let heads: BTreeSet<String> = self.heads(record, None).iter().map(|h| h.id.clone()).collect();
            if heads != undone {
                return refused(format!("{record} changed after {}", target.id));
            }
            let prior: BTreeSet<String> = ts.iter().flat_map(|t| t.prior.iter().cloned()).collect();
            if prior.iter().any(|p| !self.writes.contains_key(p)) {
                return refused(format!("the version before {} isn't here yet", target.id));
            }
            self.writable(record)?;
            let before: Vec<Option<&Write>> = match self.heads(record, Some(&prior)) {
                b if b.is_empty() => vec![None],
                b => b.into_iter().map(Some).collect(),
            };
            for b in before {
                let put = b.filter(|b| b.op == Op::Put);
                let (op, content) = put.map_or((Op::Retract, Value::Null), |b| (Op::Put, b.content.clone()));
                let mut d = Draft::new(&target.kind, &target.rid, op, content, Prior::These(undone.clone()));
                d.reverts = Some(target.id.clone());
                d.version = put.map(|b| b.version);
                drafts.push(d);
            }
        }
        self.commit_all(at, actor, drafts)
    }

    /// End a conflict with a write that has seen every version it chose between.
    pub fn resolve(&mut self, at: &str, actor: &str, kind: &str, rid: &str, choice: &Choice) -> Result<Write> {
        let record = key(kind, rid);
        let heads = self.heads(&record, None);
        let versions = self.versions(&record);
        if versions.len() < 2 {
            return refused(format!("{record} has no conflict"));
        }
        let seen: BTreeSet<String> = heads.iter().map(|h| h.id.clone()).collect();
        let (picked, version) = match choice {
            Choice::Remove => (None, None),
            Choice::Version(i) => {
                let picked = &versions[i % versions.len()];
                let same = heads.iter().find(|h| &h.shown() == picked).map(|h| h.version);
                (Some(picked.clone()), same)
            }
            Choice::Payload(_) if kind == "overlay" => return refused("an overlay is kept or removed, not combined"),
            Choice::Payload(p) if PLANNED.contains(&kind) => (Some(self.planned(kind, rid, p, at)?), None),
            Choice::Payload(p) => (Some(self.timed(kind, p.clone(), None, at)), None),
        };
        self.writable(&record)?;
        let picked = picked.filter(|p| p.get("_removed").is_none());
        let mut d = match picked {
            Some(p) => Draft::new(kind, rid, Op::Put, p, Prior::These(seen)),
            None => Draft::new(kind, rid, Op::Retract, Value::Null, Prior::These(seen)),
        };
        d.version = version;
        self.commit(at, actor, d)
    }

    /// Erase a record with every overlay on it; erased again, it takes overlays the first erase hadn't seen.
    pub fn erase(&mut self, at: &str, actor: &str, kind: &str, rid: &str) -> Result<Vec<Write>> {
        if kind == "setting" || (kind == "activity" && !rid.starts_with("x.")) {
            return refused("a setting or a library activity can't be erased");
        }
        let record = key(kind, rid);
        if !self.by_record.contains_key(&record) {
            return refused(format!("no {record} to erase"));
        }
        let on: BTreeSet<String> = self
            .writes
            .values()
            .filter(|w| w.kind == "overlay" && w.content["target"] == rid && !self.gone.contains(&w.record()))
            .map(|w| w.rid.clone())
            .collect();
        if self.gone.contains(&record) && on.is_empty() {
            return refused(format!("{record} was already erased"));
        }
        let mut drafts = vec![];
        if !self.gone.contains(&record) {
            drafts.push(Draft::new(kind, rid, Op::Erase, Value::Null, Prior::All));
        }
        drafts.extend(on.iter().map(|o| Draft::new("overlay", o, Op::Erase, Value::Null, Prior::All)));
        self.commit_all(at, actor, drafts)
    }

    /// Your values over a source record's, merged into earlier corrections; a null takes one back.
    pub fn correct(&mut self, at: &str, actor: &str, target: &Source, patch: &Value) -> Result<Write> {
        self.source(target)?;
        let rid = format!("correct:{}", target.rid());
        let before = self.fields(&key("overlay", &rid)).map_or(json!({}), |f| f["fields"].clone());
        let Value::Object(merged) = merge_patch(&before, patch) else { return refused("not an object") };
        let fields: Map<String, Value> = merged.into_iter().filter(|(_, v)| *v != json!({})).collect();
        if fields.is_empty() {
            return refused("nothing left to correct");
        }
        let content = json!({"effect": "correct", "target": target.rid(), "fields": fields});
        self.overlay(at, actor, &rid, content)
    }

    /// Leave the source record out of every read.
    pub fn exclude(&mut self, at: &str, actor: &str, target: &Source) -> Result<Write> {
        self.source(target)?;
        let content = json!({"effect": "exclude", "target": target.rid()});
        self.overlay(at, actor, &format!("exclude:{}", target.rid()), content)
    }

    /// The source record is the same workout as the session.
    pub fn same_as(&mut self, at: &str, actor: &str, target: &Source, session: &str) -> Result<Write> {
        let rid = format!("same_as:{}", target.rid());
        self.source(target)?;
        if self.fields(&key("session", session)).is_none() {
            return refused(format!("no session/{session}"));
        }
        let content = json!({"effect": "same_as", "target": target.rid(), "with": {"kind": "session", "id": session}});
        self.overlay(at, actor, &rid, content)
    }

    /// An overlay's target: a source record that is there now, never one erased or deleted.
    fn source(&self, target: &Source) -> Result<()> {
        let record = key("source_record", &target.rid());
        if self.gone.contains(&record) {
            return refused("an erased record takes no overlay");
        }
        if self.source_current(&record).is_none() {
            return refused(format!("no {record}"));
        }
        Ok(())
    }

    fn overlay(&mut self, at: &str, actor: &str, rid: &str, content: Value) -> Result<Write> {
        self.commit(at, actor, Draft::new("overlay", rid, Op::Put, content, Prior::Read))
    }

    pub fn upgrade(&mut self, version: u32) {
        self.version = version;
    }
}

/// The payload with an id on each part given without one, `before`'s where it's the same part.
fn with_parts(kind: &str, rid: &str, payload: Value, before: Option<&Value>) -> Value {
    let old = |field: &str| before.and_then(|b| b[field].as_array()).cloned().unwrap_or_default();
    if kind == "plan" { workouts(rid, payload, &old("workouts")) } else { parts(rid, payload, &old("blocks")) }
}

/// Ids for a plan's workouts given without them. A workout takes the first old one of its name that nothing has, else
/// the old one at its position if nothing has it and its name is gone, else `{rid}.{n}`, counting on from its position
/// until unused. Its parts are named after it.
fn workouts(rid: &str, mut payload: Value, old: &[Value]) -> Value {
    let Some(mut given) = payload["workouts"].as_array().cloned() else { return payload };
    let names: Vec<Value> = given.iter().map(|w| w["name"].clone()).collect();
    let mut taken: Vec<String> = given.iter().filter_map(part_id).collect();
    for (n, workout) in given.iter_mut().enumerate() {
        if workout.get("id").is_none() {
            let left = |o: &&Value| part_id(o).is_some_and(|id| !taken.contains(&id));
            let named = old.iter().filter(left).find(|o| o["name"] == workout["name"]);
            let placed = old.get(n).filter(left).filter(|o| !names.contains(&o["name"]));
            let mut id = named.or(placed).and_then(part_id);
            let mut next = n;
            while id.is_none() {
                let new = format!("{rid}.{next}");
                let used = taken.contains(&new) || old.iter().any(|o| part_id(o).as_ref() == Some(&new));
                id = (!used).then_some(new);
                next += 1;
            }
            taken.extend(id.clone());
            workout["id"] = json!(id);
        }
        let id = part_id(workout).unwrap_or_default();
        let before = old.iter().find(|o| part_id(o).as_ref() == Some(&id));
        *workout = parts(&id, workout.clone(), before.and_then(|b| b["blocks"].as_array()).map_or(&[], Vec::as_slice));
    }
    payload["workouts"] = given.into();
    payload
}

/// Ids for blocks and planned efforts given without them. Given ids stay. A block takes the old one at its position.
/// A planned effort takes the old one at its position if it is the same activity, else the first old one of its
/// activity that nothing has taken, else `{rid}.{block}.{effort}`, numbered on from 2 until unused.
fn parts(rid: &str, payload: Value, old: &[Value]) -> Value {
    let Value::Object(mut p) = payload else { return payload };
    let Some(Value::Array(blocks)) = p.get("blocks").cloned() else { return Value::Object(p) };
    let (before, now) = (placed(old), placed(&blocks));
    let same = |a: &Value, b: &Value| a["activity_id"] == b["activity_id"];
    let mut taken: BTreeSet<String> = now.iter().filter_map(|(_, e)| part_id(e)).collect();
    let missing: Vec<&((usize, usize), Value)> = now.iter().filter(|(_, e)| e.get("id").is_none()).collect();
    let mut ids = BTreeMap::new();
    for (place, e) in &missing {
        let kept = before.iter().find(|(p, o)| p == place && same(o, e)).and_then(|(_, o)| part_id(o));
        if let Some(kept) = kept.filter(|k| taken.insert(k.clone())) {
            ids.insert(*place, kept);
        }
    }
    for ((bi, ei), e) in missing {
        if ids.contains_key(&(*bi, *ei)) {
            continue;
        }
        let unused = |i: &String| !taken.contains(i) && before.iter().all(|(_, o)| part_id(o).as_ref() != Some(i));
        let kept =
            before.iter().filter(|(_, o)| same(o, e)).filter_map(|(_, o)| part_id(o)).find(|o| !taken.contains(o));
        let id = kept.unwrap_or_else(|| {
            let mut n = 1;
            loop {
                let new = if n == 1 { format!("{rid}.{bi}.{ei}") } else { format!("{rid}.{bi}.{ei}.{n}") };
                if unused(&new) {
                    break new;
                }
                n += 1;
            }
        });
        taken.insert(id.clone());
        ids.insert((*bi, *ei), id);
    }
    let blocks: Vec<Value> = blocks
        .iter()
        .enumerate()
        .map(|(bi, block)| {
            let own = old.get(bi).and_then(|b| b.get("id")).cloned().unwrap_or_else(|| format!("{rid}.{bi}").into());
            let mut block = with_id(own, block);
            for (ei, e) in block.get_mut("efforts").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
                if let Some(id) = ids.get(&(bi, ei)) {
                    *e = with_id(id.as_str().into(), e);
                }
            }
            block
        })
        .collect();
    p.insert("blocks".into(), Value::Array(blocks));
    Value::Object(p)
}

/// What a plan or planned session names: (kind, id) of its activities, locations and plan.
fn named(payload: &Value) -> Vec<(&'static str, &str)> {
    let workouts = payload["workouts"].as_array().into_iter().flatten().flat_map(named);
    let efforts =
        payload["blocks"].as_array().into_iter().flatten().flat_map(|b| b["efforts"].as_array().into_iter().flatten());
    efforts
        .filter_map(|e| Some(("activity", e["activity_id"].as_str()?)))
        .chain(payload["location_id"].as_str().map(|l| ("location", l)))
        .chain(payload["links"]["part_of"]["id"].as_str().map(|p| ("plan", p)))
        .chain(workouts)
        .collect()
}

/// Each planned effort with its (block, effort) place.
fn placed(blocks: &[Value]) -> Vec<((usize, usize), Value)> {
    let efforts = |b: &Value| b["efforts"].as_array().cloned().unwrap_or_default();
    let each = blocks
        .iter()
        .enumerate()
        .flat_map(|(bi, b)| efforts(b).into_iter().enumerate().map(move |(ei, e)| ((bi, ei), e)));
    each.collect()
}

fn part_id(part: &Value) -> Option<String> {
    part["id"].as_str().map(String::from)
}

/// The object with `id` added, unless it has its own.
fn with_id(id: Value, fields: &Value) -> Value {
    let mut out = Map::from_iter([("id".to_string(), id)]);
    out.extend(fields.as_object().cloned().unwrap_or_default());
    Value::Object(out)
}

/// Each metric's value in its code's standard unit, as reads compare it.
fn standard(metrics: Option<&Value>) -> Map<String, Value> {
    let Some(Value::Object(metrics)) = metrics else { return Map::new() };
    metrics
        .iter()
        .filter_map(|(code, m)| {
            let value = json::float(m.get("value")?)?;
            Some((code.clone(), num(value * factor(m["unit"].as_str().unwrap_or(""))).into()))
        })
        .collect()
}

/// What one of a unit is in its dimension's standard unit: kilograms, seconds, metres.
pub fn factor(unit: &str) -> f64 {
    match unit {
        "g" => 0.001,
        "[lb_av]" => 0.453_592_37,
        "min" => 60.0,
        "h" => 3600.0,
        "km" => 1000.0,
        "[mi_i]" => 1609.344,
        _ => 1.0,
    }
}

/// The write as an install one version newer would have made it: of a kind this one doesn't know, at a newer
/// version, or with a field this one doesn't know.
pub fn newer(w: &Write, variant: &str) -> Write {
    let mut w = w.clone();
    match variant {
        "unknown_kind" => {
            w.id += "~meal";
            w.kind = NEW_KIND.0.into();
            w.version = 2;
        }
        "newer_version" => {
            w.id += "~v2";
            w.version = 2;
        }
        _ => {
            w.id += "~extra";
            if let Value::Object(c) = &mut w.content {
                c.insert("x_new_field".into(), 1.into());
            }
            if w.op == Op::Put {
                w.version = 2;
            }
        }
    }
    w
}

/// An activity byobot ships.
fn library_activity(rid: &str) -> bool {
    let library = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/activities");
    library.join(format!("{rid}.json")).is_file()
}
