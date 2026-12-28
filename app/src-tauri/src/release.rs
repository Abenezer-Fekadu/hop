//! Reads the release manifest and fetches a signed file from it, for the
//! platforms Tauri's updater doesn't cover.

use std::{collections::HashMap, fs, io::Read, path::Path, time::Duration};

use serde::Deserialize;

type Error = Box<dyn std::error::Error + Send + Sync>;

/// One file holds both ARM versions, so every phone shares an entry.
pub const TARGET: &str = "android";
const LIMIT: u64 = 300 * 1024 * 1024;

/// The same key desktop builds check against, from tauri.conf.json.
pub const PUBLIC_KEY: &str = include_str!("../updater.pub");

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub notes: String,
    url: String,
    signature: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(900)))
        .build()
        .into()
}

/// The newest release, if it is newer than `current` and has a file for `target`.
pub fn newer(manifest: &str, target: &str, current: &str) -> Result<Option<Release>, Error> {
    #[derive(Deserialize)]
    struct Manifest {
        version: String,
        #[serde(default)]
        notes: String,
        platforms: HashMap<String, Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        url: String,
        signature: String,
    }
    let mut reply = match agent().get(manifest).call() {
        Err(ureq::Error::StatusCode(404)) => return Ok(None), // Nothing released yet.
        other => other?,
    };
    let mut m: Manifest = serde_json::from_reader(reply.body_mut().as_reader().take(1 << 20))?;
    let newest = semver::Version::parse(m.version.trim_start_matches('v'))?;
    if newest <= semver::Version::parse(current)? {
        return Ok(None);
    }
    Ok(m.platforms.remove(target).map(|e| Release {
        version: newest.to_string(),
        notes: m.notes,
        url: e.url,
        signature: e.signature,
    }))
}

/// Downloads to `to`, which only exists afterwards if the signature is right.
pub fn fetch(
    release: &Release,
    public_key: &str,
    to: &Path,
    progress: impl Fn(u64, u64),
) -> Result<(), Error> {
    // Already here, for example when Android closed Hop to change a permission.
    if fs::read(to).is_ok_and(|data| verify(&data, &release.signature, public_key).is_ok()) {
        return Ok(());
    }
    fs::remove_file(to).ok();
    let mut reply = agent().get(&release.url).call()?;
    let total = reply.body().content_length().unwrap_or(0);
    if total > LIMIT {
        return Err("the update is implausibly large".into());
    }
    let mut from = reply.body_mut().as_reader().take(LIMIT);
    let mut data = Vec::with_capacity(total as usize);
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..n]);
        progress(data.len() as u64, total);
    }
    verify(&data, &release.signature, public_key)?;
    fs::write(to, data)?;
    Ok(())
}

/// Both the key and the signature are minisign text wrapped in base64.
fn verify(data: &[u8], signature: &str, public_key: &str) -> Result<(), Error> {
    use data_encoding::BASE64;
    use minisign_verify::{PublicKey, Signature};
    let text = |b64: &str| -> Result<String, Error> {
        Ok(String::from_utf8(BASE64.decode(b64.trim().as_bytes())?)?)
    };
    let key = PublicKey::decode(&text(public_key)?)?;
    key.verify(data, &Signature::decode(&text(signature)?)?, false)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{io::Write, net::TcpListener};

    use super::*;

    // Made with `tauri signer`, using a key that exists only for this test.
    const KEY: &str = include_str!("../tests/update.pub");
    const FILE: &[u8] = include_bytes!("../tests/update.bin");
    const SIGNATURE: &str = include_str!("../tests/update.bin.sig");

    /// Answers every request with `body`.
    fn serve(body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = stream.unwrap();
                s.read(&mut [0; 2048]).ok();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                s.write_all(head.as_bytes()).unwrap();
                s.write_all(&body).ok();
            }
        });
        url
    }

    fn manifest(version: &str, url: &str) -> String {
        let entry = serde_json::json!({ "url": url, "signature": SIGNATURE });
        let m =
            serde_json::json!({ "version": version, "notes": "n", "platforms": { TARGET: entry } });
        serve(m.to_string().into_bytes())
    }

    #[test]
    fn only_newer_versions_count() {
        let at = manifest("0.10.0", "http://x");
        assert!(newer(&at, TARGET, "0.9.0").unwrap().is_some());
        assert!(newer(&at, TARGET, "0.10.0").unwrap().is_none());
        assert!(newer(&at, TARGET, "1.0.0").unwrap().is_none());
        assert!(newer(&at, "toaster", "0.9.0").unwrap().is_none());
    }

    #[test]
    fn only_signed_files_are_kept() {
        let dir = std::env::temp_dir().join(format!("hop-update-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let to = dir.join("file");
        let get = |body: &[u8], key: &str| {
            let at = manifest("9.0.0", &serve(body.to_vec()));
            let release = newer(&at, TARGET, "0.1.0").unwrap().unwrap();
            fetch(&release, key, &to, |_, _| {})
        };
        get(FILE, KEY).unwrap();
        assert_eq!(fs::read(&to).unwrap(), FILE);
        get(b"never asked for", KEY).expect("what is here and signed is used again");
        fs::write(&to, b"cut off").unwrap();
        assert!(get(b"something else", KEY).is_err());
        assert!(!to.exists());
        assert!(get(FILE, PUBLIC_KEY).is_err(), "signed by someone else");
        fs::remove_dir_all(dir).ok();
    }
}
