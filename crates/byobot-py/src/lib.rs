use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

fn invalid(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(("invalid", e.to_string()))
}

#[pymodule]
mod byobot_core {
    use super::*;
    use ::byobot_core::{
        canonical, commands, contract, hlc::Reading, ids, index::Index, iso, library::Library, mappers, query as reads,
        relay, sources, store, wall::Moment,
    };
    use pyo3::types::{PyBytes, PyDict, PyFloat, PyInt, PyString};
    use rusqlite::types::Value as SqlValue;
    use serde_json::Value;

    fn parse(text: &str) -> PyResult<Value> {
        serde_json::from_str(text).map_err(invalid)
    }

    /// Canonical JSON of a JSON text.
    #[pyfunction]
    fn jcs(text: &str) -> PyResult<String> {
        canonical::jcs(&parse(text)?).map_err(invalid)
    }

    #[pyfunction]
    fn derived(namespace: &str, parts: &str) -> PyResult<String> {
        let ns = uuid_of(namespace)?;
        ids::derived(&ns, &parse(parts)?).map_err(invalid)
    }

    #[pyfunction]
    fn mac(key: &[u8], payload: &str) -> PyResult<String> {
        ids::mac(key, &parse(payload)?).map_err(invalid)
    }

    #[pyfunction]
    fn uuid7() -> String {
        ids::uuid7()
    }

    #[pyfunction]
    fn hlc_parse(text: &str) -> PyResult<(u64, u32)> {
        Reading::parse(text).map(|r| (r.ms, r.counter)).map_err(invalid)
    }

    #[pyfunction]
    fn hlc_format(reading: (u64, u32)) -> PyResult<String> {
        Reading::new(reading.0, reading.1).format().map_err(invalid)
    }

    #[pyfunction]
    fn hlc_tick(floor: (u64, u32), wall_ms: u64) -> (u64, u32) {
        let r = Reading::new(floor.0, floor.1).tick(wall_ms);
        (r.ms, r.counter)
    }

    #[pyfunction]
    fn hlc_runaway(seen: (u64, u32), wall_ms: u64) -> bool {
        Reading::new(seen.0, seen.1).runaway(wall_ms)
    }

    #[pyfunction]
    fn hlc_out_of_range(seen: (u64, u32)) -> bool {
        Reading::new(seen.0, seen.1).out_of_range()
    }

    /// The shipped activity library as JSON text: every activity with its id, and the vocabulary they use.
    #[pyfunction(name = "library")]
    fn shipped_library() -> (String, &'static str) {
        let shipped = Library::shipped();
        let activities = shipped.by_id().iter().map(|(id, payload)| {
            let mut a = serde_json::Map::from_iter([("id".to_string(), Value::from(id.as_str()))]);
            a.extend(payload.as_object().cloned().unwrap_or_default());
            Value::Object(a)
        });
        (Value::from(activities.collect::<Vec<_>>()).to_string(), ::byobot_core::library::VOCABULARY)
    }

    /// The shipped schemas, in the order common, records, event, registry and sync, and the shipped registry, as
    /// JSON text.
    #[pyfunction]
    fn documents() -> (Vec<&'static str>, &'static str) {
        (contract::SCHEMAS.to_vec(), contract::REGISTRY)
    }

    #[pymodule_export]
    const SCHEMA_VERSION: u64 = contract::SCHEMA_VERSION;

    /// The kinds written by hand.
    #[pymodule_export]
    const AUTHORED: [&str; 8] = commands::AUTHORED;

    /// A contract for `registry` (shipped if None), checking events against `schemas` (a list) if given.
    fn contract_of(registry: Option<&str>, schemas: Option<&str>) -> PyResult<contract::Contract> {
        let registry = match registry {
            Some(text) => parse(text)?,
            None => contract::Contract::shipped().registry().clone(),
        };
        match schemas {
            Some(text) => serde_json::from_str(text)
                .map_err(invalid)
                .and_then(|schemas| contract::Contract::with_schemas(registry, schemas).map_err(invalid)),
            None => contract::Contract::new(registry).map_err(invalid),
        }
    }

    /// The contract, for the shipped registry or a newer one; events and payloads go in as JSON text.
    #[pyclass(frozen)]
    struct Contract(contract::Contract);

    #[pymethods]
    impl Contract {
        #[new]
        #[pyo3(signature = (registry=None, schemas=None))]
        fn new(registry: Option<&str>, schemas: Option<&str>) -> PyResult<Self> {
            contract_of(registry, schemas).map(Contract)
        }

        /// Why the event is rejected, or None.
        fn check(&self, event: &str) -> PyResult<Option<String>> {
            Ok(self.0.check(&parse(event)?).err().map(|r| r.0))
        }

        fn understands(&self, event: &str) -> PyResult<bool> {
            Ok(self.0.understands(&parse(event)?))
        }

        /// The rules the event breaks, or None when its payload can't be read.
        fn broken_rules(&self, event: &str) -> PyResult<Option<Vec<&'static str>>> {
            Ok(self.0.broken_rules(&parse(event)?).ok().map(|b| b.into_iter().collect()))
        }

        #[pyo3(signature = (kind, payload, rid=None))]
        fn payload_errors(&self, kind: &str, payload: &str, rid: Option<&str>) -> PyResult<Vec<String>> {
            Ok(self.0.payload_errors(kind, &parse(payload)?, rid))
        }

        /// Whether the measure keeps to the code's registry entry, or None when it can't be read.
        fn code_ok(&self, code: &str, measure: &str) -> PyResult<Option<bool>> {
            let Value::Object(m) = parse(measure)? else { return Err(invalid("a measure is an object")) };
            Ok(self.0.code_ok(&parse(code)?, &m).ok())
        }

        fn refusals(&self, kind: &str, payload: &str) -> PyResult<Vec<String>> {
            Ok(self.0.refusals(kind, &parse(payload)?))
        }

        /// The value in the code's own unit, as JSON text, or None.
        fn canonical(&self, code: &str, measure: &str, key: &str) -> PyResult<Option<String>> {
            let Value::Object(m) = parse(measure)? else { return Err(invalid("a measure is an object")) };
            let value = self.0.canonical(code, &m, key).map_err(|_| invalid("can't be read"))?;
            Ok(value.map(|n| n.to_value().to_string()))
        }

        fn fingerprint(&self) -> String {
            self.0.fingerprint()
        }

        /// One record's index row from its events (a JSON list), as JSON text.
        fn index(&self, kind: &str, events: &str) -> PyResult<String> {
            let events: Vec<Value> = serde_json::from_str(events).map_err(invalid)?;
            let i = Index::of(kind, &events, |e| self.0.understands(e)).map_err(invalid)?;
            let row = serde_json::json!({"current": i.current, "live": i.live, "conflict": i.conflict,
                "erased": i.erased, "heads": i.heads, "tips": i.tips});
            Ok(row.to_string())
        }
    }

    /// A logbook store whose clock is `wall()`, giving (microseconds since the epoch, UTC offset in minutes), and
    /// whose new ids are `new_id()`, or fresh UUIDv7s without it. `trace(sql)`, if given, sees each statement start.
    #[pyclass(unsendable)]
    struct Store(store::Store);

    fn failed(e: store::Error) -> PyErr {
        let kind = match e {
            store::Error::Sqlite(ref e) => match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::DatabaseBusy) => "locked",
                Some(rusqlite::ErrorCode::OperationInterrupted) => "interrupted",
                _ => "sqlite",
            },
            store::Error::Store(_) => "store",
            store::Error::Conflict(_) => "conflict",
            store::Error::NotFound(_) => "not_found",
            store::Error::Invalid(_) => "invalid",
            store::Error::Busy(settled) => return PyValueError::new_err(("busy", Value::from(settled).to_string())),
            store::Error::Hinted(message, hint) => {
                return PyValueError::new_err(("invalid", message, hint.to_string()));
            }
        };
        PyValueError::new_err((kind, e.to_string()))
    }

    fn record_json(r: &store::Record) -> Value {
        serde_json::json!({"kind": r.kind, "id": r.id, "current": r.current, "live": r.live, "conflict": r.conflict,
            "erased": r.erased, "heads": r.heads, "tips": r.tips})
    }

    /// A value bound to a statement, as Python's sqlite3 binds it.
    struct Param(SqlValue);

    impl<'a, 'py> FromPyObject<'a, 'py> for Param {
        type Error = PyErr;

        fn extract(value: Borrowed<'a, 'py, PyAny>) -> PyResult<Self> {
            Ok(Param(if value.is_none() {
                SqlValue::Null
            } else if let Ok(v) = value.cast::<PyInt>() {
                SqlValue::Integer(v.extract()?)
            } else if let Ok(v) = value.cast::<PyFloat>() {
                SqlValue::Real(v.value())
            } else if let Ok(v) = value.cast::<PyString>() {
                SqlValue::Text(v.to_str()?.to_owned())
            } else if let Ok(v) = value.cast::<PyBytes>() {
                SqlValue::Blob(v.as_bytes().to_vec())
            } else {
                return Err(invalid(format!("can't bind {}", value.get_type().name()?)));
            }))
        }
    }

    fn sql_value(py: Python<'_>, value: SqlValue) -> PyResult<Bound<'_, PyAny>> {
        Ok(match value {
            SqlValue::Null => py.None().into_bound(py),
            SqlValue::Integer(v) => v.into_pyobject(py)?.into_any(),
            SqlValue::Real(v) => v.into_pyobject(py)?.into_any(),
            SqlValue::Text(v) => v.into_pyobject(py)?.into_any(),
            SqlValue::Blob(v) => PyBytes::new(py, &v).into_any(),
        })
    }

    fn text(value: &Value) -> PyResult<String> {
        canonical::jcs(value).map_err(invalid)
    }

    fn change(value: &Value) -> PyResult<store::Change> {
        let string = |k: &str| value[k].as_str().map(String::from);
        Ok(store::Change {
            kind: string("kind").ok_or_else(|| invalid("a change has a kind"))?,
            id: string("id").ok_or_else(|| invalid("a change has an id"))?,
            op: string("op").ok_or_else(|| invalid("a change has an op"))?,
            payload: value.get("payload").cloned(),
            reverts: value.get("reverts").cloned(),
            prev: value.get("prev").map(|p| serde_json::from_value(p.clone())).transpose().map_err(invalid)?,
            create: value["create"].as_bool().unwrap_or(false),
            event_id: string("event_id"),
            kind_version: value["kind_version"].as_i64(),
        })
    }

    #[pymethods]
    impl Store {
        #[new]
        #[pyo3(signature = (path, wall, new_id=None, device_id=None, registry=None, schemas=None, library=None,
                            migrate=true, trace=None))]
        #[allow(clippy::too_many_arguments)]
        fn new(
            path: &str,
            wall: Py<PyAny>,
            new_id: Option<Py<PyAny>>,
            device_id: Option<&str>,
            registry: Option<&str>,
            schemas: Option<&str>,
            library: Option<&str>,
            migrate: bool,
            trace: Option<Py<PyAny>>,
        ) -> PyResult<Self> {
            let contract = std::sync::Arc::new(contract_of(registry, schemas)?);
            let library = match library {
                Some(text) => std::sync::Arc::new(Library::new(serde_json::from_str(text).map_err(invalid)?)),
                None => Library::shipped(),
            };
            let clock = Box::new(move || {
                let (micros, offset_minutes) = Python::attach(|py| wall.bind(py).call0()?.extract::<(i64, i32)>())
                    .expect("wall() gives (microseconds, offset minutes)");
                Moment { micros, offset_minutes }
            });
            let trace = trace.map(|f| -> store::Trace {
                Box::new(move |sql| {
                    Python::attach(|py| {
                        if let Err(e) = f.bind(py).call1((sql,)) {
                            e.write_unraisable(py, None);
                        }
                    })
                })
            });
            let store =
                store::Store::open(std::path::Path::new(path), contract, library, device_id, migrate, clock, trace)
                    .map_err(failed)?;
            Ok(Store(match new_id {
                Some(new_id) => store.with_ids(Box::new(move || {
                    Python::attach(|py| new_id.bind(py).call0()?.extract()).expect("new_id() gives text")
                })),
                None => store,
            }))
        }

        /// Switch to another contract and re-derive every record.
        #[pyo3(signature = (registry, schemas=None))]
        fn use_contract(&mut self, registry: &str, schemas: Option<&str>) -> PyResult<()> {
            self.0.use_contract(std::sync::Arc::new(contract_of(Some(registry), schemas)?)).map_err(failed)
        }

        fn rebuild(&mut self) -> PyResult<()> {
            self.0.rebuild().map_err(failed)
        }

        /// Each event as JSON text in, (outcome, reason) out.
        fn accept_many(&mut self, events: Vec<String>) -> PyResult<Vec<(&'static str, String)>> {
            let events: Vec<Value> = events.iter().map(|e| serde_json::from_str(e).unwrap_or(Value::Null)).collect();
            let out = self.0.accept_many(&events).map_err(failed)?;
            Ok(out.into_iter().map(|(o, r)| (o.as_str(), r)).collect())
        }

        /// The written events as JSON text, for an actor and a list of changes.
        fn write(&mut self, actor: &str, changes: &str) -> PyResult<Vec<String>> {
            let changes = parse(changes)?
                .as_array()
                .ok_or_else(|| invalid("changes are a list"))?
                .iter()
                .map(change)
                .collect::<PyResult<Vec<_>>>()?;
            self.0.write(&parse(actor)?, &changes).map_err(failed)?.iter().map(text).collect()
        }

        fn new_record_id(&mut self, kind: &str) -> PyResult<String> {
            self.0.new_record_id(kind).map_err(failed)
        }

        fn adopt(&mut self, store_id: &str, store_key: &str) -> PyResult<()> {
            self.0.adopt(store_id, store_key).map_err(failed)
        }

        #[pyo3(signature = (since=0))]
        fn events(&self, since: i64) -> PyResult<Vec<String>> {
            self.0.events(since).map_err(failed)?.iter().map(text).collect()
        }

        fn export(&mut self) -> PyResult<Vec<String>> {
            self.0.export().map_err(failed)
        }

        /// What was restored, as JSON text.
        fn restore(&mut self, lines: Vec<String>) -> PyResult<String> {
            let out = self.0.restore(lines.iter().map(String::as_str)).map_err(failed)?;
            text(&Value::Object(out))
        }

        fn pair(&mut self, device_id: &str, name: &str, token_sha256: &str) -> PyResult<Option<String>> {
            self.0.pair(device_id, name, token_sha256).map_err(failed)?.as_ref().map(text).transpose()
        }

        fn peer_for_token(&mut self, token_sha256: &str) -> PyResult<Option<String>> {
            self.0.peer_for_token(token_sha256).map_err(failed)?.as_ref().map(text).transpose()
        }

        fn peers(&self) -> PyResult<Vec<String>> {
            self.0.peers().map_err(failed)?.iter().map(text).collect()
        }

        fn unpair(&mut self, device_id: &str) -> PyResult<Option<String>> {
            self.0.unpair(device_id).map_err(failed)?.as_ref().map(text).transpose()
        }

        fn received(&self, device_id: &str) -> PyResult<Option<String>> {
            self.0.received(device_id).map_err(failed)
        }

        fn note_rejections(&mut self, device_id: &str, results: Vec<(String, Option<String>)>) -> PyResult<()> {
            self.0.note_rejections(device_id, &results).map_err(failed)
        }

        fn rejections(&self, device_id: &str, limit: i64) -> PyResult<Vec<(String, String)>> {
            self.0.rejections(device_id, limit).map_err(failed)
        }

        /// The live record's current version, as JSON text.
        fn current(&self, kind: &str, rid: &str) -> PyResult<Option<String>> {
            self.0.current(kind, rid).map_err(failed)?.as_ref().map(text).transpose()
        }

        // Reads, each as JSON text in the shape Python's store gives.

        fn event(&self, event_id: &str) -> PyResult<Option<String>> {
            self.0.event(event_id).map_err(failed)?.as_ref().map(text).transpose()
        }

        fn history(&self, kind: &str, rid: &str) -> PyResult<Vec<String>> {
            self.0.history(kind, rid).map_err(failed)?.iter().map(text).collect()
        }

        fn batch(&self, batch_id: &str) -> PyResult<Vec<String>> {
            self.0.batch(batch_id).map_err(failed)?.iter().map(text).collect()
        }

        fn position(&self) -> PyResult<i64> {
            self.0.position().map_err(failed)
        }

        fn is_empty(&self) -> PyResult<bool> {
            self.0.is_empty().map_err(failed)
        }

        fn compact_pending(&self) -> PyResult<bool> {
            self.0.compact_pending().map_err(failed)
        }

        fn record(&self, kind: &str, rid: &str) -> PyResult<Option<String>> {
            Ok(self.0.record(kind, rid).map_err(failed)?.map(|r| record_json(&r).to_string()))
        }

        /// The live record's content, its current event, and whether it is in conflict or holds a newer version.
        fn get(&self, kind: &str, rid: &str) -> PyResult<Option<String>> {
            let Some(found) = self.0.record(kind, rid).map_err(failed)? else { return Ok(None) };
            let Some(current) = found.current.as_deref().filter(|_| found.live) else { return Ok(None) };
            let Some(event) = self.0.event(current).map_err(failed)? else { return Ok(None) };
            let newer = found.tips != found.heads;
            text(&serde_json::json!({"kind": kind, "id": rid, "payload": event["payload"], "event": event,
                "conflict": found.conflict, "newer": newer}))
            .map(Some)
        }

        #[pyo3(signature = (kind=None))]
        fn newer(&self, kind: Option<&str>) -> PyResult<Vec<(String, String)>> {
            self.0.newer(kind.unwrap_or_default()).map_err(failed)
        }

        #[pyo3(signature = (kind=None))]
        fn records(&self, kind: Option<&str>) -> PyResult<String> {
            let found = self.0.records(kind.unwrap_or_default()).map_err(failed)?;
            let out = found.into_iter().map(|(r, event)| {
                serde_json::json!({"kind": r.kind, "id": r.id, "conflict": r.conflict, "newer": r.tips != r.heads,
                    "payload": event["payload"], "event": event})
            });
            text(&Value::Array(out.collect()))
        }

        #[pyo3(signature = (kind=None, rid=None))]
        fn conflicts(&self, kind: Option<&str>, rid: Option<&str>) -> PyResult<String> {
            let found = self.0.conflicts(kind.unwrap_or_default(), rid.unwrap_or_default()).map_err(failed)?;
            let out = found
                .into_iter()
                .map(|(r, versions)| serde_json::json!({"kind": r.kind, "id": r.id, "versions": versions}));
            text(&Value::Array(out.collect()))
        }

        fn erased(&self) -> PyResult<Vec<(String, String)>> {
            self.0.erased().map_err(failed)
        }

        fn clock_warnings(&self) -> PyResult<String> {
            let found = self.0.clock_warnings().map_err(failed)?;
            let out = found.into_iter().map(|(d, h, s)| serde_json::json!({"device_id": d, "hlc": h, "seen_at": s}));
            text(&Value::Array(out.collect()))
        }

        fn counts(&self) -> PyResult<Vec<(&'static str, i64)>> {
            self.0.counts().map_err(failed)
        }

        fn peer(&self, device_id: &str) -> PyResult<Option<String>> {
            self.0.peer(device_id).map_err(failed)?.as_ref().map(text).transpose()
        }

        /// The rows a statement gives, each a dict of its columns.
        #[pyo3(signature = (sql, params=Vec::new()))]
        fn rows<'py>(&self, py: Python<'py>, sql: &str, params: Vec<Param>) -> PyResult<Vec<Bound<'py, PyDict>>> {
            let args: Vec<SqlValue> = params.into_iter().map(|p| p.0).collect();
            let found = self.0.rows(sql, &args).map_err(failed)?;
            found
                .into_iter()
                .map(|row| {
                    let dict = PyDict::new(py);
                    for (column, value) in row {
                        if !dict.contains(&column)? {
                            dict.set_item(column, sql_value(py, value)?)?; // the first of a repeated name, as sqlite3's
                        }
                    }
                    Ok(dict)
                })
                .collect()
        }

        #[pyo3(signature = (seconds, steps=reads::PROGRESS_INTERVAL))]
        fn limit_time(&mut self, seconds: f64, steps: i32) -> PyResult<()> {
            self.0.limit_time(seconds, steps).map_err(failed)
        }

        #[getter]
        fn device_id(&self) -> String {
            self.0.device_id()
        }

        // The commands: JSON text in, the written events as JSON text out.

        /// `records` lists {kind, id?, payload}.
        fn log(&mut self, actor: &str, records: &str) -> PyResult<Vec<String>> {
            let records = parse(records)?
                .as_array()
                .ok_or_else(|| invalid("records are a list"))?
                .iter()
                .map(|r| commands::New {
                    kind: r["kind"].as_str().unwrap_or_default().into(),
                    id: r["id"].as_str().map(String::from),
                    payload: r["payload"].clone(),
                })
                .collect::<Vec<_>>();
            commands::log(&mut self.0, &parse(actor)?, &records).map_err(failed)?.iter().map(text).collect()
        }

        fn correct(&mut self, actor: &str, target: &str, fields: &str) -> PyResult<String> {
            let fields = parse(fields)?.as_object().cloned().ok_or_else(|| invalid("fields are an object"))?;
            text(&commands::correct(&mut self.0, &parse(actor)?, target, &fields).map_err(failed)?)
        }

        #[pyo3(signature = (actor, target, notes=None))]
        fn exclude(&mut self, actor: &str, target: &str, notes: Option<&str>) -> PyResult<String> {
            text(&commands::exclude(&mut self.0, &parse(actor)?, target, notes).map_err(failed)?)
        }

        fn same_as(&mut self, actor: &str, target: &str, kind: &str, rid: &str) -> PyResult<String> {
            text(&commands::same_as(&mut self.0, &parse(actor)?, target, kind, rid).map_err(failed)?)
        }

        fn edit(&mut self, actor: &str, kind: &str, rid: &str, patch: &str) -> PyResult<String> {
            text(&commands::edit(&mut self.0, &parse(actor)?, kind, rid, &parse(patch)?).map_err(failed)?)
        }

        fn replan(&mut self, actor: &str, rid: &str, payload: &str) -> PyResult<String> {
            text(&commands::replan(&mut self.0, &parse(actor)?, rid, parse(payload)?).map_err(failed)?)
        }

        #[pyo3(signature = (actor, kind, rid, reason=None))]
        fn remove(&mut self, actor: &str, kind: &str, rid: &str, reason: Option<&str>) -> PyResult<String> {
            text(&commands::remove(&mut self.0, &parse(actor)?, kind, rid, reason).map_err(failed)?)
        }

        #[pyo3(signature = (actor, kind, rid, with_efforts=false))]
        fn erase(&mut self, actor: &str, kind: &str, rid: &str, with_efforts: bool) -> PyResult<Vec<String>> {
            let written = commands::erase(&mut self.0, &parse(actor)?, kind, rid, with_efforts).map_err(failed)?;
            written.iter().map(text).collect()
        }

        fn undo(&mut self, actor: &str, event_id: &str) -> PyResult<Vec<String>> {
            commands::undo(&mut self.0, &parse(actor)?, event_id).map_err(failed)?.iter().map(text).collect()
        }

        /// `choice` and `seen` as JSON text.
        #[pyo3(signature = (actor, kind, rid, choice, seen=None))]
        fn resolve(
            &mut self,
            actor: &str,
            kind: &str,
            rid: &str,
            choice: &str,
            seen: Option<&str>,
        ) -> PyResult<String> {
            let seen = seen.map(parse).transpose()?;
            let written = commands::resolve(&mut self.0, &parse(actor)?, kind, rid, &parse(choice)?, seen.as_ref());
            text(&written.map_err(failed)?)
        }

        #[pyo3(signature = (kind, rid, link=None))]
        fn linked(&self, kind: &str, rid: &str, link: Option<&str>) -> PyResult<Vec<(String, String)>> {
            commands::linked(&self.0, kind, rid, link).map_err(failed)
        }

        /// Refuse an activity id that is neither yours (`x.`) nor the library's.
        fn check_activity_id(&self, rid: &str) -> PyResult<()> {
            commands::check_activity_id(&self.0.library, rid).map_err(failed)
        }

        // The source lane.

        fn record_id(&self, source: &str, source_type: &str, source_id: &str) -> PyResult<String> {
            sources::record_id(&self.0, source, source_type, source_id).map_err(failed)
        }

        /// `records` lists [source_type, source_id, raw] and `deleted` [source_type, source_id], as JSON text.
        fn ingest(&mut self, source: &str, records: &str, deleted: &str) -> PyResult<Vec<String>> {
            let records: Vec<(String, String, Value)> = serde_json::from_str(records).map_err(invalid)?;
            let deleted: Vec<(String, String)> = serde_json::from_str(deleted).map_err(invalid)?;
            sources::ingest(&mut self.0, source, &records, &deleted).map_err(failed)?.iter().map(text).collect()
        }

        /// The events written for each source, as (source, [event JSON text]).
        fn ingest_samples(&mut self, samples: &str, deleted: &str) -> PyResult<Vec<(String, Vec<String>)>> {
            let list = |t: &str| parse(t)?.as_array().cloned().ok_or_else(|| invalid("a list"));
            let written = sources::ingest_samples(&mut self.0, &list(samples)?, &list(deleted)?).map_err(failed)?;
            written.into_iter().map(|(s, events)| Ok((s, events.iter().map(text).collect::<PyResult<_>>()?))).collect()
        }

        fn last_start(&self, source: &str) -> PyResult<Option<String>> {
            sources::last_start(&self.0, source).map_err(failed)
        }

        fn source_history(&self, rid: &str) -> PyResult<Vec<String>> {
            sources::history(&self.0, rid).map_err(failed)?.iter().map(text).collect()
        }

        /// A device's events request, answered: a JSON object in, JSON text out. A busy store fails with
        /// ("busy", the results settled before it, as JSON text).
        fn push_events(&mut self, device_id: &str, body: &str, actor: &str) -> PyResult<String> {
            relay::push_events(&mut self.0, device_id, &parse(body)?, &parse(actor)?)
                .map_err(failed)
                .map(|v| v.to_string())
        }

        fn accept_samples(&mut self, body: &str) -> PyResult<String> {
            relay::accept_samples(&mut self.0, &parse(body)?).map_err(failed).map(|v| v.to_string())
        }

        #[pyo3(signature = (start, end, device_id=None))]
        fn plan_window(&self, start: &str, end: &str, device_id: Option<&str>) -> PyResult<String> {
            relay::plan_window(&self.0, start, end, device_id).map_err(failed).map(|v| v.to_string())
        }

        #[getter]
        fn store_id(&self) -> String {
            self.0.store_id()
        }

        #[getter]
        fn store_key(&self) -> Vec<u8> {
            self.0.store_key()
        }

        #[getter]
        fn hlc(&self) -> String {
            self.0.hlc()
        }
    }

    /// The target with the RFC 7386 patch applied, as JSON text.
    #[pyfunction]
    fn merge_patch(target: &str, patch: &str) -> PyResult<String> {
        Ok(commands::merge_patch(&parse(target)?, &parse(patch)?).to_string())
    }

    /// A time as Python's `datetime.fromisoformat` reads it: (microseconds since 1970-01-01 on its own clock,
    /// UTC offset in microseconds or None), or None when it can't be read.
    #[pyfunction]
    fn fromisoformat(text: &str) -> Option<(i64, Option<i64>)> {
        iso::parse(text).map(|w| (w.wall, w.offset))
    }

    /// The store's SQL tables.
    #[pyfunction]
    fn query_ddl() -> &'static str {
        reads::ddl()
    }

    /// Each documented table and view as JSON: its name, to whether it is a table or a view and its columns.
    #[pyfunction]
    fn query_objects() -> String {
        let found = reads::objects().iter().map(|(t, o)| (t.clone(), serde_json::json!([o.kind, o.columns])));
        Value::Object(found.collect()).to_string()
    }

    #[pyfunction]
    fn query_hint(error: &str) -> Option<String> {
        reads::hint(error).map(|h| h.to_string())
    }

    #[pyfunction]
    #[pyo3(signature = (path, sql, limit=1000, seconds=10.0))]
    fn query(path: std::path::PathBuf, sql: &str, limit: usize, seconds: f64) -> PyResult<String> {
        reads::query(&path, sql, limit, seconds).map(|v| v.to_string()).map_err(failed)
    }

    #[pyfunction]
    #[pyo3(signature = (path, table=None, values=10, seconds=10.0))]
    fn describe(path: std::path::PathBuf, table: Option<&str>, values: i64, seconds: f64) -> PyResult<String> {
        reads::describe(&path, table, values, seconds).map(|v| v.to_string()).map_err(failed)
    }

    /// Text another app wrote, on one line with no control or invisible characters, at most `limit` long.
    #[pyfunction]
    fn plain_text(text: &str, limit: usize) -> String {
        sources::plain_text(text, limit)
    }

    #[pyfunction]
    fn sample_type(hk_type: &str) -> &'static str {
        sources::sample_type(hk_type)
    }

    /// A time made local in the zone named, or this machine's: None when it stays as written.
    #[pyfunction]
    #[pyo3(signature = (ts, zone=None))]
    fn local(ts: &str, zone: Option<&str>) -> PyResult<Option<String>> {
        let zone = zone.map(|z| iso::zone(z).ok_or_else(|| invalid(format!("no time zone {z}")))).transpose()?;
        iso::local(ts, zone.as_ref()).map_err(|_| invalid("out of range"))
    }

    /// What a source record's payload reads as, as JSON text, or None when it can't be read; `related` lists the
    /// (source_type, source_id, raw JSON) of the other records it may read.
    #[pyfunction]
    fn read(payload: &str, related: Vec<(String, String, String)>) -> PyResult<Option<String>> {
        let related =
            related.into_iter().map(|(t, i, raw)| Ok(((t, i), parse(&raw)?))).collect::<PyResult<Vec<_>>>()?;
        let found =
            |t: &str, i: &str| related.iter().find(|((rt, ri), _)| rt == t && ri == i).map(|(_, raw)| raw.clone());
        let Ok(m) = mappers::read(&parse(payload)?, found) else { return Ok(None) };
        let out = serde_json::json!({"observations": m.observations, "session": m.session, "related": m.related});
        Ok(Some(out.to_string()))
    }

    #[pyfunction]
    fn revised(payload: &str) -> PyResult<String> {
        Ok(mappers::revised(&parse(payload)?))
    }

    /// (has a revision time, its seconds or 0, id)
    #[pyfunction]
    fn revision_order(event: &str) -> PyResult<(bool, f64, String)> {
        let event = parse(event)?;
        let order = mappers::RevisionOrder::of(&event);
        Ok((order.seconds.is_some(), order.seconds.unwrap_or(0.0), order.id.to_string()))
    }

    #[pyfunction]
    fn later(event: &str) -> PyResult<bool> {
        Ok(contract::later(&parse(event)?))
    }

    #[pyfunction]
    fn sync_errors(definition: &str, document: &str) -> PyResult<Vec<String>> {
        Ok(contract::sync_errors(definition, &parse(document)?))
    }

    fn uuid_of(text: &str) -> PyResult<uuid::Uuid> {
        uuid::Uuid::parse_str(text).map_err(invalid)
    }
}
