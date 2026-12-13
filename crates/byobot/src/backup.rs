//! Export files and backups: whole logbooks written where nothing can read them half-written or by someone else.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use byobot_core::error::Error;
use byobot_core::table::Store;
use serde_json::{Value, json};

use crate::home::{Home, new_private, profiles, tilde};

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
        "note": "The file holds the whole logbook and the store's key. Keep it private.",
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

/// Copy every store in the home at `root`, and its server's accounts, into `dir`, which mustn't exist yet: a home
/// of its own, consistent while a server runs. Sign-ins to services aren't copied.
pub fn backup(root: &Path, dir: &Path) -> Result<Value, Error> {
    if dir.exists() {
        return Err(Error::Conflict(format!("{} already exists", tilde(dir))));
    }
    let mut partial = dir.as_os_str().to_owned();
    partial.push(".partial");
    let partial = Path::new(&partial);
    let mut made = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
    io(made.create(partial), partial)?;
    let mut copies = vec![("host.db".into(), root.join("host.db"))];
    let default = Home { root: root.into(), dir: root.into(), profile: None };
    copies.push(("byobot.db".into(), default.store_path()));
    for name in profiles(root) {
        let rel = Path::new("profiles").join(&name);
        copies.push((rel.join("byobot.db"), Home::named(root, &name).store_path()));
    }
    let mut stores = vec![];
    for (rel, from) in copies.iter().filter(|(_, from)| from.is_file()) {
        let to = partial.join(rel);
        let copied = to
            .parent()
            .map_or(Ok(()), |p| made.recursive(true).create(p))
            .map_err(|e| e.to_string())
            .and_then(|()| vacuum_into(from, &to).map_err(|e| e.to_string()));
        if let Err(e) = copied {
            let _ = std::fs::remove_dir_all(partial);
            return Err(Error::Store(format!("{}: {e}", tilde(from))));
        }
        stores.push(rel.display().to_string());
    }
    io(std::fs::rename(partial, dir), dir)?;
    Ok(json!({
        "path": tilde(dir),
        "copied": stores,
        "note": "A copy holds whole logbooks; keep it private. Sign in to services such as WHOOP again after a restore.",
    }))
}

/// A consistent, compacted copy of the SQLite database at `from`, read as one transaction while others write.
fn vacuum_into(from: &Path, to: &Path) -> rusqlite::Result<()> {
    let conn = rusqlite::Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(std::time::Duration::from_secs(30))?;
    conn.execute("VACUUM INTO ?", [to.to_string_lossy()])?;
    Ok(())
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
