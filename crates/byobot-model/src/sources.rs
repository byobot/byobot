//! Source revisions, and sessions merged across sources into workouts.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Map, Value, json};

use crate::{Draft, Op, Prior, Replica, Result, Source, Write, canonical, instant_key, json::float, key, num, time};

/// Which source wins without a `source_priority` setting, best first.
const PRIORITY: [&str; 2] = ["whoop", "apple_health"];
/// The share of the shorter session two items must overlap to be one workout.
const SAME_WORKOUT: f64 = 0.5;
/// Occurrence metrics and the session metric each comes from.
const METRICS: [(&str, &str); 3] =
    [("duration_s", "duration"), ("distance_m", "distance"), ("heart_rate", "heart_rate")];

fn hashed(parts: &Value) -> String {
    let mut h = DefaultHasher::new();
    canonical(parts).hash(&mut h);
    format!("src:{:016x}", h.finish())
}

/// Each device's own deletion of a record it didn't hold yet.
fn tombstone(rid: &str, device: &str) -> String {
    hashed(&json!([rid, "deleted", device]))
}

/// A revision time as a moment; one without a time sorts first.
fn instant(at: &str) -> (bool, i64) {
    time::parse(at).map_or((false, 0), |t| (true, t.micros))
}

/// A revision made after the tombstone was written.
fn after(revised_at: &str, tombstone: &Write) -> bool {
    let (timed, micros) = instant(revised_at);
    timed && micros > tombstone.hlc.0 * 1000
}

fn unstamped(sample: &Value) -> Value {
    let mut out = sample.clone();
    if let Value::Object(o) = &mut out {
        o.remove("updated_at");
        o.remove("modified_at");
        if let Some(Value::Object(raw)) = o.get_mut("raw") {
            raw.remove("modified_at");
        }
    }
    out
}

/// When the source says it last changed the record.
fn revised(source: &str, raw: &Value) -> String {
    let at = if source == "whoop" { &raw["updated_at"] } else { &raw["raw"]["modified_at"] };
    at.as_str().unwrap_or_default().to_string()
}

impl Replica {
    /// Write what a source gave: each (type, id, raw) as a revision, and the deletions it sent.
    pub fn ingest(
        &mut self,
        at: &str,
        source: &str,
        records: &[(String, String, Value)],
        deleted: &[(String, String)],
    ) -> Result<Vec<Write>> {
        let actor = format!("connector:{source}");
        let mut out = vec![];
        for (source_type, source_id, raw) in records {
            let rid = Source::new(source, source_type, source_id).rid();
            let record = key("source_record", &rid);
            if self.gone.contains(&record) {
                continue;
            }
            let current = self.source_current(&record);
            if current.is_some_and(|c| unstamped(c) == unstamped(raw)) {
                continue;
            }
            let mut revised_at = revised(source, raw);
            if revised_at.is_empty() && current.is_some() {
                let last = self
                    .revisions(&record)
                    .last()
                    .map(|w| w.content["revised_at"].as_str().unwrap_or_default().to_string());
                let last = instant(&last.unwrap_or_default());
                let now = time::parse(at).expect("the world writes valid times");
                revised_at =
                    if !last.0 || now.micros > last.1 { at.to_string() } else { time::format(last.1 + 1000, 0) };
            }
            let content = json!({"payload": raw, "revised_at": revised_at});
            let wid = hashed(&json!([source, source_type, source_id, content]));
            let fresh = !self.writes.contains_key(&wid) && !out.iter().any(|w: &Write| w.id == wid);
            let buried =
                self.held(&record).any(|w| w.op == Op::Deletion && w.content.is_null() && !after(&revised_at, w));
            if fresh && !buried {
                let mut d = Draft::new("source_record", &rid, Op::Revision, content, Prior::All);
                d.id = Some(wid);
                out.push(self.commit(at, &actor, d)?);
            }
        }
        for (source_type, source_id) in deleted {
            let rid = Source::new(source, source_type, source_id).rid();
            let record = key("source_record", &rid);
            if self.gone.contains(&record)
                || (self.by_record.contains_key(&record) && self.source_current(&record).is_none())
            {
                continue;
            }
            let named = self.revisions(&record).last().map(|w| w.id.clone());
            let wid = match &named {
                Some(n) => hashed(&json!([rid, "deleted", n])),
                None => tombstone(&rid, &self.name),
            };
            if !self.writes.contains_key(&wid) {
                let mut d =
                    Draft::new("source_record", &rid, Op::Deletion, named.map_or(Value::Null, Value::from), Prior::All);
                d.id = Some(wid);
                out.push(self.commit(at, &actor, d)?);
            }
        }
        Ok(out)
    }

    /// Order a revision as its store does, by the id the store wrote it under.
    pub fn stamp(&mut self, wid: &str, order: &str) -> Write {
        let w = self.writes.get_mut(wid).expect("a revision this replica wrote");
        w.order = order.into();
        w.clone()
    }

    fn revisions(&self, record: &str) -> Vec<&Write> {
        if self.gone.contains(record) {
            return vec![];
        }
        let mut found: Vec<&Write> = self.held(record).filter(|w| w.op == Op::Revision).collect();
        found.sort_by_cached_key(|w| {
            let at = instant(w.content["revised_at"].as_str().unwrap_or_default());
            (at, w.order.clone(), w.hlc, canonical(&w.content["payload"]))
        });
        found
    }

    /// The latest revision, hidden while a deletion names it, and by a tombstone unless made after it.
    pub(crate) fn source_current(&self, record: &str) -> Option<&Value> {
        let revs = self.revisions(record);
        let last = revs.last()?;
        let revised_at = last.content["revised_at"].as_str().unwrap_or_default();
        let hidden = self.held(record).any(|w| {
            w.op == Op::Deletion && (w.content == last.id.as_str() || (w.content.is_null() && !after(revised_at, w)))
        });
        (!hidden).then_some(&last.content["payload"])
    }

    /// Every revision of the source's record readable, oldest first, whatever its type.
    pub fn source_history(&self, source: &str, source_id: &str) -> Vec<Value> {
        let records = self.by_record.keys().filter(|r| {
            r.strip_prefix(&format!("source_record/{source}:"))
                .is_some_and(|rest| rest.ends_with(&format!(":{source_id}")))
        });
        records.flat_map(|r| self.revisions(r)).map(|w| w.content["payload"].clone()).collect()
    }

    /// The `source_priority` setting: the order sources win in, and each code's own.
    fn priority(&self) -> (Vec<String>, BTreeMap<String, Vec<String>>) {
        let set = self.fields(&key("setting", "source_priority")).map_or(Value::Null, |f| f["value"].clone());
        let names = |v: &Value| -> Vec<String> {
            v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
        };
        let default = Some(names(&set["default"])).filter(|d| !d.is_empty());
        let codes = set["codes"].as_object().into_iter().flatten().map(|(code, o)| (code.clone(), names(o)));
        (default.unwrap_or_else(|| PRIORITY.map(String::from).to_vec()), codes.collect())
    }

    /// Workouts as reads see them: one per workout, each value from the best item that has it.
    pub fn workouts(&self) -> Vec<Value> {
        let mut items = vec![];
        for record in self.by_record.keys() {
            let (kind, rid) = record.split_once('/').unwrap_or_default();
            if kind == "session" {
                if let Some(f) = self.fields(record) {
                    items.push(session_item(rid, f));
                }
            } else if kind == "source_record"
                && self.fields(&key("overlay", &format!("exclude:{rid}"))).is_none()
                && let Some(p) = self.source_current(record)
                && let Some((source, "workout")) = rid.split(':').next().zip(rid.split(':').nth(1))
            {
                items.extend(source_item(source, rid, p));
            }
        }
        let overlays: Vec<&Value> =
            self.by_record.keys().filter(|r| r.starts_with("overlay/")).filter_map(|r| self.fields(r)).collect();
        let corrections: BTreeMap<&str, &Value> = overlays
            .iter()
            .filter(|o| o["effect"] == "correct")
            .filter_map(|o| Some((o["target"].as_str()?, &o["fields"])))
            .collect();
        let links: BTreeMap<String, String> = overlays
            .iter()
            .filter(|o| o["effect"] == "same_as")
            .filter_map(|o| Some((o["target"].as_str()?.to_string(), key("session", o["with"]["id"].as_str()?))))
            .collect();
        for item in &mut items {
            if let Some(fields) = corrections.get(item.id.as_str()) {
                item.metrics.extend(metrics(&fields["metrics"]).into_iter().map(|(k, v)| (k, (v, "you".to_string()))));
            }
        }
        let (default, codes) = self.priority();
        let mut out: Vec<Value> = clusters(items, &links)
            .into_iter()
            .map(|mut cluster| {
                cluster.sort_by_cached_key(|i| ranked(i, &default));
                let (mut got, mut by) = (Map::new(), Map::new());
                for (name, code) in METRICS {
                    let mut best: Vec<&Item> = cluster.iter().collect();
                    if let Some(order) = codes.get(code).filter(|o| !o.is_empty()) {
                        best.sort_by_cached_key(|i| ranked(i, order));
                    }
                    if let Some((item, (value, from))) = best.iter().find_map(|i| Some((i, i.metrics.get(name)?))) {
                        got.insert(name.into(), num(*value).into());
                        by.insert(name.into(), if from == "you" { from } else { &item.rank }.as_str().into());
                    }
                }
                let key = |t: &str| instant_key(t).unwrap_or_else(|| t.to_string());
                json!({"start": key(&cluster[0].start), "end": key(&cluster[0].end), "metrics": got, "provenance": by})
            })
            .collect();
        out.sort_by_cached_key(canonical);
        out
    }
}

struct Item {
    id: String,
    rank: String,
    start: String,
    end: String,
    metrics: BTreeMap<String, (f64, String)>,
}

impl Item {
    fn span(&self) -> (i64, i64) {
        (time::millis(&self.start).unwrap_or(0), time::millis(&self.end).unwrap_or(0))
    }
}

/// Yours first, then sources in `order`, then any other source by name; then by start and id.
fn ranked(item: &Item, order: &[String]) -> (Option<(usize, String)>, i64, String) {
    let source = (item.rank != "you").then(|| {
        let place = order.iter().position(|s| *s == item.rank).unwrap_or(order.len());
        (place, item.rank.clone())
    });
    (source, item.span().0, item.id.clone())
}

/// Occurrence metrics from a session's or a correction's metrics, in standard units.
fn metrics(m: &Value) -> BTreeMap<String, f64> {
    METRICS
        .iter()
        .filter_map(|(name, code)| {
            let v = float(&m[code]["value"])?;
            let unit = m[code]["unit"].as_str().unwrap_or("s");
            Some((name.to_string(), if *code == "heart_rate" { v } else { v * crate::factor(unit) }))
        })
        .collect()
}

fn session_item(rid: &str, f: &Value) -> Item {
    let start = f["time"]["start"].as_str().unwrap_or_default().to_string();
    let end = f["time"]["end"].as_str().map_or_else(|| start.clone(), String::from);
    let metrics = metrics(&f["metrics"]).into_iter().map(|(k, v)| (k, (v, "you".to_string()))).collect();
    Item { id: key("session", rid), rank: "you".into(), start, end, metrics }
}

fn source_item(source: &str, rid: &str, p: &Value) -> Option<Item> {
    let (start, end) = (p["start"].as_str()?.to_string(), p["end"].as_str()?.to_string());
    let (distance, heart_rate) = if source == "whoop" {
        let score = if p["score_state"] == "SCORED" { &p["score"] } else { &Value::Null };
        (&score["distance_meter"], &score["average_heart_rate"])
    } else {
        (&p["raw"]["distance_m"], &p["raw"]["heart_rate_avg_bpm"])
    };
    let mut metrics = BTreeMap::new();
    for (name, v) in [("distance_m", distance), ("heart_rate", heart_rate)] {
        if let Some(v) = float(v) {
            metrics.insert(name.to_string(), (v, source.to_string()));
        }
    }
    let ms = time::millis(&end)? - time::millis(&start)?;
    metrics.insert("duration_s".into(), (ms as f64 / 1000.0, source.to_string()));
    Some(Item { id: rid.into(), rank: source.into(), start, end, metrics })
}

fn overlap(a: &Item, b: &Item) -> bool {
    let (sa, sb) = (a.span(), b.span());
    let (point, other) = if sa.1 - sa.0 <= sb.1 - sb.0 { (sa, sb) } else { (sb, sa) };
    if point.1 == point.0 {
        return other.0 <= point.0 && point.0 < other.1;
    }
    let shared = sa.1.min(sb.1) - sa.0.max(sb.0);
    let shorter = (sa.1 - sa.0).min(sb.1 - sb.0);
    shared > 0 && shared as f64 >= SAME_WORKOUT * shorter as f64
}

/// Your sessions are one workout each. Source workouts that overlap or are tied by `same_as`, directly or through
/// one another, are a group; it joins the session one of them is tied to, or else one they overlap, choosing the
/// most shared time, then the earliest start, then the lowest id. A group that joins none stands alone.
fn clusters(items: Vec<Item>, links: &BTreeMap<String, String>) -> Vec<Vec<Item>> {
    let tied = |a: &Item, b: &Item| links.get(&a.id) == Some(&b.id) || links.get(&b.id) == Some(&a.id);
    let (yours, sources): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|i| i.rank == "you");
    let mut groups: Vec<Vec<Item>> = sources.into_iter().map(|s| vec![s]).collect();
    let together = |a: &[Item], b: &[Item]| a.iter().any(|x| b.iter().any(|y| overlap(x, y) || tied(x, y)));
    while let Some((i, j)) = (0..groups.len())
        .flat_map(|i| (i + 1..groups.len()).map(move |j| (i, j)))
        .find(|&(i, j)| together(&groups[i], &groups[j]))
    {
        let merged = groups.remove(j);
        groups[i].extend(merged);
    }
    let mut out: Vec<Vec<Item>> = yours.into_iter().map(|s| vec![s]).collect();
    let mut alone = vec![];
    for group in groups {
        let shared = |s: &Item| -> i64 {
            let (b, e) = s.span();
            group.iter().map(|m| (m.span().1.min(e) - m.span().0.max(b)).max(0)).sum()
        };
        let by_tie = out.iter().any(|c| group.iter().any(|m| tied(m, &c[0])));
        let home = (0..out.len())
            .filter(|&c| group.iter().any(|m| if by_tie { tied(m, &out[c][0]) } else { overlap(m, &out[c][0]) }))
            .min_by_key(|&c| (std::cmp::Reverse(shared(&out[c][0])), out[c][0].span().0, out[c][0].id.clone()));
        match home {
            Some(h) => out[h].extend(group),
            None => alone.push(group),
        }
    }
    out.extend(alone);
    out
}
