//! The newest plan repeats: on a session's day, or once it's started, the same session goes on the plan a week later.
//!
//! It runs before a command or a phone's sync is answered, so nothing depends on the clock while nobody is there. A
//! phone gets the copies from its server. Days inside a stretch someone wrote stay as they wrote them, and a session
//! someone removed stays removed.

use std::collections::{BTreeSet, HashSet};

use jiff::Span;
use jiff::civil::Date;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::canonical::same;
use crate::error::{Result, invalid};
use crate::ids;
use crate::store::{Change, Store};
use crate::sync;
use crate::time::{self, Moment};
use crate::writes;

const KIND: &str = "planned_session";
const WEEK: i64 = 7;
/// How long after the last session was written to wait for more of the plan, since agents write one at a time.
const SETTLED_MS: i64 = 60 * 60 * 1000;

const REPEATED: &str = "the week before, repeated";
const TAKEN_BACK: &str = "its plan ends before then";

fn byobot() -> Value {
    json!({"kind": "agent", "id": "byobot"})
}

/// Whether byobot wrote this version for `reason`. An app may call itself byobot too, but gives no such reason.
fn wrote(event: &Value, reason: &str) -> bool {
    event["actor"] == byobot() && event["reason"] == reason
}

/// Whether the planned session `id`, whose current event is `now`, is still as byobot copied it, but for its notes.
pub(crate) fn untouched(store: &Store, id: &str, now: &Value) -> Result<bool> {
    let now = writes::without_notes(&now["payload"]);
    let copied = |e: &Value| wrote(e, REPEATED) && same(&writes::without_notes(&e["payload"]), &now);
    Ok(is_copy(id) && store.history(KIND, id)?.iter().any(copied))
}

/// The id of the session that comes a week after `id`. It is the only UUIDv5 a planned session has, so each is copied
/// once and a copy is told from what someone wrote.
fn next_id(id: &str) -> Result<String> {
    let from = Uuid::parse_str(id).map_err(|_| invalid(format!("{id} isn't a UUID")))?;
    ids::derived(&from, &json!(["next week"])).map_err(|_| invalid("not JSON"))
}

pub(crate) fn is_copy(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|id| id.get_version_num() == 5)
}

/// A plan and the last day it runs, by its own end or the start of a newer plan.
struct Plan {
    id: String,
    last: Option<Date>,
}

impl Plan {
    fn runs(&self, day: Date) -> bool {
        self.last.is_none_or(|last| day <= last)
    }
}

/// Every plan, oldest first: by the day it starts, then by when it was written.
fn plans(store: &Store) -> Result<Vec<Plan>> {
    let sql = "SELECT id, starts_on, ends_on FROM plans ORDER BY starts_on, \
               (SELECT min(hlc) FROM events WHERE kind = 'plan' AND record_id = plans.id), id";
    let mut stmt = store.conn().prepare_cached(sql)?;
    let rows =
        stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
    let rows: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
    let starts: Vec<Option<Date>> = rows.iter().map(|(_, starts, _)| time::date(starts)).collect();
    let plans = rows.into_iter().enumerate().map(|(i, (id, _, ends))| {
        let newer = starts.get(i + 1).copied().flatten().and_then(|d| d.yesterday().ok());
        let last = [ends.as_deref().and_then(time::date), newer].into_iter().flatten().min();
        Plan { id, last }
    });
    Ok(plans.collect())
}

/// A session someone wrote for a plan: the day they gave it, when, and when they took it out if they did.
struct Written {
    day: Date,
    ts_ms: i64,
    removed: Option<String>,
}

fn written(store: &Store, plan: &str) -> Result<Vec<Written>> {
    let sql = "SELECT r.id, substr(json_extract(e.payload, '$.time.start'), 1, 10), \
               CAST(unixepoch(e.ts, 'subsec') * 1000 AS INTEGER), CASE WHEN r.live THEN NULL ELSE c.hlc END \
               FROM events e JOIN records r ON r.kind = e.kind AND r.id = e.record_id \
               LEFT JOIN events c ON c.id = r.current \
               WHERE e.kind = 'planned_session' AND e.op = 'put' AND e.prev = '[]' \
               AND (json_extract(e.payload, '$.links.part_of.id') = ?1 \
               OR r.id IN (SELECT id FROM planned_sessions WHERE plan_id = ?1))";
    let mut stmt = store.conn().prepare_cached(sql)?;
    let mut rows = stmt.query([plan])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let (id, day): (String, String) = (r.get(0)?, r.get(1)?);
        if let Some(day) = time::date(&day).filter(|_| !is_copy(&id)) {
            out.push(Written { day, ts_ms: r.get(2)?, removed: r.get(3)? });
        }
    }
    Ok(out)
}

/// Whether `day` lies in a stretch someone wrote, its sessions no more than a week apart. A session taken out before
/// `since` doesn't count.
fn in_a_stretch(written: &[Written], day: Date, since: &str) -> bool {
    let days = written.iter().filter(|w| w.removed.as_deref().is_none_or(|at| at > since)).map(|w| w.day);
    let days: BTreeSet<Date> = days.collect();
    let (before, after) = (days.range(..=day).next_back(), days.range(day..).next());
    before.zip(after).is_some_and(|(b, a)| days_between(*b, *a) <= WEEK)
}

fn days_between(from: Date, to: Date) -> i64 {
    from.duration_until(to).as_hours() / 24
}

/// A planned session whose day has come or that was started.
struct Due {
    id: String,
    day: Date,
    started: bool,
    next: String,
}

/// The sessions of `plan` to copy, those copied already left out.
fn due(store: &Store, plan: &str, today: Date) -> Result<Vec<Due>> {
    let mut stmt = store.conn().prepare_cached("SELECT id FROM records WHERE kind = 'planned_session' AND live")?;
    let live: HashSet<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let sql = "SELECT * FROM (SELECT id, local_date, \
               EXISTS (SELECT 1 FROM sessions s WHERE s.planned_session_id = p.id) AS started \
               FROM planned_sessions p WHERE plan_id = ?1) WHERE local_date <= ?2 OR started ORDER BY local_date, id";
    let mut stmt = store.conn().prepare_cached(sql)?;
    let mut rows = stmt.query(params![plan, today.to_string()])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let (id, day): (String, String) = (r.get(0)?, r.get(1)?);
        let next = next_id(&id)?;
        if let Some(day) = time::date(&day).filter(|_| !live.contains(&next))
            && !taken_out(store, &next)?
        {
            out.push(Due { id, day, started: r.get(2)?, next });
        }
    }
    Ok(out)
}

/// Whether someone removed the copy `id`. One byobot took back when its plan ended can be made again.
fn taken_out(store: &Store, id: &str) -> Result<bool> {
    let Some(found) = store.record(KIND, id)? else { return Ok(false) };
    let last = found.current.map(|e| store.event(&e)).transpose()?.flatten();
    Ok(!last.is_some_and(|e| wrote(&e, TAKEN_BACK)))
}

/// The day a session was first written for, and the clock reading then.
fn first_written(store: &Store, id: &str) -> Result<Option<(Date, String)>> {
    let sql = "SELECT substr(json_extract(payload, '$.time.start'), 1, 10), hlc FROM events \
               WHERE kind = 'planned_session' AND record_id = ? ORDER BY hlc, id LIMIT 1";
    let row = store.conn().prepare_cached(sql)?.query_row([id], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)));
    Ok(row.optional()?.and_then(|(day, at)| Some((time::date(&day)?, at))))
}

/// The copies due in `plan` as of `now`.
fn copies(store: &mut Store, plan: &Plan, now: Moment, today: Date) -> Result<Vec<Change>> {
    let due = due(store, &plan.id, today)?;
    if due.is_empty() {
        return Ok(vec![]);
    }
    let written = written(store, &plan.id)?;
    let settled = written.iter().all(|w| now.millis() - w.ts_ms >= SETTLED_MS);
    let mut out = vec![];
    for s in due.into_iter().filter(|s| settled || s.started) {
        let Some((first, at)) = first_written(store, &s.id)? else { continue };
        if first.checked_add(Span::new().days(WEEK)).is_ok_and(|day| in_a_stretch(&written, day, &at)) {
            continue;
        }
        let late = days_between(s.day, today).max(1);
        let days = (late + WEEK - 1) / WEEK * WEEK;
        if s.day.checked_add(Span::new().days(days)).is_ok_and(|day| plan.runs(day))
            && let Some(payload) = writes::planned_later(store, &s.id, &s.next, days)?
        {
            out.push(Change {
                kind: KIND.into(),
                id: s.next,
                op: "put".into(),
                payload: Some(payload),
                reason: Some(REPEATED.into()),
                create: true,
                ..Change::default()
            });
        }
    }
    Ok(out)
}

/// Copies still to come and not started that their plan no longer reaches, or whose plan was removed.
fn left_over(store: &Store, plans: &[Plan], today: Date) -> Result<Vec<Change>> {
    let sql = "SELECT id, plan_id, local_date FROM planned_sessions p WHERE local_date >= ? AND plan_id IS NOT NULL \
               AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.planned_session_id = p.id) ORDER BY start_ms, id";
    let mut stmt = store.conn().prepare_cached(sql)?;
    let mut rows = stmt.query([today.to_string()])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let (id, plan, day): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let runs = plans.iter().any(|p| p.id == plan && time::date(&day).is_some_and(|day| p.runs(day)));
        if is_copy(&id) && !runs {
            let reason = Some(TAKEN_BACK.into());
            out.push(Change { kind: KIND.into(), id, op: "retract".into(), reason, ..Change::default() });
        }
    }
    Ok(out)
}

/// Bring the plan up to date. What can't be written now, as while another program writes, is due again at the next
/// command, so it never stands in the way of an answer. A debug build stops on anything else.
pub(crate) fn catch_up(store: &mut Store) {
    if let Err(e) = repeat(store) {
        debug_assert!(matches!(e.to_json()["error"].as_str(), Some("busy" | "conflict")), "the plan can't repeat: {e}");
    }
}

fn repeat(store: &mut Store) -> Result<()> {
    if sync::synced(store)? {
        return Ok(());
    }
    let changes = changes(store)?;
    if !changes.is_empty() {
        store.write(&byobot(), &changes)?;
    }
    Ok(())
}

fn changes(store: &mut Store) -> Result<Vec<Change>> {
    let plans = plans(store)?;
    let now = writes::here(store)?;
    let today = now.date().ok_or_else(|| invalid("the clock is out of range"))?;
    let mut changes = left_over(store, &plans, today)?;
    for plan in plans.iter().filter(|p| p.runs(today)) {
        changes.extend(copies(store, plan, now, today)?);
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Options;
    use crate::writes::{New, log};

    #[test]
    fn a_copy_made_by_another_program_since_the_check_is_not_written_over() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let open = || Store::open(&path, Options::new().unwrap()).unwrap();
        let (mut cli, mut host) = (open(), open());
        let me = json!({"kind": "human", "id": "me"});
        let new = |kind: &str, id: &str, payload| New { kind: kind.into(), id: Some(id.into()), payload };
        let (plan, legs) = (ids::uuid7(), ids::uuid7());
        let records = [
            new("plan", &plan, json!({"name": "Legs", "starts_on": "2026-03-02"})),
            new(
                KIND,
                &legs,
                json!({"name": "Legs", "time": {"start": "2026-03-02T00:00:00"},
                    "links": {"part_of": {"kind": "plan", "id": plan}},
                    "blocks": [{"efforts": [{"activity_id": "goblet_squat"}]}]}),
            ),
            new("session", &ids::uuid7(), json!({"links": {"answers": {"kind": KIND, "id": legs}}})),
        ];
        log(&mut cli, &me, &records).unwrap();
        let late = changes(&mut cli).unwrap();
        catch_up(&mut host);
        let copy = next_id(&legs).unwrap();
        assert_eq!(cli.write(&byobot(), &late).unwrap_err().to_string(), format!("{KIND} {copy} already exists"));
    }
}
