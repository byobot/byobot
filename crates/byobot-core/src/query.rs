//! Read-only SQL over a store: the documented tables, an authorizer that keeps the rest out, and a time limit.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use regex::Regex;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags, Row};
use serde_json::{Map, Value, json};

use crate::contract::repr;
use crate::reducers;
use crate::store::{DDL, Error, Result};

/// SQLite steps between deadline checks.
pub const PROGRESS_INTERVAL: i32 = 10_000;
/// Rows counted past a limit.
pub const COUNT_CAP: usize = 100_000;

/// The store's SQL tables, for people and agents writing queries.
pub fn ddl() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let (mut out, mut pending) = (String::new(), String::new());
        for line in format!("{DDL}{}", reducers::ddl()).split_inclusive('\n') {
            pending.push_str(line);
            if pending.trim_end().ends_with(';') {
                out.push_str(pending.trim());
                out.push('\n');
                pending.clear();
            }
        }
        out
    })
}

/// A documented table or view: whether it is a table or a view, its (column, type) pairs and the columns that pick
/// out one row.
pub struct Object {
    pub kind: String,
    pub columns: Vec<(String, String)>,
    pub key: Vec<String>,
}

/// A view has no key of its own; these columns pick out one row.
const VIEW_KEYS: [(&str, &[&str]); 5] = [
    ("daily", &["date", "code"]),
    ("exercise_progress", &["date", "activity_id", "location_id"]),
    ("plan_vs_actual", &["effort_id"]),
    ("strength_sets", &["id"]),
    ("weekly_volume_by_muscle", &["week_start", "muscle"]),
];

/// The store's own key and the paired devices' token hashes stay out of queries.
fn kept_out(table: &str, column: Option<&str>) -> bool {
    table == "meta" || (table == "devices" && column == Some("token_sha256"))
}

/// Each documented table and view, less what is kept out.
pub fn objects() -> &'static BTreeMap<String, Object> {
    static FOUND: OnceLock<BTreeMap<String, Object>> = OnceLock::new();
    FOUND.get_or_init(|| documented().expect("the store's tables are made in memory"))
}

fn documented() -> rusqlite::Result<BTreeMap<String, Object>> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(ddl())?;
    let mut found = conn.prepare("SELECT name, type FROM sqlite_schema WHERE type IN ('table', 'view')")?;
    let mut out = BTreeMap::new();
    for row in found.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (table, kind) = row?;
        if kept_out(&table, None) {
            continue;
        }
        let mut info = conn.prepare(&format!("PRAGMA table_xinfo({table})"))?;
        let columns = info
            .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .filter(|c| c.as_ref().map_or(true, |(name, _)| !kept_out(&table, Some(name))))
            .collect::<rusqlite::Result<_>>()?;
        let key = match VIEW_KEYS.iter().find(|(v, _)| *v == table) {
            Some((_, key)) => key.iter().map(|c| c.to_string()).collect(),
            None => {
                let mut info = conn.prepare(&format!("PRAGMA table_info({table})"))?;
                let mut key = info
                    .query_map([], |r| Ok((r.get::<_, i64>(5)?, r.get::<_, String>(1)?)))?
                    .filter(|c| c.as_ref().map_or(true, |(at, _)| *at > 0))
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                key.sort();
                key.into_iter().map(|(_, c)| c).collect()
            }
        };
        out.insert(table, Object { kind, columns, key });
    }
    Ok(out)
}

/// Whether a query may read `column` of `table`: only what `ddl()` documents, less what is kept out.
fn readable(table: &str, column: &str) -> bool {
    static FOUND: OnceLock<HashMap<&'static str, HashSet<String>>> = OnceLock::new();
    let found = FOUND.get_or_init(|| {
        let names = |cols: &[&str]| cols.iter().map(|c| c.to_string()).collect::<HashSet<_>>();
        let schema = names(&["type", "name", "tbl_name", "rootpage", "sql"]);
        let json = names(&["key", "value", "type", "atom", "id", "parent", "fullkey", "path", "json", "root"]);
        let mut found: HashMap<&str, HashSet<String>> = objects()
            .iter()
            .map(|(t, o)| {
                let cols = o.columns.iter().map(|(c, _)| c.to_lowercase()).chain(["rowid".to_string()]);
                (t.as_str(), cols.collect())
            })
            .collect();
        found.extend([("sqlite_master", schema.clone()), ("sqlite_schema", schema)]);
        found.extend([("json_each", json.clone()), ("json_tree", json)]);
        found
    });
    found.get(table).is_some_and(|cols| cols.contains(&column.to_lowercase()))
}

fn authorize(ctx: AuthContext<'_>) -> Authorization {
    match ctx.action {
        // A read with no database is a row count or a CTE: it carries no column of a stored table.
        AuthAction::Read { table_name, column_name } if ctx.database_name.is_some() => {
            if readable(table_name, column_name) { Authorization::Allow } else { Authorization::Deny }
        }
        AuthAction::Read { .. } | AuthAction::Select | AuthAction::Function { .. } | AuthAction::Recursive => {
            Authorization::Allow
        }
        _ => Authorization::Deny,
    }
}

/// For a table or column that doesn't exist, the closest real names.
pub fn hint(error: &str) -> Option<Value> {
    static MISSING: OnceLock<Regex> = OnceLock::new();
    let missing = MISSING.get_or_init(|| {
        Regex::new(r"no such (table|column): (?:[\p{L}\p{N}_]+\.)?([\p{L}\p{N}_]+)").expect("a valid pattern")
    });
    let found = missing.captures(error)?;
    let (kind, name) = (&found[1], &found[2]);
    let tables: Vec<&str> = objects().keys().map(String::as_str).collect();
    let known: Vec<&str> = if kind == "table" {
        tables.clone()
    } else {
        let columns = objects().values().flat_map(|o| o.columns.iter().map(|(c, _)| c.as_str()));
        columns.collect::<BTreeSet<_>>().into_iter().collect()
    };
    let lower = name.to_lowercase();
    let mut contains: Vec<&str> = known.iter().copied().filter(|k| k.to_lowercase().contains(&lower)).collect();
    contains.sort_by_key(|k| k.chars().count());
    let mut close: Vec<&str> = Vec::new();
    for k in close_matches(&lower, &known, 5, 0.6).into_iter().chain(contains) {
        if !close.contains(&k) {
            close.push(k);
        }
    }
    close.truncate(5);
    let mut out = Map::new();
    out.insert(kind.into(), name.into());
    if close.is_empty() {
        out.insert("tables".into(), json!(tables));
    } else {
        out.insert("did_you_mean".into(), json!(close));
    }
    Some(Value::Object(out))
}

/// The `n` names closest to `word`, best first, with a similarity of at least `cutoff`, as Python's
/// `difflib.get_close_matches` finds them.
fn close_matches<'a>(word: &str, names: &[&'a str], n: usize, cutoff: f64) -> Vec<&'a str> {
    let b: Vec<char> = word.chars().collect();
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, c) in b.iter().enumerate() {
        b2j.entry(*c).or_default().push(j);
    }
    if b.len() >= 200 {
        let common = b.len() / 100 + 1;
        b2j.retain(|_, js| js.len() <= common);
    }
    let mut scored: Vec<(f64, &str)> = names
        .iter()
        .filter_map(|name| {
            let a: Vec<char> = name.chars().collect();
            let length = a.len() + b.len();
            let ratio = if length == 0 { 1.0 } else { 2.0 * matched(&a, &b, &b2j) as f64 / length as f64 };
            (ratio >= cutoff).then_some((ratio, *name))
        })
        .collect();
    scored.sort_by(|p, q| q.0.total_cmp(&p.0).then(q.1.cmp(p.1)));
    scored.into_iter().take(n).map(|(_, name)| name).collect()
}

/// How many of `a` match `b` in difflib's matching blocks.
fn matched(a: &[char], b: &[char], b2j: &HashMap<char, Vec<usize>>) -> usize {
    let (mut total, mut queue) = (0, vec![(0, a.len(), 0, b.len())]);
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest_match(a, b, b2j, (alo, ahi), (blo, bhi));
        if k > 0 {
            total += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    total
}

fn longest_match(
    a: &[char],
    b: &[char],
    b2j: &HashMap<char, Vec<usize>>,
    (alo, ahi): (usize, usize),
    (blo, bhi): (usize, usize),
) -> (usize, usize, usize) {
    let (mut besti, mut bestj, mut size) = (alo, blo, 0);
    let mut j2len: HashMap<usize, usize> = HashMap::new();
    for (i, c) in a.iter().enumerate().take(ahi).skip(alo) {
        let mut next = HashMap::new();
        for &j in b2j.get(c).map_or(&[][..], Vec::as_slice) {
            if j < blo {
                continue;
            }
            if j >= bhi {
                break;
            }
            let k = j.checked_sub(1).and_then(|p| j2len.get(&p)).copied().unwrap_or(0) + 1;
            next.insert(j, k);
            if k > size {
                (besti, bestj, size) = (i + 1 - k, j + 1 - k, k);
            }
        }
        j2len = next;
    }
    while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
        (besti, bestj, size) = (besti - 1, bestj - 1, size + 1);
    }
    while besti + size < ahi && bestj + size < bhi && a[besti + size] == b[bestj + size] {
        size += 1;
    }
    (besti, bestj, size)
}

fn interrupted(e: &rusqlite::Error) -> bool {
    e.sqlite_error_code() == Some(ErrorCode::OperationInterrupted)
}

/// Stop statements on `conn` that run past `seconds` from now, checking every `steps` SQLite steps.
pub fn limit_time(conn: &mut Connection, seconds: f64, steps: i32) -> rusqlite::Result<()> {
    let deadline = Duration::try_from_secs_f64(seconds).ok().and_then(|d| Instant::now().checked_add(d));
    conn.progress_handler(steps, Some(move || deadline.is_some_and(|d| Instant::now() > d)))
}

fn reader(path: &Path, seconds: f64) -> Result<Connection> {
    let mut conn =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.pragma_update(None, "query_only", "ON")?;
    conn.authorizer(Some(authorize))?;
    limit_time(&mut conn, seconds, PROGRESS_INTERVAL)?;
    Ok(conn)
}

/// Why a query stopped short of an answer.
enum Stop {
    Sqlite(rusqlite::Error),
    /// A refusal Python's sqlite3 makes itself, worded as it words it.
    Refused(String),
    /// A column holding a BLOB, which JSON can't.
    Blob(String),
}

impl From<rusqlite::Error> for Stop {
    fn from(e: rusqlite::Error) -> Stop {
        Stop::Sqlite(e)
    }
}

/// SQLite's own message for `e`.
fn said(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(_, Some(m)) | rusqlite::Error::SqlInputError { msg: m, .. } => m.clone(),
        e => e.to_string(),
    }
}

fn refused(message: String, hint: Option<Value>) -> Error {
    match hint {
        Some(h) => Error::Hinted(message, h),
        None => Error::Invalid(message),
    }
}

/// Run one read-only SQL statement, stopped after `seconds`. Writes, ATTACH and PRAGMA are refused.
pub fn query(path: &Path, sql: &str, limit: usize, seconds: f64) -> Result<Value> {
    let conn = reader(path, seconds)?;
    run(&conn, sql, limit).map_err(|stop| match stop {
        Stop::Sqlite(e) if interrupted(&e) => {
            Error::Invalid(format!("query stopped after {} s; narrow it or add a LIMIT", general(seconds)))
        }
        Stop::Sqlite(e) => {
            let message = said(&e);
            refused(format!("query refused: {message}"), hint(&message))
        }
        Stop::Refused(message) => refused(format!("query refused: {message}"), hint(&message)),
        Stop::Blob(column) => Error::Invalid(format!(
            "query refused: column {} is a BLOB, which JSON can't hold; select hex() of it",
            repr(&column.into())
        )),
    })
}

fn run(conn: &Connection, sql: &str, limit: usize) -> std::result::Result<Value, Stop> {
    if sql.contains('\0') {
        return Err(Stop::Refused("the query contains a null character".into()));
    }
    let end = first_end(sql);
    let mut stmt = match conn.prepare(&sql[..end]) {
        Err(rusqlite::Error::Empty) => return Ok(json!({"columns": [], "rows": [], "truncated": false})),
        Err(rusqlite::Error::MultipleStatement) => return Err(one_at_a_time()),
        found => found?,
    };
    if more(&sql[end..]) {
        return Err(one_at_a_time());
    }
    let wanted = stmt.parameter_count();
    if wanted > 0 {
        return Err(Stop::Refused(format!(
            "Incorrect number of bindings supplied. The current statement uses {wanted}, and there are 0 supplied."
        )));
    }
    let columns: Vec<String> = stmt.column_names().map(String::from).collect();
    let mut found = stmt.query([])?;
    let mut fetched: Vec<Vec<Option<Value>>> = Vec::new();
    while fetched.len() <= limit {
        let Some(row) = found.next()? else { break };
        fetched.push((0..columns.len()).map(|i| cell(row, i, &columns[i])).collect::<std::result::Result<_, _>>()?);
    }
    let truncated = fetched.len() > limit;
    let mut rows = Vec::new();
    for values in fetched.iter().take(limit) {
        let mut out = Map::new();
        for (column, v) in columns.iter().zip(values) {
            out.insert(column.clone(), v.clone().ok_or_else(|| Stop::Blob(column.clone()))?);
        }
        rows.push(Value::Object(out));
    }
    let mut answer = json!({"columns": columns, "rows": rows, "truncated": truncated});
    if truncated {
        let (mut seen, cap) = (fetched.len(), limit + COUNT_CAP);
        let exact = loop {
            if seen >= cap {
                break false;
            }
            match found.next() {
                Ok(Some(_)) => seen += 1,
                Ok(None) => break true,
                Err(e) if interrupted(&e) => break false,
                Err(e) => return Err(e.into()),
            }
        };
        answer["total_rows"] = seen.into();
        answer["total_rows_exact"] = exact.into();
    }
    Ok(answer)
}

fn one_at_a_time() -> Stop {
    Stop::Refused("You can only execute one statement at a time.".into())
}

/// Row `row`'s `i`th cell as JSON holds it, with no Infinity or NaN; None for a BLOB, which JSON can't hold.
fn cell(row: &Row<'_>, i: usize, column: &str) -> std::result::Result<Option<Value>, Stop> {
    Ok(Some(match row.get_ref(i)? {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) => n.into(),
        ValueRef::Real(x) => x.into(),
        ValueRef::Text(t) => std::str::from_utf8(t)
            .map_err(|_| {
                let text = String::from_utf8_lossy(t.split(|b| *b == 0).next().unwrap_or_default());
                Stop::Refused(format!("Could not decode to UTF-8 column '{column}' with text '{text}'"))
            })?
            .into(),
        ValueRef::Blob(_) => return Ok(None),
    }))
}

fn held(row: &Row<'_>, i: usize, column: &str) -> std::result::Result<Value, Stop> {
    cell(row, i, column)?.ok_or_else(|| Stop::Blob(column.into()))
}

/// Where the first statement in `sql` ends: past its `;`, or at the end. Statements before it that hold nothing
/// are skipped, as SQLite skips them.
fn first_end(sql: &str) -> usize {
    let b = sql.as_bytes();
    let past = |from: usize, end: &str| sql[from..].find(end).map_or(b.len(), |i| from + i + end.len());
    let (mut i, mut started) = (0, false);
    while i < b.len() {
        i = match (b[i], b.get(i + 1)) {
            (b'-', Some(b'-')) => past(i + 2, "\n"),
            (b'/', Some(b'*')) => past(i + 2, "*/"),
            (b';', _) if started => return i + 1,
            (b';' | b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r', _) => i + 1,
            (q @ (b'\'' | b'"' | b'`' | b'['), _) => {
                started = true;
                past(i + 1, if q == b'[' { "]" } else { &sql[i..i + 1] })
            }
            _ => {
                started = true;
                i + 1
            }
        };
    }
    b.len()
}

/// Whether more than whitespace and comments follows a statement, as Python's sqlite3 judges it.
fn more(sql: &str) -> bool {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches([' ', '\t', '\x0c', '\n', '\r']);
        let (open, close) = if rest.starts_with("--") {
            ("--", "\n")
        } else if rest.starts_with("/*") {
            ("/*", "*/")
        } else {
            return !rest.is_empty();
        };
        match rest[open.len()..].find(close) {
            Some(at) => rest = &rest[open.len() + at + close.len()..],
            None => return false,
        }
    }
}

/// What the tables and views hold: each one's key and rows, or for one of them each column's nulls, distinct values,
/// range and commonest values. Long text shows no values.
pub fn describe(path: &Path, table: Option<&str>, values: i64, seconds: f64) -> Result<Value> {
    if let Some(t) = table.filter(|t| !objects().contains_key(*t)) {
        return Err(refused(
            format!("no table or view named {}", repr(&t.into())),
            hint(&format!("no such table: {t}")),
        ));
    }
    let conn = reader(path, seconds)?;
    tables(&conn, table, values).map_err(|stop| match stop {
        Stop::Sqlite(e) if interrupted(&e) => {
            Error::Invalid(format!("describe stopped after {} s; query the table instead", general(seconds)))
        }
        Stop::Sqlite(e) => Error::Sqlite(e),
        Stop::Refused(m) | Stop::Blob(m) => Error::Invalid(m),
    })
}

fn tables(conn: &Connection, table: Option<&str>, values: i64) -> std::result::Result<Value, Stop> {
    let count = |t: &str| conn.query_row(&format!("SELECT count(*) FROM \"{t}\""), [], |r| r.get::<_, i64>(0));
    let Some(table) = table else {
        let found =
            objects().iter().map(|(t, o)| Ok(json!({"name": t, "kind": o.kind, "key": o.key, "rows": count(t)?})));
        return Ok(json!({"objects": found.collect::<rusqlite::Result<Vec<_>>>()?}));
    };
    let object = &objects()[table];
    let mut columns = Vec::new();
    for (name, decl) in &object.columns {
        let c = format!("\"{name}\"");
        let sql = format!(
            "SELECT count(*) - count({c}), count(DISTINCT {c}), min({c}), max({c}), max(length({c})) FROM \"{table}\""
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut found = stmt.query([])?;
        let row = found.next()?.expect("an aggregate gives a row");
        let distinct: i64 = row.get(1)?;
        let mut info = json!({"name": name, "type": (!decl.is_empty()).then_some(decl), "nulls": row.get::<_, i64>(0)?,
                              "distinct": distinct});
        if row.get::<_, Option<i64>>(4)?.unwrap_or(0) <= 100 {
            info["min"] = held(row, 2, name)?;
            info["max"] = held(row, 3, name)?;
            if 0 < distinct && distinct <= 100 && values > 0 {
                let mut top = conn.prepare(&format!(
                    "SELECT {c}, count(*) FROM \"{table}\" WHERE {c} IS NOT NULL GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT ?"
                ))?;
                let mut rows = top.query([values])?;
                let mut found = Vec::new();
                while let Some(r) = rows.next()? {
                    found.push(json!({"value": held(r, 0, name)?, "rows": r.get::<_, i64>(1)?}));
                }
                info["top"] = found.into();
            }
        }
        columns.push(info);
    }
    Ok(json!({"name": table, "kind": object.kind, "key": object.key, "rows": count(table)?, "columns": columns}))
}

/// `x` as Python's `format(x, "g")` writes it.
fn general(x: f64) -> String {
    if !x.is_finite() {
        return if x.is_nan() {
            "nan"
        } else if x > 0.0 {
            "inf"
        } else {
            "-inf"
        }
        .into();
    }
    let trim =
        |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.into() };
    let sci = format!("{x:.5e}");
    let (mantissa, exp) = sci.split_once('e').expect("an exponent");
    let exp: i32 = exp.parse().expect("a whole exponent");
    if (-4..6).contains(&exp) {
        trim(&format!("{x:.*}", (5 - exp) as usize))
    } else {
        format!("{}e{}{:02}", trim(mantissa), if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_end_where_sqlite_ends_them() {
        for (sql, end) in [
            ("SELECT 1; SELECT 2", 9),
            ("; ;SELECT 1;x", 12),
            ("SELECT ';' ; x", 12),
            ("SELECT \"a;\" ;", 13),
            ("SELECT [a;b];", 13),
            ("SELECT 1 /* ; */;", 17),
            ("SELECT 1 -- ;\n;", 15),
            ("-- only", 7),
            ("SELECT 'a", 9),
        ] {
            assert_eq!(first_end(sql), end, "{sql}");
        }
    }

    #[test]
    fn numbers_read_as_python_formats_them() {
        for (x, g) in [(10.0, "10"), (0.5, "0.5"), (1e-5, "1e-05"), (1234567.0, "1.23457e+06"), (0.0001, "0.0001")] {
            assert_eq!(general(x), g);
        }
    }
}
