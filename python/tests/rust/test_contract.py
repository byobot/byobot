"""Differential tests: the Rust contract against the Python one, on the shared cases and on events made from them."""

import copy
import json
import re

import pytest
from hypothesis import assume, given, settings
from hypothesis import strategies as st

from byobot.core.contract import Contract, Rejected, later, sync_errors

from conftest import newer_contract
from helpers import fixture

rust = pytest.importorskip("byobot_core")

CASES = fixture("cases.json")["cases"]
SYNC = fixture("sync.json")["cases"]
SHIPPED = Contract.shipped()
NEWER = newer_contract(SHIPPED, 2, {"meal": {"version": 1, "description": "A meal."}})
CONTRACTS = {"shipped": (SHIPPED, rust.Contract()), "newer": (NEWER, rust.Contract(json.dumps(NEWER.registry)))}
COMMON = SHIPPED.schemas["common"]["$defs"]
TIMESTAMP, DAY = re.compile(COMMON["timestamp"]["pattern"]), re.compile(COMMON["date"]["pattern"])
CODES = sorted(SHIPPED.registry["codes"])
UNITS = sorted({u for c in SHIPPED.registry["codes"].values() for u in c.get("units", {})})


def text_without_a_trailing_newline():
    # Python's `$` also matches before a final newline, so its schema checks accept "id\n"; JSON Schema doesn't.
    return st.text(max_size=12).filter(lambda s: not s.endswith("\n"))


days = st.builds("{:04}-{:02}-{:02}".format, st.integers(0, 9999), st.integers(1, 12), st.integers(1, 31))
times = st.builds("{}T{:02}:{:02}:{:02}{}{}".format, days, st.integers(0, 23), st.integers(0, 59), st.integers(0, 59),
                  st.sampled_from(["", ".1", ".123456", ".1234567", ".999999999"]),
                  st.sampled_from(["Z", "+00:00", "-05:00", "+14:00", "+23:59"]))
numbers = (st.integers(-(10**400), 10**400) | st.integers(-5, 5000) | st.floats(allow_nan=False, allow_infinity=False)
           | st.sampled_from([0.5, 1.0, -0.0, 1e21, 2.5e-7]))
scalars = (st.none() | st.booleans() | numbers | text_without_a_trailing_newline() | days | times
           | st.sampled_from(CODES + UNITS + ["x.mine", "a", "b"]))
measures = st.dictionaries(st.sampled_from(["value", "min", "max", "unit"]), scalars | st.sampled_from(UNITS))
documents = st.recursive(scalars | measures,
                         lambda c: st.lists(c, max_size=3) | st.dictionaries(text_without_a_trailing_newline()
                                                                              | st.sampled_from(CODES), c, max_size=3),
                         max_leaves=12)


def paths(value, at=()):
    yield at
    if isinstance(value, dict):
        for k, v in value.items():
            yield from paths(v, (*at, k))
    elif isinstance(value, list):
        for i, v in enumerate(value):
            yield from paths(v, (*at, i))


@st.composite
def events(draw):
    """A shared case's event with one part of its payload replaced, removed or added, and maybe made of another kind
    or kind version."""
    event = copy.deepcopy(draw(st.sampled_from(CASES))["data"])
    payload = event["payload"]
    at = draw(st.sampled_from(list(paths(payload))))
    holder = payload
    for step in at[:-1]:
        holder = holder[step]
    action = draw(st.sampled_from(["replace", "remove", "add"]))
    if not at:
        event["payload"] = draw(st.dictionaries(st.sampled_from(["time", "metrics", "blocks", "code", "fields"]),
                                                documents, max_size=3))
    elif action == "remove" and isinstance(holder, dict):
        del holder[at[-1]]
    elif action == "add" and isinstance(holder[at[-1]], dict):
        holder[at[-1]][draw(st.sampled_from(CODES + ["time", "end", "min", "max", "id", "efforts"]))] = draw(documents)
    else:
        holder[at[-1]] = draw(documents)
    if "kind_version" in event and draw(st.booleans()):
        event["kind_version"] = draw(st.sampled_from([2, 3]))
    if draw(st.integers(0, 9)) == 0:
        event["record"]["kind"] = "meal"
    return event


def schema_times(event):
    """Whether the times and days the rules read are in the schema's forms. Python reads other forms too, and which
    ones depends on its version."""
    p = event["payload"]
    fields = p.get("fields") or {}
    times = [t.get(k) for t in (p.get("time"), fields.get("time") if isinstance(fields, dict) else None)
             if isinstance(t, dict) for k in ("start", "end")]
    days = [p.get(k) for k in ("starts_on", "ends_on", "scheduled_on")]
    return all(not isinstance(t, str) or TIMESTAMP.fullmatch(t) for t in times) and \
        all(not isinstance(d, str) or DAY.fullmatch(d) for d in days)


def python(contract, event):
    try:
        contract.check(event)
    except Rejected as exc:
        return verdict(exc.reason)
    except OverflowError:  # Python crashes on a number too large to be a float; Rust can't read the payload
        assume(False)
    return None


def verdict(reason):
    return reason if reason.startswith("broken rule") or reason == "payload can't be read" else "schema"


def python_rules(contract, event):
    try:
        return sorted(contract.broken_rules(event))
    except (KeyError, TypeError, ValueError, AttributeError):
        return None
    except OverflowError:
        assume(False)


def same(name, event):
    """Both cores reach the same verdict on the event and, where it keeps to the schemas, read it the same way."""
    py, rs = CONTRACTS[name]
    text = json.dumps(event)
    reason = rs.check(text)
    assert python(py, event) == (reason and verdict(reason))
    assert later(event) == rust.later(text)
    if reason is None or verdict(reason) != "schema":
        assert python_rules(py, event) == rs.broken_rules(text)
        assert py.understands(event) == rs.understands(text)


@pytest.mark.parametrize("case", CASES, ids=[c["name"] for c in CASES])
@pytest.mark.parametrize("name", CONTRACTS)
def test_every_shared_case_has_the_same_outcome(case, name):
    same(name, case["data"])


@settings(max_examples=3000)
@given(events(), st.sampled_from(sorted(CONTRACTS)))
def test_events_made_from_the_cases_have_the_same_outcome(event, name):
    assume(schema_times(event))
    same(name, event)


@settings(max_examples=2000)
@given(st.sampled_from(CODES + ["x.mine", "unknown"]), measures)
def test_measures_keep_to_the_registry_the_same_way(code, measure):
    rs = CONTRACTS["shipped"][1]
    try:
        expected = SHIPPED.code_ok(code, measure)
    except (KeyError, TypeError, ValueError, AttributeError):
        expected = None
    except OverflowError:
        assume(False)
    assert rs.code_ok(json.dumps(code), json.dumps(measure)) == expected
    for key in ("value", "min", "max"):
        try:
            value = SHIPPED.canonical(code, measure, key)
        except OverflowError:
            continue
        except TypeError:
            with pytest.raises(ValueError):
                rs.canonical(code, json.dumps(measure), key)
            continue
        got = rs.canonical(code, json.dumps(measure), key)
        assert (got if got is None else json.loads(got)) == value
        assert type(json.loads(got) if got else None) is type(value)


@settings(max_examples=1000)
@given(st.sampled_from(sorted(SHIPPED.registry["kinds"])), st.dictionaries(st.sampled_from(["metrics", "code", "value",
       "unit", "min", "max"]), documents, max_size=4))
def test_refusals_are_the_same(kind, payload):
    try:
        expected = SHIPPED.refusals(kind, payload)
    except (KeyError, TypeError, ValueError, AttributeError, OverflowError):
        assume(False)
    assert CONTRACTS["shipped"][1].refusals(kind, json.dumps(payload)) == expected


@pytest.mark.parametrize("kind", sorted(SHIPPED.registry["kinds"]))
def test_payload_errors_agree_on_whether_a_payload_can_be_written(kind):
    rs = CONTRACTS["shipped"][1]
    for case in CASES:
        if case["data"]["record"]["kind"] == kind and case["data"]["op"] == "put":
            payload, rid = case["data"]["payload"], case["data"]["record"]["id"]
            assert bool(SHIPPED.payload_errors(kind, payload, rid)) == bool(rs.payload_errors(kind, json.dumps(payload),
                                                                                                rid))


def test_fingerprints_are_the_same():
    for py, rs in CONTRACTS.values():
        assert py.fingerprint() == rs.fingerprint()


@pytest.mark.parametrize("case", SYNC, ids=[c["name"] for c in SYNC])
def test_sync_messages_are_valid_or_not_the_same(case):
    assert bool(sync_errors(case["def"], case["data"])) == bool(rust.sync_errors(case["def"], json.dumps(case["data"])))
