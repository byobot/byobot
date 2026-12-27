//! The command table: what each command takes, refuses and answers.

use byobot_core::error::Error;
use byobot_core::query;
use byobot_core::reads;
use byobot_core::review::readable_seconds;
use byobot_core::sources;
use byobot_core::store::{Change, Store};
use byobot_core::table::{command, command_named, commands};
use serde_json::{Value, json};

use crate::world::{Scratch, at};

const MON: &str = "01a2147e-0000-7000-8000-000000000001";
const WED: &str = "01a2147e-0000-7000-8000-000000000002";
const NEXT: &str = "01a2147e-0000-7000-8000-000000000003";
const TODAY: &str = "01a2147e-0000-7000-8000-000000000004";
const S1: &str = "01a2147e-0000-7000-8000-000000000004";
const PLAN: &str = "01a2147e-0000-7000-8000-000000000005";
const NOW: i64 = 1_779_548_400_000_000; // 2026-05-23T15:00:00Z

/// One store and the directory it's in.
struct Bench {
    store: Store,
    dir: Scratch,
}

fn bench() -> Bench {
    let dir = Scratch::new();
    Bench { store: dir.open("a", at(NOW, -300)), dir }
}

impl Bench {
    fn try_run(&mut self, name: &str, args: Value) -> Result<Value, Error> {
        let actor = json!({"kind": "human", "id": "me"});
        command_named(name).unwrap().run(&mut self.store, &actor, args.as_object().unwrap().clone())
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.try_run(name, args).unwrap()
    }

    fn log(&mut self, kind: &str, id: Option<&str>, payload: Value) -> Value {
        self.run("log", json!({"kind": kind, "id": id, "payload": payload}))
    }

    fn refused(&mut self, name: &str, args: Value) -> String {
        match self.try_run(name, args) {
            Err(Error::Invalid(m) | Error::NotFound(m)) => m,
            Err(Error::Hinted(m, d)) => format!("{m} {d}"),
            other => panic!("{name} wasn't refused: {other:?}"),
        }
    }
}

fn rid(out: &Value) -> String {
    out["events"][0]["record"]["id"].as_str().unwrap().into()
}

#[test]
fn names_are_lowercase_and_unique() {
    let mut tools: Vec<String> = commands().iter().map(|c| c.tool()).collect();
    assert!(tools.iter().all(|t| t.chars().all(|c| c.is_ascii_lowercase() || c == '_')), "{tools:?}");
    let n = tools.len();
    tools.sort();
    tools.dedup();
    assert_eq!(tools.len(), n);
    let name = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_lowercase())
            && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    for c in commands() {
        assert!(
            c.name.split(' ').count() <= 2 && c.name.split(' ').all(name),
            "{:?}: one or two lowercase words",
            c.name
        );
        for p in &c.params {
            assert!(name(p.name), "{} {:?}: lowercase with underscores", c.name, p.name);
            assert!(p.choices.iter().all(|v| name(v)), "{} {}: {:?}", c.name, p.name, p.choices);
        }
        let schema = c.input_schema();
        assert_eq!(schema["additionalProperties"], false);
        assert!(c.params.iter().all(|p| !p.help.is_empty()), "{}", c.name);
        assert!(
            c.params.iter().all(|p| p.positional || !p.required),
            "{}: a required argument is given in order",
            c.name
        );
        assert!(c.params.is_sorted_by_key(|p| !p.positional), "{}: arguments given in order come first", c.name);
        assert!(!c.destructive || c.writes, "{}", c.name);
    }
    let named = |f: fn(&byobot_core::table::Command) -> bool| -> Vec<&str> {
        commands().iter().filter(|c| f(c)).map(|c| c.name).collect()
    };
    assert_eq!(named(|c| c.destructive), ["remove", "erase", "undo", "resolve"]);
    assert_eq!(
        named(|c| c.writes && !c.destructive),
        [
            "log",
            "edit",
            "correct",
            "exclude",
            "same_as",
            "import activities",
            "equipment change",
            "workout swap",
            "workout change",
            "workout move",
            "workout add",
            "workout remove",
            "workout keep"
        ]
    );
    assert_eq!(named(|c| !c.agents), ["erase"]);
    assert_eq!(named(|c| c.agents && !c.server), ["sync refused"], "a server keeps no refusals");
    assert!(!command("new", "", vec![], |_, _, _| Ok(Value::Null)).server, "a new command stays off servers");
    assert!(command_named("describe").unwrap().description.starts_with("Run it before writing SQL"));
    assert!(command_named("status").unwrap().description.is_empty());
    let table = &command_named("describe").unwrap().params[0];
    assert!(table.positional && !table.required, "an optional argument may be given in order");
}

#[test]
fn a_command_s_help_is_its_summary_then_its_description() {
    let log = command_named("log").unwrap();
    assert_eq!(log.help(), format!("{} {}", log.summary, log.description));
    let plain = commands().iter().find(|c| c.description.is_empty()).unwrap();
    assert_eq!(plain.help(), plain.summary);
}

#[test]
fn each_argument_says_its_type_and_limits_to_agents() {
    let props = |name: &str| command_named(name).unwrap().input_schema()["properties"].clone();
    let describe = props("describe");
    assert_eq!(
        describe["table"],
        json!({"type": "string", "description": "The table or view. Leave out to list them all."})
    );
    assert_eq!(props("undo")["event_id"]["minLength"], 1);
    assert_eq!(
        describe["values"],
        json!({"type": "integer", "description": "At most this many commonest values per column.",
            "minimum": 0, "maximum": 100, "default": 10})
    );
    assert_eq!(props("erase")["efforts"]["type"], "boolean");
    assert_eq!(props("resolve")["choice"]["type"], json!(["string", "object"]));
    assert!(props("validate")["document"].get("type").is_none(), "any JSON");
    assert!(props("log")["kind"]["enum"].as_array().unwrap().contains(&json!("effort")));
    let seen = &props("resolve")["seen"];
    assert_eq!((&seen["type"], &seen["items"]), (&json!(["array"]), &json!({"type": "string"})));
    assert_eq!(command_named("resolve").unwrap().input_schema()["required"], json!(["kind", "id", "choice", "seen"]));
}

#[test]
fn arguments_are_checked_before_a_command_runs() {
    let mut s = bench();
    assert!(s.refused("status", json!({"x": 1})).contains("status doesn't take x; it takes none"));
    assert!(s.refused("list", json!({"kind": "effort", "colour": 1})).contains("doesn't take colour; it takes kind"));
    assert_eq!(s.refused("list", json!({})), "list needs kind");
    assert!(s.refused("list", json!({"kind": "nope"})).starts_with("kind must be one of"));
    assert_eq!(s.refused("list", json!({"kind": "effort", "limit": -1})), "limit must be from 0 to 1000000");
    assert_eq!(s.refused("list", json!({"kind": "effort", "limit": "5"})), "limit must be a whole number");
    assert_eq!(s.refused("list", json!({"kind": "effort", "limit": 5.5})), "limit must be a whole number");
    let whole: Value = serde_json::from_str(r#"{"kind": "observation", "limit": 1.0e0}"#).unwrap();
    s.log("observation", None, json!({"code": "body_mass", "value": 80, "unit": "kg"}));
    s.log("observation", None, json!({"code": "body_mass", "value": 81, "unit": "kg"}));
    assert_eq!(s.run("list", whole)["count"], 1, "1.0e0 is the whole number 1");
    assert_eq!(s.refused("list", json!({"kind": 5})), "kind must be text");
    assert_eq!(
        s.refused("erase", json!({"kind": "session", "id": "x", "efforts": 1})),
        "efforts must be true or false"
    );
    assert_eq!(s.refused("log", json!({"kind": "plan", "payload": "x"})), "payload must be an object or a list");
    assert_eq!(
        s.refused("resolve", json!({"kind": "effort", "id": "x", "choice": 5, "seen": []})),
        "choice must be text or an object"
    );
    assert_eq!(
        s.refused("resolve", json!({"kind": "effort", "id": "x", "choice": "remove", "seen": [1]})),
        "seen must be a list of text"
    );
    assert_eq!(
        s.refused("log", json!({"kind": "plan", "payload": []})),
        "payload must be an object; a list is a batch"
    );
    assert_eq!(s.refused("log", json!({"kind": "batch", "payload": [1]})), "a batch is a list of {kind, id?, payload}");
    assert_eq!(
        s.refused("log", json!({"kind": "batch", "id": "example_gym", "payload": []})),
        "a batch takes no id; give each record its own"
    );
    assert_eq!(
        s.refused("resolve", json!({"kind": "effort", "id": "", "choice": "remove", "seen": []})),
        "id can't be empty"
    );
    let listed = s.run("list", json!({"kind": "effort", "id": null}));
    assert_eq!((listed["count"].clone(), listed["truncated"].clone()), (json!(0), json!(false)));
}

#[test]
fn a_planned_session_must_name_records_that_exist() {
    let mut s = bench();
    let plan = |activity: &str| {
        json!({"time": {"start": "2026-11-25T00:00:00", "end": "2026-11-26T00:00:00"}, "name": "Legs", "location_id": "example_gim",
            "blocks": [{"efforts": [{"activity_id": activity}]}], "links": {"part_of": {"kind": "plan", "id": PLAN}}})
    };
    let why = s.refused("log", json!({"kind": "planned_session", "payload": plan("back_squat")}));
    assert!(why.contains("the planned session names records that don't exist"), "{why}");
    assert!(why.contains("barbell_back_squat") && why.contains("example_gim") && why.contains("\"plan\""), "{why}");

    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    let batch = json!([{"kind": "plan", "id": PLAN, "payload": {"name": "Strength", "starts_on": "2026-11-23"}},
        {"kind": "planned_session", "payload": plan("barbell_back_squat")}]);
    let why = s.refused("log", json!({"kind": "batch", "payload": batch}));
    assert!(why.contains("example_gim") && why.contains("example_gym") && !why.contains("\"plan\""), "{why}");
    batch_ok(&mut s, batch);
}

#[test]
fn a_record_over_one_mib_is_refused() {
    let mut s = bench();
    let effort = json!({"activity_id": "barbell_back_squat", "notes": "💪".repeat(4000)});
    let payload = json!({"time": {"start": "2026-11-25T00:00:00", "end": "2026-11-26T00:00:00"}, "name": "Legs", "blocks": [{"efforts": vec![effort; 100]}]});
    let why = s.refused("log", json!({"kind": "planned_session", "payload": payload}));
    assert_eq!(why, "the event is over 1048576 bytes");
}

fn batch_ok(s: &mut Bench, mut batch: Value) {
    batch[1]["payload"]["location_id"] = "example_gym".into();
    let out = s.log("batch", None, batch);
    let batches: Vec<&Value> = out["events"].as_array().unwrap().iter().map(|e| &e["batch"]).collect();
    assert!(batches[0].is_string() && batches.iter().all(|b| *b == batches[0]), "one batch: {batches:?}");
    let ps = out["events"][1]["record"]["id"].as_str().unwrap().to_string();
    let why = s.refused("edit", json!({"kind": "planned_session", "id": ps, "patch": {"location_id": "nowhere"}}));
    assert!(why.contains("nowhere"), "{why}");
}

#[test]
fn import_activities_keeps_yours_unless_told() {
    let mut s = bench();
    let row = json!({"id": "x.row", "name": "Row", "targets": {"main": ["lats"]}});
    let out = s.run("import activities", json!({"activities": [row]}));
    assert_eq!(out, json!({"added": ["x.row"], "replaced": [], "kept": []}));
    let mut renamed = row.clone();
    renamed["name"] = "Cable row".into();
    let out = s.run("import activities", json!({"activities": {"activities": [renamed.clone()]}}));
    assert_eq!(out, json!({"added": [], "replaced": [], "kept": ["x.row"]}));
    let out = s.run("import activities", json!({"activities": [renamed.clone()], "existing": "replace"}));
    assert_eq!(out, json!({"added": [], "replaced": ["x.row"], "kept": []}));
    let out = s.run("import activities", json!({"activities": [renamed], "existing": "replace"}));
    assert_eq!(out["kept"], json!(["x.row"]));
    let why = s.refused("import activities", json!({"activities": [{"name": "Row"}]}));
    assert!(why.contains("activity 0 is not valid") && why.contains("it needs an id"), "{why}");
    let why = s.refused("import activities", json!({"activities": [row, row]}));
    assert_eq!(why, "activity 1 repeats x.row");
    let why = s.refused("import activities", json!({"activities": [1]}));
    assert!(why.starts_with("activities must be a list of objects"), "{why}");
    assert!(s.try_run("import activities", json!({"activities": [{"id": "row", "name": "Row"}]})).is_err());
    s.run("erase", json!({"kind": "activity", "id": "x.row"}));
    let gone = s.try_run("import activities", json!({"activities": [row]}));
    assert!(matches!(gone, Err(Error::Conflict(m)) if m.contains("was erased")));
}

#[test]
fn list_refuses_filters_that_dont_fit_and_says_when_cut_short() {
    let mut s = bench();
    for reps in [5, 6, 7] {
        let at = format!("2026-11-2{reps}T10:00:00-05:00");
        s.log(
            "effort",
            None,
            json!({"activity_id": "barbell_back_squat", "time": {"start": at},
            "metrics": {"reps": {"value": reps}}}),
        );
    }
    let why = s.refused("list", json!({"kind": "session", "muscle": "lats"}));
    assert!(why.starts_with("muscle doesn't apply to list session; it fits activity"), "{why}");
    assert!(s.refused("list", json!({"kind": "effort", "detail": "brief"})).starts_with("detail brief doesn't apply"));
    let out = s.run("list", json!({"kind": "effort", "limit": 2}));
    assert_eq!((out["count"].clone(), out["truncated"].clone()), (json!(2), json!(true)));
    assert_eq!(out["items"][0]["metrics"]["reps"]["value"], 7.0);
    assert_eq!(out["untrusted_text"]["in"], json!(["items"]));
    let out = s.run("list", json!({"kind": "effort", "since": "2026-11-26", "until": "2026-11-26"}));
    assert_eq!(out["count"], 1, "until takes the day it names");
    let out = s.run("list", json!({"kind": "effort", "until": "2026-11-26T15:00:00Z"}));
    assert_eq!(out["count"], 1, "until stops before a timestamp");
    let out = s.run("list", json!({"kind": "effort", "since": "2026-11-26T14:59:59Z"}));
    assert_eq!(out["count"], 2);
    for bad in ["tomorrow", "2026-02-30"] {
        let why = s.refused("list", json!({"kind": "effort", "until": bad}));
        assert!(why.contains("is not a date (YYYY-MM-DD) or a timestamp"), "{why}");
    }
    let one = s.run("list", json!({"kind": "effort", "id": out["items"][1]["id"]}));
    assert_eq!(one["count"], 1);
    assert_eq!(s.run("list", json!({"kind": "effort", "activity": "x.none"}))["count"], 0);
}

#[test]
fn list_bounds_a_kind_with_only_a_date_by_that_date() {
    let mut s = bench();
    for day in [25, 26, 27] {
        s.log("plan", None, json!({"name": "Block", "starts_on": format!("2026-11-{day}")}));
    }
    let on = |s: &mut Bench, since: &str, until: &str| {
        s.run("list", json!({"kind": "plan", "since": since, "until": until}))["count"].clone()
    };
    assert_eq!(on(&mut s, "2026-11-26", "2026-11-26"), 1, "until takes the day it names");
    assert_eq!(on(&mut s, "2026-11-25", "2026-11-26T12:00:00-05:00"), 1, "until stops before a timestamp's day");
}

#[test]
fn list_bounds_planned_sessions_by_when_they_start() {
    let mut s = bench();
    for day in [25, 26, 27] {
        let start = format!("2026-11-{day}T18:00:00-05:00");
        s.log(
            "planned_session",
            None,
            json!({"time": {"start": start}, "name": "Pull",
            "blocks": [{"efforts": [{"activity_id": "barbell_back_squat"}]}]}),
        );
    }
    let on = |s: &mut Bench, since: &str, until: &str| {
        s.run("list", json!({"kind": "planned_session", "since": since, "until": until}))["count"].clone()
    };
    assert_eq!(on(&mut s, "2026-11-26", "2026-11-26"), 1, "a date takes the whole day");
    assert_eq!(on(&mut s, "2026-11-25", "2026-11-26T12:00:00-05:00"), 1, "a timestamp stops at that instant");
    assert_eq!(on(&mut s, "2026-11-25T19:00:00-05:00", "2026-11-27T18:00:01-05:00"), 2, "both ends by the start");
}

#[test]
fn list_activities_by_library_muscle_and_equipment() {
    let mut s = bench();
    s.run(
        "import activities",
        json!({"activities": [{"id": "x.fly", "name": "Fly", "load_type": "cable",
        "targets": {"main": ["chest"]}}]}),
    );
    let mine = s.run("list", json!({"kind": "activity", "library": false}));
    assert_eq!(mine["count"], 1);
    let library = s.run("list", json!({"kind": "activity", "library": true, "limit": 1000}))["count"].clone();
    assert!(library.as_i64().unwrap() > 100);
    let cable = s.run("list", json!({"kind": "activity", "equipment": "cable", "muscle": "chest", "limit": 1000}));
    let ids: Vec<&str> = cable["items"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"x.fly"), "{ids:?}");
    for nothing in [json!({"muscle": "zzz"}), json!({"equipment": "zzz"})] {
        let mut args = json!({"kind": "activity"});
        args.as_object_mut().unwrap().extend(nothing.as_object().unwrap().clone());
        assert_eq!(s.run("list", args)["count"], 0, "{nothing}");
    }
    let brief = s.run("list", json!({"kind": "activity", "detail": "brief", "limit": 1}));
    let keys: Vec<&String> = brief["items"][0].as_object().unwrap().keys().collect();
    assert!(keys.len() < 9 && keys.iter().any(|k| *k == "id"), "{keys:?}");
    let full = s.run("list", json!({"kind": "activity", "limit": 1}));
    assert!(full["items"][0].as_object().unwrap().len() > keys.len(), "{full}");
}

#[test]
fn list_shows_payloads_as_written() {
    let mut s = bench();
    s.log("location", Some("home"), json!({"name": "Home", "equipment": ["band"]}));
    let out = s.run("list", json!({"kind": "location", "detail": "payload"}));
    assert_eq!(out["items"], json!([{"id": "home", "payload": {"name": "Home", "equipment": ["band"]}}]));
    let shipped = s.run("list", json!({"kind": "activity", "id": "barbell_back_squat", "detail": "payload"}));
    assert!(shipped["items"][0]["payload"]["name"].is_string(), "{shipped}");
    assert!(s.refused("list", json!({"kind": "workout", "detail": "payload"})).starts_with("detail payload"));
}

#[test]
fn swap_list_uses_the_equipment_where_you_train() {
    let mut s = bench();
    s.log("location", Some("example_gym"), json!({"name": "Example gym", "equipment": ["cable"]}));
    s.log("location", Some("home"), json!({"name": "Home"}));
    let at_gym = s.run("swap list", json!({"activity": "pull_up_overhand_grip", "location": "example_gym"}));
    assert_eq!(at_gym["equipment"], json!(["cable"]));
    let top = &at_gym["items"][0];
    assert!(top["id"].as_str().unwrap().starts_with("cable_") && top["missing_equipment"] == json!([]), "{top}");
    assert_eq!(
        s.run("swap list", json!({"activity": "pull_up_overhand_grip", "location": "home"}))["equipment"],
        Value::Null
    );
    s.log("setting", Some("equipment"), json!({"value": ["dumbbell"]}));
    assert_eq!(s.run("swap list", json!({"activity": "pull_up_overhand_grip"}))["equipment"], json!(["dumbbell"]));
    let home = s.run("swap list", json!({"activity": "pull_up_overhand_grip", "location": "home"}));
    assert_eq!(home["equipment"], Value::Null, "a location without a list has everything, whatever the setting says");
    assert_eq!(
        s.run("swap list", json!({"activity": "pull_up_overhand_grip", "limit": 2}))["items"].as_array().unwrap().len(),
        2
    );
    assert!(matches!(s.try_run("swap list", json!({"activity": "x.nothing"})), Err(Error::NotFound(_))));
    let nowhere = s.try_run("swap list", json!({"activity": "pull_up_overhand_grip", "location": "nowhere"}));
    assert!(matches!(nowhere, Err(Error::NotFound(_))));
}

fn has(list: &Value, item: &str) -> bool {
    list.as_array().unwrap().contains(&item.into())
}

#[test]
fn a_location_has_everything_until_its_equipment_is_listed() {
    let mut s = bench();
    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    s.log("location", Some("home"), json!({"name": "Home", "equipment": ["bench", "dumbbell"]}));
    s.log("activity", Some("x.sled_push"), json!({"name": "Sled Push", "equipment": ["sled"]}));
    let listed = |s: &mut Bench, at: &str| s.run("equipment list", json!({"location": at}));

    let gym = listed(&mut s, "example_gym");
    assert!(has(&gym["equipment"], "leg_press") && has(&gym["equipment"], "sled"), "{gym}");
    assert_eq!(gym["missing"], json!([]));
    for not_kit in ["machine", "plate_loaded_machine", "bodyweight"] {
        assert!(!has(&gym["equipment"], not_kit), "{not_kit} is how a thing is loaded, not a thing a gym has");
    }

    let home = listed(&mut s, "home");
    assert_eq!(home["equipment"], json!(["bench", "dumbbell"]));
    assert!(has(&home["missing"], "leg_press") && has(&home["missing"], "sled"), "{home}");

    squat(&mut s, "2026-11-18T18:00:00Z", Some("home"), None, Some(100));
    assert_eq!(listed(&mut s, "home")["equipment"], json!(["bench", "dumbbell"]), "an exercise done there adds none");
    let swaps = s.run("swap list", json!({"activity": "machine_leg_press", "location": "home", "limit": 100}));
    assert_eq!(swaps["equipment"], json!(["bench", "dumbbell"]));
    let hack = swaps["items"].as_array().unwrap().iter().find(|i| i["id"] == "hack_squat").unwrap();
    assert_eq!(hack["missing_equipment"], json!(["hack_squat_machine"]), "it names the machine");
}

#[test]
fn equipment_change_adds_to_and_takes_from_what_a_location_has() {
    let mut s = bench();
    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    s.log("location", Some("home"), json!({"name": "Home", "equipment": ["bench"]}));
    let mut change = |at: &str, has: Value, lacks: Value| {
        s.run("equipment change", json!({"location": at, "has": has, "lacks": lacks}));
        s.run("equipment list", json!({"location": at}))
    };
    assert_eq!(change("home", json!(["dumbbell", "band"]), json!(["bench"]))["equipment"], json!(["band", "dumbbell"]));
    assert_eq!(change("home", json!([]), json!(["band", "dumbbell"]))["equipment"], json!([]), "it can have nothing");
    let gym = change("example_gym", json!([]), json!(["pendulum_squat_machine"]));
    assert_eq!(gym["missing"], json!(["pendulum_squat_machine"]), "all the rest is listed now");
    let why = s.refused("equipment change", json!({"location": "home", "has": ["band"], "lacks": ["band"]}));
    assert_eq!(why, "band is in both has and lacks");
    assert!(matches!(s.try_run("equipment list", json!({"location": "nowhere"})), Err(Error::NotFound(_))));
}

#[test]
fn equipment_byobot_does_not_know_works_like_the_rest() {
    let mut s = bench();
    s.log("location", Some("example_gym"), json!({"name": "Example gym", "equipment": ["bench"]}));
    s.log("location", Some("home"), json!({"name": "Home", "equipment": ["bench"]}));
    s.log("location", Some("park"), json!({"name": "Park"}));
    s.run("equipment change", json!({"location": "example_gym", "has": ["belt_squat"]}));
    assert!(has(&s.run("equipment list", json!({"location": "home"}))["missing"], "belt_squat"));
    assert!(has(&s.run("equipment list", json!({"location": "park"}))["equipment"], "belt_squat"));

    let squat = json!({"name": "Belt Squat", "equipment": ["belt_squat"], "targets": {"main": ["quads"]}});
    s.log("activity", Some("x.belt_squat"), squat);
    let mut missing = |at: &str| {
        let swaps = s.run("swap list", json!({"activity": "machine_leg_press", "location": at, "limit": 1000}));
        let found = swaps["items"].as_array().unwrap().iter().find(|i| i["id"] == "x.belt_squat").unwrap().clone();
        found["missing_equipment"].clone()
    };
    assert_eq!(missing("example_gym"), json!([]));
    assert_eq!(missing("home"), json!(["belt_squat"]));
}

#[test]
fn a_location_from_before_version_3_has_everything_but_what_it_lacks() {
    let mut s = bench();
    let me = json!({"kind": "human", "id": "me"});
    let mut older = |id: &str, version: u64, payload: Value| {
        let (kind, op) = ("location".into(), "put".into());
        let change = Change {
            kind,
            id: id.into(),
            op,
            payload: Some(payload),
            kind_version: Some(version),
            ..Change::default()
        };
        s.store.write(&me, &[change]).unwrap();
    };
    older("home", 1, json!({"name": "Home", "equipment": ["dumbbell"]}));
    older("example_gym", 2, json!({"name": "Example gym", "equipment": ["cable"], "lacks": ["barbell"]}));
    older("garage", 1, json!({"name": "Garage", "equipment": ["belt_squat", "bench", "machine"]}));
    let both = json!(["machine", "plate_loaded_machine"]);
    older("no_machines", 2, json!({"name": "No machines", "equipment": ["belt_squat"], "lacks": both}));
    older("no_stacks", 2, json!({"name": "No stacks", "lacks": ["machine"]}));
    let listed = |s: &mut Bench, at: &str| s.run("equipment list", json!({"location": at}));
    assert_eq!(listed(&mut s, "home")["missing"], json!([]));
    assert_eq!(listed(&mut s, "example_gym")["missing"], json!(["barbell", "belt_squat"]));
    let has =
        |s: &mut Bench, at: &str, item: &str| listed(s, at)["equipment"].as_array().unwrap().iter().any(|e| e == item);
    assert_eq!(listed(&mut s, "garage")["missing"], json!([]));
    assert!(has(&mut s, "garage", "belt_squat"), "one the vocabulary doesn't name is kept");
    assert!(!has(&mut s, "garage", "machine"), "that was a kind of load, not a machine");
    for (item, at_no_machines, at_no_stacks) in [
        ("belt_squat", true, false),
        ("pec_deck", false, false),
        ("leg_press", false, true),
        ("hack_squat_machine", false, true),
        ("smith_machine", true, true),
        ("lat_pulldown", true, true),
        ("bench", true, true),
    ] {
        assert_eq!(has(&mut s, "no_machines", item), at_no_machines, "{item} with no machines");
        assert_eq!(has(&mut s, "no_stacks", item), at_no_stacks, "{item} with plate-loaded ones only");
    }

    let renamed = s.run("edit", json!({"kind": "location", "id": "example_gym", "patch": {"name": "The gym"}}));
    let written = s.store.event(renamed["events"][0]["id"].as_str().unwrap()).unwrap().unwrap();
    assert_eq!(written["kind_version"], 3, "a change to it is written as today's");
    assert_eq!(listed(&mut s, "example_gym")["missing"], json!(["barbell", "belt_squat"]));
    s.run("undo", json!({"event_id": renamed["events"][0]["id"]}));
    assert_eq!(listed(&mut s, "example_gym")["missing"], json!(["barbell", "belt_squat"]));
}

fn squat(s: &mut Bench, start: &str, location: Option<&str>, session: Option<&str>, load: Option<i64>) {
    let mut payload = json!({"activity_id": "barbell_back_squat", "time": {"start": start},
        "metrics": {"reps": {"value": 5}}});
    if let Some(load) = load {
        payload["metrics"]["load"] = json!({"value": load, "unit": "kg"});
    }
    if let Some(l) = location {
        payload["location_id"] = l.into();
    }
    if let Some(id) = session {
        payload["links"] = json!({"part_of": {"kind": "session", "id": id}});
    }
    s.log("effort", None, payload);
}

#[test]
fn effort_history_compares_loads_only_at_one_location() {
    let mut s = bench();
    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    s.log("location", Some("home"), json!({"name": "Home"}));
    let sid = rid(&s.log(
        "session",
        None,
        json!({"location_id": "example_gym",
        "time": {"start": "2026-11-18T18:00:00Z"}}),
    ));
    squat(&mut s, "2026-11-18T18:00:00Z", None, Some(&sid), Some(100));
    squat(&mut s, "2026-11-18T18:05:00Z", None, Some(&sid), Some(105));
    squat(&mut s, "2026-11-20T18:00:00Z", Some("home"), None, Some(60));

    let history = |s: &mut Bench, args: Value| s.run("effort history", args);
    let gym = history(&mut s, json!({"activity": "barbell_back_squat", "location": "example_gym"}));
    assert_eq!(gym["elsewhere"], false);
    let [time] = gym["times"].as_array().unwrap().as_slice() else { panic!("{gym}") };
    assert_eq!(
        (&time["session_id"], &time["location_id"], &time["date"]),
        (&json!(sid), &json!("example_gym"), &json!("2026-11-18"))
    );
    let loads: Vec<&Value> = time["sets"].as_array().unwrap().iter().map(|s| &s["metrics"]["load"]["value"]).collect();
    assert_eq!(loads, [&json!(100), &json!(105)], "whole numbers read back whole");
    assert_eq!(time["sets"][0]["metrics"]["reps"], json!({"value": 5}));

    let anywhere = history(&mut s, json!({"activity": "barbell_back_squat"}));
    let at: Vec<&Value> = anywhere["times"].as_array().unwrap().iter().map(|t| &t["location_id"]).collect();
    assert_eq!(at, [&json!("home"), &json!("example_gym")]);
    let one = history(&mut s, json!({"activity": "barbell_back_squat", "limit": 1}));
    assert_eq!(one["times"].as_array().unwrap().len(), 1);
    let new_gym = history(&mut s, json!({"activity": "barbell_back_squat", "location": "other_gym"}));
    assert_eq!((&new_gym["elsewhere"], &new_gym["times"][0]["location_id"]), (&json!(true), &json!("home")));
    assert!(matches!(s.try_run("effort history", json!({"activity": "x.nothing"})), Err(Error::NotFound(_))));
    let never = history(&mut s, json!({"activity": "ab_wheel"}));
    assert_eq!(never["times"], json!([]));
    let before = json!({"activity": "barbell_back_squat", "location": "home", "until": "2026-11-20T18:00:00Z"});
    let before = history(&mut s, before);
    assert_eq!((&before["elsewhere"], &before["times"][0]["session_id"]), (&json!(true), &json!(sid)));
}

#[test]
fn an_assisted_set_keeps_to_its_gym_and_a_warmup_says_so() {
    let mut s = bench();
    let set = |at: &str, gym: &str, kg: i64, warmup: bool| {
        let mut p = json!({"activity_id": "assisted_pull_up", "location_id": gym, "time": {"start": at},
            "metrics": {"assistance": {"value": kg, "unit": "kg"}, "reps": {"value": 8}}});
        if warmup {
            p["warmup"] = true.into();
        }
        p
    };
    s.log("effort", None, set("2026-11-18T18:00:00Z", "example_gym", 40, true));
    s.log("effort", None, set("2026-11-18T18:05:00Z", "example_gym", 20, false));
    s.log("effort", None, set("2026-11-20T18:00:00Z", "home", 30, false));
    let out = s.run("effort history", json!({"activity": "assisted_pull_up", "location": "example_gym"}));
    let warmups: Vec<Option<&Value>> =
        out["times"].as_array().unwrap().iter().map(|t| t["sets"][0].get("warmup")).collect();
    assert_eq!((&out["elsewhere"], warmups), (&json!(false), vec![None, Some(&json!(true))]));
    let activity = s.run("list", json!({"kind": "activity", "id": "assisted_pull_up", "detail": "payload"}));
    assert_eq!(activity["items"][0]["payload"]["default_metrics"], json!(["assistance", "reps"]), "{activity}");
    s.log("planned_session", Some(MON), json!({"time": {"start": "2026-11-25T18:00:00Z"}, "name": "Pull",
        "blocks": [{"efforts": [{"activity_id": "assisted_pull_up", "warmup": true}, {"activity_id": "assisted_pull_up"}]}]}));
    let planned = s.run("list", json!({"kind": "planned_session", "id": MON}));
    let efforts = &planned["items"][0]["blocks"][0]["efforts"];
    assert_eq!((efforts[0].get("warmup"), efforts[1].get("warmup")), (Some(&json!(true)), None), "{planned}");
}

#[test]
fn effort_history_without_loads_ignores_the_location() {
    let mut s = bench();
    squat(&mut s, "2026-11-20T18:00:00Z", Some("home"), None, None);
    let out = s.run("effort history", json!({"activity": "barbell_back_squat", "location": "example_gym"}));
    assert_eq!((&out["elsewhere"], &out["times"][0]["location_id"]), (&json!(false), &json!("home")));
    assert_eq!(out["untrusted_text"]["in"], json!(["times"]));
    let set = out["times"][0]["sets"][0].as_object().unwrap();
    assert!(set.contains_key("metrics") && !set.contains_key("session_id") && set.values().all(|v| !v.is_null()));
}

#[test]
fn the_guide_describes_every_table_view_and_column_and_its_examples_run() {
    let mut s = bench();
    let guide = reads::guide().unwrap();
    let mut described: Vec<&String> = guide["objects"].as_object().unwrap().keys().collect();
    described.sort();
    let objects = query::objects().unwrap();
    assert_eq!(described, objects.keys().collect::<Vec<_>>());
    for (name, object) in objects {
        let about = &guide["objects"][name];
        let columns: Vec<&String> = about["columns"].as_object().unwrap().keys().collect();
        let mut want: Vec<&String> = object.columns.iter().map(|(c, _)| c).collect();
        let mut got = columns.clone();
        want.sort();
        got.sort();
        assert_eq!(got, want, "{name}");
        assert!(about["about"].as_str().is_some_and(|a| !a.is_empty()), "{name}");
    }
    for example in guide["examples"].as_array().unwrap() {
        s.run("query", json!({"sql": example["sql"]}));
    }
    let served = s.run("schema", json!({"name": "guide"}));
    assert_eq!(served["name"], "guide");
    assert!(served["objects"]["daily"].is_object() && served["examples"].is_array());
}

#[test]
fn the_guide_s_plan_is_one_log_takes() {
    let mut s = bench();
    let text = s.run("planning", json!({}))["planning"].as_str().unwrap().to_string();
    let example = text.split("```json").nth(1).unwrap().split("```").next().unwrap();
    s.run("log", serde_json::from_str(example).unwrap());
    let plan = &s.run("review", json!({}))["plans"][0];
    assert!(plan["notes"].as_str().unwrap().contains("knee"), "{plan}");
}

#[test]
fn a_review_shows_what_is_in_the_next_two_weeks_of_sessions() {
    let mut s = bench();
    let day = |start: &str, end: &str| {
        json!({"kind": "planned_session", "payload": {"name": "Legs", "time": {"start": start, "end": end}, "blocks": [
            {"rounds": 3, "metrics": {"rest": {"value": 90, "unit": "s"}}, "efforts": [{"activity_id": "goblet_squat",
                "notes": "Heels down",
                "metrics": {"reps": {"min": 8, "max": 10}, "load": {"value": 25, "unit": "[lb_av]"}}}]}]}})
    };
    let sessions =
        [day("2026-05-25T00:00:00", "2026-05-26T00:00:00"), day("2026-06-06T00:00:00", "2026-06-07T00:00:00")];
    s.run("log", json!({"kind": "batch", "payload": sessions}));
    let upcoming = s.run("review", json!({}))["upcoming"].clone();
    let block = &upcoming[0]["blocks"][0];
    assert_eq!((&block["rounds"], &block["metrics"]["rest"]), (&json!(3), &json!("1 min 30 s")));
    assert_eq!(block["efforts"][0]["metrics"], json!({"reps": "8-10", "load": "25 [lb_av]"}));
    assert_eq!(block["efforts"][0]["notes"], "Heels down");
    assert_eq!(upcoming[1].get("blocks"), None);
}

#[test]
fn schema_names_every_schema_and_serves_each() {
    let mut s = bench();
    let listed = s.run("schema", json!({}));
    for name in listed["schemas"].as_array().unwrap() {
        assert!(s.run("schema", json!({"name": name})).is_object(), "{name}");
    }
    for name in ["common", "records", "event", "sync"] {
        let id = s.run("schema", json!({"name": name}))["$id"].as_str().unwrap().to_string();
        assert!(id.ends_with(&format!("/{name}.schema.json")), "{name}: {id}");
    }
    assert!(s.run("schema", json!({"name": "registry"}))["kinds"].is_object());
    assert!(s.run("schema", json!({"name": "sql"}))["ddl"].as_str().unwrap().contains("CREATE"));
    assert!(s.run("schema", json!({"name": "vocabulary"}))["name"] == "vocabulary");
}

#[test]
fn validate_answers_as_log_would() {
    let mut s = bench();
    let legs = json!({"time": {"start": "2026-11-25T00:00:00", "end": "2026-11-26T00:00:00"}, "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "barbell_back_squat"}]}]});
    let mut typo = legs.clone();
    typo["blocks"][0]["efforts"][0]["activity_id"] = "back_squat".into();
    let set = json!({"activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 5}}});
    let cases = [
        ("location", Some("example_gym"), json!({"name": "Example gym"}), true),
        ("location", None, json!({"name": "Example gym"}), false),
        ("location", Some("home"), json!({"name": 3}), false),
        ("planned_session", None, legs, true),
        ("planned_session", None, typo.clone(), false),
        ("effort", None, set, true),
    ];
    for (kind, id, document, valid) in cases {
        let checked = s.run("validate", json!({"kind": kind, "id": id, "document": document}));
        let logged = s.try_run("log", json!({"kind": kind, "id": id, "payload": document}));
        assert_eq!((checked["valid"].clone(), logged.is_ok()), (json!(valid), valid), "{checked} {logged:?}");
    }
    let taken = json!({"kind": "location", "id": "example_gym", "document": {"name": "Example gym"}});
    let checked = s.try_run("validate", taken.clone());
    let logged = s.try_run("log", json!({"kind": "location", "id": "example_gym", "payload": taken["document"]}));
    assert!(matches!(&checked, Err(Error::Conflict(m)) if m == "location example_gym already exists"), "{checked:?}");
    assert_eq!(format!("{checked:?}"), format!("{logged:?}"));
    let checked = s.run("validate", json!({"kind": "planned_session", "document": typo}));
    assert_eq!(checked["errors"], json!(["the planned session names records that don't exist"]));
    assert!(checked["details"][0]["did_you_mean"].as_array().unwrap().contains(&json!("barbell_back_squat")));
    let batch = json!([{"kind": "location", "id": "a", "payload": {"name": "A"}},
        {"kind": "location", "id": "b", "payload": {}}]);
    let checked = s.run("validate", json!({"kind": "batch", "document": batch}));
    assert!(checked["errors"][0].as_str().unwrap().starts_with("record 1: "), "{checked}");
    let not = s.run("validate", json!({"kind": "batch", "document": {}}));
    assert_eq!(not["errors"], json!(["a batch is a list of {kind, id?, payload}"]));
    assert_eq!(
        s.run("validate", json!({"kind": "event", "document": []}))["errors"],
        json!(["an event is a JSON object"])
    );
    assert_eq!(s.run("validate", json!({"kind": "event", "document": {}}))["valid"], false);
}

#[test]
fn writes_answer_with_their_events_and_take_back() {
    let mut s = bench();
    let out = s.log("plan", Some(PLAN), json!({"name": "Strength", "starts_on": "2026-11-23"}));
    let event = out["events"][0]["id"].as_str().unwrap().to_string();
    s.run("edit", json!({"kind": "plan", "id": PLAN, "patch": {"name": "Power"}}));
    let versions = s.run("versions", json!({"kind": "plan", "id": PLAN}));
    assert_eq!(versions["versions"].as_array().unwrap().len(), 2);
    assert_eq!(versions["record"]["current"], versions["versions"][1]["id"]);
    assert!(s.try_run("undo", json!({"event_id": event})).is_err());
    s.run("remove", json!({"kind": "plan", "id": PLAN, "reason": "done"}));
    assert_eq!(s.run("list", json!({"kind": "plan"}))["count"], 0);
    assert!(matches!(s.try_run("versions", json!({"kind": "plan", "id": "q"})), Err(Error::NotFound(_))));
    let status = s.run("status", json!({}));
    assert_eq!(status["schema_version"], 1);
    assert!(status["counts"].is_object() && status.get("clock_warnings").is_none());
    assert_eq!(s.run("conflicts", json!({}))["count"], 0);
}

#[test]
fn erase_says_what_still_links_to_the_record() {
    let mut s = bench();
    let sid = rid(&s.log("session", None, json!({"time": {"start": "2026-11-20T18:00:00Z"}})));
    squat(&mut s, "2026-11-20T18:00:00Z", None, Some(&sid), None);
    s.log("plan", Some(&sid), json!({"name": "Strength", "starts_on": "2026-11-23"}));
    let legs = json!({"name": "Legs", "time": {"start": "2026-11-25T00:00:00", "end": "2026-11-26T00:00:00"},
        "blocks": [{"efforts": [{"activity_id": "barbell_back_squat"}]}], "links": {"part_of": {"kind": "plan", "id": sid}}});
    s.log("planned_session", None, legs);
    let out = s.run("erase", json!({"kind": "session", "id": sid}));
    let still: Vec<_> = out["still_linked"].as_array().unwrap().iter().map(|l| &l["kind"]).collect();
    assert_eq!(still, ["effort"]);
    let sid = rid(&s.log("session", None, json!({"time": {"start": "2026-11-21T18:00:00Z"}})));
    squat(&mut s, "2026-11-21T18:00:00Z", None, Some(&sid), None);
    let out = s.run("erase", json!({"kind": "session", "id": sid, "efforts": true}));
    let kinds: Vec<_> = out["events"].as_array().unwrap().iter().map(|e| &e["record"]["kind"]).collect();
    assert_eq!(kinds, ["session", "effort"], "efforts: true erases the session's efforts too");
}

#[test]
fn imports_take_corrections_exclusions_and_matches() {
    let mut s = bench();
    let workout = json!({"id": "w1", "start": "2026-11-20T17:00:00Z", "end": "2026-11-20T17:45:00Z",
        "timezone_offset": "-05:00", "sport_name": "running", "score_state": "SCORED",
        "updated_at": "2026-11-20T18:00:00Z", "score": {"strain": 8.1}});
    sources::ingest(&mut s.store, "whoop", &[("workout".into(), "w1".into(), workout)], &[]).unwrap();
    let imported = s.run("list", json!({"kind": "source_record"}));
    let id = imported["items"][0]["id"].as_str().unwrap().to_string();
    let missing = s.try_run("correct", json!({"id": "nope", "fields": {}}));
    assert!(matches!(missing, Err(Error::NotFound(m)) if m == "no source_record nope"));
    s.run("correct", json!({"id": id, "fields": {"name": "Easy run"}}));
    let sid = rid(&s.log("session", None, json!({"time": {"start": "2026-11-20T17:00:00Z"}})));
    assert!(matches!(s.try_run("same_as", json!({"id": id, "other_id": "x"})), Err(Error::NotFound(_))));
    s.run("same_as", json!({"id": id, "other_id": sid}));
    s.run("exclude", json!({"id": id}));
    assert!(s.run("versions", json!({"kind": "source_record", "id": id}))["versions"].is_array());
}

#[test]
fn source_records_list_by_when_they_were_revised() {
    let mut s = bench();
    let workout = |id: &str, updated_at: &str| {
        let w = json!({"id": id, "start": "2026-11-20T17:00:00Z", "end": "2026-11-20T17:45:00Z",
            "timezone_offset": "-05:00", "sport_name": "running", "score_state": "SCORED",
            "updated_at": updated_at, "score": {"strain": 8.1}});
        ("workout".to_string(), id.to_string(), w)
    };
    let both = [workout("w1", "2026-11-20T20:00:00-05:00"), workout("w2", "2026-11-20T19:00:00-08:00")];
    sources::ingest(&mut s.store, "whoop", &both, &[]).unwrap();
    let listed = s.run("list", json!({"kind": "source_record"}));
    let ids: Vec<&Value> = listed["items"].as_array().unwrap().iter().map(|r| &r["source_id"]).collect();
    assert_eq!(ids, ["w2", "w1"], "03:00Z comes before 01:00Z, newest first");
}

#[test]
fn a_workout_said_to_be_the_same_joins_that_one_not_one_it_overlaps() {
    let mut s = bench();
    let workout = json!({"id": "w1", "start": "2026-11-20T17:00:00Z", "end": "2026-11-20T17:45:00Z",
        "timezone_offset": "-05:00", "sport_name": "running", "score_state": "SCORED",
        "updated_at": "2026-11-20T18:00:00Z", "score": {"strain": 8.1}});
    sources::ingest(&mut s.store, "whoop", &[("workout".into(), "w1".into(), workout)], &[]).unwrap();
    let id = s.run("list", json!({"kind": "source_record"}))["items"][0]["id"].as_str().unwrap().to_string();
    let watch = json!({"value": "running", "start": "2026-11-20T17:05:00Z", "end": "2026-11-20T17:40:00Z", "raw": {}});
    sources::ingest(&mut s.store, "apple_health", &[("workout".into(), "h1".into(), watch)], &[]).unwrap();
    let overlapping = rid(&s.log("session", None, json!({"time": {"start": "2026-11-20T17:10:00Z"}})));
    let later = rid(&s.log("session", None, json!({"time": {"start": "2026-11-20T20:00:00Z"}})));
    let joined = |s: &mut Bench| {
        let sql = "SELECT workout_id FROM workout_items WHERE kind = 'source_record'";
        s.run("query", json!({"sql": sql}))["rows"].clone()
    };
    let both_in = |o: &str| json!([{"workout_id": o}, {"workout_id": o}]);
    assert_eq!(joined(&mut s), both_in(&overlapping));
    let said = s.run("same_as", json!({"id": id, "other_id": later}));
    assert_eq!(joined(&mut s), both_in(&later));
    let workouts = |s: &mut Bench, source: &str| {
        let out = s.run("list", json!({"kind": "workout", "source": source}));
        out["items"].as_array().unwrap().iter().map(|w| w["started_at"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(workouts(&mut s, "whoop"), [json!("2026-11-20T20:00:00Z")]);
    assert!(workouts(&mut s, "garmin").is_empty());
    let from = json!({"kind": "source_record", "id": id});
    assert_eq!(
        s.run("list", json!({"kind": "workout", "source": "whoop"}))["items"][0]["metrics"],
        json!({"duration": {"value": 2700, "unit": "s", "from": from}, "whoop_strain": {"value": 8.1, "from": from}})
    );
    s.run("undo", json!({"event_id": said["events"][0]["id"]}));
    assert_eq!(joined(&mut s), both_in(&overlapping));
}

#[test]
fn source_priority_picks_which_source_gives_each_value() {
    let mut s = bench();
    let band = json!({"id": "w1", "start": "2026-11-20T17:00:00Z", "end": "2026-11-20T17:45:00Z",
        "timezone_offset": "-05:00", "sport_name": "running", "score_state": "SCORED",
        "updated_at": "2026-11-20T18:00:00Z", "score": {"average_heart_rate": 140}});
    sources::ingest(&mut s.store, "whoop", &[("workout".into(), "w1".into(), band)], &[]).unwrap();
    let watch = json!({"value": "running", "start": "2026-11-20T17:00:00Z", "end": "2026-11-20T17:45:00Z",
        "raw": {"heart_rate_avg_bpm": 150}});
    sources::ingest(&mut s.store, "apple_health", &[("workout".into(), "h1".into(), watch)], &[]).unwrap();
    let heart_rate = |s: &mut Bench| {
        let sql = "SELECT value FROM workout_metrics WHERE code = 'heart_rate'";
        s.run("query", json!({"sql": sql}))["rows"][0]["value"].clone()
    };
    s.log("setting", Some("source_priority"), json!({"value": {"default": []}}));
    assert_eq!(heart_rate(&mut s), 140.0);
    let codes = |s: &mut Bench, order: Value| {
        let patch = json!({"value": {"codes": {"heart_rate": order}}});
        s.run("edit", json!({"kind": "setting", "id": "source_priority", "patch": patch}));
        heart_rate(s)
    };
    assert_eq!(codes(&mut s, json!(["apple_health"])), 150.0);
    assert_eq!(codes(&mut s, json!([])), 140.0);
}

#[test]
fn query_and_describe_read_the_store() {
    let mut s = bench();
    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    let rows = s.run("query", json!({"sql": "SELECT id FROM locations"}));
    assert_eq!(rows["rows"], json!([{"id": "example_gym"}]));
    let rows = s.run("query", json!({"sql": " ;\n SELECT id FROM locations"}));
    assert_eq!(rows["rows"], json!([{"id": "example_gym"}]));
    assert!(s.try_run("query", json!({"sql": "DELETE FROM locations"})).is_err());
    let refused = s.try_run("query", json!({"sql": "SELECT * FROM meta"})).unwrap_err().to_string();
    assert!(refused.contains("query refused"), "{refused}");
    let long =
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10000000) SELECT count(*) FROM n";
    let stopped = query::query(s.dir.0.join("a.db"), long, 10, 0.05).unwrap_err().to_string();
    assert!(stopped.starts_with("query stopped after 0.05 s"), "{stopped}");
    let all = s.run("describe", json!({}));
    assert!(all.is_object());
    let one = s.run("describe", json!({"table": "locations", "values": 1}));
    assert!(one["columns"].is_array() || one["columns"].is_object(), "{one}");
    let key = |s: &mut Bench, t: &str| s.run("describe", json!({"table": t}))["key"].clone();
    assert_eq!(key(&mut s, "daily"), json!(["date", "code"]));
    assert_eq!(key(&mut s, "workout_items"), json!(["kind", "id"]));
}

#[test]
fn describe_shows_each_columns_nulls_range_and_commonest_values() {
    let mut s = bench();
    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    s.log("location", Some("home"), json!({"name": "Home"}));
    let name = |s: &mut Bench, values: i64| {
        s.run("describe", json!({"table": "locations", "values": values}))["columns"][1].clone()
    };
    assert_eq!(
        name(&mut s, 1),
        json!({"name": "name", "type": "TEXT", "nulls": 0, "distinct": 2, "min": "Example gym", "max": "Home",
               "top": [{"value": "Example gym", "count": 1}]})
    );
    assert!(name(&mut s, 0).get("top").is_none());
    assert!(s.run("describe", json!({"table": "unprojected", "values": 5}))["columns"][0].get("top").is_none());
    s.log("location", Some("long"), json!({"name": "x".repeat(100)}));
    assert_eq!(name(&mut s, 1)["max"], json!("x".repeat(100)));
    for i in 0..97 {
        s.log("location", Some(&format!("gym_{i}")), json!({"name": format!("Gym {i}")}));
    }
    assert!(name(&mut s, 1).get("top").is_some());
    s.log("location", Some("one_more"), json!({"name": "Gym 97"}));
    assert!(name(&mut s, 1).get("top").is_none());
    s.log("location", Some("longer"), json!({"name": "x".repeat(101)}));
    assert_eq!(name(&mut s, 1), json!({"name": "name", "type": "TEXT", "nulls": 0, "distinct": 102}));
    assert_eq!(s.run("describe", json!({"table": "daily"}))["columns"][0]["type"], Value::Null);
    match s.try_run("describe", json!({"table": "location"})) {
        Err(Error::Hinted(m, h)) => assert_eq!(
            (m.as_str(), h),
            ("no table or view named \"location\"", json!({"table": "location", "did_you_mean": ["locations"]}))
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn describe_stops_at_its_time_and_says_what_failed() {
    let s = bench();
    let path = s.dir.0.join("a.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 50000)
         INSERT INTO locations (id, name) SELECT 'gym_' || i, 'Gym' FROM n",
    )
    .unwrap();
    let stopped = query::describe(&path, Some("locations"), 1, 0.0).unwrap_err().to_string();
    assert!(stopped.starts_with("describe stopped after 0 s"), "{stopped}");
    let junk = s.dir.0.join("junk.db");
    std::fs::write(&junk, "not a database".repeat(100)).unwrap();
    let failed = query::describe(&junk, None, 1, 5.0).unwrap_err().to_string();
    assert!(!failed.contains("stopped"), "{failed}");
}

#[test]
fn a_query_is_held_to_its_size_and_time() {
    let s = bench();
    let path = s.dir.0.join("a.db");
    let refused = |sql: &str, seconds| match query::query(&path, sql, 1000, seconds) {
        Err(Error::Invalid(m)) => m,
        other => panic!("{sql}: {other:?}"),
    };
    assert_eq!(refused("SELECT hex(zeroblob(600000)) AS x", 10.0), "query refused: string or blob too big");
    let n = |rows: i64| format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows}) ");
    let big = format!("{}SELECT printf('%.*c', 900000, 'x') AS x FROM n", n(20));
    assert_eq!(
        refused(&big, 10.0),
        "query refused: the answer is over 8 MiB; select fewer rows, columns or characters"
    );
    let cross_join_of_the_counter = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000) \
         SELECT sum((a.i * b.i) % (a.i + b.i)) FROM n a, n b";
    let (sent, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || sent.send(query::query(&path, cross_join_of_the_counter, 1000, 0.2)));
    match answer.recv_timeout(std::time::Duration::from_secs(2)) {
        Ok(Err(Error::Invalid(m))) => assert_eq!(m, "query stopped after 0.2 s; narrow it or add a LIMIT"),
        other => panic!("the time limit didn't stop a query that runs for minutes: {other:?}"),
    }
}

#[test]
fn a_query_past_its_limit_counts_the_rest_up_to_a_cap() {
    let s = bench();
    let path = s.dir.0.join("a.db");
    let numbers = |n: usize| {
        format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {n}) SELECT i FROM n")
    };
    let all = query::query(&path, &numbers(10), 10, 5.0).unwrap();
    assert_eq!((all["rows"].as_array().unwrap().len(), &all["truncated"]), (10, &json!(false)));
    assert!(all.get("total_rows").is_none());
    let some = query::query(&path, &numbers(10), 3, 5.0).unwrap();
    assert_eq!(some["rows"], json!([{"i": 1}, {"i": 2}, {"i": 3}]));
    assert_eq!(
        (&some["truncated"], &some["total_rows"], &some["total_rows_exact"]),
        (&json!(true), &json!(10), &json!(true))
    );
    let many = query::query(&path, &numbers(query::COUNT_CAP + 10), 3, 5.0).unwrap();
    assert_eq!((&many["total_rows"], &many["total_rows_exact"]), (&json!(query::COUNT_CAP + 3), &json!(false)));
    let slow = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000000) SELECT i FROM n WHERE i % 100000 = 0";
    let stopped = query::query(&path, slow, 1, 0.5).unwrap();
    assert_eq!((&stopped["truncated"], &stopped["total_rows_exact"]), (&json!(true), &json!(false)));
    let fails_later = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 9) SELECT CASE WHEN i < 5 THEN i ELSE json('bad') END FROM n";
    assert!(query::query(&path, fails_later, 2, 5.0).unwrap_err().to_string().contains("malformed JSON"));
}

#[test]
fn review_summarizes_recent_training() {
    let mut s = bench();
    s.log(
        "activity",
        Some("x.barbell_row"),
        json!({"name": "Barbell Row",
        "targets": {"main": ["lats"], "synergists": ["biceps"]}}),
    );
    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    for (id, day, name) in [
        (MON, "2026-11-16", "Pull"),
        (WED, "2026-11-18", "Pull again"),
        (TODAY, "2026-11-23", "Today"),
        (NEXT, "2026-11-25", "Next"),
    ] {
        s.log(
            "planned_session",
            Some(id),
            json!({"time": {"start": format!("{day}T00:00:00")}, "name": name, "location_id": "example_gym",
            "blocks": [{"efforts": [{"activity_id": "x.barbell_row"}]}]}),
        );
    }
    let first = json!({"reps": {"value": 8}, "load": {"value": 60, "unit": "kg"}, "rpe": {"value": 7.5}});
    let second = json!({"reps": {"min": 8, "max": 10}});
    let sets = [(1, first), (2, second)].map(|(r, metrics)| {
        let mut set = json!({"kind": "effort", "payload": {"activity_id": "x.barbell_row", "round": r,
            "time": {"start": format!("2026-11-16T12:0{r}:00-05:00")},
            "links": {"part_of": {"kind": "session", "id": S1},
                "answers": {"kind": "planned_session", "id": MON, "part": format!("{MON}.0.0")}},
            "metrics": metrics}});
        if r == 2 {
            set["payload"]["side"] = "left".into();
        }
        set
    });
    let session = json!({"kind": "session", "id": S1, "payload": {"name": "Pull", "location_id": "example_gym",
        "links": {"answers": {"kind": "planned_session", "id": MON}},
        "time": {"start": "2026-11-16T12:00:00-05:00", "end": "2026-11-16T12:45:00-05:00"}}});
    let warmup = json!({"kind": "effort", "payload": {"activity_id": "x.barbell_row", "warmup": true,
        "time": {"start": "2026-11-16T11:58:00-05:00"}, "links": {"part_of": {"kind": "session", "id": S1}},
        "metrics": {"reps": {"value": 10}, "load": {"value": 40, "unit": "kg"}}}});
    s.log("batch", None, Value::Array([session, warmup].into_iter().chain(sets).collect()));

    let out = s.run("review", json!({"weeks": 2, "until": "2026-11-23"}));
    assert_eq!((&out["from"], &out["to"]), (&json!("2026-11-09"), &json!("2026-11-23")));
    assert_eq!(out["untrusted_text"]["in"], json!(["plans", "workouts", "plan_adherence", "exercises", "upcoming"]));
    assert_eq!(
        out["workouts"],
        json!([{"date": "2026-11-16", "name": "Pull", "location_id": "example_gym",
        "planned_session_id": MON, "sets": 2}])
    );
    assert_eq!(
        out["plan_adherence"],
        json!({"planned": 2, "done": 1,
        "missed": [{"id": WED, "local_date": "2026-11-18", "name": "Pull again"}]})
    );
    let sets = json!([{"load": "60 kg", "reps": 8, "rpe": 7.5}, {"reps": "8-10", "side": "left"}]);
    assert_eq!(
        out["exercises"],
        json!([{"activity_id": "x.barbell_row", "location_id": "example_gym",
        "days_done": 1, "recent": [{"date": "2026-11-16", "sets": sets}]}])
    );
    assert_eq!(
        out["weekly_sets_per_muscle"],
        json!({"2026-11-16": {"biceps": {"main": 0, "synergist": 2},
        "lats": {"main": 2, "synergist": 0}}})
    );
    let upcoming: Vec<&Value> = out["upcoming"].as_array().unwrap().iter().map(|p| &p["id"]).collect();
    assert_eq!(upcoming, [&json!(TODAY), &json!(NEXT)]);
    assert_eq!(out["upcoming"][0]["blocks"][0]["efforts"][0]["activity_id"], "x.barbell_row");

    s.run("edit", json!({"kind": "planned_session", "id": WED, "patch": {"status": "skipped"}}));
    let out = s.run("review", json!({"weeks": 2, "until": "2026-11-23"}));
    assert_eq!(out["plan_adherence"]["missed"], json!([]));
    let why = s.refused("review", json!({"until": "tomorrow"}));
    assert!(why.starts_with("until must be a date such as"), "{why}");
}

#[test]
fn a_write_answers_with_what_it_wrote_to_and_not_the_payload_back() {
    let mut s = bench();
    let event = s.log("location", Some("example_gym"), json!({"name": "Example gym"}))["events"][0].clone();
    let keys: Vec<&String> = event.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["id", "ts", "op", "record", "actor"]);
    assert_eq!(event["record"], json!({"kind": "location", "id": "example_gym"}));
}

#[test]
fn review_opens_with_the_plans_running_then_and_what_their_notes_say() {
    let mut s = bench();
    let over = json!({"name": "Autumn", "starts_on": "2026-09-01", "ends_on": "2026-10-31", "notes": "Over."});
    let on =
        json!({"name": "Winter", "goal": "Get stronger.", "starts_on": "2026-11-02", "notes": "No deep knee bends."});
    s.log("plan", None, over);
    s.log("plan", Some(PLAN), on.clone());
    let out = s.run("review", json!({"weeks": 1, "until": "2026-11-23"}));
    let mut wanted = on;
    wanted["id"] = PLAN.into();
    assert_eq!(out["plans"], json!([wanted]));
}

#[test]
fn today_is_where_you_are_not_where_the_server_is() {
    let dir = Scratch::new();
    let evening = 1_779_584_400_000_000;
    let mut s = Bench { store: dir.open("server", at(evening, 0)), dir };
    let status = s.run("status", json!({}));
    assert_eq!((&status["now"], &status["home_zone"]), (&json!("2026-05-24T01:00:00.000Z"), &Value::Null));
    s.log("session", None, json!({"time": {"start": "2026-05-22T18:00:00-04:00", "zone": "America/New_York"}}));
    assert_eq!(s.run("status", json!({}))["now"], "2026-05-23T21:00:00.000-04:00");
    let day = json!({"start": "2026-05-23T00:00:00-04:00", "end": "2026-05-24T00:00:00-04:00"});
    let blocks = json!([{"efforts": [{"activity_id": "push_up"}]}]);
    s.log("planned_session", Some(TODAY), json!({"name": "Push", "time": day, "blocks": blocks}));
    let out = s.run("review", json!({}));
    assert_eq!((&out["to"], &out["upcoming"][0]["id"]), (&json!("2026-05-23"), &json!(TODAY)));
    s.log("setting", Some("home_zone"), json!({"value": "Europe/Paris"}));
    let status = s.run("status", json!({}));
    assert_eq!(
        (&status["now"], &status["home_zone"]),
        (&json!("2026-05-24T03:00:00.000+02:00"), &json!("Europe/Paris"))
    );
}

fn scored(mut raw: Value, score: Value) -> Value {
    raw["updated_at"] = "2026-11-20T13:00:00Z".into();
    raw["score_state"] = "SCORED".into();
    raw["score"] = score;
    raw
}

#[test]
fn review_shows_recovery_and_imported_workouts() {
    let mut s = bench();
    let records = [
        (
            "sleep",
            "n1",
            scored(
                json!({"id": "n1", "start": "2026-11-20T03:00:00Z", "end": "2026-11-20T11:00:00Z",
            "timezone_offset": "-05:00"}),
                json!({"stage_summary": {"total_slow_wave_sleep_time_milli": 5_400_000,
            "total_rem_sleep_time_milli": 7_200_000}}),
            ),
        ),
        (
            "recovery",
            "7",
            scored(
                json!({"cycle_id": 7, "sleep_id": "n1", "created_at": "2026-11-20T12:00:00Z"}),
                json!({"recovery_score": 68, "hrv_rmssd_milli": 61.24}),
            ),
        ),
        (
            "cycle",
            "7",
            scored(
                json!({"id": 7, "start": "2026-11-20T11:00:00Z", "timezone_offset": "-05:00"}),
                json!({"strain": 12.7}),
            ),
        ),
        (
            "workout",
            "w1",
            scored(
                json!({"id": "w1", "start": "2026-11-20T17:00:00Z", "end": "2026-11-20T17:45:00Z",
            "timezone_offset": "-05:00", "sport_name": "running"}),
                json!({}),
            ),
        ),
    ];
    let records: Vec<(String, String, Value)> = records.into_iter().map(|(t, i, v)| (t.into(), i.into(), v)).collect();
    sources::ingest(&mut s.store, "whoop", &records, &[]).unwrap();
    let out = s.run("review", json!({"weeks": 1, "until": "2026-11-22"}));
    assert_eq!(
        out["recovery"],
        json!([{"date": "2026-11-20", "asleep": {"value": 3.5, "unit": "h"},
        "hrv_rmssd": {"value": 61.2, "unit": "ms"}, "whoop_recovery_score": {"value": 68.0, "unit": "%"},
        "whoop_strain": {"value": 12.7}}])
    );
    assert_eq!(
        out["workouts"],
        json!([{"date": "2026-11-20", "name": "running", "metrics": {"duration": "45 min"},
        "sources": ["whoop"]}])
    );
}

fn quantity(kind: &str, start: &str, end: &str, value: f64, unit: &str) -> Value {
    json!({"source": "apple_health", "source_id": format!("{kind}:{start}:{value}"),
        "type": format!("HKQuantityTypeIdentifier{kind}"), "start": format!("{start}-05:00"),
        "end": format!("{end}-05:00"), "value": value, "unit": unit})
}

#[test]
fn review_shows_activity_mobility_vitals_and_your_own_measurement_first() {
    let mut s = bench();
    let day = ("2026-11-20T00:00:00", "2026-11-21T00:00:00");
    let samples = [
        quantity("StepCount", day.0, day.1, 9412.0, ""),
        quantity("DistanceWalkingRunning", day.0, day.1, 7210.5, "m"),
        quantity("AppleExerciseTime", day.0, day.1, 2520.0, "s"),
        quantity("AppleStandTime", day.0, day.1, 1800.0, "s"),
        quantity("HeartRate", day.0, day.1, 71.4, "/min"),
        quantity("WalkingSpeed", "2026-11-20T09:00:00", "2026-11-20T09:05:00", 1.4, "m/s"),
        quantity("WalkingSpeed", "2026-11-20T17:00:00", "2026-11-20T17:05:00", 1.2, "m/s"),
        quantity("BloodPressureSystolic", "2026-11-20T08:00:00", "2026-11-20T08:00:00", 120.0, "mm[Hg]"),
        quantity("BloodPressureSystolic", "2026-11-20T20:00:00", "2026-11-20T20:00:00", 116.0, "mm[Hg]"),
        quantity("WaistCircumference", "2026-11-20T08:00:00", "2026-11-20T08:00:00", 0.82, "m"),
        quantity("BodyMass", "2026-11-20T07:00:00", "2026-11-20T07:00:00", 82.4, "kg"),
    ];
    sources::ingest_samples(&mut s.store, &samples, &[]).unwrap();
    s.log(
        "observation",
        None,
        json!({"code": "body_mass", "value": 81.5, "unit": "kg",
        "time": {"start": "2026-11-20T08:00:00-05:00"}}),
    );
    let out = s.run("review", json!({"weeks": 1, "until": "2026-11-22"}));
    assert_eq!(
        out["activity"],
        json!([{"date": "2026-11-20", "distance_walking_running": {"value": 7.2, "unit": "km"},
        "exercise_time": {"value": 42.0, "unit": "min"}, "heart_rate": {"value": 71.4, "unit": "/min"},
        "stand_time": {"value": 30.0, "unit": "min"}, "step_count": {"value": 9412.0}}])
    );
    assert_eq!(out["mobility"], json!([{"date": "2026-11-20", "walking_speed": {"value": 4.7, "unit": "km/h"}}]));
    assert_eq!(
        out["vitals"],
        json!([{"date": "2026-11-20",
        "blood_pressure_systolic": {"value": 118.0, "unit": "mm[Hg]"}}])
    );
    assert_eq!(
        out["body"],
        json!([{"date": "2026-11-20", "body_mass": {"value": 81.5, "unit": "kg"},
        "waist_circumference": {"value": 82.0, "unit": "cm"}}])
    );
}

#[test]
fn list_filters_by_type_and_source() {
    let mut s = bench();
    let day = ("2026-11-20T00:00:00", "2026-11-21T00:00:00");
    let samples = [
        quantity("StepCount", day.0, day.1, 9412.0, ""),
        quantity("BodyMass", "2026-11-20T07:00:00", "2026-11-20T07:00:00", 82.4, "kg"),
    ];
    sources::ingest_samples(&mut s.store, &samples, &[]).unwrap();
    s.log(
        "observation",
        None,
        json!({"code": "body_mass", "value": 81.5, "unit": "kg",
        "time": {"start": "2026-11-20T08:00:00-05:00"}}),
    );
    let count = |s: &mut Bench, args: Value| s.run("list", args)["count"].clone();
    assert_eq!(count(&mut s, json!({"kind": "observation"})), 3);
    assert_eq!(count(&mut s, json!({"kind": "observation", "type": "body_mass"})), 2);
    assert_eq!(count(&mut s, json!({"kind": "observation", "type": "body_mass", "source": "apple_health"})), 1);
    assert_eq!(count(&mut s, json!({"kind": "source_record", "type": "quantity_sample"})), 2);
    assert_eq!(count(&mut s, json!({"kind": "source_record", "type": "workout"})), 0);
    assert_eq!(count(&mut s, json!({"kind": "source_record", "source": "whoop"})), 0);
    assert_eq!(count(&mut s, json!({"kind": "event", "type": "observation"})), 1);
    let event = s.run("list", json!({"kind": "event", "type": "observation"}));
    assert_eq!(event["items"][0]["payload"]["code"], "body_mass");
    let truncated = |s: &mut Bench, limit: i64| {
        s.run("list", json!({"kind": "observation", "type": "body_mass", "limit": limit}))["truncated"].clone()
    };
    assert_eq!((truncated(&mut s, 2), truncated(&mut s, 1)), (json!(false), json!(true)));
    s.log("setting", Some("source_priority"), json!({"value": {"default": ["whoop"]}}));
    let settings = s.run("list", json!({"kind": "setting"}));
    assert_eq!(settings["items"][0]["value"], json!({"default": ["whoop"]}));
}

#[test]
fn durations_read_as_people_say_them() {
    let shown: Vec<String> =
        [45.0, 59.6, 60.0, 90.0, 120.0, 599.7, 600.0, 2295.5, 3600.0, 4320.0].map(readable_seconds).into();
    let said = ["45 s", "1 min", "1 min", "1 min 30 s", "2 min", "10 min", "10 min", "38 min", "1 h", "1 h 12 min"];
    assert_eq!(shown, said);
}

#[test]
fn every_failure_has_one_code() {
    let mut s = bench();
    let code = |r: Result<Value, Error>| r.unwrap_err().to_json();
    let missing = code(s.try_run("versions", json!({"kind": "plan", "id": PLAN})));
    assert_eq!(missing, json!({"error": "not_found", "message": format!("no plan {PLAN}")}));
    let plan = json!({"time": {"start": "2026-11-25T00:00:00", "end": "2026-11-26T00:00:00"}, "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "back_squat"}]}]});
    let hinted = code(s.try_run("log", json!({"kind": "planned_session", "payload": plan})));
    assert_eq!(hinted["error"], "invalid");
    assert!(hinted["details"][0]["did_you_mean"].as_array().unwrap().contains(&json!("barbell_back_squat")));
    assert_eq!(code(s.try_run("status", json!({"x": 1})))["error"], "invalid");
    s.log("location", Some("example_gym"), json!({"name": "Example gym"}));
    let agent = json!({"kind": "agent", "id": "assistant"});
    let args = json!({"kind": "location", "id": "example_gym"}).as_object().unwrap().clone();
    let forbidden = command_named("erase").unwrap().run(&mut s.store, &agent, args).unwrap_err().to_json();
    assert_eq!(forbidden, json!({"error": "forbidden", "message": "erase is for people only, not agents"}));
    assert_eq!(s.run("list", json!({"kind": "location"}))["count"], 1);
}

#[test]
fn a_correction_fixes_the_readings_it_names() {
    let mut s = bench();
    let recovery = scored(
        json!({"cycle_id": 7, "sleep_id": "n1", "created_at": "2026-11-20T12:00:00Z"}),
        json!({"recovery_score": 68, "hrv_rmssd_milli": 61.24}),
    );
    sources::ingest(&mut s.store, "whoop", &[("recovery".into(), "7".into(), recovery)], &[]).unwrap();
    let mut odd = quantity("BodyMass", "2026-11-20T07:00:00", "2026-11-20T07:00:00", 82.4, "kg");
    odd["unit"] = json!(5);
    let weight = quantity("BodyMass", "2026-11-21T07:00:00", "2026-11-21T07:00:00", 82.0, "kg");
    sources::ingest_samples(&mut s.store, &[odd, weight], &[]).unwrap();
    let sql = "SELECT id FROM source_records ORDER BY source DESC, source_id";
    let ids: Vec<Value> =
        s.run("query", json!({"sql": sql}))["rows"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect();
    let hrv = json!({"hrv_rmssd": {"value": 50, "unit": "ms"}});
    s.run("correct", json!({"id": ids[0], "fields": {"value": 1, "metrics": hrv}}));
    s.run("correct", json!({"id": ids[2], "fields": {"value": 80}}));
    let sql = "SELECT code, value, overlay_id IS NOT NULL AS corrected FROM observations ORDER BY code, value";
    assert_eq!(
        s.run("query", json!({"sql": sql}))["rows"],
        json!([{"code": "body_mass", "value": 80.0, "corrected": 1}, {"code": "hrv_rmssd", "value": 50.0, "corrected": 1},
            {"code": "whoop_recovery_score", "value": 68.0, "corrected": 0}])
    );
}

#[test]
fn a_recovery_is_dated_by_its_sleep_once_the_sleep_arrives() {
    let mut s = bench();
    let recovery = scored(
        json!({"cycle_id": 7, "sleep_id": "n1", "created_at": "2026-11-20T12:00:00Z"}),
        json!({"recovery_score": 68}),
    );
    let sleep = scored(
        json!({"id": "n1", "start": "2026-11-20T03:00:00Z", "end": "2026-11-20T11:00:00Z", "timezone_offset": "-05:00"}),
        json!({}),
    );
    let sql = "SELECT start_ms, offset_min FROM observations WHERE code = 'whoop_recovery_score'";
    let mut dated = vec![];
    for (source_type, id, raw) in [("recovery", "7", recovery), ("sleep", "n1", sleep)] {
        sources::ingest(&mut s.store, "whoop", &[(source_type.into(), id.into(), raw)], &[]).unwrap();
        dated.push(s.run("query", json!({"sql": sql}))["rows"][0].clone());
    }
    let (created, woke) = (1_795_176_000_000_i64, 1_795_172_400_000_i64);
    assert_eq!(dated, [json!({"start_ms": created, "offset_min": 0}), json!({"start_ms": woke, "offset_min": -300})]);
}

#[test]
fn a_deleted_recovery_stays_gone_when_its_sleep_arrives() {
    let mut s = bench();
    let recovery = scored(
        json!({"cycle_id": 7, "sleep_id": "n1", "created_at": "2026-11-20T12:00:00Z"}),
        json!({"recovery_score": 68}),
    );
    let sleep = scored(
        json!({"id": "n1", "start": "2026-11-20T03:00:00Z", "end": "2026-11-20T11:00:00Z", "timezone_offset": "-05:00"}),
        json!({}),
    );
    sources::ingest(&mut s.store, "whoop", &[("recovery".into(), "7".into(), recovery)], &[]).unwrap();
    sources::ingest(&mut s.store, "whoop", &[], &[("recovery".into(), "7".into())]).unwrap();
    sources::ingest(&mut s.store, "whoop", &[("sleep".into(), "n1".into(), sleep)], &[]).unwrap();
    let sql = "SELECT count(*) AS n FROM observations WHERE code = 'whoop_recovery_score'";
    assert_eq!(s.run("query", json!({"sql": sql}))["rows"], json!([{"n": 0}]));
}
