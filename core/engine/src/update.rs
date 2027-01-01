//! Is there a newer version, and do its files really come from us? The app downloads them.
//!
//! Every release has `SHA256SUMS.txt` with the checksums of its files, and a signature of that list
//! made with the key that also signs the Android app. Somebody who can only replace files on GitHub
//! cannot make the signature.

use std::{fs::File, io::Read, path::Path};

use anyhow::{anyhow, bail, Context, Result};
use ring::{digest, signature};

/// The public half of the key.
const KEY: &[u8] = include_bytes!("release-key.der");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// Its name in the release.
    pub file: String,
    pub sha256: String,
}

/// The version in this list, if it is newer than this app and made for this system.
pub fn newer(list: &[u8], signature: &[u8]) -> Result<Option<Update>> {
    let end = if cfg!(windows) {
        "-Setup.exe"
    } else if cfg!(target_os = "android") {
        ".apk"
    } else {
        return Ok(None);
    };
    find(list, signature, env!("CARGO_PKG_VERSION"), end)
}

fn find(list: &[u8], signature: &[u8], now: &str, end: &str) -> Result<Option<Update>> {
    signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, KEY)
        .verify(list, signature)
        .map_err(|_| anyhow!("the list of files is not signed by us"))?;
    let now = number(now).context("the version of this app")?;
    for line in std::str::from_utf8(list)?.lines() {
        // the version comes from the signed list, so nobody can offer an old one as new
        let Some((sha256, file)) = line.split_once("  ") else {
            continue;
        };
        let version = file
            .strip_prefix("SoundSetu-")
            .and_then(|f| f.strip_suffix(end));
        if let Some((version, number)) = version.and_then(|v| Some((v, number(v)?))) {
            return Ok((number > now).then(|| Update {
                version: version.into(),
                file: file.into(),
                sha256: sha256.into(),
            }));
        }
    }
    bail!("the release has no file for this system")
}

fn number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let number = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(number)
}

/// An error if the file is damaged or not ours.
pub fn check(file: &Path, sha256: &str) -> Result<()> {
    let mut file = File::open(file)?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut part = vec![0; 1 << 16];
    loop {
        match file.read(&mut part)? {
            0 => break,
            n => hash.update(&part[..n]),
        }
    }
    let found: String = hash
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if found != sha256 {
        bail!("the file is not the one we published");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // from the release of 0.1.0
    const LIST: &[u8] = include_bytes!("../tests/release/SHA256SUMS.txt");
    const SIGNATURE: &[u8] = include_bytes!("../tests/release/SHA256SUMS.txt.sig");

    #[test]
    fn a_newer_version_is_found_for_each_system() {
        let find = |now, end| find(LIST, SIGNATURE, now, end).unwrap();
        let update = find("0.0.9", ".apk").unwrap();
        assert_eq!(update.version, "0.1.0");
        assert_eq!(update.file, "SoundSetu-0.1.0.apk");
        assert!(update.sha256.starts_with("a4af5c8f"));
        let file = find("0.0.9", "-Setup.exe").unwrap().file;
        assert_eq!(file, "SoundSetu-0.1.0-Setup.exe");
        assert_eq!(find("0.1.0", ".apk"), None);
        assert_eq!(find("0.1.1", ".apk"), None);
        assert!(number("0.10.0") > number("0.9.9"));
        assert_eq!(number("1.2"), None);
    }

    #[test]
    fn a_changed_list_is_refused() {
        let mut list = LIST.to_vec();
        list[0] ^= 1;
        assert!(find(&list, SIGNATURE, "0.0.9", ".apk").is_err());
        assert!(find(LIST, &SIGNATURE[1..], "0.0.9", ".apk").is_err());
        assert!(find(LIST, b"", "0.0.9", ".apk").is_err());
        assert!(find(LIST, SIGNATURE, "0.0.9", ".dmg").is_err());
    }

    #[test]
    fn a_changed_file_is_refused() {
        let file = std::env::temp_dir().join(format!("soundsetu-update-{}", std::process::id()));
        std::fs::write(&file, "abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        check(&file, abc).unwrap();
        std::fs::write(&file, "abd").unwrap();
        assert!(check(&file, abc).is_err());
        std::fs::remove_file(file).unwrap();
    }
}
