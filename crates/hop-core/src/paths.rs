use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use crate::error::{HopError, Result};

/// Turns a path chosen by the sender into a safe relative path, or refuses it.
/// The rules of every platform apply everywhere, so a name that is harmless on
/// Linux can't become a drive or device name on Windows.
pub fn safe_relative(raw: &str) -> Result<PathBuf> {
    let refuse = |why: &str| Err(HopError::Security(format!("{why} in file name {raw:?}")));
    if raw.is_empty() || raw.len() > 4096 {
        return refuse("bad length");
    }
    let mut out = PathBuf::new();
    for part in raw.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return refuse("unsafe folder step");
        }
        if part.len() > 255 {
            return refuse("bad length");
        }
        if part.contains(['\\', '\0']) {
            return refuse("unsafe character");
        }
        out.push(portable(part));
    }
    Ok(out)
}

/// Replaces characters Windows can't store, so files from other systems arrive.
fn portable(part: &str) -> String {
    let mut name: String = part
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if name.ends_with(['.', ' ']) {
        name.pop();
        name.push('_');
    }
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |p: &str| {
        stem.strip_prefix(p)
            .is_some_and(|r| r.len() == 1 && r.as_bytes()[0].is_ascii_digit())
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
    {
        name.insert(0, '_');
    }
    name
}

/// Moves finished files into the download folder without overwriting anything.
/// Each top-level name is claimed once per transfer, so a folder stays together.
pub struct Placer {
    root: PathBuf,
    /// Folders of this transfer, and what they are called here.
    pub claimed: HashMap<PathBuf, PathBuf>,
}

impl Placer {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            claimed: HashMap::new(),
        }
    }

    pub fn dir(&mut self, rel: &Path) -> io::Result<PathBuf> {
        let target = self.resolve(rel, true)?;
        fs::create_dir_all(&target)?;
        Ok(target)
    }

    pub fn file(&mut self, staged: &Path, rel: &Path) -> io::Result<PathBuf> {
        let nested = rel.components().count() > 1;
        let mut target = self.resolve(rel, nested)?;
        if nested {
            fs::create_dir_all(target.parent().unwrap())?;
            // The folder is new and ours, but two names may differ only by case.
            target = claim(&target, false)?;
        }
        fs::rename(staged, &target)?;
        Ok(target)
    }

    fn resolve(&mut self, rel: &Path, folder: bool) -> io::Result<PathBuf> {
        let mut parts = rel.components();
        let top = PathBuf::from(parts.next().unwrap().as_os_str());
        let rest = parts.as_path().to_path_buf();
        let base = match self.claimed.get(&top) {
            Some(p) if folder => p.clone(),
            _ => {
                let p = claim(&self.root.join(&top), folder)?;
                if folder {
                    self.claimed.insert(top, p.clone());
                }
                p
            }
        };
        Ok(if rest.as_os_str().is_empty() {
            base
        } else {
            base.join(rest)
        })
    }
}

/// Atomically reserves `wanted`, or `wanted (2)`, `(3)`, ... if it is taken.
fn claim(wanted: &Path, folder: bool) -> io::Result<PathBuf> {
    let stem = wanted.file_stem().unwrap_or_default().to_string_lossy();
    let ext = wanted.extension().map(|e| e.to_string_lossy());
    for n in 1..10_000 {
        let path = match (n, &ext) {
            (1, _) => wanted.to_path_buf(),
            (_, Some(e)) if !folder => wanted.with_file_name(format!("{stem} ({n}).{e}")),
            _ => {
                let full = wanted.file_name().unwrap_or_default().to_string_lossy();
                wanted.with_file_name(format!("{full} ({n})"))
            }
        };
        let made = if folder {
            fs::create_dir(&path)
        } else {
            fs::File::create_new(&path).map(drop)
        };
        match made {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many files with this name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_escapes() {
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a//b",
            "./x",
            "a\\..\\b",
            "C:\\x",
            "a\0b",
            "a/",
        ] {
            assert!(safe_relative(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn makes_names_portable() {
        for (raw, want) in [
            ("photos/été 🌞.jpg", "photos/été 🌞.jpg"),
            ("C:evil", "C_evil"),
            ("con.txt", "_con.txt"),
            ("COM1", "_COM1"),
            ("notes.", "notes_"),
            ("a?b*.txt", "a_b_.txt"),
            (".bashrc", ".bashrc"),
        ] {
            assert_eq!(safe_relative(raw).unwrap(), PathBuf::from(want));
        }
    }

    #[test]
    fn never_overwrites() {
        let root = tempfile::tempdir().unwrap();
        let staged = root.path().join("staged");
        let put = |placer: &mut Placer, rel: &str, body: &str| {
            fs::write(&staged, body).unwrap();
            placer.file(&staged, Path::new(rel)).unwrap()
        };
        fs::write(root.path().join("a.txt"), "mine").unwrap();
        fs::create_dir(root.path().join("trip")).unwrap();

        let mut p = Placer::new(root.path());
        assert!(put(&mut p, "a.txt", "new").ends_with("a (2).txt"));
        assert!(put(&mut p, "a.txt", "new").ends_with("a (3).txt"));
        assert!(put(&mut p, "trip/1.jpg", "1").ends_with("trip (2)/1.jpg"));
        assert!(put(&mut p, "trip/sub/2.jpg", "2").ends_with("trip (2)/sub/2.jpg"));
        assert_eq!(
            fs::read_to_string(root.path().join("a.txt")).unwrap(),
            "mine"
        );
    }
}
