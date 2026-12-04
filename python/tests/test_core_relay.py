"""The rules every transport checks a relay device's events and samples with."""

import json
import sqlite3

import pytest

from byobot.util import ValidationFailed, uuid7

from oracle import commands, hlc, relay
from oracle.contract import sync_errors
from oracle.store import Store
from helpers import ME, PHONE


@pytest.fixture
def store(byobot_home):
    """A store kept by the Python core."""
    with Store(byobot_home / "byobot.db") as s:
        yield s


def event(kind="effort", op="put", device_id=PHONE, actor=ME, **extra):
    payload = {"activity_id": "barbell_back_squat",
               "time": {"start": "2026-11-23T07:40:00-05:00"}} if op == "put" else {}
    return {"id": uuid7(), "schema_version": 1, "record": {"kind": kind, "id": uuid7()}, "op": op,
            "hlc": hlc.format((1764000000000, 0)), "ts": "2026-11-23T08:00:00-05:00", "device_id": device_id,
            "actor": actor, "prev": [], **({"kind_version": 1} if op == "put" else {}), "payload": payload, **extra}


def test_a_device_writes_only_what_its_person_writes(store):
    sent = [event(), event(device_id="another-device"), event(actor={"kind": "agent", "id": "coach"}),
            event(kind="source_record"), event(op="erase"), event(redacted_by=uuid7()), "not an event"]
    assert [r["status"] for r in relay.accept_events(store, PHONE, sent)] == ["accepted"] + ["rejected"] * 6


def test_a_kind_this_byobot_doesnt_know_is_kept_for_a_newer_one(store):
    note = event(kind="note", payload={"text": "felt strong"})
    assert relay.accept_events(store, PHONE, [note]) == [{"index": 0, "id": note["id"], "status": "stored_unprojected"}]
    assert store.event(note["id"]) == note
    store.accept({**event(kind="note", op="erase"), "record": note["record"], "device_id": "example-laptop",
                  "actor": {"kind": "human", "id": "me"}, "prev": [note["id"]]})
    assert {"kind": "note", "id": note["record"]["id"]} in relay.plan_window(store, "2026-11-23", "2026-11-23",
                                                                              PHONE)["erased"]


def test_a_push_is_counted_and_retrying_it_is_harmless(store):
    body = {"events": [event(), event(device_id="another-device")]}
    first = relay.push_events(store, PHONE, body)
    assert (first["accepted"], first["rejected"]) == (1, 1)
    again = relay.push_events(store, PHONE, body)
    assert (again["duplicate"], again["rejected"], again["accepted"]) == (1, 1, 0)


@pytest.mark.parametrize("body", [None, {}, {"events": {}}, {"events": [event()] * (relay.MAX_BATCH + 1)},
                                  {"events": [], "kind_versions": {"effort": 0}}])
def test_a_malformed_push_writes_nothing(store, body):
    with pytest.raises(ValidationFailed):
        relay.push_events(store, PHONE, body)
    assert store.position() == 0


def test_a_device_sends_only_apple_health_samples(store):
    sample = {"source": "apple_health", "source_id": "S1", "type": "HKQuantityTypeIdentifierBodyMass",
              "start": "2026-11-23T07:00:00Z", "value": 80.1, "unit": "kg"}
    assert relay.accept_samples(store, {"samples": [sample]})["written"] == 1
    for other in ("whoop", "apple-health"):
        with pytest.raises(ValidationFailed):
            relay.accept_samples(store, {"samples": [{**sample, "source": other}]})
    with pytest.raises(ValidationFailed):
        relay.accept_samples(store, {"samples": [sample] * (relay.MAX_BATCH + 1)})


def logged(n, start=1764000000000):
    """n sets as a phone logs them, one a second."""
    return [{**event(), "hlc": hlc.format((start + 1000 * i, 0))} for i in range(n)]


def test_the_plan_carries_the_store_id_hub_clock_and_kind_versions(store):
    relay.accept_events(store, PHONE, logged(1, start=1795000000000))
    window = relay.plan_window(store, "2026-11-22", "2026-12-05", PHONE)
    assert sync_errors("plan_window", window) == []
    assert window["store_id"] == store.store_id
    assert window["hlc"] == store.hlc == hlc.format((1795000000000, 0))
    assert window["kind_versions"]["effort"] == store.contract.version("effort")


def test_the_plan_names_a_removed_location_so_a_phone_doesnt_reuse_its_id(store):
    commands.log(store, ME, [{"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}},
                             {"kind": "location", "id": "example_park", "payload": {"name": "Example park"}}])
    removed = commands.remove(store, ME, "location", "example_gym")
    commands.erase(store, ME, "location", "example_park")
    window = relay.plan_window(store, "2026-11-22", "2026-12-05", PHONE)
    assert sync_errors("plan_window", window) == []
    assert window["removed"] == [{"kind": "location", "id": "example_gym", "prev": [removed["id"]]}]

    again = {**event(kind="location", payload={"name": "Example gym"}), "prev": [removed["id"]]}
    again["record"]["id"] = "example_gym"
    erased = {**event(kind="location", payload={"name": "Example park"})}
    erased["record"]["id"] = "example_park"
    results = relay.accept_events(store, PHONE, [again, erased])
    assert [r["status"] for r in results] == ["accepted", "rejected"]
    assert results[1]["reason"] == "this id was erased; choose another"
    assert not store.record("location", "example_gym")["conflict"]


def test_the_plan_names_what_was_erased(store):
    [sent] = logged(1)
    relay.accept_events(store, PHONE, [sent])
    commands.erase(store, ME, "effort", sent["record"]["id"])
    window = relay.plan_window(store, "2026-11-22", "2026-12-05", PHONE)
    assert window["erased"] == [{"kind": "effort", "id": sent["record"]["id"]}]


def test_the_plan_tells_a_device_what_the_hub_holds_and_refused(store):
    sent = logged(2) + [{**event(device_id="another-device")}]
    relay.accept_events(store, PHONE, sent)
    window = relay.plan_window(store, "2026-11-22", "2026-12-05", PHONE)
    assert window["received"] == {PHONE: sent[1]["hlc"]}
    assert window["rejected"] == [{"id": sent[2]["id"], "reason": relay.accept_events(store, PHONE, sent[2:])[0]
                                   ["reason"]}]
    assert relay.plan_window(store, "2026-11-22", "2026-12-05", "a-new-phone")["received"] == {}
    assert relay.plan_window(store, "2026-11-22", "2026-12-05", "a-new-phone")["rejected"] == []


def test_a_hub_restored_from_an_older_backup_ends_complete(store, tmp_path):
    sent = logged(3)
    relay.accept_events(store, PHONE, sent[:2])
    backup = list(store.export())
    relay.accept_events(store, PHONE, sent[2:])
    with Store(tmp_path / "restored.db") as restored:
        restored.restore(backup)
        marker = relay.plan_window(restored, "2026-11-22", "2026-12-05", PHONE)["received"][PHONE]
        again = [e for e in sent if e["hlc"] > marker]  # what the phone sends again
        assert [r["status"] for r in relay.accept_events(restored, PHONE, again)] == ["accepted"]
        assert {e["id"] for e in restored.events()} == {e["id"] for e in store.events()}


def test_a_device_s_refusals_stay_bounded_and_go_when_it_is_unpaired(store, monkeypatch):
    monkeypatch.setattr("oracle.store.MAX_REJECTIONS", 3)
    store.pair(PHONE, "Example iPhone", "ab" * 32)
    for _ in range(2):
        relay.accept_events(store, PHONE, [event(device_id="another-device") for _ in range(2)])
    assert len(store.rejections(PHONE, limit=10)) == 3
    store.unpair(PHONE)
    assert store.rejections(PHONE) == []


def test_a_setting_is_never_erased_so_it_can_always_be_set_again(store):
    [put] = commands.log(store, ME, [{"kind": "setting", "id": "equipment", "payload": {"value": ["barbell"]}}])
    with pytest.raises(ValidationFailed, match="remove it instead"):
        commands.erase(store, ME, "setting", "equipment")
    commands.remove(store, ME, "setting", "equipment")
    later = {**event(kind="setting"), "record": {"kind": "setting", "id": "equipment"}, "payload": {"value": ["rack"]},
             "hlc": hlc.format((1795000000000, 0)), "prev": store.record("setting", "equipment")["heads"]}
    assert relay.accept_events(store, PHONE, [later])[0]["status"] == "accepted"
    assert store.get("setting", "equipment")["payload"] == {"value": ["rack"]}
    assert relay.plan_window(store, "2026-11-22", "2026-12-05", PHONE)["erased"] == []


def sample(value):
    return {"source": "apple_health", "source_id": "S1", "type": "HKQuantityTypeIdentifierBodyMass",
            "start": "2026-11-23T07:00:00Z", "value": value, "unit": "kg"}


@pytest.mark.parametrize("text", ["Infinity", "NaN", "1e999"])
def test_a_non_finite_number_in_a_sample_is_refused(store, text):
    body = json.loads('{"samples": [%s]}' % json.dumps(sample(0)).replace('"value": 0', f'"value": {text}'))
    with pytest.raises(ValidationFailed):
        relay.accept_samples(store, body)
    assert store.position() == 0


def test_a_newer_phones_event_of_a_later_schema_is_kept_not_refused(tmp_path):
    with Store(tmp_path / "s.db") as s:
        event = {"id": "01a20000-0000-7000-8000-000000000001", "schema_version": 2, "op": "move",
                 "record": {"kind": "effort", "id": "01a20000-0000-7000-8000-0000000000e1"},
                 "hlc": "1772463600000-000000", "ts": "2026-03-02T10:00:00-05:00", "device_id": "example-iphone",
                 "actor": relay.PERSON, "prev": [], "payload": {}}
        [result] = relay.push_events(s, "example-iphone", {"events": [event]})["results"]
        assert result["status"] == "stored_unprojected", result


def test_a_plan_is_one_snapshot_even_when_an_erase_lands_while_it_is_read(store, byobot_home, monkeypatch):
    commands.log(store, ME, [{"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}}])
    real = relay._device_state

    def erase_meanwhile(s, device_id):
        with Store(byobot_home / "byobot.db") as other:  # the CLI, on its own connection
            commands.erase(other, ME, "location", "example_gym")
        return real(s, device_id)

    monkeypatch.setattr(relay, "_device_state", erase_meanwhile)
    window = relay.plan_window(store, "2026-11-01", "2026-11-14", PHONE)
    live = {e["id"] for e in window["locations"]}
    erased = {e["id"] for e in window["erased"] if e["kind"] == "location"}
    assert not live & erased, "the window shows example_gym as live, with its payload, and as erased"


def test_a_push_after_an_erase_compacts_the_file_at_most_once(store, byobot_home):
    commands.log(store, ME, [{"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}}])
    reader = sqlite3.connect(byobot_home / "byobot.db", isolation_level=None)
    reader.execute("BEGIN")
    reader.execute("SELECT count(*) FROM events").fetchone()  # another process mid-read, e.g. a remote tool call
    commands.erase(store, ME, "location", "example_gym")
    assert store.compact_pending()

    vacuums = []
    store.conn.set_trace_callback(lambda sql: vacuums.append(sql) if sql.strip().upper() == "VACUUM" else None)
    events = []
    for i in range(20):
        events.append({"id": uuid7(), "schema_version": 1, "record": {"kind": "location", "id": f"example_place_{i}"},
                       "op": "put", "kind_version": 1, "hlc": hlc.format((1795700000000 + i * 1000, 0)),
                       "ts": "2026-11-23T08:00:00-05:00", "device_id": PHONE, "actor": ME, "prev": [],
                       "payload": {"name": f"Example place {i}"}})
    results = relay.accept_events(store, PHONE, events)
    reader.execute("COMMIT")
    reader.close()
    assert all(r["status"] == "accepted" for r in results)
    assert len(vacuums) <= 1, f"one push of {len(events)} events ran VACUUM {len(vacuums)} times"
