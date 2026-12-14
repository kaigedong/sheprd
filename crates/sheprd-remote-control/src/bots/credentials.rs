//! Provider API keys for bots, kept in Sheprd's own credential store under
//! `~/.config/sheprd` (or the platform keyring in signed releases) — never in
//! `bots-v1/data.json` and never under `~/.herdr`.

use super::{Backend, Error, ProviderStatus, Result};
use secrecy::{ExposeSecret, SecretString};
use sheprd_credentials::{Entry, Store};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
};

const MAX_KEY_BYTES: usize = 4096;

#[derive(Debug, thiserror::Error)]
enum StoreError {
    #[error("Invalid provider credential data")]
    Invalid,
    #[error(transparent)]
    Store(#[from] sheprd_credentials::Error),
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Invalid => Error::Invalid,
            StoreError::Store(_) => Error::Credentials,
        }
    }
}

fn valid_key(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_KEY_BYTES && !value.chars().any(char::is_control)
}

fn decode(secret: &SecretString) -> std::result::Result<BTreeMap<String, String>, StoreError> {
    let map: BTreeMap<String, String> =
        serde_json::from_str(secret.expose_secret()).map_err(|_| StoreError::Invalid)?;
    if map.len() > 16
        || map
            .iter()
            .any(|(k, v)| k.parse::<Backend>().is_err() || !valid_key(v))
    {
        return Err(StoreError::Invalid);
    }
    Ok(map)
}

const ENTRY: Entry<StoreError> = Entry {
    service: "org.sheprd.bots",
    account: "providers",
    label: "Sheprd bot providers",
    file: c"bot-providers.json",
    validate: |value| decode(value).map(drop),
};

#[cfg(all(test, not(unix)))]
type MemorySlot = std::sync::Arc<std::sync::Mutex<Option<SecretString>>>;

/// Where bot provider API keys live on this computer.
#[derive(Clone, Debug)]
pub(super) struct Credentials {
    directory: PathBuf,
    store: Store,
    read_env: bool,
    /// `sheprd_credentials::Store::File` requires POSIX permissions and returns
    /// `Unsupported` on Windows; Windows unit tests use an isolated in-memory
    /// slot rather than touching the host's Credential Manager.
    #[cfg(all(test, not(unix)))]
    memory: Option<MemorySlot>,
}

impl Credentials {
    /// Production credential store rooted in Sheprd's config directory
    /// (`~/.config/sheprd` / `%APPDATA%\sheprd`). Falls back to `fallback`
    /// only when the config directory cannot be determined.
    pub(super) fn for_host(fallback: &Path) -> Self {
        #[cfg(test)]
        {
            Self::isolated(fallback.join("sheprd-config"))
        }
        #[cfg(not(test))]
        {
            let directory = sheprd_client::local_path::config_dir()
                .unwrap_or_else(|_| fallback.join("sheprd-config"));
            Self {
                directory,
                store: Store::for_policy(false),
                read_env: true,
            }
        }
    }

    #[cfg(test)]
    pub(super) fn isolated(directory: PathBuf) -> Self {
        Self {
            directory,
            store: Store::File,
            read_env: false,
            #[cfg(not(unix))]
            memory: Some(std::sync::Arc::new(std::sync::Mutex::new(None))),
        }
    }

    #[cfg(test)]
    pub(super) fn with_env(mut self, read_env: bool) -> Self {
        self.read_env = read_env;
        self
    }

    fn load_saved(&self) -> Result<BTreeMap<String, String>> {
        #[cfg(all(test, not(unix)))]
        if let Some(memory) = &self.memory {
            let guard = memory.lock().map_err(|_| Error::Credentials)?;
            return match guard.as_ref() {
                Some(secret) => Ok(decode(secret)?),
                None => Ok(BTreeMap::new()),
            };
        }
        if self.store == Store::File && !self.directory.exists() {
            return Ok(BTreeMap::new());
        }
        let Some(secret) = sheprd_credentials::read_entry(self.store, &ENTRY, &self.directory)
            .map_err(Error::from)?
        else {
            return Ok(BTreeMap::new());
        };
        Ok(decode(&secret)?)
    }

    /// Saves a key for `provider`, or clears it when `key` is empty.
    pub(super) fn set(&self, provider: Backend, key: &str) -> Result<()> {
        if !provider.accepts_key() {
            return Err(Error::Invalid);
        }
        let cleaned = key.trim();
        if !cleaned.is_empty() && !valid_key(cleaned) {
            return Err(Error::Invalid);
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(&self.directory)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.directory.join("bot-providers.lock"))?;
        lock.lock()?;
        let mut map = self.load_saved()?;
        if cleaned.is_empty() {
            map.remove(provider.key());
        } else {
            map.insert(provider.key().to_owned(), cleaned.to_owned());
        }
        let secret = if map.is_empty() {
            None
        } else {
            Some(SecretString::from(
                serde_json::to_string(&map).map_err(|_| Error::Invalid)?,
            ))
        };
        #[cfg(all(test, not(unix)))]
        if let Some(memory) = &self.memory {
            if let Some(secret) = secret.as_ref() {
                (ENTRY.validate)(secret)?;
            }
            let mut guard = memory.lock().map_err(|_| Error::Credentials)?;
            *guard = secret;
            return Ok(());
        }
        sheprd_credentials::save_entry(self.store, &ENTRY, &self.directory, secret.as_ref())
            .map_err(Error::from)?;
        Ok(())
    }

    /// Resolves the API key for `provider`: saved Sheprd credential first,
    /// then the provider's standard host environment variable. Never leaks
    /// `OPENAI_API_KEY` to arbitrary `OpenaiCompatible` URLs.
    pub(super) fn resolve(&self, provider: Backend) -> Option<SecretString> {
        if let Ok(map) = self.load_saved()
            && let Some(saved) = map.get(provider.key())
            && !saved.is_empty()
        {
            return Some(SecretString::from(saved.clone()));
        }
        if !self.read_env {
            return None;
        }
        for name in env_vars(provider) {
            if let Ok(value) = std::env::var(name) {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    return Some(SecretString::from(trimmed.to_owned()));
                }
            }
        }
        None
    }

    /// Returns which providers have credentials available on this computer
    /// without ever exposing secret values.
    pub(super) fn statuses(&self) -> Vec<ProviderStatus> {
        let saved = self.load_saved().unwrap_or_default();
        Backend::PROVIDERS
            .iter()
            .copied()
            .map(|backend| {
                let is_saved = saved.get(backend.key()).is_some_and(|v| !v.is_empty());
                let from_env = self.read_env
                    && env_vars(backend)
                        .iter()
                        .any(|name| std::env::var(name).is_ok_and(|v| !v.trim().is_empty()));
                ProviderStatus {
                    backend,
                    configured: !backend.requires_key() || is_saved || from_env,
                    saved: is_saved,
                }
            })
            .collect()
    }
}

pub(super) fn env_vars(provider: Backend) -> &'static [&'static str] {
    match provider {
        Backend::Openai => &["OPENAI_API_KEY"],
        Backend::Anthropic => &["ANTHROPIC_API_KEY"],
        Backend::Gemini => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        Backend::Openrouter => &["OPENROUTER_API_KEY"],
        Backend::Ollama | Backend::OpenaiCompatible | Backend::Acp => &[],
    }
}
