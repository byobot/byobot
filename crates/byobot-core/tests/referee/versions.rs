//! S12 and the version mechanisms: a newer store is refused, a newer kind version is kept and relayed but not
//! applied until the install upgrades, and derived tables rebuild when the rules change.

use byobot_core::store::{Change, Options, STORE_VERSION, Store};
use byobot_core::writes;
use serde_json::json;

use crate::scenarios::{at, edit, effort};
use crate::world::{Scratch, VARIANTS, World, tables};

#[test]
fn an_older_install_keeps_relays_and_later_applies_newer_data() {
    for variant in VARIANTS {
        let mut w = World::new();
        for name in ["new", "old", "relay", "fresh"] {
            w.replica(name);
        }
        let logged = w.author("new", effort("e1", 5, &at(0)));
        let newer = w.newer(logged, variant);
        assert!(!w.deliver("old", &[newer]).contains(&"rejected"), "{variant}");
        w.sync("old", "relay");
        for name in ["old", "relay"] {
            w.check(name);
            assert_eq!(w.expected(name)["records"], json!({}), "{variant}: {name} applied what it can't read");
        }
        w.upgrade("fresh", 2);
        w.sync("relay", "fresh");
        for name in ["old", "relay"] {
            w.upgrade(name, 2);
        }
        for name in ["old", "relay", "fresh"] {
            w.check(name);
        }
        assert_eq!(w.snapshot("old"), w.snapshot("fresh"), "{variant}");
        assert_eq!(w.snapshot("relay"), w.snapshot("fresh"), "{variant}");
    }
}

#[test]
fn an_older_install_sees_no_conflict_through_a_newer_edit() {
    let mut w = World::new();
    w.replica("new");
    w.replica("old");
    let first = w.author("new", effort("e1", 5, &at(0)));
    let middle = w.author("new", edit("e1", 6));
    let last = w.author("new", edit("e1", 7));
    let newer = w.newer(middle, "newer_version");
    let (was, now) = (w.changes[middle].writes[0].id.clone(), w.changes[newer].writes[0].id.clone());
    let event = w.changes[newer].events[0]["id"].clone();
    let c = &mut w.changes[last];
    c.events[0]["prev"] = json!([event]);
    c.writes[0].prior.remove(&was);
    c.writes[0].prior.insert(now);
    w.deliver("old", &[first, newer, last]);
    w.check("old");
    assert_eq!(w.snapshot("old")["conflicts"], json!({}));
}

#[test]
fn an_older_install_refuses_to_edit_a_record_a_newer_one_changed() {
    let mut w = World::new();
    w.replica("new");
    w.replica("old");
    let first = w.author("new", effort("e1", 5, &at(0)));
    let edited = w.author("new", edit("e1", 6));
    let newer = w.newer(edited, "newer_version");
    w.deliver("old", &[first, newer]);
    assert!(w.refuses("old", edit("e1", 7)), "an edit over a version it can't read");
    w.check("old");
}

fn open(scratch: &Scratch) -> byobot_core::error::Result<Store> {
    Store::open(scratch.0.join("byobot.db"), Options::new().unwrap())
}

#[test]
fn a_store_written_by_a_newer_byobot_is_refused() {
    let dir = Scratch::new();
    drop(open(&dir).unwrap());
    let conn = rusqlite::Connection::open(dir.0.join("byobot.db")).unwrap();
    conn.pragma_update(None, "user_version", STORE_VERSION + 1).unwrap();
    drop(conn);
    let err = open(&dir).err().unwrap();
    assert!(err.to_string().contains("newer byobot"), "{err}");
}

#[test]
fn derived_tables_rebuild_when_the_rules_change() {
    let mut w = World::new();
    w.replica("laptop");
    w.author("laptop", effort("e1", 5, &at(0)));
    let path = w.replicas["laptop"].path.clone();
    let want = w.tables("laptop");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute("UPDATE meta SET value = 'older' WHERE key = 'shape'", []).unwrap();
    conn.execute("DELETE FROM efforts", []).unwrap();
    drop(conn);
    let store =
        Store::open(&path, Options { device_id: Some(crate::world::device("laptop")), ..Options::new().unwrap() })
            .unwrap();
    assert_eq!(tables(&store), want);
}

#[test]
fn a_plan_of_kind_version_1_is_kept_without_its_dates_and_edited_as_version_2() {
    let mut w = World::new();
    w.replica("laptop");
    let path = w.replicas["laptop"].path.clone();
    let mut store = Store::open(&path, Options::new().unwrap()).unwrap();
    let plan = "01a2147e-0000-7000-8000-0000000000b1";
    let me = json!({"kind": "human", "id": "me"});
    let dated = json!({"name": "Base block", "goal": "A base.", "starts_on": "2026-11-16", "ends_on": "2027-01-10"});
    let written = Change {
        kind: "plan".into(),
        id: plan.into(),
        op: "put".into(),
        payload: Some(dated.clone()),
        kind_version: Some(1),
        ..Change::default()
    };
    store.write(&me, &[written]).unwrap();
    let read = |store: &Store| store.current("plan", plan).unwrap().unwrap();
    assert_eq!(read(&store)["payload"], json!({"name": "Base block", "goal": "A base."}));
    writes::edit(&mut store, &me, "plan", plan, &json!({"goal": "A bigger base."})).unwrap();
    assert_eq!(read(&store)["kind_version"], 2);
    let versions = store.history("plan", plan).unwrap();
    assert_eq!(versions[0]["payload"], dated, "the logbook keeps what was written");
    let edit = versions[1]["id"].as_str().unwrap();
    writes::undo(&mut store, &me, edit).unwrap();
    assert_eq!(read(&store)["payload"], json!({"name": "Base block", "goal": "A base."}));
}
