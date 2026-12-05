#![allow(dead_code)]

//! A world of replicas, each a core store shadowed by a model replica that sees the same intents and deliveries, so
//! `expected(name)` is what the decided semantics say that store should show.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use byobot_core::contract::{Contract, REGISTRY};
use byobot_core::error::Error;
use byobot_core::sources;
use byobot_core::store::{Options, Outcome, Store};
use byobot_core::time::Moment;
use byobot_core::writes::{self, New};
use byobot_model::{AUTHORED, Choice, Replica, Source, Write, canonical, instant_key, num, time};
use rusqlite::types::Value as Sql;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub const HUMAN: &str = "human:me";
pub const AGENT: &str = "agent:example-agent";
pub const START: &str = "2026-03-02T09:00:00Z";
/// A value the test and a store's clock or ids both hold.
#[derive(Clone)]
pub struct Shared<T>(Arc<Mutex<T>>);

impl<T: Copy> Shared<T> {
    pub fn new(value: T) -> Shared<T> {
        Shared(Arc::new(Mutex::new(value)))
    }

    pub fn get(&self) -> T {
        *self.0.lock().unwrap()
    }

    pub fn set(&self, value: T) {
        *self.0.lock().unwrap() = value;
    }
}

/// Each new copy `newer` makes of an event gets its own id, marked in the counter's top bits.
pub const VARIANTS: [&str; 3] = ["unknown_kind", "newer_version", "extra_field"];
/// Tables that hold what one device received or noticed, not what the logbook says.
const DEVICE_TABLES: [&str; 4] = ["events", "meta", "clocks", "refused"];
/// Workout metrics and their codes.
const FIELDS: [(&str, &str); 3] =
    [("duration_s", "duration"), ("distance_m", "distance"), ("heart_rate", "heart_rate")];

/// What a person or agent asks of one replica, in schema 1's terms.
#[derive(Debug, Clone)]
pub enum Intent {
    /// (kind, id, payload) records, all or none.
    Log(Vec<(String, String, Value)>),
    Replan(String, Value),
    Edit(String, String, Value),
    Remove(String, String),
    /// Undo a change, by its index in the world.
    Undo(usize),
    Resolve(String, String, Choice),
    Erase(String, String),
    EraseSource(Source),
    Correct(Source, Value),
    Exclude(Source),
    SameAs(Source, String),
}

/// A device clock: true time plus a skew, written in the device's UTC offset; or stopped.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clock {
    pub skew_ms: i64,
    pub offset_minutes: i32,
    pub frozen: Option<i64>,
}

impl Clock {
    fn read(&self, now_ms: i64) -> Moment {
        let ms = self.frozen.unwrap_or(now_ms + self.skew_ms);
        Moment { micros: ms * 1000, offset_minutes: self.offset_minutes }
    }
}

/// One intent or import on one replica: the store's events and the model's writes for it.
#[derive(Debug, Clone)]
pub struct Change {
    pub replica: String,
    pub events: Vec<Value>,
    pub writes: Vec<Write>,
    pub refused: bool,
}

pub struct Rep {
    pub store: Store,
    pub shadow: Replica,
    pub held: BTreeSet<usize>,
    pub clock: Clock,
    pub path: PathBuf,
    at: Shared<Moment>,
    counter: Shared<u64>,
}

pub struct World {
    dir: Scratch,
    pub now_ms: i64,
    pub replicas: BTreeMap<String, Rep>,
    pub changes: Vec<Change>,
    identity: Option<(String, String)>,
    contract: Arc<Contract>,
    /// Stores opened so far, so each gets its own file.
    opened: usize,
}

/// A directory removed when dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Scratch {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("byobot-referee-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    /// The store `name` in this directory, on the device named `name` too.
    pub fn open(&self, name: &str, options: Options) -> Store {
        Store::open(&self.0.join(format!("{name}.db")), Options { device_id: Some(device(name)), ..options }).unwrap()
    }
}

/// A store whose clock stands still at `micros`, in `offset_minutes`.
pub fn at(micros: i64, offset_minutes: i32) -> Options {
    Options { wall: Box::new(move || Moment { micros, offset_minutes }), ..Options::default() }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The device id a test's device name stands for.
pub fn device(name: &str) -> String {
    rid("device", name)
}

/// The id a test's short name stands for: itself for kinds named by slug, else a UUID made from it.
pub fn rid(kind: &str, name: &str) -> String {
    if byobot_core::contract::SLUG_KINDS.contains(&kind) {
        return name.into();
    }
    let ns = Uuid::from_u128(0x6f1d3c52_8a27_4f0e_9b61_2d7c0e5a9f14);
    Uuid::new_v5(&ns, format!("{kind}:{name}").as_bytes()).to_string()
}

/// The contract of an install that knows `version` of efforts, meals and the field a newer effort has.
pub fn upgraded(version: u32) -> Arc<Contract> {
    let mut registry: Value = serde_json::from_str(REGISTRY).unwrap();
    registry["kinds"]["effort"]["version"] = version.into();
    if version >= 2 {
        registry["kinds"]["meal"] = json!({"version": version, "description": "meal"});
    }
    let mut schemas: Vec<Value> =
        byobot_core::contract::SCHEMAS.iter().map(|s| serde_json::from_str(s).unwrap()).collect();
    for s in &mut schemas {
        if s["$id"].as_str().is_some_and(|id| id.ends_with("records.schema.json")) {
            s["$defs"]["effort"]["properties"]["x_new_field"] = json!({"type": "integer"});
        }
    }
    Arc::new(Contract::with_schemas(registry, schemas).unwrap())
}

pub fn ms(text: &str) -> i64 {
    time::millis(text).unwrap_or_else(|| panic!("not a time: {text}"))
}

/// `n` days after 2026-03-01 at `hour:minute`, written in UTC.
pub fn day(n: i64, hour: i64, minute: i64) -> String {
    time::format(((n * 24 + hour) * 60 + minute) * 60_000_000 + ms("2026-03-01T00:00:00Z") * 1000, 0)
}

/// Event ids that sort like the model's: by device id, then by count.
fn device_ids(name: &str, counter: Shared<u64>) -> Box<dyn FnMut() -> String + Send> {
    let prefix: [u8; 10] = Uuid::parse_str(&device(name)).unwrap().as_bytes()[..10].try_into().unwrap();
    Box::new(move || {
        counter.set(counter.get() + 1);
        id_of(prefix, counter.get())
    })
}

fn id_of(prefix: [u8; 10], counter: u64) -> String {
    let mut b = [0u8; 16];
    b[..10].copy_from_slice(&prefix);
    b[10..].copy_from_slice(&counter.to_be_bytes()[2..]);
    Uuid::from_bytes(b).to_string()
}

fn actor_json(actor: &str) -> Value {
    let (kind, id) = actor.split_once(':').unwrap();
    json!({"kind": kind, "id": id})
}

impl Default for World {
    fn default() -> Self {
        World::new()
    }
}

impl World {
    pub fn new() -> World {
        World {
            dir: Scratch::new(),
            now_ms: ms(START),
            replicas: BTreeMap::new(),
            changes: vec![],
            identity: None,
            contract: Contract::shipped(),
            opened: 0,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir.0
    }

    pub fn rep(&mut self, name: &str) -> &mut Rep {
        self.replicas.get_mut(name).unwrap_or_else(|| panic!("no replica {name}"))
    }

    pub fn store(&mut self, name: &str) -> &mut Store {
        &mut self.rep(name).store
    }

    fn open(&mut self, name: &str, contract: Arc<Contract>) -> Rep {
        self.opened += 1;
        let path = self.dir().join(format!("{name}-{}.db", self.opened));
        let at = Shared::new(Clock::default().read(self.now_ms));
        let counter = Shared::new(0);
        let wall = {
            let at = at.clone();
            Box::new(move || at.get())
        };
        let new_id = device_ids(name, counter.clone());
        let options = Options { contract, device_id: Some(device(name)), wall, new_id, ..Options::default() };
        let store = Store::open(&path, options).unwrap();
        let mut rep = Rep {
            store,
            shadow: Replica::new(&device(name)),
            held: BTreeSet::new(),
            clock: Clock::default(),
            path,
            at,
            counter,
        };
        match &self.identity {
            None => self.identity = Some((rep.store.store_id(), hex(&rep.store.store_key()))),
            Some((id, key)) if rep.store.is_empty().unwrap() => rep.store.adopt(id, key).unwrap(),
            Some(_) => {}
        }
        rep
    }

    pub fn replica(&mut self, name: &str) -> &mut Rep {
        let rep = self.open(name, self.contract.clone());
        self.replicas.insert(name.into(), rep);
        self.rep(name)
    }

    pub fn tick(&mut self, seconds: i64) {
        self.now_ms += seconds * 1000;
    }

    pub fn clock(&mut self, name: &str) -> &mut Clock {
        &mut self.rep(name).clock
    }

    /// Read the replica's clock for one write, and move true time on a second.
    fn at(&mut self, name: &str) -> String {
        let now = self.now_ms;
        let rep = self.rep(name);
        let moment = rep.clock.read(now);
        rep.at.set(moment);
        self.tick(1);
        time::format(moment.micros, moment.offset_minutes)
    }

    fn change(&mut self, name: &str, events: Vec<Value>, writes: Vec<Write>, refused: bool) -> usize {
        self.changes.push(Change { replica: name.into(), events, writes, refused });
        let id = self.changes.len() - 1;
        self.rep(name).held.insert(id);
        id
    }

    // -- writes ---------------------------------------------------------------------------------------------

    pub fn author(&mut self, name: &str, intent: Intent) -> usize {
        self.author_as(name, intent, HUMAN)
    }

    /// Apply an intent on a replica, as the store and as the model. A refusal by both is recorded, not raised.
    pub fn author_as(&mut self, name: &str, intent: Intent, actor: &str) -> usize {
        let at = self.at(name);
        let targets = match &intent {
            Intent::Undo(t) => self.changes[*t].clone(),
            _ => Change { replica: String::new(), events: vec![], writes: vec![], refused: false },
        };
        let rep = self.rep(name);
        let model = model_author(&mut rep.shadow, &at, actor, &intent, &targets.writes);
        let core = core_author(&mut rep.store, &actor_json(actor), &intent, &targets.events);
        match (core, model) {
            (Ok(events), Ok(writes)) => self.change(name, events, writes, false),
            (Err(_), Err(_)) => self.change(name, vec![], vec![], true),
            (core, model) => panic!(
                "the store and the model disagree on refusing {intent:?}: store {:?}, model {:?}",
                core.err(),
                model.err()
            ),
        }
    }

    /// Whether both the store and the model refuse the intent.
    pub fn refuses(&mut self, name: &str, intent: Intent) -> bool {
        let c = self.author(name, intent);
        self.changes[c].refused
    }

    /// A connector delivering (type, id, raw) records and the (type, id) it deleted.
    pub fn ingest(
        &mut self,
        name: &str,
        source: &str,
        records: &[(&str, &str, Value)],
        deleted: &[(&str, &str)],
    ) -> usize {
        let at = self.at(name);
        let records: Vec<(String, String, Value)> =
            records.iter().map(|(t, i, r)| (t.to_string(), i.to_string(), r.clone())).collect();
        let deleted: Vec<(String, String)> = deleted.iter().map(|(t, i)| (t.to_string(), i.to_string())).collect();
        let rep = self.rep(name);
        let model = rep.shadow.ingest(&at, source, &records, &deleted);
        let (mut writes, events) = match (model, sources::ingest(&mut rep.store, source, &records, &deleted)) {
            (Ok(writes), Ok(events)) => (writes, events),
            (Err(_), Err(_)) => return self.change(name, vec![], vec![], true),
            (model, core) => panic!("the store and the model disagree on refusing an import: {core:?}, {model:?}"),
        };
        let puts: Vec<&str> = events.iter().filter(|e| e["op"] == "put").filter_map(|e| e["id"].as_str()).collect();
        let revisions = writes.iter().filter(|w| w.op == byobot_model::Op::Revision).count();
        assert_eq!(
            (events.len(), puts.len()),
            (writes.len(), revisions),
            "the store and the model wrote different imports"
        );
        let mut order = puts.into_iter();
        for w in writes.iter_mut().filter(|w| w.op == byobot_model::Op::Revision) {
            *w = rep.shadow.stamp(&w.id, order.next().unwrap());
        }
        self.change(name, events, writes, false)
    }

    /// The change as an install one version newer would have written it, held nowhere until delivered.
    pub fn newer(&mut self, change: usize, variant: &str) -> usize {
        let c = self.changes[change].clone();
        let mark = (1u64 << 47) | ((VARIANTS.iter().position(|v| *v == variant).unwrap() as u64) << 44);
        let events = c
            .events
            .iter()
            .map(|e| {
                let mut e = e.clone();
                let mut b = *Uuid::parse_str(e["id"].as_str().unwrap()).unwrap().as_bytes();
                let n = u64::from_be_bytes([0, 0, b[10], b[11], b[12], b[13], b[14], b[15]]) | mark;
                b[10..].copy_from_slice(&n.to_be_bytes()[2..]);
                e["id"] = Uuid::from_bytes(b).to_string().into();
                if e["op"] == "put" {
                    e["kind_version"] = 2.into();
                }
                match variant {
                    "unknown_kind" => e["record"]["kind"] = "meal".into(),
                    "extra_field" => e["payload"]["x_new_field"] = 1.into(),
                    _ => {}
                }
                e
            })
            .collect();
        let writes = c.writes.iter().map(|w| byobot_model::newer(w, variant)).collect();
        self.changes.push(Change { replica: c.replica, events, writes, refused: false });
        self.changes.len() - 1
    }

    /// The replica as an install that knows `version` of efforts, meals and the field a newer effort has.
    pub fn upgrade(&mut self, name: &str, version: u32) {
        let rep = self.rep(name);
        let at = rep.at.clone();
        let options = Options {
            contract: upgraded(version),
            device_id: Some(device(name)),
            wall: Box::new(move || at.get()),
            new_id: device_ids(name, rep.counter.clone()),
            ..Options::default()
        };
        rep.store = Store::open(&rep.path, options).unwrap();
        rep.shadow.upgrade(version);
    }

    /// A store opened beside the world's replicas, of the same logbook, held by no replica.
    pub fn fresh(&mut self, name: &str) -> Store {
        self.open(name, self.contract.clone()).store
    }

    /// The same, opened by an install that knows `version` of efforts.
    pub fn fresh_upgraded(&mut self, name: &str, version: u32) -> Store {
        self.open(name, upgraded(version)).store
    }

    /// Every byte a replica keeps on disk, and its export.
    pub fn held_bytes(&mut self, name: &str) -> Vec<u8> {
        let rep = self.rep(name);
        let mut out = vec![];
        for suffix in ["", "-wal", "-shm"] {
            out.extend(std::fs::read(format!("{}{suffix}", rep.path.display())).unwrap_or_default());
        }
        out.extend(rep.store.export().unwrap().concat().into_bytes());
        out
    }

    // -- sync -----------------------------------------------------------------------------------------------

    /// Deliver changes to a replica; the store's and the model's outcomes must agree.
    pub fn deliver(&mut self, name: &str, changes: &[usize]) -> Vec<&'static str> {
        let events: Vec<Value> = changes.iter().flat_map(|c| self.changes[*c].events.clone()).collect();
        let writes: Vec<Write> = changes.iter().flat_map(|c| self.changes[*c].writes.clone()).collect();
        let rep = self.rep(name);
        let outcomes: Vec<&str> =
            rep.store.accept_many(&events).unwrap().into_iter().map(|(o, _)| o.as_str()).collect();
        let expected: Vec<&str> = rep.shadow.deliver(&writes).into_iter().map(model_outcome).collect();
        assert_eq!(outcomes, expected, "the store and the model disagree on delivering to {name}");
        rep.held.extend(changes);
        outcomes
    }

    pub fn missing(&self, src: &str, dst: &str) -> Vec<usize> {
        let have = &self.replicas[dst].held;
        self.replicas[src].held.iter().copied().filter(|c| !have.contains(c)).collect()
    }

    pub fn sync(&mut self, src: &str, dst: &str) -> Vec<&'static str> {
        let missing = self.missing(src, dst);
        self.deliver(dst, &missing)
    }

    /// Every replica named gets every change the others hold.
    pub fn both_ways(&mut self, names: &[&str]) {
        for _ in 0..2 {
            for a in names {
                for b in names {
                    if a != b {
                        self.sync(a, b);
                    }
                }
            }
        }
    }

    // -- backup ---------------------------------------------------------------------------------------------

    pub fn export(&mut self, name: &str) -> Backup {
        let rep = self.rep(name);
        Backup {
            lines: rep.store.export().unwrap(),
            writes: rep.shadow.writes().cloned().collect(),
            held: rep.held.clone(),
        }
    }

    /// A new install of `name` restored from a backup, on the same device.
    pub fn restore(&mut self, name: &str, backup: &Backup) {
        let mut rep = self.open(name, self.contract.clone());
        rep.store.restore(backup.lines.iter().map(String::as_str)).unwrap();
        let mut prefix = [0u8; 10];
        prefix[..name.len()].copy_from_slice(name.as_bytes());
        let own = rep.store.events(0).unwrap().into_iter().filter_map(|e| {
            let b = *Uuid::parse_str(e["id"].as_str()?).ok()?.as_bytes();
            (b[..10] == prefix && b[10] & 0x80 == 0)
                .then(|| u64::from_be_bytes([0, 0, b[10], b[11], b[12], b[13], b[14], b[15]]))
        });
        rep.counter.set(own.max().unwrap_or(0));
        rep.shadow = Replica::restore(&device(name), &backup.writes);
        rep.held = backup.held.clone();
        self.replicas.insert(name.into(), rep);
    }

    // -- reads ----------------------------------------------------------------------------------------------

    pub fn rebuild(&mut self, name: &str) {
        self.store(name).rebuild().unwrap();
    }

    pub fn expected(&self, name: &str) -> Value {
        self.replicas[name].shadow.snapshot()
    }

    pub fn snapshot(&self, name: &str) -> Value {
        snapshot(&self.replicas[name].store)
    }

    /// The store shows what the model says it should.
    #[track_caller]
    pub fn check(&self, name: &str) {
        assert_same(&self.snapshot(name), &self.expected(name), name);
    }

    pub fn check_all(&self) {
        for name in self.replicas.keys() {
            self.check(name);
        }
    }

    /// Every row of every table, by table, as text.
    pub fn tables(&self, name: &str) -> BTreeMap<String, Vec<String>> {
        tables(&self.replicas[name].store)
    }

    /// Every table the logbook decides, which replicas holding the same events must agree on.
    pub fn derived(&self, name: &str) -> BTreeMap<String, Vec<String>> {
        let mut all = self.tables(name);
        all.retain(|t, _| !DEVICE_TABLES.contains(&t.as_str()));
        all
    }

    pub fn source_history(&self, name: &str, source: &str, source_id: &str) -> Vec<Value> {
        let store = &self.replicas[name].store;
        ["sleep", "recovery", "cycle", "workout", "quantity_sample", "category_sample"]
            .iter()
            .flat_map(|t| {
                let rid = sources::record_id(store, source, t, source_id).unwrap();
                sources::history(store, &rid).unwrap()
            })
            .map(|e| e["payload"]["raw"].clone())
            .collect()
    }

    pub fn log_digest(&self, name: &str) -> Vec<String> {
        let store = &self.replicas[name].store;
        let mut out: Vec<String> = store
            .events(0)
            .unwrap()
            .iter()
            .map(|e| {
                let actor = format!("{}:{}", text(&e["actor"]["kind"]), text(&e["actor"]["id"]));
                canonical(&json!([e["record"]["kind"], e["record"]["id"], e["op"], actor, e["payload"]]))
            })
            .collect();
        out.sort();
        out
    }
}

pub struct Backup {
    pub lines: Vec<String>,
    pub writes: Vec<Write>,
    pub held: BTreeSet<usize>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn model_outcome(o: byobot_model::Outcome) -> &'static str {
    match o {
        byobot_model::Outcome::Accepted => Outcome::Accepted.as_str(),
        byobot_model::Outcome::StoredUnprojected => Outcome::StoredUnprojected.as_str(),
        byobot_model::Outcome::Duplicate => Outcome::Duplicate.as_str(),
        byobot_model::Outcome::Rejected => Outcome::Rejected.as_str(),
    }
}

fn model_author(
    m: &mut Replica,
    at: &str,
    actor: &str,
    intent: &Intent,
    targets: &[Write],
) -> Result<Vec<Write>, String> {
    let r = match intent {
        Intent::Log(records) => m.log(at, actor, records),
        Intent::Replan(rid, payload) => m.replan(at, actor, rid, payload).map(|w| vec![w]),
        Intent::Edit(kind, rid, patch) => m.edit(at, actor, kind, rid, patch).map(|w| vec![w]),
        Intent::Remove(kind, rid) => m.remove(at, actor, kind, rid).map(|w| vec![w]),
        Intent::Undo(_) => m.undo(at, actor, targets),
        Intent::Resolve(kind, rid, choice) => m.resolve(at, actor, kind, rid, choice).map(|w| vec![w]),
        Intent::Erase(kind, rid) => m.erase(at, actor, kind, rid),
        Intent::EraseSource(s) => {
            m.erase(at, actor, "source_record", &format!("{}:{}:{}", s.source, s.source_type, s.source_id))
        }
        Intent::Correct(s, patch) => m.correct(at, actor, s, patch).map(|w| vec![w]),
        Intent::Exclude(s) => m.exclude(at, actor, s).map(|w| vec![w]),
        Intent::SameAs(s, session) => m.same_as(at, actor, s, session).map(|w| vec![w]),
    };
    r.map_err(|e| e.0)
}

fn core_author(store: &mut Store, actor: &Value, intent: &Intent, targets: &[Value]) -> Result<Vec<Value>, Error> {
    let source = |store: &Store, s: &Source| sources::record_id(store, &s.source, &s.source_type, &s.source_id);
    match intent {
        Intent::Log(records) => {
            let records: Vec<New> = records
                .iter()
                .map(|(kind, id, payload)| New { kind: kind.clone(), id: Some(id.clone()), payload: payload.clone() })
                .collect();
            writes::log(store, actor, &records)
        }
        Intent::Replan(rid, payload) => writes::replan(store, actor, rid, payload.clone()).map(|e| vec![e]),
        Intent::Edit(kind, rid, patch) => writes::edit(store, actor, kind, rid, patch).map(|e| vec![e]),
        Intent::Remove(kind, rid) => writes::remove(store, actor, kind, rid, None).map(|e| vec![e]),
        Intent::Undo(_) => {
            let last = targets.last().ok_or_else(|| Error::NotFound("nothing to undo".into()))?;
            writes::undo(store, actor, last["id"].as_str().unwrap())
        }
        Intent::Resolve(kind, rid, choice) => {
            let rid = &if kind == "overlay" { overlay_id(store, rid)? } else { rid.clone() };
            let choice = match choice {
                Choice::Remove => json!("remove"),
                Choice::Payload(p) if p.get("_removed").is_some() => json!("remove"),
                Choice::Payload(p) => p.clone(),
                Choice::Version(i) => {
                    let found = store.conflicts(kind, rid)?;
                    let Some((_, versions)) = found.first() else {
                        return Err(Error::NotFound(format!("{kind} {rid} has no conflict")));
                    };
                    let mut by_version: BTreeMap<String, String> = BTreeMap::new();
                    for v in versions {
                        by_version.entry(canonical(&shown(v))).or_insert_with(|| text(&v["id"]));
                    }
                    let ids: Vec<&String> = by_version.values().collect();
                    json!(ids[i % ids.len()])
                }
            };
            let found = store.conflicts(kind, rid)?;
            let seen: Value = found.iter().flat_map(|(_, versions)| versions.iter().map(|v| v["id"].clone())).collect();
            writes::resolve(store, actor, kind, rid, &choice, &seen).map(|e| vec![e])
        }
        Intent::Erase(kind, rid) => writes::erase(store, actor, kind, rid, false),
        Intent::EraseSource(s) => {
            let rid = source(store, s)?;
            writes::erase(store, actor, "source_record", &rid, false)
        }
        Intent::Correct(s, patch) => {
            let rid = source(store, s)?;
            writes::correct(store, actor, &rid, patch.as_object().unwrap()).map(|e| vec![e])
        }
        Intent::Exclude(s) => {
            let rid = source(store, s)?;
            writes::exclude(store, actor, &rid, None).map(|e| vec![e])
        }
        Intent::SameAs(s, session) => {
            let rid = source(store, s)?;
            writes::same_as(store, actor, &rid, "session", session).map(|e| vec![e])
        }
    }
}

/// The store's id for the overlay the model names `{effect}:{source}:{type}:{id}`, derived as the contract says.
fn overlay_id(store: &Store, named: &str) -> Result<String, Error> {
    let [effect, source, source_type, source_id] = named.splitn(4, ':').collect::<Vec<_>>()[..] else {
        panic!("not an overlay the model names: {named}")
    };
    let target = sources::record_id(store, source, source_type, source_id)?;
    Ok(store.contract.derived("overlay", &json!([effect, "source_record", target])).unwrap())
}

/// The version a conflict shows: the payload, or a mark that the record was removed.
fn shown(event: &Value) -> Value {
    if event["op"] == "put" { event["payload"].clone() } else { json!({"_removed": true}) }
}

fn sql_text(v: &Sql) -> Value {
    match v {
        Sql::Null => Value::Null,
        Sql::Integer(i) => (*i).into(),
        Sql::Real(f) => json!(f),
        Sql::Text(t) => t.as_str().into(),
        Sql::Blob(b) => hex(b).into(),
    }
}

fn rows(store: &Store, sql: &str, args: &[Sql]) -> Vec<Vec<Value>> {
    store.rows(sql, args).unwrap().into_iter().map(|r| r.iter().map(|(_, v)| sql_text(v)).collect()).collect()
}

/// What an agent could learn from a store, in the model's shape.
pub fn snapshot(store: &Store) -> Value {
    let shown_kind =
        |kind: &str| AUTHORED.contains(&kind) || (kind == "meal" && store.contract.version("meal").is_some());
    let mut records = Map::new();
    for (r, e) in store.records("").unwrap() {
        if shown_kind(&r.kind) {
            let by = format!("{}:{}", text(&e["actor"]["kind"]), text(&e["actor"]["id"]));
            records.insert(
                format!("{}/{}", r.kind, r.id),
                json!({"fields": e["payload"], "by": by, "on": e["device_id"]}),
            );
        }
    }
    let (mut conflicts, mut overlay_conflicts) = (Map::new(), 0);
    for (r, versions) in store.conflicts("", "").unwrap() {
        overlay_conflicts += usize::from(r.kind == "overlay");
        if shown_kind(&r.kind) {
            let unique: BTreeMap<String, Value> = versions.iter().map(|v| (canonical(&shown(v)), shown(v))).collect();
            conflicts.insert(format!("{}/{}", r.kind, r.id), Value::Array(unique.into_values().collect()));
        }
    }
    let erased: Vec<String> = store
        .erased()
        .unwrap()
        .into_iter()
        .filter(|(k, _)| AUTHORED.contains(&k.as_str()))
        .map(|(k, i)| format!("{k}/{i}"))
        .collect();
    let mut derived = Map::new();
    for (kind, table) in [("session", "sessions"), ("effort", "efforts")] {
        for row in rows(store, &format!("SELECT id, local_date FROM {table}"), &[]) {
            derived.insert(format!("{kind}/{}", text(&row[0])), json!({"local_date": row[1], "metrics": {}}));
        }
    }
    for row in rows(store, "SELECT id, local_date, code, std_value FROM observations WHERE source IS NULL", &[]) {
        let mut metrics = Map::new();
        if !row[3].is_null() {
            metrics.insert(text(&row[2]), num(row[3].as_f64().unwrap()).into());
        }
        derived.insert(format!("observation/{}", text(&row[0])), json!({"local_date": row[1], "metrics": metrics}));
    }
    let sql = "SELECT owner_kind, owner_id, code, std_value FROM metrics WHERE owner_kind IN ('session', 'effort') \
               AND part_id = '' AND std_value IS NOT NULL";
    for row in rows(store, sql, &[]) {
        let k = format!("{}/{}", text(&row[0]), text(&row[1]));
        let entry = derived.entry(k).or_insert_with(|| json!({"metrics": {}}));
        entry["metrics"][text(&row[2])] = num(row[3].as_f64().unwrap()).into();
    }
    json!({"records": records, "conflicts": conflicts, "overlay_conflicts": overlay_conflicts, "erased": erased,
        "derived": derived, "workouts": workouts(store)})
}

/// Workouts with the provenance of each metric: you, or the source it came from.
pub fn workouts(store: &Store) -> Vec<Value> {
    let mut out = vec![];
    for o in rows(store, "SELECT id, started_at, ended_at FROM workouts", &[]) {
        let (mut got, mut by) = (Map::new(), Map::new());
        let sql = "SELECT m.code, m.std_value, m.from_kind, m.overlay_id, s.source FROM workout_metrics m \
                   LEFT JOIN source_records s ON s.id = m.from_id WHERE m.workout_id = ?";
        let metrics: BTreeMap<String, Vec<Value>> =
            rows(store, sql, &[Sql::Text(text(&o[0]))]).into_iter().map(|r| (text(&r[0]), r)).collect();
        for (name, code) in FIELDS {
            if let Some(r) = metrics.get(code).filter(|r| !r[1].is_null()) {
                got.insert(name.into(), num(r[1].as_f64().unwrap()).into());
                let you = r[2] == "session" || !(r[3].is_null() || r[3] == "");
                by.insert(name.into(), if you { "you".into() } else { r[4].clone() });
            }
        }
        let start = text(&o[1]);
        let end = if o[2].is_null() { start.clone() } else { text(&o[2]) };
        let key = |t: &str| instant_key(t).unwrap_or_else(|| t.to_string());
        out.push(json!({"start": key(&start), "end": key(&end), "metrics": got, "provenance": by}));
    }
    out.sort_by_cached_key(canonical);
    out
}

pub fn tables(store: &Store) -> BTreeMap<String, Vec<String>> {
    let names = rows(store, "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name", &[]);
    names
        .into_iter()
        .map(|n| {
            let name = text(&n[0]);
            let mut all: Vec<String> =
                rows(store, &format!("SELECT * FROM \"{name}\""), &[]).iter().map(|r| canonical(&json!(r))).collect();
            all.sort();
            (name, all)
        })
        .collect()
}

/// Both snapshots alike, section by section, with readable differences.
#[track_caller]
pub fn assert_same(got: &Value, want: &Value, what: &str) {
    let mut out = vec![];
    for section in ["records", "conflicts", "overlay_conflicts", "erased", "derived", "workouts"] {
        let (x, y) = (&got[section], &want[section]);
        match (x.as_object(), y.as_object()) {
            (Some(x), Some(y)) => {
                let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
                for k in keys {
                    let (a, b) = (x.get(k).map(canonical), y.get(k).map(canonical));
                    if a != b {
                        out.push(format!("{section} {k}: {a:?} != {b:?}"));
                    }
                }
            }
            _ if canonical(x) != canonical(y) => out.push(format!("{section}: {} != {}", canonical(x), canonical(y))),
            _ => {}
        }
    }
    assert!(out.is_empty(), "{what}: the store and the model differ:\n{}", out.join("\n"));
}
