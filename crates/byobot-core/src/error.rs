//! What every command fails with.

use serde_json::{Value, json};

use crate::reducers::Fault;

#[derive(Debug)]
pub enum Error {
    Sqlite(rusqlite::Error),
    /// The store can't be used, such as one written by a newer byobot.
    Store(String),
    Conflict(String),
    NotFound(String),
    /// The actor may not run it, such as an agent running a command for people only.
    Forbidden(String),
    Invalid(String),
    /// Invalid, with details for the caller, such as the names closest to one that doesn't exist.
    Hinted(String, Value),
    /// A service byobot reads from failed or answered with something it can't read, such as WHOOP.
    Upstream(String),
    /// Too much is waiting for this store already; the same call works once some of it is done.
    Busy(String),
}

impl Error {
    /// What every caller is told: `{error, message, details?}`, `error` being one code per kind of failure.
    pub fn to_json(&self) -> Value {
        let code = match self {
            Error::Sqlite(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) => "busy",
            Error::Busy(_) => "busy",
            Error::Sqlite(_) => "internal",
            Error::Store(_) => "store",
            Error::Conflict(_) => "conflict",
            Error::NotFound(_) => "not_found",
            Error::Forbidden(_) => "forbidden",
            Error::Invalid(_) | Error::Hinted(..) => "invalid",
            Error::Upstream(_) => "upstream",
        };
        let mut out = json!({"error": code, "message": self.to_string()});
        if let Error::Hinted(_, d) = self {
            out["details"] = d.clone();
        }
        out
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Sqlite(e) => e.fmt(f),
            Error::Store(m)
            | Error::Conflict(m)
            | Error::NotFound(m)
            | Error::Forbidden(m)
            | Error::Invalid(m)
            | Error::Hinted(m, _)
            | Error::Upstream(m)
            | Error::Busy(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Error {
        Error::Sqlite(e)
    }
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Error {
        match f {
            Fault::Sqlite(e) => Error::Sqlite(e),
            Fault::Unreadable => invalid("payload can't be read"),
        }
    }
}

impl From<crate::canonical::BadNumber> for Error {
    fn from(e: crate::canonical::BadNumber) -> Error {
        Error::Invalid(e.to_string())
    }
}

impl From<crate::hlc::HlcError> for Error {
    fn from(e: crate::hlc::HlcError) -> Error {
        Error::Invalid(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn invalid(m: impl Into<String>) -> Error {
    Error::Invalid(m.into())
}
