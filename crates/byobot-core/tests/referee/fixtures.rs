use std::collections::BTreeSet;

use byobot_core::canonical::{BadNumber, jcs};
use byobot_core::contract::{Contract, Rejected, sync_errors};
use byobot_core::ids::{derived, mac};
use byobot_core::{reads, time};
use regex::Regex;
use serde_json::{Value, json};
use uuid::Uuid;

fn read(path: &str) -> Value {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    serde_json::from_str(&std::fs::read_to_string(format!("{root}{path}")).unwrap()).unwrap()
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn canonical_json_matches_the_rfc_8785_vectors() {
    let fixture = read("schema/fixtures/v1/canonical.json");
    let parse = |v: &Value| serde_json::from_str::<Value>(v.as_str().unwrap()).unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let canonical = jcs(&parse(&case["input"])).unwrap();
        assert_eq!(canonical, case["canonical"].as_str().unwrap(), "{}", case["input"]);
        assert_eq!(jcs(&serde_json::from_str(&canonical).unwrap()).unwrap(), canonical);
    }
    for bad in fixture["refused"].as_array().unwrap() {
        assert_eq!(jcs(&parse(bad)), Err(BadNumber), "{bad}");
    }
}

#[test]
fn timestamps_and_dates_read_as_the_fixture_says() {
    let fixture = read("schema/fixtures/v1/times.json");
    let defs = &read("schema/v1/common.schema.json")["$defs"];
    let shaped = |def: &str, s: &str| Regex::new(defs[def]["pattern"].as_str().unwrap()).unwrap().is_match(s);
    for case in fixture["timestamps"].as_array().unwrap() {
        let s = text(&case["text"]);
        let core = time::parse(s).and_then(|w| w.moment()).map(|m| m.micros);
        let model = byobot_model::time::parse(s).map(|w| w.micros);
        assert_eq!(case["micros"].as_i64(), core.filter(|_| shaped("timestamp", s)), "{s}");
        assert_eq!(core, model, "{s}");
    }
    for case in fixture["dates"].as_array().unwrap() {
        let s = text(&case["text"]);
        assert_eq!(case["valid"], shaped("date", s) && time::date(s).is_some(), "{s}");
    }
}

#[test]
fn derived_ids_and_macs_match_the_shared_fixture() {
    let ids = read("schema/fixtures/v1/ids.json");
    let namespaces = &read("schema/v1/registry.json")["namespaces"];
    let ns = |name: &str| Uuid::parse_str(namespaces[name].as_str().unwrap()).unwrap();
    let key = hex(ids["store_key"].as_str().unwrap());
    for s in ids["source_records"].as_array().unwrap() {
        let p = &s["payload"];
        let rid = derived(&ns("source_record"), &json!([p["source"], p["source_type"], p["source_id"]])).unwrap();
        assert_eq!(s["record_id"], rid);
        assert_eq!(s["mac"], mac(&key, p).unwrap());
        assert_eq!(s["put_event_id"], derived(&ns("source_revision"), &json!([rid, s["mac"]])).unwrap());
        assert_eq!(s["retract_event_id"], derived(&ns("source_deletion"), &json!([rid, s["put_event_id"]])).unwrap());
        let tombstone = derived(&ns("source_deletion"), &json!([rid, ids["device_id"]])).unwrap();
        assert_eq!(s["tombstone_event_id"], tombstone);
    }
    for o in ids["overlays"].as_array().unwrap() {
        let parts = json!([o["effect"], o["target"]["kind"], o["target"]["id"]]);
        assert_eq!(o["record_id"], derived(&ns("overlay"), &parts).unwrap());
    }
}

#[test]
fn every_contract_case_has_its_outcome_and_rule() {
    let contract = Contract::shipped().unwrap();
    for case in read("schema/fixtures/v1/cases.json")["cases"].as_array().unwrap() {
        let event = &case["data"];
        let outcome = match contract.check(event) {
            Err(_) => "rejected",
            Ok(()) if contract.understands(event) => "accepted",
            Ok(()) => "stored_unprojected",
        };
        assert_eq!(case["outcome"], outcome, "{}", case["name"]);
        if let Some(rule) = case["rule"].as_str() {
            assert_eq!(contract.broken_rules(event), Ok([rule].into()), "{}", case["name"]);
            let reason = Rejected(format!("broken rule: {rule}"));
            assert_eq!(contract.check(event), Err(reason), "{}: a rule case keeps to the schemas", case["name"]);
        }
    }
}

#[test]
fn every_sync_case_is_valid_or_not_as_it_says() {
    for case in read("schema/fixtures/v1/sync.json")["cases"].as_array().unwrap() {
        let errors = sync_errors(case["def"].as_str().unwrap(), &case["data"]);
        assert_eq!(case["valid"], errors.is_empty(), "{}: {errors:?}", case["name"]);
    }
}

const RULES: [&str; 8] =
    ["code_value", "date_order", "derived_id", "part_ids", "range_order", "real_date", "self_reference", "time_order"];

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn keys(v: &Value) -> BTreeSet<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

#[test]
fn the_registry_matches_the_record_schemas() {
    let (registry, records) = (read("schema/v1/registry.json"), read("schema/v1/records.schema.json"));
    let defs = keys(&records["$defs"]);
    assert!(keys(&registry["kinds"]).is_subset(&defs));
    assert!(keys(&registry["settings"]).is_subset(&defs));
    let codes = registry["codes"].as_object().unwrap().values();
    let healthkit: Vec<_> = codes.clone().filter_map(|c| c["healthkit"].as_str()).collect();
    assert_eq!(healthkit.len(), healthkit.iter().collect::<BTreeSet<_>>().len(), "a HealthKit type maps to one code");
    for c in codes.filter(|c| c["value"] == "quantity") {
        assert_eq!(c["units"][c["unit"].as_str().unwrap()], json!(1), "{c}: the canonical unit has factor 1");
    }
}

#[test]
fn the_cases_cover_every_kind_setting_op_outcome_and_rule() {
    let (registry, cases) = (read("schema/v1/registry.json"), read("schema/fixtures/v1/cases.json"));
    let cases = cases["cases"].as_array().unwrap();
    let accepted: Vec<_> = cases.iter().filter(|c| c["outcome"] == "accepted").map(|c| &c["data"]).collect();
    let kinds: BTreeSet<_> = accepted.iter().filter(|e| e["op"] == "put").map(|e| text(&e["record"]["kind"])).collect();
    assert_eq!(kinds, keys(&registry["kinds"]));
    let settings: BTreeSet<_> =
        accepted.iter().filter(|e| e["record"]["kind"] == "setting").map(|e| text(&e["record"]["id"])).collect();
    assert_eq!(settings, keys(&registry["settings"]));
    assert_eq!(accepted.iter().map(|e| text(&e["op"])).collect::<BTreeSet<_>>(), ["erase", "put", "retract"].into());
    let outcomes: BTreeSet<_> = cases.iter().map(|c| c["outcome"].as_str().unwrap()).collect();
    assert_eq!(outcomes, BTreeSet::from(["accepted", "rejected", "stored_unprojected"]));
    assert_eq!(cases.iter().filter_map(|c| c["rule"].as_str()).collect::<BTreeSet<_>>(), RULES.into());
    let names: BTreeSet<_> = cases.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), cases.len(), "case names are unique");
    assert!(cases.iter().all(|c| c["description"].as_str().is_some_and(|d| !d.is_empty())));
}

#[test]
fn the_readme_names_every_rule() {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../schema/v1/README.md")).unwrap();
    let rules = readme.split("## Rules beyond the schemas").nth(1).unwrap();
    let named: BTreeSet<_> =
        rules.lines().filter_map(|l| l.strip_prefix("- `")?.split_once("`:").map(|(rule, _)| rule)).collect();
    assert_eq!(named, RULES.into());
}

#[test]
fn source_events_in_the_cases_use_the_derived_ids() {
    let ids = read("schema/fixtures/v1/ids.json");
    let records = ids["source_records"].as_array().unwrap();
    for case in read("schema/fixtures/v1/cases.json")["cases"].as_array().unwrap() {
        let e = &case["data"];
        if case["outcome"] != "accepted" || e["record"]["kind"] != "source_record" || e["op"] == "erase" {
            continue;
        }
        let s = records.iter().find(|s| s["record_id"] == e["record"]["id"]).unwrap();
        let want = match (e["op"].as_str(), e["prev"].as_array().is_some_and(|p| !p.is_empty())) {
            (Some("put"), _) => &s["put_event_id"],
            (_, true) => &s["retract_event_id"],
            (_, false) => &s["tombstone_event_id"],
        };
        assert_eq!(&e["id"], want, "{}", case["name"]);
    }
}

#[test]
fn swaps_rank_as_the_fixtures_say() {
    let fixture = read("schema/fixtures/v1/swaps.json");
    let library: Vec<(String, Value)> = fixture["library"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["id"].as_str().unwrap().to_string(), a["payload"].clone()))
        .collect();
    for case in fixture["cases"].as_array().unwrap() {
        let have: Option<BTreeSet<String>> = serde_json::from_value(case["equipment"].clone()).unwrap();
        let limit = case["limit"].as_u64().unwrap_or(8) as usize;
        let got: Vec<Value> =
            reads::alternatives(case["activity_id"].as_str().unwrap(), &library, have.as_ref(), limit)
                .iter()
                .map(|s| json!({"id": s.id, "score": s.score, "missing_equipment": s.missing_equipment}))
                .collect();
        assert_eq!(Value::from(got), case["expect"], "{}", case["name"]);
    }
}
