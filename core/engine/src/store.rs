//! What the app remembers: its own identity, paired devices and the chosen settings.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use soundsetu_net::Identity;
use soundsetu_protocol::Quality;

use crate::ports::Choice;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trusted {
    /// Fingerprint of the device's certificate.
    pub id: String,
    pub name: String,
    /// Where it was the last time.
    pub address: Option<std::net::IpAddr>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    cert: Vec<u8>,
    key: Vec<u8>,
    pub trusted: Vec<Trusted>,
    /// Connect to this device at the next start.
    pub last: Option<String>,
    pub mic_on_phone: bool,
    pub speaker_on_phone: bool,
    pub quality: Quality,
    pub clean_voice: bool,
    /// For the app; the engine does not look at it.
    pub theme: String,
    /// For the app: look on GitHub for a newer version.
    #[serde(default = "yes")]
    pub look_for_updates: bool,
    /// The PC speaker that SoundSetu made silent. Still here after a crash.
    pub silenced: Option<String>,
    /// Microphone and speaker of this device that the user chose.
    #[serde(default)]
    pub ports: Choice,
    /// The microphones Windows used before SoundSetu took their place. Still here after a crash.
    #[serde(default)]
    pub mic_before: Option<(String, String)>,
}

fn yes() -> bool {
    true
}

pub struct Store {
    path: PathBuf,
    pub saved: Saved,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let path = dir.join("soundsetu.json");
        let saved = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(saved) => saved,
                Err(e) => {
                    // keep the damaged file for a look, and start like the first time
                    let _ = fs::rename(&path, dir.join("soundsetu.damaged.json"));
                    log::warn!("settings could not be read: {e}");
                    Saved::new()?
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Saved::new()?,
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        let store = Self { path, saved };
        store.write()?;
        Ok(store)
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Saved)) {
        let before = self.saved.clone();
        change(&mut self.saved);
        if self.saved != before {
            if let Err(e) = self.write() {
                log::warn!("settings could not be saved: {e:#}");
            }
        }
    }

    fn write(&self) -> Result<()> {
        // a crash in the middle must not damage the old file
        let new = self.path.with_extension("new");
        fs::write(&new, serde_json::to_vec(&self.saved)?)?;
        fs::rename(&new, &self.path)?;
        Ok(())
    }
}

impl Saved {
    fn new() -> Result<Self> {
        let me = Identity::new()?;
        let (cert, key) = me.parts();
        Ok(Self {
            cert: cert.to_vec(),
            key: key.to_vec(),
            trusted: Vec::new(),
            last: None,
            mic_on_phone: true,
            speaker_on_phone: true,
            quality: Quality::Balanced,
            clean_voice: true,
            theme: String::new(),
            look_for_updates: true,
            silenced: None,
            ports: Choice::default(),
            mic_before: None,
        })
    }

    pub fn identity(&self) -> Identity {
        Identity::from_parts(self.cert.clone(), self.key.clone())
    }

    pub fn trusts(&self, id: &str) -> bool {
        self.trusted.iter().any(|t| t.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_and_survives_a_damaged_file() {
        let dir = std::env::temp_dir().join(format!("soundsetu-store-{}", std::process::id()));
        let mut store = Store::open(&dir).unwrap();
        let me = store.saved.identity().fingerprint();
        store.change(|s| s.theme = "dark".into());

        let again = Store::open(&dir).unwrap();
        assert_eq!(again.saved, store.saved);
        assert_eq!(again.saved.identity().fingerprint(), me);

        // settings of 0.1.0 do not know about updates
        let mut old = serde_json::to_value(&store.saved).unwrap();
        old.as_object_mut().unwrap().remove("look_for_updates");
        fs::write(dir.join("soundsetu.json"), old.to_string()).unwrap();
        assert_eq!(Store::open(&dir).unwrap().saved, store.saved);

        fs::write(dir.join("soundsetu.json"), b"{\"cert\":").unwrap();
        let fresh = Store::open(&dir).unwrap();
        assert_ne!(fresh.saved.identity().fingerprint(), me);
        assert!(dir.join("soundsetu.damaged.json").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
