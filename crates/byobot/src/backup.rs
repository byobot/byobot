//! Export files: the whole logbook written where nothing can read it half-written or by someone else.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use byobot_core::error::Error;
use byobot_core::store::Store;
use serde_json::{Value, json};

use crate::home::{new_private, tilde};

/// Write `store`'s logbook to `path`, which mustn't exist yet: to `path.partial` first, then renamed.
pub fn export(store: &mut Store, path: &Path) -> Result<Value, Error> {
    if path.exists() {
        return Err(Error::Conflict(format!("{} already exists", tilde(path))));
    }
    let dir = match path.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => d.to_path_buf(),
        None => ".".into(),
    };
    if !dir.is_dir() {
        return Err(Error::NotFound(format!("no folder {}", tilde(&dir))));
    }
    let lines = store.export()?;
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = Path::new(&partial);
    let file = io(new_private(partial), partial)?;
    let written = write_all(file, &lines).and_then(|()| std::fs::rename(partial, path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(partial);
        return Err(Error::Store(format!("{}: {e}", tilde(path))));
    }
    io(File::open(&dir).and_then(|d| d.sync_all()), &dir)?;
    Ok(json!({
        "path": tilde(path),
        "events": lines.len() - 1,
        "note": "The file holds the store's key: anyone with it can read the whole logbook. Keep it private.",
    }))
}

/// Restore an export file into `store`, which must hold nothing yet.
pub fn restore(store: &mut Store, path: &Path) -> Result<Value, Error> {
    let text = read(path)?;
    if !store.is_empty()? {
        return Err(Error::Conflict(format!(
            "{} already holds a logbook; restore into a new profile",
            tilde(store.path())
        )));
    }
    Ok(store.restore(text.lines())?.into())
}

/// Bring the events of another logbook's export file into `store`.
pub fn import(store: &mut Store, path: &Path) -> Result<Value, Error> {
    Ok(store.import(read(path)?.lines())?.into())
}

fn read(path: &Path) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Error::NotFound(format!("no file {}", tilde(path))),
        _ => Error::Invalid(format!("{} can't be read: {e}", tilde(path))),
    })
}

fn write_all(file: File, lines: &[String]) -> std::io::Result<()> {
    let mut out = BufWriter::new(file);
    for line in lines {
        out.write_all(line.as_bytes())?;
    }
    out.into_inner().map_err(|e| e.into_error())?.sync_all()
}

fn io<T>(result: std::io::Result<T>, path: &Path) -> Result<T, Error> {
    result.map_err(|e| Error::Store(format!("{}: {e}", tilde(path))))
}
