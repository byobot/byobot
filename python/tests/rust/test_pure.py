"""Differential tests: the Rust core against the Python one. Skipped unless the bindings are built."""

import json
import uuid

import pytest
from hypothesis import given
from hypothesis import strategies as st

from byobot.core import hlc
from byobot.core.commands import merge_patch
from byobot.core.contract import Contract, NotFinite, jcs, mac

rust = pytest.importorskip("byobot_core")

CONTRACT = Contract.shipped()

scalars = (st.none() | st.booleans() | st.integers(min_value=-(10**30), max_value=10**30)
           | st.floats(allow_nan=False, allow_infinity=False) | st.text())
documents = st.recursive(scalars, lambda c: st.lists(c, max_size=4) | st.dictionaries(st.text(), c, max_size=4),
                         max_leaves=20)
readings = st.tuples(st.integers(0, 10**13 - 1), st.integers(0, 10**6 - 1))


@given(documents)
def test_canonical_json_is_byte_for_byte_the_same(value):
    assert rust.jcs(json.dumps(value)) == jcs(value)


@pytest.mark.parametrize("text", ["NaN", "Infinity", "-Infinity", "1e400", '{"a": [1, -1e999]}'])
def test_both_refuse_numbers_that_arent_finite(text):
    with pytest.raises(NotFinite):
        jcs(json.loads(text))
    with pytest.raises(ValueError):
        rust.jcs(text)


@given(st.sampled_from(sorted(CONTRACT.registry["namespaces"])), st.lists(scalars, max_size=4))
def test_derived_ids_are_the_same(namespace, parts):
    ns = CONTRACT.registry["namespaces"][namespace]
    assert rust.derived(ns, json.dumps(parts)) == CONTRACT.derived(namespace, parts)


@given(st.binary(max_size=64), documents)
def test_macs_are_the_same(key, payload):
    assert rust.mac(key, json.dumps(payload)) == mac(key, payload)


@given(readings, st.integers(0, 10**13))
def test_the_clock_ticks_the_same(floor, wall_ms):
    assert rust.hlc_tick(floor, wall_ms) == hlc.tick(floor, wall_ms)
    assert rust.hlc_runaway(floor, wall_ms) == hlc.runaway(floor, wall_ms)
    assert rust.hlc_out_of_range(floor) == hlc.out_of_range(floor)


@given(readings)
def test_clock_readings_read_and_write_the_same(reading):
    text = hlc.format(reading)
    assert rust.hlc_format(reading) == text and rust.hlc_parse(text) == hlc.parse(text)


def test_uuid7_ids_are_version_7_and_ordered():
    made = [rust.uuid7() for _ in range(2000)]
    assert made == sorted(made) and len(set(made)) == len(made)
    assert {uuid.UUID(m).version for m in made} == {7}


def test_floats_where_shortest_digits_tie_or_the_gap_is_uneven():
    values = [8796093022208.812, 5.960464477539063e-08, 9007199254740993.0, 5e-324, 1.7976931348623157e308]
    values += [s * 2.0**e for e in range(-1074, 1024) for s in (1, -1)]
    assert [rust.jcs(json.dumps(x)) for x in values] == [jcs(x) for x in values]


@given(documents, documents)
def test_merge_patches_are_the_same(target, patch):
    assert json.loads(rust.merge_patch(json.dumps(target), json.dumps(patch))) == merge_patch(target, patch)
