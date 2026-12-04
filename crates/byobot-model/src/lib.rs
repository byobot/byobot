//! The reference logbook: schema 1's decided semantics (`schema/v1/README.md`) written plainly over a set of
//! writes, without SQLite and sharing no code with the core, so a bug can't hide in both. Only the core's tests use
//! it.
//!
//! * Every write changes one record and names what its author had seen of that record (`prior`), with a hybrid
//!   logical clock above everything the author held.
//! * A record's heads are its writes no other held write had seen. More than one distinct head is a visible
//!   conflict; reads show the head with the highest clock meanwhile.
//! * Undo writes the previous content back, only while the undone writes are the record's heads. Remove is a
//!   retract. Resolving is a write that has seen every head. Logging an id already taken is refused.
//! * Erase wins over everything: the record and every write to it, earlier or later, are gone.
//! * Source revisions are writes keyed by their content; the latest is current, and a deletion hides the one it
//!   names. Workouts seen by several sources are one occurrence, each field from the best source that has it.

pub mod json;
mod sources;
pub mod time;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

pub use json::{canonical, instant_key, merge_patch, num};

/// The kinds a person writes that reads show.
pub const AUTHORED: [&str; 6] = ["activity", "location", "plan", "planned_session", "session", "effort"];
const TIMED: [&str; 2] = ["session", "effort"];
/// A kind a newer install writes, and the version that brought it.
pub const NEW_KIND: (&str, u32) = ("meal", 2);
/// The kind whose version an upgrade raises.
pub const RAISED: &str = "effort";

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
    /// A revision's place among revisions made at one time: the id its store gave it.
    pub order: String,
}

impl Write {
    pub fn record(&self) -> String {
        key(&self.kind, &self.rid)
    }

    fn order(&self) -> (i64, u32, &str, &str) {
        (self.hlc.0, self.hlc.1, &self.replica, &self.id)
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
    /// The current version, or every write held if there is none.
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

    fn clock(&self, at: &str) -> (i64, u32) {
        let wall = time::millis(at).expect("the world writes valid times");
        if wall > self.floor.0 { (wall, 0) } else { (self.floor.0, self.floor.1 + 1) }
    }

    pub fn held(&self, record: &str) -> impl Iterator<Item = &Write> {
        self.by_record.get(record).into_iter().flatten().map(|i| &self.writes[i])
    }

    fn commit(&mut self, at: &str, actor: &str, d: Draft) -> Write {
        let record = key(&d.kind, &d.rid);
        let prior = match d.prior {
            Prior::These(ids) => ids,
            Prior::Read if self.current(&record).is_some() => [self.current(&record).unwrap().id.clone()].into(),
            Prior::Read | Prior::All => self.held(&record).map(|w| w.id.clone()).collect(),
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
            hlc: self.clock(at),
            reverts: d.reverts,
            version: d.version.unwrap_or(if raised { self.version } else { 1 }),
            order: String::new(),
        };
        self.deliver(std::slice::from_ref(&w));
        w
    }

    fn commit_all(&mut self, at: &str, actor: &str, drafts: Vec<Draft>) -> Vec<Write> {
        drafts.into_iter().map(|d| self.commit(at, actor, d)).collect()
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

    /// The record holds a version written by a newer byobot that this one doesn't read.
    fn unread(&self, record: &str) -> bool {
        let versions: Vec<&Write> = self.held(record).filter(|w| matches!(w.op, Op::Put | Op::Retract)).collect();
        let superseded: BTreeSet<&String> = versions.iter().flat_map(|v| &v.prior).collect();
        !self.gone.contains(record) && versions.iter().any(|v| !superseded.contains(&v.id) && !self.understands(v))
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
                let metrics = standard(self.fields(&r).and_then(|f| f.get("metrics")));
                (r, json!({"local_date": day, "metrics": metrics}))
            })
            .collect();
        json!({"records": records, "conflicts": conflicts, "erased": erased, "derived": derived,
               "workouts": self.occurrences()})
    }

    /// Each session and effort's local date, in the offset its time was written in.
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
        if self.unread(record) {
            refused(format!("{record} holds a version written by a newer byobot"))
        } else {
            Ok(())
        }
    }

    /// A planned session names only activities, a location and a plan that exist here or in `pending`.
    fn references(&self, payload: &Value, pending: &BTreeSet<String>) -> Result<()> {
        let efforts = payload["blocks"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|b| b["efforts"].as_array().into_iter().flatten());
        let named = efforts
            .filter_map(|e| Some(("activity", e["activity_id"].as_str()?)))
            .chain(payload["location_id"].as_str().map(|l| ("location", l)))
            .chain(payload["links"]["part_of"]["id"].as_str().map(|p| ("plan", p)));
        for (kind, rid) in named {
            let record = key(kind, rid);
            let library = kind == "activity" && library_activity(rid);
            if !library && self.fields(&record).is_none() && !pending.contains(&record) {
                return refused(format!("no {record}"));
            }
        }
        Ok(())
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
            let mut payload = timed(kind, payload.clone(), at);
            if kind == "planned_session" {
                payload = parts(rid, payload, &[]);
            }
            drafts.push(Draft::new(kind, rid, Op::Put, payload, Prior::Read));
        }
        for d in drafts.iter().filter(|d| d.kind == "planned_session") {
            self.references(&d.content, &seen)?;
        }
        Ok(self.commit_all(at, actor, drafts))
    }

    /// A planned session's new version; blocks and planned efforts without ids keep the old ones (see `parts`).
    pub fn replan(&mut self, at: &str, actor: &str, rid: &str, payload: &Value) -> Result<Write> {
        let record = key("planned_session", rid);
        self.references(payload, &BTreeSet::new())?;
        self.writable(&record)?;
        let old = self.fields(&record).and_then(|f| f["blocks"].as_array()).cloned().unwrap_or_default();
        let payload = parts(rid, payload.clone(), &old);
        Ok(self.commit(at, actor, Draft::new("planned_session", rid, Op::Put, payload, Prior::Read)))
    }

    /// Change a live record by a merge patch over its current version.
    pub fn edit(&mut self, at: &str, actor: &str, kind: &str, rid: &str, patch: &Value) -> Result<Write> {
        let record = key(kind, rid);
        let Some(current) = self.fields(&record) else { return refused(format!("no {record}")) };
        let merged = merge_patch(current, patch);
        if kind == "planned_session" {
            return self.replan(at, actor, rid, &merged);
        }
        self.writable(&record)?;
        Ok(self.commit(at, actor, Draft::new(kind, rid, Op::Put, merged, Prior::Read)))
    }

    pub fn remove(&mut self, at: &str, actor: &str, kind: &str, rid: &str) -> Result<Write> {
        let record = key(kind, rid);
        if self.fields(&record).is_none() {
            return refused(format!("no {record}"));
        }
        self.writable(&record)?;
        Ok(self.commit(at, actor, Draft::new(kind, rid, Op::Retract, Value::Null, Prior::Read)))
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
        Ok(self.commit_all(at, actor, drafts))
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
            Choice::Payload(p) => (Some(timed(kind, p.clone(), at)), None),
        };
        self.writable(&record)?;
        let picked = picked.filter(|p| p.get("_removed").is_none());
        let mut d = match picked {
            Some(p) => Draft::new(kind, rid, Op::Put, p, Prior::These(seen)),
            None => Draft::new(kind, rid, Op::Retract, Value::Null, Prior::These(seen)),
        };
        d.version = version;
        Ok(self.commit(at, actor, d))
    }

    /// Erase a record with every overlay on it; erased again, it takes overlays the first erase hadn't seen.
    pub fn erase(&mut self, at: &str, actor: &str, kind: &str, rid: &str) -> Result<Vec<Write>> {
        if kind == "activity" && !rid.starts_with("x.") {
            return refused("a library activity can't be erased");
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
        Ok(self.commit_all(at, actor, drafts))
    }

    /// Your values over a source record's, merged into earlier corrections; a null takes one back.
    pub fn correct(&mut self, at: &str, actor: &str, target: &Source, patch: &Value) -> Result<Write> {
        let rid = format!("correct:{}", target.rid());
        let before = self.fields(&key("overlay", &rid)).map_or(json!({}), |f| f["fields"].clone());
        let Value::Object(merged) = merge_patch(&before, patch) else { return refused("not an object") };
        let fields: Map<String, Value> = merged.into_iter().filter(|(_, v)| *v != json!({})).collect();
        if fields.is_empty() {
            return refused("nothing left to correct");
        }
        let content = json!({"effect": "correct", "target": target.rid(), "fields": fields});
        self.overlay(at, actor, target, &rid, content)
    }

    /// The source record is the same workout as the session.
    pub fn same_as(&mut self, at: &str, actor: &str, target: &Source, session: &str) -> Result<Write> {
        let rid = format!("same_as:{}", target.rid());
        let content = json!({"effect": "same_as", "target": target.rid(), "with": {"kind": "session", "id": session}});
        self.overlay(at, actor, target, &rid, content)
    }

    fn overlay(&mut self, at: &str, actor: &str, target: &Source, rid: &str, content: Value) -> Result<Write> {
        if self.gone.contains(&key("source_record", &target.rid())) {
            return refused("an erased record takes no overlay");
        }
        Ok(self.commit(at, actor, Draft::new("overlay", rid, Op::Put, content, Prior::Read)))
    }

    pub fn upgrade(&mut self, version: u32) {
        self.version = version;
    }
}

/// A timed record without a time is stamped with when it was written.
fn timed(kind: &str, payload: Value, at: &str) -> Value {
    let Value::Object(mut p) = payload else { return payload };
    if TIMED.contains(&kind) && p.get("time").is_none_or(Value::is_null) {
        p.insert("time".into(), json!({"start": at}));
    }
    Value::Object(p)
}

/// Ids for blocks and planned efforts given without them. A block keeps the id at its position before; a planned
/// effort keeps the one at its position if that's the same activity, else the first of that activity not kept yet,
/// else a new one.
fn parts(rid: &str, payload: Value, old: &[Value]) -> Value {
    let Value::Object(mut p) = payload else { return payload };
    let Some(Value::Array(blocks)) = p.get("blocks").cloned() else { return Value::Object(p) };
    let efforts = |b: &Value| b["efforts"].as_array().cloned().unwrap_or_default();
    let used: BTreeSet<String> =
        old.iter().flat_map(efforts).filter_map(|e| e["id"].as_str().map(String::from)).collect();
    let mut kept: BTreeSet<String> =
        blocks.iter().flat_map(efforts).filter_map(|e| e.get("id").and_then(Value::as_str).map(String::from)).collect();
    let given: Vec<(usize, usize, Value)> = blocks
        .iter()
        .enumerate()
        .flat_map(|(bi, b)| efforts(b).into_iter().enumerate().map(move |(ei, e)| (bi, ei, e)))
        .filter(|(_, _, e)| e.get("id").is_none())
        .collect();
    let mut ids: BTreeMap<(usize, usize), String> = BTreeMap::new();
    for (bi, ei, e) in &given {
        let was = old.get(*bi).map(efforts).unwrap_or_default();
        if let Some(id) =
            was.get(*ei).filter(|w| w.get("activity_id") == e.get("activity_id")).and_then(|w| w["id"].as_str())
            && !kept.contains(id)
        {
            ids.insert((*bi, *ei), id.to_string());
            kept.insert(id.to_string());
        }
    }
    for (bi, ei, e) in &given {
        if ids.contains_key(&(*bi, *ei)) {
            continue;
        }
        let same = old.iter().flat_map(efforts).find(|o| {
            o.get("activity_id") == e.get("activity_id") && o["id"].as_str().is_some_and(|i| !kept.contains(i))
        });
        let id = match same.and_then(|o| o["id"].as_str().map(String::from)) {
            Some(id) => id.to_string(),
            None => {
                let mut n = 1;
                let mut id = format!("{rid}.{bi}.{ei}");
                while used.contains(&id) || kept.contains(&id) {
                    n += 1;
                    id = format!("{rid}.{bi}.{ei}.{n}");
                }
                id
            }
        };
        kept.insert(id.clone());
        ids.insert((*bi, *ei), id);
    }
    let blocks: Vec<Value> = blocks
        .into_iter()
        .enumerate()
        .map(|(bi, block)| {
            let mut out = Map::new();
            let was = old.get(bi).and_then(|b| b.get("id")).cloned();
            out.insert("id".into(), was.unwrap_or_else(|| format!("{rid}.{bi}").into()));
            out.extend(block.as_object().cloned().unwrap_or_default());
            let efforts: Vec<Value> = efforts(&block)
                .into_iter()
                .enumerate()
                .map(|(ei, e)| match ids.get(&(bi, ei)) {
                    Some(id) => {
                        let mut with = Map::from_iter([("id".to_string(), Value::from(id.as_str()))]);
                        with.extend(e.as_object().cloned().unwrap_or_default());
                        Value::Object(with)
                    }
                    None => e,
                })
                .collect();
            out.insert("efforts".into(), Value::Array(efforts));
            Value::Object(out)
        })
        .collect();
    p.insert("blocks".into(), Value::Array(blocks));
    Value::Object(p)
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
        "lb" => 0.453_592_37,
        "min" => 60.0,
        "h" => 3600.0,
        "km" => 1000.0,
        "mi" => 1609.344,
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
