//! The refresh tokens, in `accounts.json` beside the secrets overlay.
//!
//! A file of their own because only the server writes it: the desktop rewrites
//! the overlay whole, and could drop a token renewed in between. They are not in
//! the database because that is copied around, as snapshots and backups.

use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use anyhow::Context;

pub struct TokenFile {
    path: PathBuf,
    lock: Mutex<()>,
}

/// Account id to refresh token.
type Tokens = BTreeMap<String, String>;

impl TokenFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path, lock: Mutex::new(()) }
    }

    pub fn get(&self, account: &str) -> anyhow::Result<Option<String>> {
        let _held = self.hold();
        Ok(self.read()?.remove(account))
    }

    pub fn set(&self, account: &str, token: &str) -> anyhow::Result<()> {
        let _held = self.hold();
        let mut tokens = self.read()?;
        tokens.insert(account.to_string(), token.to_string());
        self.write(&tokens)
    }

    pub fn remove(&self, account: &str) -> anyhow::Result<()> {
        let _held = self.hold();
        let mut tokens = self.read()?;
        if tokens.remove(account).is_some() {
            self.write(&tokens)?;
        }
        Ok(())
    }

    fn hold(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A file that cannot be read is an error, never an empty one: writing over
    /// it would sign every account out.
    fn read(&self) -> anyhow::Result<Tokens> {
        match std::fs::read(&self.path) {
            // The parse error is left out: it can quote the file.
            Ok(body) => serde_json::from_slice(&body)
                .map_err(|_| anyhow::anyhow!("{} is not valid", self.path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Tokens::new()),
            Err(e) => Err(e).with_context(|| format!("reading {}", self.path.display())),
        }
    }

    fn write(&self, tokens: &Tokens) -> anyhow::Result<()> {
        let temp = self.path.with_extension("json.tmp");
        let written = (|| {
            // One left by a crash could have other permissions.
            match std::fs::remove_file(&temp) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&temp)?;
            file.write_all(&serde_json::to_vec_pretty(tokens)?)?;
            file.sync_all()?;
            std::fs::rename(&temp, &self.path)
        })();
        written.with_context(|| format!("writing {}", self.path.display()))
    }
}
