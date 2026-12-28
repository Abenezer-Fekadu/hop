use std::{
    fs,
    io::Write,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use iroh::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};

use crate::{
    error::{HopError, Result},
    node::{ItemSummary, Peer},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub device_name: String,
    pub download_dir: PathBuf,
    /// Announce this device to others on the same network.
    pub discoverable: bool,
    /// Allow connections beyond the local network, using relays when needed.
    pub internet: bool,
    /// Skip the question for devices the user has trusted.
    pub auto_accept_trusted: bool,
    /// Phones only: keep running, so files can arrive while the app is closed.
    pub background: bool,
    /// Download new versions by themselves. Installing still takes a tap.
    pub auto_update: bool,
    /// Remember finished transfers. Texts are never written down.
    pub keep_history: bool,
    /// Light, dark or following the system, and the colour. The page knows the
    /// choices; empty until one is made.
    pub mode: String,
    pub accent: String,
}

impl Settings {
    /// Whether going from `old` to `self` needs a new engine.
    pub fn needs_restart(&self, old: &Self) -> bool {
        self.device_name != old.device_name
            || self.discoverable != old.discoverable
            || self.internet != old.internet
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device_name: "My device".into(),
            download_dir: PathBuf::new(),
            discoverable: true,
            internet: true,
            auto_accept_trusted: false,
            background: false,
            auto_update: true,
            keep_history: true,
            mode: String::new(),
            accent: String::new(),
        }
    }
}

/// A device this one has exchanged something with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Known {
    pub id: EndpointId,
    /// What the device calls itself.
    pub name: String,
    /// What the user calls it, or empty.
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub trusted: bool,
    #[serde(default)]
    pub favorite: bool,
    /// Seconds since 1970.
    #[serde(default)]
    pub last_used: u64,
    /// Where it was last reached. Only a hint: its identity is what counts.
    #[serde(default)]
    pub addresses: Vec<SocketAddr>,
}

impl Known {
    pub fn shown_name(&self) -> &str {
        match self.label.as_str() {
            "" => &self.name,
            label => label,
        }
    }
}

/// One finished or failed transfer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    /// Seconds since 1970.
    pub at: u64,
    pub sending: bool,
    pub peer: Peer,
    pub summary: ItemSummary,
    pub paths: Vec<PathBuf>,
    pub seconds: f64,
    /// Why it failed, or nothing.
    pub problem: Option<String>,
    pub pinned: bool,
}

/// Unpinned records kept.
const HISTORY: usize = 300;

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).map_err(|e| HopError::file(dir, e))?;
        Ok(Self { dir: dir.into() })
    }

    /// The device's identity. A damaged key file is an error rather than a new
    /// identity, since that would silently break trust with every other device.
    pub fn secret_key(&self) -> Result<SecretKey> {
        let path = self.dir.join("identity.key");
        match fs::read(&path) {
            Ok(bytes) => {
                let bytes: [u8; 32] = bytes
                    .try_into()
                    .map_err(|_| HopError::file(&path, "the identity file is damaged"))?;
                Ok(SecretKey::from_bytes(&bytes))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = SecretKey::generate();
                self.write("identity.key", &key.to_bytes())?;
                Ok(key)
            }
            Err(e) => Err(HopError::file(path, e)),
        }
    }

    pub fn settings(&self) -> Result<Option<Settings>> {
        self.read_json("settings.json")
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        self.write_json("settings.json", s)
    }

    pub fn devices(&self) -> Result<Vec<Known>> {
        Ok(self.read_json("devices.json")?.unwrap_or_default())
    }

    pub fn save_devices(&self, list: &[Known]) -> Result<()> {
        self.write_json("devices.json", &list)
    }

    /// Newest first. Damaged history isn't worth refusing to start over.
    pub fn history(&self) -> Vec<Record> {
        let read = self.read_json("history.json");
        read.inspect_err(|e| tracing::warn!("history starts empty: {e}"))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn save_history(&self, list: &mut Vec<Record>) -> Result<()> {
        let mut unpinned = 0;
        list.retain(|r| {
            unpinned += usize::from(!r.pinned);
            r.pinned || unpinned <= HISTORY
        });
        self.write_json("history.json", list)
    }

    fn read_json<T: serde::de::DeserializeOwned>(&self, name: &str) -> Result<Option<T>> {
        let path = self.dir.join(name);
        match fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|e| HopError::file(path, e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(HopError::file(path, e)),
        }
    }

    fn write_json<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        self.write(name, &serde_json::to_vec_pretty(value).expect("serialises"))
    }

    /// Writes beside the target and renames, so a crash can't leave half a file.
    fn write(&self, name: &str, body: &[u8]) -> Result<()> {
        let path = self.dir.join(name);
        let temp = self.dir.join(format!("{name}.tmp"));
        let run = || -> std::io::Result<()> {
            let mut opts = fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
            let mut f = opts.open(&temp)?;
            f.write_all(body)?;
            f.sync_all()?;
            fs::rename(&temp, &path)
        };
        run().map_err(|e| HopError::file(&path, e))
    }
}
