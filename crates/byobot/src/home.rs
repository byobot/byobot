//! Where a profile keeps its store: `$BYOBOT_HOME` or `~/.byobot`, and `profiles/<name>` inside it for a named one.

use std::path::{Path, PathBuf};

use byobot_core::error::Error;
use byobot_core::table::{self, Store};

/// How a locked logbook's file name starts.
pub const LOCKED: &str = "locked-";

pub struct Home {
    /// The byobot home: the default profile, `profiles/` and the server's `host.db`.
    pub root: PathBuf,
    pub dir: PathBuf,
    pub profile: Option<String>,
}

impl Home {
    /// The home that `home` (else `$BYOBOT_HOME`) and `profile` (else `$BYOBOT_PROFILE`) name.
    pub fn find(home: Option<String>, profile: Option<String>) -> Result<Home, Error> {
        let base = match home.or_else(|| env("BYOBOT_HOME")) {
            Some(dir) => expand(&dir),
            None => user_home()?.join(".byobot"),
        };
        let profile = profile.or_else(|| env("BYOBOT_PROFILE"));
        if let Some(name) = &profile
            && !valid_profile(name)
        {
            return Err(Error::Invalid(format!(
                "a profile name is 1 to 40 lowercase letters, digits and _, not {name:?}"
            )));
        }
        Ok(match profile {
            Some(name) => Home::named(&base, &name),
            None => Home { dir: base.clone(), root: base, profile: None },
        })
    }

    /// Profile `name` in the home at `root`.
    pub fn named(root: &Path, name: &str) -> Home {
        Home { root: root.into(), dir: root.join("profiles").join(name), profile: Some(name.into()) }
    }

    pub fn store_path(&self) -> PathBuf {
        self.dir.join("byobot.db")
    }

    /// Open the store, making it in the default profile; a named profile is made only by `init` or `restore`.
    pub fn open(&self, make: bool) -> Result<Store, Error> {
        if let Some(name) = &self.profile
            && !make
            && !self.dir.is_dir()
        {
            return Err(Error::NotFound(format!("no profile {name}; run `byobot --profile {name} init` to make it")));
        }
        self.unlocked()?;
        table::open(self.store_path())
    }

    /// Refuse a profile that's an account whose logbook its server keeps locked.
    pub fn unlocked(&self) -> Result<(), Error> {
        let mut files = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        if files.any(|f| f.file_name().to_string_lossy().starts_with(LOCKED)) {
            let name = self.profile.as_deref().unwrap_or_default();
            return Err(Error::Forbidden(format!(
                "{name}'s logbook is locked; it opens only from the byobot app or an app {name} approved"
            )));
        }
        Ok(())
    }
}

/// The named profiles in the home at `root`, sorted.
pub fn profiles(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join("profiles"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| valid_profile(n))
        .collect();
    names.sort();
    names
}

pub const LONGEST_PROFILE: usize = 40;

pub fn valid_profile(name: &str) -> bool {
    (1..=LONGEST_PROFILE).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn user_home() -> Result<PathBuf, Error> {
    env("HOME").map(PathBuf::from).ok_or_else(|| Error::Store("HOME isn't set; set BYOBOT_HOME".into()))
}

fn expand(dir: &str) -> PathBuf {
    match (dir.strip_prefix("~/"), user_home()) {
        (Some(rest), Ok(home)) => home.join(rest),
        _ => PathBuf::from(dir),
    }
}

/// A new file at `path` only the user can read, refused if one is there.
pub fn new_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// `path` with the user's home folder as ~, so an answer doesn't carry the account name.
pub fn tilde(path: &Path) -> String {
    match user_home().ok().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::valid_profile;

    #[test]
    fn profile_names_are_lowercase_letters_digits_and_underscores() {
        assert!(valid_profile("guest_2"));
        for bad in ["", "Guest", "a-b", "../x", "a b", &"a".repeat(41)] {
            assert!(!valid_profile(bad), "{bad:?}");
        }
    }
}
