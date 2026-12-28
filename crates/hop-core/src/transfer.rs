//! Moves file contents. Each file gets its own stream, disk and hashing run on
//! their own threads, and both sides hash everything end to end.

use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use bytes::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, mpsc};

use crate::{
    error::{HopError, Result},
    node::{Opener, Outgoing, Pause},
    paths::{Placer, safe_relative},
    protocol::{Have, Item, MAX_ITEMS, MAX_TEXT},
};

/// Files in flight at once. Helps folders of small files; large files are
/// limited by the network and encryption, not by this.
pub const PARALLEL: usize = 8;
/// From this size on, files go one after another, so that the first one is
/// ready to use early instead of all of them at the end.
const LARGE: u64 = 32 * 1024 * 1024;
const CHUNK: usize = 512 * 1024;
/// Chunks buffered between disk and network per file.
const QUEUE: usize = 4;
const HEADER: usize = 12;

pub struct Manifest {
    pub items: Vec<Item>,
    /// Where to read each `Item::File` from, by index.
    sources: HashMap<u32, Source>,
}

#[derive(Clone)]
enum Source {
    Path(PathBuf),
    Handle(String, Opener),
}

impl Source {
    fn open(&self) -> std::io::Result<fs::File> {
        match self {
            Self::Path(p) => fs::File::open(p),
            Self::Handle(uri, opener) => opener(uri),
        }
    }
}

impl Manifest {
    fn name(&self, index: u32) -> PathBuf {
        match &self.items[index as usize] {
            Item::File { path, .. } => path.into(),
            _ => PathBuf::new(),
        }
    }
}

/// Expands what the user picked into a flat list. Blocking.
pub fn build_manifest(outgoing: &[Outgoing], opener: Option<Opener>) -> Result<Manifest> {
    let mut m = Manifest {
        items: vec![],
        sources: HashMap::new(),
    };
    for out in outgoing {
        match out {
            Outgoing::Text { text } => {
                if text.len() > MAX_TEXT {
                    return Err(HopError::file("text", "it is over 1 MB; send it as a file"));
                }
                m.items.push(Item::Text { text: text.clone() });
            }
            Outgoing::Path { path } => add_path(&mut m, path)?,
            Outgoing::Shared { entries } => {
                let opener = opener
                    .clone()
                    .ok_or_else(|| HopError::file("selection", "it can't be opened here"))?;
                for e in entries {
                    let path = e.path.clone();
                    if e.dir {
                        m.items.push(Item::Dir { path });
                        continue;
                    }
                    let source = Source::Handle(e.uri.clone(), opener.clone());
                    m.sources.insert(m.items.len() as u32, source);
                    m.items.push(Item::File {
                        path,
                        size: e.size,
                        modified: e.modified,
                    });
                }
            }
        }
        if m.items.len() > MAX_ITEMS {
            return Err(HopError::file(
                "selection",
                "it has over 100,000 files; send it as a zip",
            ));
        }
    }
    if m.items.is_empty() {
        return Err(HopError::file("selection", "it is empty"));
    }
    Ok(m)
}

fn add_path(m: &mut Manifest, picked: &Path) -> Result<()> {
    // Resolves "." and a link the user picked directly; links inside a folder
    // are skipped so a folder can't pull in files from elsewhere.
    let root = fs::canonicalize(picked).map_err(|e| HopError::file(picked, e))?;
    let base = root.parent().unwrap_or(&root).to_path_buf();
    for entry in walkdir::WalkDir::new(&root).sort_by_file_name() {
        let entry = entry.map_err(|e| HopError::file(picked, e))?;
        let rel = entry
            .path()
            .strip_prefix(&base)
            .map_err(|e| HopError::file(picked, e))?;
        let parts: Option<Vec<_>> = rel.iter().map(|p| p.to_str()).collect();
        let path = parts
            .filter(|p| !p.is_empty())
            .ok_or_else(|| HopError::file(entry.path(), "its name can't be sent"))?
            .join("/");
        if entry.file_type().is_dir() {
            m.items.push(Item::Dir { path });
        } else if entry.file_type().is_file() {
            let meta = entry
                .metadata()
                .map_err(|e| HopError::file(entry.path(), e))?;
            m.sources.insert(
                m.items.len() as u32,
                Source::Path(entry.path().to_path_buf()),
            );
            m.items.push(Item::File {
                path,
                size: meta.len(),
                modified: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs()),
            });
        }
        if m.items.len() > MAX_ITEMS {
            break;
        }
    }
    Ok(())
}

/// Checks an offer from the network and returns its total size.
pub fn check_offer(items: &[Item]) -> Result<u64> {
    if items.is_empty() || items.len() > MAX_ITEMS {
        return Err(HopError::Protocol(format!("{} items", items.len())));
    }
    let mut total = 0u64;
    for item in items {
        match item {
            Item::File { path, size, .. } => {
                safe_relative(path)?;
                total = total
                    .checked_add(*size)
                    .ok_or_else(|| HopError::Protocol("size overflow".into()))?;
            }
            Item::Dir { path } => drop(safe_relative(path)?),
            Item::Text { text } if text.len() > MAX_TEXT => {
                return Err(HopError::Protocol("text too long".into()));
            }
            Item::Text { .. } => {}
        }
    }
    Ok(total)
}

pub async fn send_files(
    conn: &Connection,
    manifest: Arc<Manifest>,
    have: Vec<Have>,
    moved: Arc<Moved>,
    pause: &Pause,
) -> Result<()> {
    let have: HashMap<u32, Have> = have.into_iter().map(|h| (h.index, h)).collect();
    let one = Semaphore::new(1);
    let one = &one;
    stream::iter(manifest.items.iter().enumerate())
        .filter_map(|(i, item)| async move {
            match item {
                Item::File { size, .. } => Some((i as u32, *size)),
                _ => None,
            }
        })
        .map(Ok)
        .try_for_each_concurrent(PARALLEL, |(index, size)| {
            let source = manifest.sources[&index].clone();
            let name = manifest.name(index);
            let have = have.get(&index).cloned();
            let moved = moved.clone();
            async move {
                let _turn = match size >= LARGE {
                    true => one.acquire().await.ok(),
                    false => None,
                };
                let mut s = conn
                    .open_uni()
                    .await
                    .map_err(|e| HopError::ConnectionLost(e.to_string()))?;
                send_file(&mut s, index, source, name, size, have, moved, pause).await
            }
        })
        .await
}

#[allow(clippy::too_many_arguments)]
async fn send_file(
    s: &mut SendStream,
    index: u32,
    source: Source,
    name: PathBuf,
    size: u64,
    have: Option<Have>,
    moved: Arc<Moved>,
    pause: &Pause,
) -> Result<()> {
    let (tx, mut rx) = mpsc::channel::<Bytes>(QUEUE);
    let reader = tokio::task::spawn_blocking(move || {
        read_file(&source, &name, index, size, have, &tx, &moved)
    });
    let lost = |e: iroh::endpoint::WriteError| HopError::ConnectionLost(e.to_string());
    while let Some(chunk) = rx.recv().await {
        pause.wait().await;
        s.write_chunk(chunk).await.map_err(lost)?;
    }
    // A read error must not look like a complete file: only finish on success.
    reader
        .await
        .map_err(|e| HopError::Protocol(e.to_string()))??;
    s.finish()
        .map_err(|e| HopError::ConnectionLost(e.to_string()))
}

/// Emits a header (index, start offset), the bytes, then the whole-file hash.
fn read_file(
    source: &Source,
    path: &Path,
    index: u32,
    size: u64,
    have: Option<Have>,
    tx: &mpsc::Sender<Bytes>,
    moved: &Moved,
) -> Result<()> {
    let err = |e: std::io::Error| HopError::file(path, e);
    let mut file = source.open().map_err(err)?;
    let mut hasher = blake3::Hasher::new();
    let mut start = 0;
    if let Some(h) = have.filter(|h| h.offset > 0 && h.offset <= size) {
        std::io::copy(&mut (&mut file).take(h.offset), &mut hasher).map_err(err)?;
        if hasher.count() == h.offset && *hasher.finalize().as_bytes() == h.hash {
            start = h.offset;
        } else {
            tracing::info!(
                index,
                "partial copy differs, sending the file from the start"
            );
            hasher = blake3::Hasher::new();
            // Some handles are streams that can't be rewound, so open it again.
            file = source.open().map_err(err)?;
        }
    }
    let mut header = Vec::with_capacity(HEADER);
    header.extend(index.to_be_bytes());
    header.extend(start.to_be_bytes());
    if tx.blocking_send(header.into()).is_err() {
        return Ok(());
    }
    moved.resume(start);
    let mut left = size - start;
    while left > 0 {
        let mut buf = vec![0; left.min(CHUNK as u64) as usize];
        file.read_exact(&mut buf)
            .map_err(|_| HopError::file(path, "it changed while being sent"))?;
        hasher.update(&buf);
        left -= buf.len() as u64;
        let n = buf.len() as u64;
        if tx.blocking_send(buf.into()).is_err() {
            return Ok(()); // The network side has already failed and reports why.
        }
        moved.add(n);
    }
    tx.blocking_send(Bytes::copy_from_slice(hasher.finalize().as_bytes()))
        .ok();
    Ok(())
}

/// How much of a transfer is there, and how much of that came over just now.
#[derive(Default)]
pub struct Moved {
    kept: AtomicU64,
    fresh: AtomicU64,
    /// Files put into the download folder that nobody was told of yet.
    arrived: Mutex<Vec<PathBuf>>,
}

impl Moved {
    /// Counts what an earlier attempt already brought over.
    fn resume(&self, n: u64) {
        self.kept.fetch_add(n, Relaxed);
    }
    fn add(&self, n: u64) {
        self.fresh.fetch_add(n, Relaxed);
    }
    pub fn arrive(&self, paths: impl IntoIterator<Item = PathBuf>) {
        self.arrived.lock().unwrap().extend(paths);
    }
    pub fn take_arrived(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.arrived.lock().unwrap())
    }
    /// What crossed the network this time, which is what speed is about.
    pub fn fresh(&self) -> u64 {
        self.fresh.load(Relaxed)
    }
    pub fn all(&self) -> u64 {
        self.kept.load(Relaxed) + self.fresh()
    }
}

fn staged(dir: &Path, index: u32) -> PathBuf {
    dir.join(index.to_string())
}

pub async fn receive_files(
    conn: &Connection,
    shelf: &Arc<Shelf>,
    moved: Arc<Moved>,
    pause: &Pause,
) -> Result<()> {
    let sizes: HashMap<u32, u64> = shelf
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            Item::File { size, .. } => Some((i as u32, *size)),
            _ => None,
        })
        .collect();
    let count = sizes.len();
    let waiting = Arc::new(Mutex::new(sizes));
    stream::iter(0..count)
        .map(Ok)
        .try_for_each_concurrent(PARALLEL, |_| {
            let (waiting, moved) = (waiting.clone(), moved.clone());
            async move {
                let mut r = conn
                    .accept_uni()
                    .await
                    .map_err(|e| HopError::ConnectionLost(e.to_string()))?;
                receive_file(&mut r, &waiting, shelf, moved, pause).await
            }
        })
        .await
}

async fn receive_file(
    r: &mut RecvStream,
    waiting: &Mutex<HashMap<u32, u64>>,
    shelf: &Arc<Shelf>,
    moved: Arc<Moved>,
    pause: &Pause,
) -> Result<()> {
    let lost = |e: iroh::endpoint::ReadExactError| HopError::ConnectionLost(e.to_string());
    let mut header = [0; HEADER];
    r.read_exact(&mut header).await.map_err(lost)?;
    let index = u32::from_be_bytes(header[..4].try_into().unwrap());
    let start = u64::from_be_bytes(header[4..].try_into().unwrap());
    // Removing it means a file can only be written once per connection.
    let size = waiting
        .lock()
        .unwrap()
        .remove(&index)
        .filter(|size| start <= *size)
        .ok_or_else(|| HopError::Protocol(format!("unexpected file {index} at {start}")))?;

    moved.resume(start);
    let mut expected = [0; 32];
    if let Some(hash) = shelf.hash(index).filter(|_| start == size) {
        r.read_exact(&mut expected).await.map_err(lost)?;
        return match hash == expected {
            true => Ok(()),
            false => Err(HopError::Corrupt(format!("file {index} has changed"))),
        };
    }
    let path = staged(&shelf.dir, index);
    let (tx, rx) = mpsc::channel::<Bytes>(QUEUE * 4);
    let writer = tokio::task::spawn_blocking(move || write_file(&path, start, rx));
    let mut left = size - start;
    while left > 0 {
        // Stop taking data in at once, not only when the sender hears of it.
        pause.wait_here().await;
        let chunk = r
            .read_chunk(left.min(CHUNK as u64) as usize)
            .await
            .map_err(|e| HopError::ConnectionLost(e.to_string()))?
            .ok_or_else(|| HopError::ConnectionLost("file ended early".into()))?;
        left -= chunk.len() as u64;
        moved.add(chunk.len() as u64);
        if tx.send(chunk).await.is_err() {
            break; // The writer failed; its error is picked up below.
        }
    }
    drop(tx);
    let hash = writer
        .await
        .map_err(|e| HopError::Protocol(e.to_string()))??;
    r.read_exact(&mut expected).await.map_err(lost)?;
    if *hash.as_bytes() != expected {
        fs::remove_file(staged(&shelf.dir, index)).ok();
        return Err(HopError::Corrupt(format!("hash mismatch in file {index}")));
    }
    let shelf = shelf.clone();
    let placed = tokio::task::spawn_blocking(move || shelf.place(index, expected))
        .await
        .map_err(|e| HopError::Protocol(e.to_string()))??;
    moved.arrive([placed]);
    Ok(())
}

fn write_file(path: &Path, start: u64, mut rx: mpsc::Receiver<Bytes>) -> Result<blake3::Hash> {
    let err = |e: std::io::Error| HopError::file(path, e);
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(err)?;
    let mut hasher = blake3::Hasher::new();
    // Rehash the kept part rather than trusting that it hasn't changed.
    std::io::copy(&mut (&mut file).take(start), &mut hasher).map_err(err)?;
    if hasher.count() != start {
        return Err(HopError::Corrupt(
            "partial file is shorter than expected".into(),
        ));
    }
    file.set_len(start).map_err(err)?;
    file.seek(SeekFrom::Start(start)).map_err(err)?;
    let mut file = std::io::BufWriter::with_capacity(1024 * 1024, file);
    while let Some(chunk) = rx.blocking_recv() {
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(err)?;
    }
    file.flush().map_err(err)?;
    Ok(hasher.finalize())
}

/// Puts each file into the download folder as soon as it is complete, and
/// remembers which ones, so that continuing later doesn't fetch them again.
pub struct Shelf {
    /// Where unfinished files grow.
    dir: PathBuf,
    items: Arc<Vec<Item>>,
    state: Mutex<Shelved>,
}

struct Shelved {
    placer: Placer,
    done: HashMap<u32, (PathBuf, [u8; 32])>,
    journal: fs::File,
}

#[derive(Serialize, Deserialize)]
enum Line {
    Folder {
        name: PathBuf,
        path: PathBuf,
    },
    File {
        index: u32,
        path: PathBuf,
        hash: [u8; 32],
        modified: Option<SystemTime>,
    },
}

impl Shelf {
    /// Continues from what an earlier attempt left in `dir`. Blocking.
    pub fn open(dir: &Path, items: Arc<Vec<Item>>, downloads: &Path) -> Result<Self> {
        let err = |e: std::io::Error| HopError::file(dir, e);
        fs::create_dir_all(dir).map_err(err)?;
        let journal = dir.join("arrived");
        let mut placer = Placer::new(downloads);
        let mut done = HashMap::new();
        for line in fs::read_to_string(&journal).unwrap_or_default().lines() {
            // The last line may be cut off.
            match serde_json::from_str(line) {
                Ok(Line::Folder { name, path }) => drop(placer.claimed.insert(name, path)),
                Ok(Line::File {
                    index,
                    path,
                    hash,
                    modified,
                }) => {
                    // One that is gone or changed since is fetched again.
                    let there = fs::metadata(&path)
                        .ok()
                        .filter(|m| m.is_file() && m.modified().ok() == modified);
                    let size = match items.get(index as usize) {
                        Some(Item::File { size, .. }) => Some(*size),
                        _ => None,
                    };
                    if size.is_some() && there.map(|m| m.len()) == size {
                        done.insert(index, (path, hash));
                    } else {
                        done.remove(&index);
                    }
                }
                Err(_) => {}
            }
        }
        let journal = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&journal)
            .map_err(err)?;
        let state = Mutex::new(Shelved {
            placer,
            done,
            journal,
        });
        Ok(Self {
            dir: dir.into(),
            items,
            state,
        })
    }

    /// What needn't be sent again. Hashes unfinished files. Blocking.
    pub fn have(&self) -> Vec<Have> {
        let mut out = vec![];
        for (i, item) in self.items.iter().enumerate() {
            let Item::File { size, .. } = item else {
                continue;
            };
            let index = i as u32;
            if let Some(hash) = self.hash(index) {
                out.push(Have {
                    index,
                    offset: *size,
                    hash,
                });
                continue;
            }
            let Ok(file) = fs::File::open(staged(&self.dir, index)) else {
                continue;
            };
            let mut hasher = blake3::Hasher::new();
            if std::io::copy(&mut file.take(*size), &mut hasher).is_ok() && hasher.count() > 0 {
                out.push(Have {
                    index,
                    offset: hasher.count(),
                    hash: *hasher.finalize().as_bytes(),
                });
            }
        }
        out
    }

    /// The files already in the download folder.
    pub fn arrived(&self) -> Vec<PathBuf> {
        let state = self.state.lock().unwrap();
        state.done.values().map(|(path, _)| path.clone()).collect()
    }

    fn hash(&self, index: u32) -> Option<[u8; 32]> {
        Some(self.state.lock().unwrap().done.get(&index)?.1)
    }

    /// Moves a verified file into place. Blocking.
    fn place(&self, index: u32, hash: [u8; 32]) -> Result<PathBuf> {
        let Item::File { path, modified, .. } = &self.items[index as usize] else {
            return Err(HopError::Protocol(format!("{index} isn't a file")));
        };
        let from = staged(&self.dir, index);
        if let (Some(secs), Ok(f)) = (modified, fs::File::options().write(true).open(&from))
            && let Some(t) = UNIX_EPOCH.checked_add(std::time::Duration::from_secs(*secs))
        {
            f.set_modified(t).ok();
        }
        let rel = safe_relative(path)?;
        let mut state = self.state.lock().unwrap();
        let folders = state.placer.claimed.len();
        let target = state
            .placer
            .file(&from, &rel)
            .map_err(|e| HopError::file(path, e))?;
        if state.placer.claimed.len() > folders
            && let Some(name) = rel.iter().next().map(PathBuf::from)
        {
            let path = state.placer.claimed[&name].clone();
            state.note(&Line::Folder { name, path });
        }
        let path = target.clone();
        let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
        state.note(&Line::File {
            index,
            path,
            hash,
            modified,
        });
        state.done.insert(index, (target.clone(), hash));
        Ok(target)
    }

    /// Adds empty folders and returns the top-level results. Blocking.
    pub fn finish(&self) -> Result<Vec<PathBuf>> {
        let mut state = self.state.lock().unwrap();
        let mut out = vec![];
        for (i, item) in self.items.iter().enumerate() {
            let (raw, target) = match item {
                Item::Dir { path } => {
                    let made = state.placer.dir(&safe_relative(path)?);
                    (path, made.map_err(|e| HopError::file(path, e))?)
                }
                Item::File { path, .. } => match state.done.get(&(i as u32)) {
                    Some((target, _)) => (path, target.clone()),
                    None => return Err(HopError::Protocol(format!("file {i} never came"))),
                },
                Item::Text { .. } => continue,
            };
            if !raw.contains('/') {
                out.push(target);
            }
        }
        Ok(out)
    }
}

impl Shelved {
    /// Without its line, a file would only be fetched once more than needed.
    fn note(&mut self, line: &Line) {
        if let Ok(mut text) = serde_json::to_vec(line) {
            text.push(b'\n');
            self.journal.write_all(&text).ok();
        }
    }
}
