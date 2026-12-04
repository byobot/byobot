use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

fn invalid(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}

#[pymodule]
mod byobot_core {
    use super::*;
    use ::byobot_core::{canonical, commands, contract, hlc::Reading, ids, index::Index};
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

    /// The contract, for the shipped registry or a newer one; events and payloads go in as JSON text.
    #[pyclass(frozen)]
    struct Contract(contract::Contract);

    #[pymethods]
    impl Contract {
        #[new]
        #[pyo3(signature = (registry=None))]
        fn new(registry: Option<&str>) -> PyResult<Self> {
            let registry = match registry {
                Some(text) => parse(text)?,
                None => contract::Contract::shipped().registry().clone(),
            };
            contract::Contract::new(registry).map(Contract).map_err(invalid)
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

    /// The target with the RFC 7386 patch applied, as JSON text.
    #[pyfunction]
    fn merge_patch(target: &str, patch: &str) -> PyResult<String> {
        Ok(commands::merge_patch(&parse(target)?, &parse(patch)?).to_string())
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
