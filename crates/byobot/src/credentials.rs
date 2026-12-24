//! Where a service's sign-in is kept: the macOS Keychain, else a file only the user can read beside the store.
//! `BYOBOT_CREDENTIALS=file` uses the file on a Mac too. A server keeps it sealed under the account's logbook key.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use byobot_core::error::Error;
use byobot_core::table::Key;
use data_encoding::HEXLOWER;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::home::{new_private, tilde};
use crate::host::locks::{seal, unseal};

const SERVICE: &str = "byobot";

/// One service's sign-in for the profile whose store is in `dir`.
pub struct Credentials {
    dir: PathBuf,
    name: &'static str,
    keychain: bool,
    key: Option<Key>,
}

impl Credentials {
    pub fn new(dir: &Path, name: &'static str) -> Credentials {
        let keychain = cfg!(target_os = "macos") && std::env::var("BYOBOT_CREDENTIALS").as_deref() != Ok("file");
        Credentials { dir: dir.to_path_buf(), name, keychain, key: None }
    }

    /// In a file sealed under `key`.
    pub fn sealed(dir: &Path, name: &'static str, key: &Key) -> Credentials {
        Credentials { dir: dir.to_path_buf(), name, keychain: false, key: Some(key.clone()) }
    }

    #[cfg(test)]
    pub fn in_file(dir: &Path, name: &'static str) -> Credentials {
        Credentials { keychain: false, ..Credentials::new(dir, name) }
    }

    /// `whoop` for the default profile, `guest/whoop` for profile `guest`, and for any other home a hash of its path
    /// first, so two homes never share a sign-in.
    fn account(&self) -> String {
        let shown = tilde(&self.dir);
        match shown.strip_prefix("~/.byobot") {
            Some("") => self.name.to_string(),
            Some(rest) if rest.strip_prefix("/profiles/").is_some_and(|p| !p.contains('/')) => {
                format!("{}/{}", &rest["/profiles/".len()..], self.name)
            }
            _ => {
                let hash = HEXLOWER.encode(&Sha256::digest(self.dir.as_os_str().as_encoded_bytes()));
                format!("{}/{}", &hash[..16], self.name)
            }
        }
    }

    fn folder(&self) -> PathBuf {
        self.dir.join("credentials")
    }

    fn file(&self) -> PathBuf {
        self.folder().join(format!("{}.{}", self.name, if self.key.is_some() { "sealed" } else { "json" }))
    }

    /// The sign-in, if there is one. One sealed under another key is none: it ended when that key did.
    pub fn load(&self) -> Result<Option<Value>, Error> {
        let text = if self.keychain {
            let out = security(&["find-generic-password", "-s", SERVICE, "-a", &self.account(), "-w"], None)?;
            if !out.status.success() {
                return Ok(None);
            }
            let hex = String::from_utf8_lossy(&out.stdout).trim().to_string();
            HEXLOWER.decode(hex.as_bytes()).map_err(|_| self.unreadable())?
        } else {
            match std::fs::read(self.file()) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(Error::Store(format!("{}: {e}", tilde(&self.file())))),
            }
        };
        let text = match &self.key {
            Some(key) => match unseal(&text, key.bytes(), self.name) {
                Some(text) => text.to_vec(),
                None => return Ok(None),
            },
            None => text,
        };
        serde_json::from_slice(&text).map(Some).map_err(|_| self.unreadable())
    }

    pub fn save(&self, secret: &Value) -> Result<(), Error> {
        let data = serde_json::to_vec(secret).map_err(|e| Error::Store(format!("can't write the sign-in: {e}")))?;
        if self.keychain {
            // on stdin, so the secret never shows in the process list
            let line =
                format!("add-generic-password -U -s {SERVICE} -a {} -w {}\n", self.account(), HEXLOWER.encode(&data));
            let out = security(&["-i"], Some(&line))?;
            let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if !out.status.success() || !said.is_empty() {
                return Err(Error::Store(format!("can't save to the Keychain: {said}")));
            }
            return Ok(());
        }
        let data = match &self.key {
            Some(key) => seal(&data, key.bytes(), self.name)?,
            None => data,
        };
        let file = self.file();
        let fail = |e: std::io::Error| Error::Store(format!("{}: {e}", tilde(&file)));
        self.make_folder().map_err(fail)?;
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).map_err(|e| Error::Store(e.to_string()))?;
        let partial = self.folder().join(format!(".{}.{}.tmp", self.name, HEXLOWER.encode(&nonce)));
        let written = new_private(&partial)
            .and_then(|mut f| f.write_all(&data).and_then(|()| f.sync_all()))
            .and_then(|()| std::fs::rename(&partial, &file));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&partial);
            return Err(fail(e));
        }
        Ok(())
    }

    /// Forget the sign-in; false if there was none.
    pub fn delete(&self) -> Result<bool, Error> {
        if self.keychain {
            return Ok(security(&["delete-generic-password", "-s", SERVICE, "-a", &self.account()], None)?
                .status
                .success());
        }
        if self.key.is_some() && self.load()?.is_none() {
            return Ok(false);
        }
        match std::fs::remove_file(self.file()) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(Error::Store(format!("{}: {e}", tilde(&self.file())))),
        }
    }

    /// Held by one process at a time until dropped, for a read then a save such as a token refresh.
    pub fn lock(&self) -> Result<File, Error> {
        let path = self.folder().join(format!("{}.lock", self.name));
        let fail = |e: std::io::Error| Error::Store(format!("{}: {e}", tilde(&path)));
        self.make_folder().map_err(fail)?;
        let file = File::options().create(true).truncate(false).write(true).open(&path).map_err(fail)?;
        file.lock().map_err(fail)?;
        Ok(file)
    }

    /// Never the profile's own folder, so a sign-in saved late can't bring a deleted account's back.
    fn make_folder(&self) -> std::io::Result<()> {
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(self.folder()) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            made => made,
        }
    }

    fn unreadable(&self) -> Error {
        Error::Store(format!("the saved {} sign-in can't be read; connect again", self.name))
    }
}

fn security(args: &[&str], input: Option<&str>) -> Result<std::process::Output, Error> {
    let mut child = Command::new("security")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Store(format!("can't reach the Keychain: {e}")))?;
    if let Some(text) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(text.as_bytes());
    }
    child.wait_with_output().map_err(|e| Error::Store(format!("can't reach the Keychain: {e}")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn temp() -> PathBuf {
        let mut n = [0u8; 8];
        getrandom::fill(&mut n).unwrap();
        let dir = std::env::temp_dir().join(format!("byobot-credentials-{}", HEXLOWER.encode(&n)));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn the_file_is_private_and_saved_whole() {
        let dir = temp();
        let c = Credentials::in_file(&dir, "whoop");
        assert_eq!(c.load().unwrap(), None);
        c.save(&json!({"access_token": "a"})).unwrap();
        c.save(&json!({"access_token": "b"})).unwrap();
        assert_eq!(c.load().unwrap(), Some(json!({"access_token": "b"})));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(c.file()).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(c.folder()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        let left: Vec<_> = std::fs::read_dir(c.folder()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["whoop.json"]);
        assert!(c.delete().unwrap());
        assert!(!c.delete().unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn each_profile_and_home_has_its_own_account() {
        let home = PathBuf::from(std::env::var("HOME").unwrap()).join(".byobot");
        let account = |dir: PathBuf| Credentials::new(&dir, "whoop").account();
        assert_eq!(account(home.clone()), "whoop");
        assert_eq!(account(home.join("profiles").join("guest")), "guest/whoop");
        assert_eq!(account(home.join("profiles").join("guest").join("deeper")).len(), 22);
        let other = account(PathBuf::from("/srv/byobot"));
        assert!(other.ends_with("/whoop") && other.len() == 22);
        assert_ne!(other, account(PathBuf::from("/srv/byobot/profiles/guest")));
    }
}
