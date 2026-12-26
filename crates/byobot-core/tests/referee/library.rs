//! Checks every file in library/, the activity library that ships with byobot.

use std::collections::BTreeSet;
use std::path::PathBuf;

use byobot_core::contract::Contract;
use serde_json::{Map, Value};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library")
}

fn read(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// Each piece of equipment's id and name, in the vocabulary's order.
fn equipment() -> Vec<(String, String)> {
    let all = read(root().join("vocabulary.json"));
    let items = all["equipment"].as_array().unwrap().iter().flat_map(|g| g["items"].as_array().unwrap().clone());
    items.map(|i| (i["id"].as_str().unwrap().into(), i["name"].as_str().unwrap().into())).collect()
}

fn vocabulary(kind: &str) -> BTreeSet<String> {
    let all = read(root().join("vocabulary.json"));
    all[kind].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

fn activities() -> Vec<(String, Map<String, Value>)> {
    let mut files: Vec<_> = std::fs::read_dir(root().join("activities")).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    files
        .into_iter()
        .map(|p| (p.file_stem().unwrap().to_str().unwrap().into(), read(p).as_object().unwrap().clone()))
        .collect()
}

fn names_of(v: Option<&Value>) -> BTreeSet<String> {
    v.and_then(Value::as_array).into_iter().flatten().map(|n| n.as_str().unwrap().to_string()).collect()
}

fn is_id(s: &str) -> bool {
    s.split('_').enumerate().all(|(i, w)| {
        let mut c = w.chars();
        c.next()
            .is_some_and(|f| if i == 0 { f.is_ascii_lowercase() } else { f.is_ascii_lowercase() || f.is_ascii_digit() })
            && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

#[test]
fn vocabulary_is_sorted_unique_names() {
    let all = read(root().join("vocabulary.json"));
    let kinds: BTreeSet<_> = all.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(kinds, BTreeSet::from(["equipment", "load_types", "movement_types", "muscles"]));
    for (kind, list) in all.as_object().unwrap().iter().filter(|(kind, _)| *kind != "equipment") {
        let list: Vec<_> = list.as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert!(list.is_sorted() && list.windows(2).all(|w| w[0] != w[1]), "{kind} must be sorted, without repeats");
        for name in list {
            let errors =
                Contract::shipped().unwrap().payload_errors("activity", &serde_json::json!({"name": name}), Some(name));
            assert!(errors.is_empty(), "{name}: {errors:?}");
        }
    }
    assert_eq!(all["movement_types"], serde_json::json!(["compound", "isolation"]));
}

#[test]
fn equipment_is_named_once_and_something_needs_it() {
    let (ids, names): (BTreeSet<_>, BTreeSet<_>) = equipment().into_iter().unzip();
    assert_eq!((ids.len(), names.len()), (equipment().len(), equipment().len()), "an id or a name repeats");
    assert!(ids.iter().all(|id| is_id(id)), "ids are lowercase words joined by underscores: {ids:?}");
    let needed: BTreeSet<_> = activities()
        .iter()
        .flat_map(|(_, a)| names_of(a.get("equipment")).into_iter().chain([a["load_type"].as_str().unwrap().into()]))
        .collect();
    let unused: Vec<_> = ids.difference(&needed).collect();
    assert!(unused.is_empty(), "no exercise needs {unused:?}");
}

#[test]
fn an_exercise_on_a_machine_names_the_machine() {
    for (id, a) in activities() {
        let machine = a["load_type"].as_str().unwrap().contains("machine");
        assert!(!machine || a.contains_key("equipment"), "{id}: name the machine in its equipment");
    }
}

#[test]
fn every_activity_is_valid_and_uses_the_vocabulary() {
    let (muscles, loads, movements) = (vocabulary("muscles"), vocabulary("load_types"), vocabulary("movement_types"));
    let equipment: BTreeSet<_> = equipment().into_iter().map(|(id, _)| id).collect();
    let mut seen = BTreeSet::new();
    for (id, a) in activities() {
        assert!(is_id(&id), "{id}: name the file by its id, lowercase words joined by underscores");
        let errors = Contract::shipped().unwrap().payload_errors("activity", &Value::Object(a.clone()), Some(&id));
        assert!(errors.is_empty(), "{id}: {errors:?}");
        assert!(!a.contains_key("id"), "{id}: the file name is the id");
        let targets = a.get("targets").and_then(Value::as_object).cloned().unwrap_or_default();
        let empty = |v: &Value| v.as_array().is_some_and(Vec::is_empty) || v.as_object().is_some_and(Map::is_empty);
        assert!(!a.values().chain(targets.values()).any(empty), "{id}: leave out empty lists");
        let (main, synergists) = (names_of(targets.get("main")), names_of(targets.get("synergists")));
        assert!(main.union(&synergists).all(|m| muscles.contains(m)), "{id}: use muscles from vocabulary.json");
        assert!(main.is_disjoint(&synergists), "{id}: a muscle is main or a synergist, not both");
        assert!(loads.contains(a["load_type"].as_str().unwrap()), "{id}: use a load type from vocabulary.json");
        assert!(names_of(a.get("equipment")).is_subset(&equipment), "{id}: use equipment from vocabulary.json");
        if let Some(m) = a.get("movement_type") {
            assert!(movements.contains(m.as_str().unwrap()), "{id}: use a movement type from vocabulary.json");
        }
        assert!(seen.insert(a["name"].as_str().unwrap().to_lowercase()), "{id}: its name is taken");
    }
}

#[test]
fn names_spell_an_ids_terms_one_way() {
    let terms =
        [("ez_bar", "EZ Bar"), ("one_arm", "One Arm"), ("plate_loaded", "Plate-Loaded"), ("trap_bar", "Trap Bar")];
    for (id, a) in activities() {
        let name = format!(" {} ", a["name"].as_str().unwrap().replace(['(', ')'], " "));
        for (term, spelled) in terms {
            if format!("_{id}_").contains(&format!("_{term}_")) {
                assert!(name.contains(&format!(" {spelled} ")), "{id}: write {term} as {spelled}");
            }
        }
    }
}
