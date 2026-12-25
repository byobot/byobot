//! Read-only SQL over a store: the documented tables, two guards that keep the rest out, and a time limit.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use regex::Regex;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags, Row};
use serde_json::{Map, Value, json};

use crate::error::{Error, Result, invalid};
use crate::key::Place;
use crate::reducers;
use crate::store::{BUSY, DDL};

/// SQLite steps between deadline checks.
const PROGRESS_INTERVAL: i32 = 1_000;
/// The longest text a query may make, in bytes, so one call can't build a huge one.
const LONGEST_TEXT: i32 = 1_000_000;
/// The most bytes an answer's rows take as JSON, each repeating its column names.
const ANSWER_BYTES: usize = 8 << 20;
/// Rows counted past a limit.
pub const COUNT_CAP: usize = 100_000;

/// The store's SQL tables, for people and agents writing queries.
pub(crate) fn ddl() -> &'static str {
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

/// Tables no query may name: the store's own, and SQLite's views of the file itself.
const KEPT_OUT: [&str; 3] = ["meta", "dbstat", "sqlite_dbpage"];

/// The kept-out table `sql` names, if any. SQLite opens a table only by a name written in the statement or in a view,
/// so refusing the word keeps the table out whatever SQLite makes of the rest.
fn kept_out(sql: &str) -> Option<&'static str> {
    let mut words = sql.split(|c: char| !c.is_alphanumeric() && c != '_');
    words.find_map(|word| KEPT_OUT.into_iter().find(|table| word.eq_ignore_ascii_case(table)))
}

/// A view has no key of its own; these columns pick out one row.
const VIEW_KEYS: [(&str, &[&str]); 5] = [
    ("daily", &["date", "code"]),
    ("exercise_progress", &["local_date", "activity_id", "location_id"]),
    ("plan_vs_actual", &["effort_id"]),
    ("strength_sets", &["id"]),
    ("weekly_volume_by_muscle", &["week_start", "muscle"]),
];

/// Each documented table and view, less what is kept out.
pub fn objects() -> Result<&'static BTreeMap<String, Object>> {
    static FOUND: OnceLock<std::result::Result<BTreeMap<String, Object>, String>> = OnceLock::new();
    match FOUND.get_or_init(|| documented().map_err(|e| e.to_string())) {
        Ok(found) => Ok(found),
        Err(e) => Err(Error::Store(format!("the store's tables can't be read: {e}"))),
    }
}

fn documented() -> rusqlite::Result<BTreeMap<String, Object>> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(ddl())?;
    let mut found = conn.prepare("SELECT name, type FROM sqlite_schema WHERE type IN ('table', 'view')")?;
    let mut out = BTreeMap::new();
    for row in found.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (table, kind) = row?;
        if KEPT_OUT.contains(&table.as_str()) {
            continue;
        }
        let mut info = conn.prepare(&format!("PRAGMA table_xinfo({table})"))?;
        let columns = info
            .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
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
    static FOUND: OnceLock<HashMap<String, HashSet<String>>> = OnceLock::new();
    let Ok(catalog) = objects() else { return false };
    let found = FOUND.get_or_init(|| {
        let names = |cols: &[&str]| cols.iter().map(|c| c.to_string()).collect::<HashSet<_>>();
        let schema = names(&["type", "name", "tbl_name", "rootpage", "sql"]);
        let json = names(&["key", "value", "type", "atom", "id", "parent", "fullkey", "path", "json", "root"]);
        let mut found: HashMap<String, HashSet<String>> = catalog
            .iter()
            .map(|(t, o)| {
                let cols = o.columns.iter().map(|(c, _)| c.to_lowercase()).chain(["rowid".to_string()]);
                (t.clone(), cols.collect())
            })
            .collect();
        found.extend([("sqlite_master".into(), schema.clone()), ("sqlite_schema".into(), schema)]);
        found.extend([("json_each".into(), json.clone()), ("json_tree".into(), json)]);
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

/// The kind (table or column) and name in SQLite's message about one that doesn't exist.
fn missing(error: &str) -> Option<(&str, &str)> {
    static MISSING: OnceLock<std::result::Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(missing) =
        MISSING.get_or_init(|| Regex::new(r"no such (table|column): (?:[\p{L}\p{N}_]+\.)?([\p{L}\p{N}_]+)"))
    else {
        return None;
    };
    let found = missing.captures(error)?;
    Some((found.get(1)?.as_str(), found.get(2)?.as_str()))
}

/// For a table or column that doesn't exist, the closest real names.
fn hint(error: &str) -> Option<Value> {
    let (kind, name) = missing(error)?;
    let catalog = objects().ok()?;
    let tables: Vec<&str> = catalog.keys().map(String::as_str).collect();
    let known: Vec<&str> = if kind == "table" {
        tables.clone()
    } else {
        let columns = catalog.values().flat_map(|o| o.columns.iter().map(|(c, _)| c.as_str()));
        columns.collect::<BTreeSet<_>>().into_iter().collect()
    };
    let close = closest(name, &known);
    let mut out = Map::new();
    out.insert(kind.into(), shown(name).into());
    if close.is_empty() {
        out.insert("tables".into(), json!(tables));
    } else {
        out.insert("did_you_mean".into(), json!(close));
    }
    Some(Value::Object(out))
}

/// Longer than any real name: such a name gets no hint and is cut short where it is echoed.
const LONGEST_NAME: usize = 64;

/// `name`, or any text an answer repeats, cut short if it is longer than any real name.
pub(crate) fn shown(name: &str) -> String {
    match name.char_indices().nth(LONGEST_NAME) {
        Some((at, _)) => format!("{}...", &name[..at]),
        None => name.into(),
    }
}

/// Up to five of `names` that contain `word` or are a few edits from it, nearest first, ignoring case.
pub(crate) fn closest<'a>(word: &str, names: &[&'a str]) -> Vec<&'a str> {
    if word.chars().count() > LONGEST_NAME {
        return vec![];
    }
    let word = word.to_lowercase();
    let near = (word.chars().count() / 3).max(2);
    let mut found: Vec<(usize, &str)> = names
        .iter()
        .filter_map(|name| {
            let lower = name.to_lowercase();
            let d = edits(&word, &lower);
            (lower.contains(&word) || d <= near).then_some((d, *name))
        })
        .collect();
    found.sort();
    found.into_iter().take(5).map(|(_, name)| name).collect()
}

/// How many characters to insert, delete or replace to turn `a` into `b`.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (diagonal + usize::from(ca != *cb)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

fn interrupted(e: &rusqlite::Error) -> bool {
    e.sqlite_error_code() == Some(ErrorCode::OperationInterrupted)
}

/// Stop statements on `conn` that run past `seconds` from now, checking every `steps` SQLite steps.
fn limit_time(conn: &mut Connection, seconds: f64, steps: i32) -> rusqlite::Result<()> {
    let deadline = Duration::try_from_secs_f64(seconds).ok().and_then(|d| Instant::now().checked_add(d));
    conn.progress_handler(steps, Some(move || deadline.is_some_and(|d| Instant::now() > d)))
}

fn reader(at: &Place, seconds: f64) -> Result<Connection> {
    let mut conn = at.connect(OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX, BUSY)?;
    conn.pragma_update(None, "query_only", "ON")?;
    conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, LONGEST_TEXT)?;
    conn.authorizer(Some(authorize))?;
    limit_time(&mut conn, seconds, PROGRESS_INTERVAL)?;
    Ok(conn)
}

/// Why a query stopped short of an answer.
enum Stop {
    Sqlite(rusqlite::Error),
    /// A refusal of our own.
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
        None => invalid(message),
    }
}

/// A query refused for SQLite's `message`, with a name that doesn't exist cut short if it is long.
fn query_refused(message: &str) -> Error {
    let cut = match missing(message) {
        Some((_, name)) => message.replace(name, &shown(name)),
        None => message.into(),
    };
    refused(format!("query refused: {cut}"), hint(message))
}

/// Run one read-only SQL statement, stopped after `seconds`. Writes, ATTACH and PRAGMA are refused.
pub fn query(at: impl Into<Place>, sql: &str, limit: usize, seconds: f64) -> Result<Value> {
    let conn = reader(&at.into(), seconds)?;
    run(&conn, sql, limit).map_err(|stop| match stop {
        Stop::Sqlite(e) if interrupted(&e) => {
            invalid(format!("query stopped after {seconds} s; narrow it or add a LIMIT"))
        }
        Stop::Sqlite(e) => query_refused(&said(&e)),
        Stop::Refused(message) => query_refused(&message),
        Stop::Blob(column) => invalid(format!(
            "query refused: column {} is a BLOB, which JSON can't hold; select hex() of it",
            Value::from(column)
        )),
    })
}

fn run(conn: &Connection, sql: &str, limit: usize) -> std::result::Result<Value, Stop> {
    if sql.contains('\0') {
        return Err(Stop::Refused("the query contains a null character".into()));
    }
    if let Some(table) = kept_out(sql) {
        return Err(Stop::Refused(format!("{table} is for byobot's own use")));
    }
    let mut stmt = match conn.prepare(sql) {
        Err(rusqlite::Error::Empty) => return Ok(json!({"columns": [], "rows": [], "truncated": false})),
        Err(rusqlite::Error::MultipleStatement) => return Err(Stop::Refused("only one statement at a time".into())),
        found => found?,
    };
    if stmt.parameter_count() > 0 {
        return Err(Stop::Refused("the query has parameters; write their values into it".into()));
    }
    let columns: Vec<String> = stmt.column_names().map(String::from).collect();
    let written = |v: serde_json::Result<Vec<u8>>| v.map_or(usize::MAX, |json| json.len());
    let names = written(serde_json::to_vec(&columns));
    let mut found = stmt.query([])?;
    let (mut fetched, mut bytes): (Vec<Vec<Option<Value>>>, usize) = (Vec::new(), 0);
    while fetched.len() <= limit {
        let Some(row) = found.next()? else { break };
        let values =
            (0..columns.len()).map(|i| cell(row, i, &columns[i])).collect::<std::result::Result<Vec<_>, _>>()?;
        bytes = bytes.saturating_add(names).saturating_add(written(serde_json::to_vec(&values)));
        if bytes > ANSWER_BYTES {
            let mib = ANSWER_BYTES >> 20;
            return Err(Stop::Refused(format!(
                "the answer is over {mib} MiB; select fewer rows, columns or characters"
            )));
        }
        fetched.push(values);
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

/// Row `row`'s `i`th cell as JSON holds it, with no Infinity or NaN; None for a BLOB, which JSON can't hold.
fn cell(row: &Row<'_>, i: usize, column: &str) -> std::result::Result<Option<Value>, Stop> {
    Ok(Some(match row.get_ref(i)? {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) => n.into(),
        ValueRef::Real(x) => x.into(),
        ValueRef::Text(t) => std::str::from_utf8(t)
            .map_err(|_| Stop::Refused(format!("column {} holds text that isn't UTF-8", Value::from(column))))?
            .into(),
        ValueRef::Blob(_) => return Ok(None),
    }))
}

fn held(row: &Row<'_>, i: usize, column: &str) -> std::result::Result<Value, Stop> {
    cell(row, i, column)?.ok_or_else(|| Stop::Blob(column.into()))
}

/// What the tables and views hold: each one's key and row count, or for one of them each column's nulls, distinct values,
/// range and commonest values. Long text shows no values.
pub fn describe(at: impl Into<Place>, table: Option<&str>, values: i64, seconds: f64) -> Result<Value> {
    let catalog = objects()?;
    if let Some(t) = table.filter(|t| !catalog.contains_key(*t)) {
        return Err(refused(
            format!("no table or view named {}", Value::from(shown(t))),
            hint(&format!("no such table: {t}")),
        ));
    }
    let conn = reader(&at.into(), seconds)?;
    tables(&conn, table, values).map_err(|stop| match stop {
        Stop::Sqlite(e) if interrupted(&e) => {
            invalid(format!("describe stopped after {seconds} s; query the table instead"))
        }
        Stop::Sqlite(e) => Error::Sqlite(e),
        Stop::Refused(m) | Stop::Blob(m) => invalid(m),
    })
}

fn tables(conn: &Connection, table: Option<&str>, values: i64) -> std::result::Result<Value, Stop> {
    let catalog = objects().map_err(|e| Stop::Refused(e.to_string()))?;
    let count = |t: &str| conn.query_row(&format!("SELECT count(*) FROM \"{t}\""), [], |r| r.get::<_, i64>(0));
    let Some(table) = table else {
        let found =
            catalog.iter().map(|(t, o)| Ok(json!({"name": t, "kind": o.kind, "key": o.key, "count": count(t)?})));
        return Ok(json!({"objects": found.collect::<rusqlite::Result<Vec<_>>>()?}));
    };
    let object = &catalog[table];
    let mut columns = Vec::new();
    for (name, decl) in &object.columns {
        let c = format!("\"{name}\"");
        let sql = format!(
            "SELECT count(*) - count({c}), count(DISTINCT {c}), min({c}), max({c}), max(length({c})) FROM \"{table}\""
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut found = stmt.query([])?;
        let Some(row) = found.next()? else {
            return Err(Stop::Refused("a summary returned no row".into()));
        };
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
                    found.push(json!({"value": held(r, 0, name)?, "count": r.get::<_, i64>(1)?}));
                }
                info["top"] = found.into();
            }
        }
        columns.push(info);
    }
    Ok(json!({"name": table, "kind": object.kind, "key": object.key, "count": count(table)?, "columns": columns}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_close_names() {
        let names = ["session", "sessions", "effort", "planned_session", "observation"];
        assert_eq!(closest("sesion", &names), ["session", "sessions"]);
        assert_eq!(closest("ession", &names), ["session", "sessions", "planned_session"]);
        assert_eq!(closest("EFORT", &names), ["effort"]);
        assert_eq!(closest("observashun", &names), ["observation"]);
        assert!(closest("zzz", &names).is_empty());
        assert_eq!(edits("kitten", "sitting"), 3);
        assert_eq!((edits("abc", ""), edits("", "ab"), edits("ab", "a"), edits("a", "ab")), (3, 2, 1, 1));
        let hinted = hint("no such column: sesion_id").unwrap();
        assert_eq!(hinted["column"], "sesion_id");
        assert!(hinted["did_you_mean"].as_array().unwrap().contains(&json!("session_id")));
        assert!(hint("no such table: zzzzzz").unwrap()["tables"].is_array());
    }

    #[test]
    fn a_long_name_gets_no_hint_and_is_cut_short() {
        let long = "session".repeat(100_000);
        assert!(closest(&long, &["session"]).is_empty());
        let longest = "s".repeat(LONGEST_NAME);
        assert_eq!(closest(&longest, &[&longest[1..]]), [&longest[1..]]);
        let hinted = hint(&format!("no such column: {long}")).unwrap();
        assert_eq!(hinted["column"], format!("{}...", &long[..64]));
        assert!(hinted.get("did_you_mean").is_none());
        let Error::Hinted(message, _) = query_refused(&format!("no such column: {long}")) else { panic!() };
        assert_eq!(message, format!("query refused: no such column: {}...", &long[..64]));
    }

    #[test]
    fn no_query_names_a_kept_out_table_even_with_no_authorizer() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(ddl()).unwrap();
        let spellings = [
            "meta",
            "META",
            "Meta",
            "\"meta\"",
            "[meta]",
            "`meta`",
            "'meta'",
            "main.meta",
            "main.\"meta\"",
            "main . meta",
            "/**/meta/**/",
            "\u{feff}meta",
            "\nmeta\n",
            "meta m",
            "meta AS \"é\"",
            "(meta)",
            "dbstat",
            "main.[DBSTAT]",
        ];
        let places = [
            "SELECT * FROM {}",
            "SELECT count(*) FROM {}",
            "SELECT 1 FROM locations, {}",
            "SELECT 1 FROM locations LEFT JOIN {}",
            "SELECT * FROM (SELECT * FROM {})",
            "WITH t AS (SELECT * FROM {}) SELECT * FROM t",
            "SELECT id FROM locations WHERE EXISTS (SELECT 1 FROM {})",
            "SELECT name FROM locations UNION SELECT name FROM (SELECT 1 AS name FROM {})",
        ];
        for sql in places.iter().flat_map(|place| spellings.map(|table| place.replace("{}", table))) {
            assert!(conn.prepare(&sql).is_ok(), "SQLite would run {sql}");
            match run(&conn, &sql, 10) {
                Err(Stop::Refused(m)) => assert!(m.ends_with(" is for byobot's own use"), "{sql}: {m}"),
                _ => panic!("{sql} ran"),
            }
        }
        assert!(conn.prepare("SELECT * FROM sqlite_dbpage").is_err(), "this SQLite has no raw pages to read");
    }

    #[test]
    fn a_word_that_only_contains_a_kept_out_name_is_fine() {
        let conn = Connection::open_in_memory().unwrap();
        let sql = "SELECT 'metabolic' AS metadata, 'x' AS meta_1, 'y' AS \"méta\"";
        assert!(run(&conn, sql, 10).is_ok());
    }

    #[test]
    fn what_a_query_may_read_never_leads_to_a_kept_out_table() {
        for (name, sql) in crate::views::VIEWS {
            assert_eq!(kept_out(sql), None, "{name}");
        }
        for table in KEPT_OUT {
            assert!(!objects().unwrap().contains_key(table), "{table}");
        }
    }

    #[test]
    fn refuses_what_it_cannot_answer() {
        let conn = Connection::open_in_memory().unwrap();
        let refused = |sql: &str| match run(&conn, sql, 10) {
            Err(Stop::Refused(m)) | Err(Stop::Blob(m)) => m,
            Err(Stop::Sqlite(e)) => said(&e),
            Ok(v) => panic!("{sql} answered {v}"),
        };
        assert_eq!(refused("SELECT 1; SELECT 2"), "only one statement at a time");
        assert_eq!(refused("SELECT ?"), "the query has parameters; write their values into it");
        assert_eq!(refused("SELECT x'00' AS b"), "b");
        assert_eq!(refused("SELECT CAST(x'ff' AS TEXT) AS t"), "column \"t\" holds text that isn't UTF-8");
        assert!(refused("SELECT 1; x").contains("syntax error"));
        assert_eq!(run(&conn, " ;; SELECT 1 AS n; -- done", 10).ok().unwrap()["rows"], json!([{"n": 1}]));
        assert_eq!(run(&conn, "-- nothing", 10).ok().unwrap()["rows"], json!([]));
        let text = |bytes: usize| format!("SELECT printf('%.*c', {bytes}, 'x') AS x");
        let written = |bytes: usize| bytes - r#"["x"][""]"#.len();
        assert!(run(&conn, &text(written(ANSWER_BYTES)), 10).is_ok());
        assert!(refused(&text(written(ANSWER_BYTES) + 1)).starts_with("the answer is over 8 MiB"));
        let escaped = format!("SELECT replace(printf('%.*c', {}, 'x'), 'x', char(1)) AS x", ANSWER_BYTES / 6);
        assert!(refused(&escaped).contains("8 MiB"), "a control character takes six bytes");
        let name = "n".repeat(ANSWER_BYTES / 10);
        assert!(refused(&format!("SELECT value AS {name} FROM json_each('[1,2,3,4,5,6,7,8,9,10]')")).contains("8 MiB"));
    }
}
