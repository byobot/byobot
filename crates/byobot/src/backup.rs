//! Export files and backups: whole logbooks written where nothing can read them half-written or by someone else.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::host::{accounts, logbooks};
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
    made.recursive(true);
    let (stores, skipped) = match copy_all(root, partial, &made) {
        Ok(copied) => copied,
        Err(e) => {
            let _ = std::fs::remove_dir_all(partial);
            return Err(e);
        }
    };
    io(std::fs::rename(partial, dir), dir)?;
    Ok(json!({
        "path": tilde(dir),
        "copied": stores,
        "skipped": skipped,
        "note": "A copy holds whole logbooks, and those of a server's accounts stay locked in it; keep it private. After \
                 a restore, sign in again everywhere, to services such as WHOOP too.",
    }))
}

/// How often the accounts are copied again when a logbook moved meanwhile.
const TRIES: usize = 3;

/// Copy every database under `root` into `to`, and name them. A server's accounts come first, so a logbook that moves
/// before its turn is noticed, and the accounts are copied again. One that can't be copied is named, and the others are.
fn copy_all(root: &Path, to: &Path, made: &std::fs::DirBuilder) -> Result<(Vec<String>, Vec<String>), Error> {
    let mut stores = vec![];
    let mut plain = vec![("byobot.db".into(), root.join("byobot.db"))];
    for name in profiles(root) {
        let rel = Path::new("profiles").join(&name);
        plain.push((rel.join("byobot.db"), Home::named(root, &name).store_path()));
        io(made.create(to.join(rel)), to)?;
    }
    for (rel, from) in plain.iter().filter(|(_, from)| from.is_file()) {
        vacuum_into(from, &to.join(rel)).map_err(|e| Error::Store(format!("{}: {e}", tilde(from))))?;
        stores.push(rel.display().to_string());
    }
    let (host, copy) = (root.join("host.db"), to.join("host.db"));
    if !host.is_file() {
        return Ok((stores, vec![]));
    }
    let mut skipped = vec![];
    for _ in 0..TRIES {
        let _ = std::fs::remove_file(&copy);
        vacuum_into(&host, &copy).map_err(|e| Error::Store(format!("{}: {e}", tilde(&host))))?;
        let (mut locked, mut missed) = (vec![], vec![]);
        for (name, file) in accounts::for_backup(&copy)? {
            let rel = Path::new("profiles").join(name).join(file);
            match logbooks::copy(&root.join(&rel), &to.join(&rel)) {
                Ok(true) => locked.push(rel.display().to_string()),
                Ok(false) => missed.push(format!("{} isn't there", rel.display())),
                Err(e) => missed.push(format!("{}: {e}", rel.display())),
            }
        }
        if missed.is_empty() || missed == skipped {
            stores.push("host.db".into());
            stores.extend(locked);
            return Ok((stores, missed));
        }
        skipped = missed;
    }
    Err(Error::Busy("the logbooks kept moving while they were copied; run the backup again".into()))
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
