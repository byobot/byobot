use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

fn invalid(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}

#[pymodule]
mod byobot_core {
    use super::*;
    use ::byobot_core::{canonical, hlc::Reading, ids};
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

    fn uuid_of(text: &str) -> PyResult<uuid::Uuid> {
        uuid::Uuid::parse_str(text).map_err(invalid)
    }
}
