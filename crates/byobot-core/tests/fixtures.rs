use byobot_core::contract::{Contract, sync_errors};
use byobot_core::ids::{derived, mac};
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
        assert_eq!(s["tombstone_event_id"], derived(&ns("source_deletion"), &json!([rid])).unwrap());
    }
    for o in ids["overlays"].as_array().unwrap() {
        let parts = json!([o["effect"], o["target"]["kind"], o["target"]["id"]]);
        assert_eq!(o["record_id"], derived(&ns("overlay"), &parts).unwrap());
    }
}

#[test]
fn every_contract_case_has_its_outcome_and_rule() {
    let contract = Contract::shipped();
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
