//! What a relay device, such as a phone, may write into the byobot logbook, and the plan it reads back. Every
//! transport uses these (today only the hub), so a second one would follow the same rules.

use std::sync::OnceLock;

use regex::Regex;
use rusqlite::ToSql;
use serde_json::{Map, Value, json};

use crate::contract::{self, sync_errors};
use crate::iso;
use crate::library::Library;
use crate::num::{Num, same};
use crate::sources;
use crate::store::{Error, MAX_REJECTIONS, Result, Store};
use crate::wall::civil;

pub const MAX_BATCH: usize = 2000;
const NAMED_KINDS: [&str; 2] = ["location", "setting"]; // kinds a phone writes under an id it picks, not a fresh UUID
const CONNECTOR_KINDS: [&str; 1] = ["source_record"]; // a phone writes any other kind; an unknown one is kept for later
const OUTCOMES: [&str; 4] = ["accepted", "duplicate", "stored_unprojected", "rejected"];
const PLAN_SETTINGS: [&str; 3] = ["equipment", "current_location", "home_zone"];
const HISTORY_DAYS: i64 = 60;

/// Who a relay writes as: it logs the person's training and doesn't get to name another actor.
pub fn person() -> Value {
    json!({"kind": "human", "id": "me"})
}

fn event_id(id: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            let common = contract::shipped_schema("common.schema.json");
            Regex::new(common["$defs"]["id"]["pattern"].as_str().expect("the id pattern")).expect("a valid pattern")
        })
        .is_match(id)
}

/// The kind version an app must know to change a record on top of this event; None when this byobot can't read it.
fn needs(store: &Store, event: &Value) -> Option<Num> {
    if event["op"] != "put" {
        return Some(Num::Int(1.into()));
    }
    store.contract.understands(event).then(|| Num::from_value(&event["kind_version"])).flatten()
}

/// Whether a pushed put names as prev a version its app doesn't know, whose fields the app would drop.
fn too_new(store: &Store, event: &Value, kind_versions: &Map<String, Value>) -> Result<bool> {
    let Some(prev) = event.get("prev").and_then(Value::as_array).filter(|_| event["op"] == "put") else {
        return Ok(false);
    };
    let kind = event["record"]["kind"].as_str().unwrap_or_default();
    let known = kind_versions.get(kind).and_then(Num::from_value).unwrap_or(Num::Int(1.into()));
    for p in prev.iter().filter_map(Value::as_str) {
        if let Some(held) = store.event(p)?
            && same(&held["record"], &event["record"])
            && needs(store, &held).is_none_or(|n| n > known)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Accept a device's events one by one, in order. Retrying an event already accepted is harmless.
///
/// `device_id` and `actor` are the authenticated device's. An event that names another device or actor, or writes a
/// record only a connector writes, is rejected and not written. A kind this byobot doesn't know is stored,
/// unprojected, for a newer one. So is a put on top of a version newer than `kind_versions`, the app's kind versions
/// (all 1 when it sends none). A busy store stops the push with [`Error::Busy`], holding the events settled before.
pub fn accept_events(
    store: &mut Store,
    device_id: &str,
    events: &[Value],
    actor: &Value,
    kind_versions: &Map<String, Value>,
) -> Result<Vec<Value>> {
    let mut results = vec![];
    for (i, event) in events.iter().enumerate() {
        // an event and its refusal, or the end of an earlier one, commit together
        let settled = store.transaction(|s| {
            let (outcome, reason) = settle(s, device_id, event, actor, kind_versions)?;
            let id = event.get("id").cloned().unwrap_or(Value::Null);
            if let Some(id) = id.as_str().filter(|id| event_id(id)) {
                let refused = (outcome == "rejected").then(|| reason.clone());
                s.note_rejections(device_id, &[(id.into(), refused)])?;
            }
            let mut result = json!({"index": i, "id": id, "status": outcome});
            if !reason.is_empty() {
                result["reason"] = reason.into();
            }
            Ok(result)
        });
        match settled {
            Ok(result) => results.push(result),
            Err(e) if e.busy() => return Err(Error::Busy(results)),
            Err(e) => return Err(e),
        }
    }
    Ok(results)
}

/// What became of one pushed event, and why when it was refused.
fn settle(
    store: &mut Store,
    device_id: &str,
    event: &Value,
    actor: &Value,
    kind_versions: &Map<String, Value>,
) -> Result<(&'static str, String)> {
    let text = |path: &str| event.pointer(path).and_then(Value::as_str);
    let (Some(id), Some(kind), Some(rid)) = (text("/id"), text("/record/kind"), text("/record/id")) else {
        return Ok(("rejected", "not an event".into()));
    };
    let reason = if text("/device_id") != Some(device_id) {
        "events must be authored by the paired device that pushes them"
    } else if !event.get("actor").is_some_and(|a| same(a, actor)) {
        "events must be authored by the paired device's user"
    } else if CONNECTOR_KINDS.contains(&kind) || event["op"] == "erase" || event.get("redacted_by").is_some() {
        "a phone writes only what a person writes"
    } else if too_new(store, event, kind_versions)? {
        "a newer byobot wrote this record; update the app to change it"
    } else if event["op"] == "put" && store.event(id)?.is_none() && store.record(kind, rid)?.is_some_and(|r| r.erased) {
        "this id was erased; choose another"
    } else {
        let (outcome, reason) = store.accept(event)?;
        return Ok((outcome.as_str(), reason));
    };
    Ok(("rejected", reason.into()))
}

/// An events request ({events, kind_versions}) from a device, and its answer: a result per event and the counts.
pub fn push_events(store: &mut Store, device_id: &str, body: &Value, actor: &Value) -> Result<Value> {
    let Some(events) = body.get("events").and_then(Value::as_array).filter(|e| e.len() <= MAX_BATCH) else {
        return Err(Error::Invalid(format!("send {{events: [...]}} with at most {MAX_BATCH} events")));
    };
    let kind_versions = body.get("kind_versions").cloned().unwrap_or_else(|| json!({}));
    if !sync_errors("kind_versions", &kind_versions).is_empty() {
        return Err(Error::Invalid("kind_versions must map each kind to the version the app knows".into()));
    }
    let known = kind_versions.as_object().cloned().unwrap_or_default();
    let results = accept_events(store, device_id, events, actor, &known)?;
    let mut answer = json!({"results": results});
    for outcome in OUTCOMES {
        answer[outcome] = results.iter().filter(|r| r["status"] == outcome).count().into();
    }
    Ok(answer)
}

/// A samples request ({samples, deleted}): Apple Health's samples as source records, all or none per source.
pub fn accept_samples(store: &mut Store, body: &Value) -> Result<Value> {
    let empty = json!([]);
    let list = |k: &str| body.as_object().and_then(|b| b.get(k).unwrap_or(&empty).as_array());
    let (Some(samples), Some(deleted)) = (list("samples"), list("deleted")) else {
        return Err(Error::Invalid(format!("send {{samples: [...], deleted: [...]}} with at most {MAX_BATCH} in all")));
    };
    if samples.len() + deleted.len() > MAX_BATCH {
        return Err(Error::Invalid(format!("send {{samples: [...], deleted: [...]}} with at most {MAX_BATCH} in all")));
    }
    if samples.iter().chain(deleted).any(|s| !s.is_object() || s["source"] != "apple_health") {
        return Err(Error::Invalid("a phone sends only apple_health samples".into()));
    }
    let written = sources::ingest_samples(store, samples, deleted)?;
    let by_source: Map<String, Value> = written.iter().map(|(s, e)| (s.clone(), e.len().into())).collect();
    Ok(json!({"written": written.iter().map(|(_, e)| e.len()).sum::<usize>(), "by_source": by_source}))
}

// -- what a relay reads --------------------------------------------------------

/// Everything the phone needs to run the sessions scheduled from `start` to `end` (inclusive).
///
/// Activities (yours, and the library's that the rest names, with an empty prev; the app ships the library),
/// locations, the settings a workout reads, plans, planned sessions, and what was logged: the sessions against the
/// planned ones, those of the `HISTORY_DAYS` before `start` through `end`, and those holding the last two times each
/// activity was done at each location, all with their efforts, and efforts logged outside a session in those days.
///
/// Beside them: the removed records a phone would name by an id it picks, so it picks another or names the removal
/// as prev; this store's id and clock, the erased records a phone may hold, its kind versions, and for `device_id`
/// the latest of its events held and the ones refused.
pub fn plan_window(store: &Store, start: &str, end: &str, device_id: Option<&str>) -> Result<Value> {
    store.snapshot(|store| {
        let planned = ids(
            store,
            "SELECT id FROM planned_sessions WHERE scheduled_on >= ? AND scheduled_on <= ? ORDER BY scheduled_on, name, id",
            &[&start, &end],
        )?;
        let window = json!(planned).to_string();
        let plans = ids(
            store,
            "SELECT id FROM plans WHERE id IN (SELECT plan_id FROM planned_sessions WHERE id IN \
             (SELECT value FROM json_each(?))) OR (starts_on <= ? AND (ends_on IS NULL OR ends_on >= ?)) \
             ORDER BY starts_on, id",
            &[&window, &end, &start],
        )?;
        let since = since(start);
        let recent = json!(recent_efforts(store)?).to_string();
        let sessions = ids(
            store,
            "SELECT id FROM sessions WHERE planned_session_id IN (SELECT value FROM json_each(?)) \
             OR (local_date >= ? AND local_date <= ?) \
             OR id IN (SELECT session_id FROM efforts WHERE id IN (SELECT value FROM json_each(?))) \
             ORDER BY start_ms, id",
            &[&window, &since, &end, &recent],
        )?;
        let efforts = ids(
            store,
            "SELECT id FROM efforts WHERE planned_session_id IN (SELECT value FROM json_each(?)) \
             OR session_id IN (SELECT value FROM json_each(?)) \
             OR (session_id IS NULL AND local_date >= ? AND local_date <= ?) \
             OR id IN (SELECT value FROM json_each(?)) ORDER BY start_ms, id",
            &[&window, &json!(sessions).to_string(), &since, &end, &recent],
        )?;
        let mut activities = vec![];
        for (id, source) in activity_rows(store, &window, &json!(efforts).to_string())? {
            if source == "store" {
                activities.extend(entries(store, "activity", &[id])?);
            } else {
                let payload = Library::shipped().by_id().get(&id).cloned().unwrap_or_default();
                let version = store.contract.version("activity").map_or(Value::Null, Num::to_value);
                activities.push(json!({"id": id, "payload": payload, "prev": [], "kind_version": version, "library": true}));
            }
        }
        let locations = ids(store, "SELECT id FROM locations ORDER BY name, id", &[])?;
        let settings: Vec<String> = PLAN_SETTINGS.iter().map(|s| s.to_string()).collect();
        let mut out = json!({
            "from": start, "to": end, "since": since, "activities": activities,
            "locations": entries(store, "location", &locations)?, "settings": entries(store, "setting", &settings)?,
            "plans": entries(store, "plan", &plans)?, "planned_sessions": entries(store, "planned_session", &planned)?,
            "sessions": entries(store, "session", &sessions)?, "efforts": entries(store, "effort", &efforts)?,
            "removed": removed(store)?,
        });
        let Value::Object(fields) = &mut out else { unreachable!("an object") };
        fields.extend(device_state(store, device_id)?);
        Ok(out)
    })
}

fn ids(store: &Store, sql: &str, params: &[&dyn ToSql]) -> Result<Vec<String>> {
    let mut stmt = store.conn().prepare(sql)?;
    let rows = stmt.query_map(params, |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn activity_rows(store: &Store, window: &str, efforts: &str) -> Result<Vec<(String, String)>> {
    let mut stmt = store.conn().prepare(
        "SELECT id, source FROM activities WHERE source = 'store' OR id IN (SELECT activity_id FROM planned_efforts \
         WHERE planned_session_id IN (SELECT value FROM json_each(?)) UNION SELECT activity_id FROM efforts WHERE id \
         IN (SELECT value FROM json_each(?))) ORDER BY id",
    )?;
    let rows = stmt.query_map([window, efforts], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// A live record as the phone keeps it: its payload, and the version a change to it names as prev. In a conflict,
/// every current version too, so the phone can show them and resolve it.
fn entry(store: &Store, kind: &str, rid: &str) -> Result<Option<Value>> {
    let Some(found) = store.record(kind, rid)?.filter(|r| r.live) else { return Ok(None) };
    let Some(event) = store.event(found.current.as_deref().unwrap_or_default())? else { return Ok(None) };
    let mut entry = json!({"id": rid, "payload": event["payload"], "prev": [event["id"]],
                           "kind_version": event["kind_version"]});
    if found.conflict {
        let heads = found.heads.iter().filter_map(|h| store.event(h).transpose()).collect::<Result<Vec<_>>>()?;
        entry["conflict"] = true.into();
        entry["versions"] = heads.iter().map(version).collect();
    }
    Ok(Some(entry))
}

fn version(event: &Value) -> Value {
    let mut v = json!({"event_id": event["id"]});
    if event["op"] == "put" {
        v["payload"] = event["payload"].clone();
    }
    v["actor"] = event["actor"].clone();
    v["ts"] = event["ts"].clone();
    v
}

fn entries(store: &Store, kind: &str, ids: &[String]) -> Result<Vec<Value>> {
    ids.iter().filter_map(|rid| entry(store, kind, rid).transpose()).collect()
}

fn removed(store: &Store) -> Result<Vec<Value>> {
    let mut stmt = store.conn().prepare(
        "SELECT kind, id, heads FROM records WHERE live = 0 AND erased = 0 AND heads != '[]' \
         AND kind IN (SELECT value FROM json_each(?)) ORDER BY kind, id",
    )?;
    let rows = stmt.query_map([json!(NAMED_KINDS).to_string()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    rows.map(|r| {
        let (kind, id, heads) = r?;
        let prev: Value = serde_json::from_str(&heads).map_err(|_| Error::Store("unreadable heads".into()))?;
        Ok(json!({"kind": kind, "id": id, "prev": prev}))
    })
    .collect()
}

/// The first day of logged history the plan carries.
fn since(start: &str) -> String {
    let Some(day) = iso::date_of(start).map(|d| civil(d - HISTORY_DAYS)).filter(|(y, _, _)| *y >= 1) else {
        return start.to_string();
    };
    format!("{:04}-{:02}-{:02}", day.0, day.1, day.2)
}

fn device_state(store: &Store, device_id: Option<&str>) -> Result<Map<String, Value>> {
    let received = device_id.map(|d| store.received(d)).transpose()?.flatten();
    let erased: Vec<Value> = store
        .erased()?
        .into_iter()
        .filter(|(k, _)| !CONNECTOR_KINDS.contains(&k.as_str()))
        .map(|(kind, id)| json!({"kind": kind, "id": id}))
        .collect();
    let rejected = match device_id {
        Some(d) => store
            .rejections(d, MAX_REJECTIONS)?
            .into_iter()
            .map(|(id, reason)| json!({"id": id, "reason": reason}))
            .collect(),
        None => vec![],
    };
    let kind_versions: Map<String, Value> =
        store.contract.kind_versions().iter().map(|(k, v)| (k.clone(), v.to_value())).collect();
    let received = match (device_id, received) {
        (Some(d), Some(r)) => json!({d: r}),
        _ => json!({}),
    };
    let Value::Object(state) = json!({
        "store_id": store.store_id(), "hlc": store.hlc(), "erased": erased, "kind_versions": kind_versions,
        "received": received, "rejected": rejected,
    }) else {
        unreachable!("an object")
    };
    Ok(state)
}

/// Efforts from the last two occasions each activity was done, per location.
fn recent_efforts(store: &Store) -> Result<Vec<String>> {
    ids(
        store,
        "WITH done AS (
           SELECT e.id, e.activity_id, e.start_ms, coalesce(e.location_id, s.location_id, '') AS location_id,
                  coalesce(e.session_id, e.local_date) AS occasion
           FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id),
         occasions AS (
           SELECT activity_id, location_id, occasion, dense_rank() OVER (
             PARTITION BY activity_id, location_id ORDER BY max(start_ms) DESC, occasion DESC) AS n
           FROM done GROUP BY activity_id, location_id, occasion)
         SELECT d.id FROM done d JOIN occasions o ON o.activity_id = d.activity_id AND o.occasion = d.occasion
           AND o.location_id = d.location_id
         WHERE o.n <= 2 ORDER BY d.start_ms, d.id",
        &[],
    )
}
