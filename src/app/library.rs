use crate::config::{atomic_write, state_dir};
use anyhow::{Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{hash_map::DefaultHasher, BTreeSet, HashMap},
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, SystemTime},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Song {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
    pub mtime: u64,
}
impl Song {
    pub fn file(&self) -> &str {
        Path::new(&self.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
    }
    pub fn format(&self) -> String {
        Path::new(&self.path)
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_uppercase()
    }
}

pub type Songs = Arc<Vec<Song>>;
#[derive(Deserialize)]
struct Disk {
    folder: String,
    songs: Vec<Song>,
}
#[derive(Serialize)]
struct Borrowed<'a> {
    folder: &'a str,
    songs: &'a [Song],
}

pub fn normal(path: &Path) -> String {
    let mut full = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    if let Ok(p) = full.canonicalize() {
        full = p;
    }
    let value = full.to_string_lossy();
    #[cfg(windows)]
    {
        if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{unc}");
        }
        value.strip_prefix(r"\\?\").unwrap_or(&value).to_string()
    }
    #[cfg(not(windows))]
    {
        value.into_owned()
    }
}

pub fn cache_path(folder: &str) -> PathBuf {
    let mut h = DefaultHasher::new();
    folder.hash(&mut h);
    state_dir()
        .join("cache")
        .join(format!("v2-{:016x}.json", h.finish()))
}
fn read_cache(folder: &str) -> Option<Songs> {
    let disk: Disk = serde_json::from_slice(&fs::read(cache_path(folder)).ok()?).ok()?;
    (disk.folder == folder).then(|| Arc::new(disk.songs))
}

/// The directory cache contains only local entries. External favorites are
/// appended in memory, followed by unavailable items kept for display/removal.
pub struct Catalog {
    pub songs: Songs,
    pub external: usize,
    pub offline: usize,
}
impl From<Songs> for Catalog {
    fn from(songs: Songs) -> Self {
        Self {
            songs,
            external: 0,
            offline: 0,
        }
    }
}

impl Catalog {
    pub(super) fn assemble(
        mut songs: Songs,
        old_external: usize,
        mut wanted: BTreeSet<String>,
        cancel: &AtomicBool,
    ) -> Option<Self> {
        let local = songs.len() - old_external;
        for song in &songs[..local] {
            if wanted.is_empty() {
                break;
            }
            wanted.remove(&song.path);
        }
        if wanted.is_empty() && old_external == 0 {
            return Some(songs.into());
        }
        let mut found = Vec::new();
        let mut offline = Vec::new();
        let cached: HashMap<_, _> = songs[local..]
            .iter()
            .map(|s| (s.path.as_str(), s))
            .collect();
        for path in wanted {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let file = Path::new(&path);
            let mtime = if file.is_absolute() && file.is_file() && supported(file) {
                get_file_mtime(file)
            } else {
                0
            };
            if let Some(song) = cached
                .get(path.as_str())
                .filter(|s| mtime != 0 && s.mtime == mtime)
            {
                found.push((*song).clone());
                continue;
            }
            if mtime != 0 {
                if let Ok(Ok(song)) = std::panic::catch_unwind(|| parse_song(&path, mtime)) {
                    found.push(song);
                    continue;
                }
            }
            offline.push(Song {
                title: file
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .unwrap_or(&path)
                    .to_owned(),
                artist: "文件不可用".into(),
                album: file
                    .parent()
                    .and_then(|p| p.file_name())
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path,
                duration: Duration::ZERO,
                mtime: 0,
            });
        }
        drop(cached);
        let missing = offline.len();
        let list = Arc::make_mut(&mut songs);
        list.truncate(local);
        list.extend(found);
        list.extend(offline);
        Some(Self {
            external: list.len() - local,
            offline: missing,
            songs,
        })
    }
}
fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            [
                "mp3", "flac", "wav", "ogg", "oga", "aac", "m4a", "aif", "aiff",
            ]
            .iter()
            .any(|s| ext.eq_ignore_ascii_case(s))
        })
}

pub enum Update {
    Seed(Songs),
    Progress(usize, usize),
    Done(Option<Catalog>, usize),
    Failure(String, Option<Catalog>),
}
// Each job owns its channel and writes only to its captured folder.
pub struct Scan {
    pub rx: mpsc::Receiver<Update>,
    pub cancelled: Arc<AtomicBool>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release)
    }
}
impl Scan {
    pub fn spawn(
        folder: String,
        existing: Option<Songs>,
        external: usize,
        wanted: BTreeSet<String>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let token = cancelled.clone();
        std::thread::spawn(move || {
            let initial = existing.is_none();
            match work(&folder, existing, external, &tx, &token) {
                Ok(Some((songs, changed, errors))) => {
                    if !changed && wanted.is_empty() && external == 0 {
                        let _ = tx.send(Update::Done(None, errors));
                        return;
                    }
                    // Show a new local library while other drives are resolving.
                    if initial && changed && !wanted.is_empty() && !songs.is_empty() {
                        let _ = tx.send(Update::Seed(songs.clone()));
                    }
                    let old_external = if changed { 0 } else { external };
                    if let Some(catalog) = Catalog::assemble(songs, old_external, wanted, &token) {
                        let _ = tx.send(Update::Done(Some(catalog), errors));
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    // Even if the last directory is offline, favorites on other
                    // drives remain available. A failed rescan keeps the old list.
                    let fallback = if initial && !wanted.is_empty() && !Path::new(&folder).is_dir()
                    {
                        Catalog::assemble(Songs::default(), 0, wanted, &token)
                    } else {
                        None
                    };
                    let _ = tx.send(Update::Failure(e.to_string(), fallback));
                }
            }
        });
        Self { rx, cancelled }
    }
}
fn work(
    folder: &str,
    existing: Option<Songs>,
    external: usize,
    tx: &mpsc::Sender<Update>,
    cancel: &AtomicBool,
) -> Result<Option<(Songs, bool, usize)>> {
    fs::read_dir(folder).with_context(|| format!("无法读取目录 {folder}"))?;
    let old = if let Some(list) = existing {
        list
    } else if let Some(songs) = read_cache(folder) {
        tx.send(Update::Seed(songs.clone())).ok();
        songs
    } else {
        Arc::default()
    };
    let local_len = old.len() - external;
    let map: HashMap<_, _> = old[..local_len]
        .iter()
        .enumerate()
        .map(|(i, s)| (s.path.as_str(), i))
        .collect();
    let mut entries = Vec::with_capacity(old.len());
    let mut missing = vec![];
    let mut errors = 0usize;
    for item in walkdir::WalkDir::new(folder).follow_links(false) {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let entry = match item {
            Ok(e) => e,
            Err(_) => {
                errors += 1;
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if !supported(path) {
            continue;
        }
        let Some(name) = path.to_str() else {
            errors += 1;
            continue;
        };
        let mtime = get_file_mtime(path);
        if let Some(&i) = map
            .get(name)
            .filter(|&&i| mtime != 0 && old[i].mtime == mtime)
        {
            entries.push(Ok(i))
        } else {
            entries.push(Err(missing.len()));
            missing.push((name.to_owned(), mtime));
        }
        if entries.len() % 512 == 0 {
            let _ = tx.send(Update::Progress(entries.len(), 0));
        }
    }
    if errors > 0 && local_len > 0 {
        anyhow::bail!("部分目录不可读，已保留旧曲库")
    }
    if missing.is_empty() && entries.len() == local_len {
        return Ok(Some((old, false, errors)));
    }
    let parsed = AtomicUsize::new(0);
    let total = missing.len();
    let parse = |(path, mtime): &(String, u64)| {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let song = std::panic::catch_unwind(|| parse_song(path, *mtime))
            .ok()
            .and_then(Result::ok);
        let n = parsed.fetch_add(1, Ordering::Relaxed) + 1;
        if n % 128 == 0 || n == total {
            let _ = tx.send(Update::Progress(n, total));
        }
        song
    };
    let mut output: Vec<_> = if total >= 32 {
        let n = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(4);
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()?
            .install(|| missing.par_iter().map(parse).collect())
    } else {
        missing.iter().map(parse).collect()
    };
    if cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    let mut fresh = Vec::with_capacity(entries.len());
    for item in entries {
        match item {
            Ok(i) => fresh.push(old[i].clone()),
            Err(j) => {
                if let Some(s) = output[j].take() {
                    fresh.push(s)
                } else {
                    errors += 1;
                    if let Some(&i) = map.get(missing[j].0.as_str()) {
                        fresh.push(old[i].clone())
                    }
                }
            }
        }
    }
    drop(map);
    drop(old);
    drop(missing);
    drop(output);
    let list = Arc::new(fresh);
    if !cancel.load(Ordering::Acquire) {
        let write = atomic_write(&cache_path(folder), |w| {
            serde_json::to_writer(
                w,
                &Borrowed {
                    folder,
                    songs: &list,
                },
            )?;
            anyhow::ensure!(!cancel.load(Ordering::Acquire), "扫描已取消");
            Ok(())
        });
        if write.is_err() {
            errors += 1
        }
        return Ok(Some((list, true, errors)));
    }
    Ok(None)
}
fn get_file_mtime(path: &Path) -> u64 {
    path.metadata()
        .ok()
        .and_then(|m| {
            Some(
                (m.modified()
                    .ok()?
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .ok()?
                    .as_nanos() as u64)
                    ^ m.len().rotate_left(32),
            )
        })
        .unwrap_or(0)
}
/// Parse a song file's metadata (try lofty first, fallback to symphonia)
fn parse_song(path: &str, mtime: u64) -> Result<Song> {
    let file_path = std::path::Path::new(path);

    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string();

    // Try lofty first (faster, lighter)
    match parse_song_lofty(path, &stem, mtime) {
        Ok(song) => Ok(song),
        Err(_) => parse_song_symphonia(path, &stem, mtime),
    }
}

/// Parse song metadata using lofty (lightweight, only reads tags)
fn parse_song_lofty(path: &str, stem: &str, mtime: u64) -> Result<Song> {
    use lofty::prelude::*;
    use lofty::probe::Probe;

    let file_path = std::path::Path::new(path);

    // Use lofty to read only metadata (much lighter than symphonia)
    let tagged_file = Probe::open(file_path)?
        .options(lofty::config::ParseOptions::new().read_cover_art(false))
        .read()?;

    // Get duration from properties
    let duration = tagged_file.properties().duration();

    // Extract tags
    let (title, artist, album) = if let Some(tag) = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
    {
        (
            tag.title().map(|s| s.to_string()),
            tag.artist().map(|s| s.to_string()),
            tag.album().map(|s| s.to_string()),
        )
    } else {
        (None, None, None)
    };

    Ok(Song {
        path: path.to_string(),
        title: title.unwrap_or_else(|| stem.to_string()),
        artist: artist.unwrap_or_else(|| "未知歌手".to_string()),
        album: album.unwrap_or_else(|| "未知专辑".to_string()),
        duration,
        mtime,
    })
}

/// Parse song metadata using symphonia (fallback, more tolerant)
fn parse_song_symphonia(path: &str, stem: &str, mtime: u64) -> Result<Song> {
    use symphonia::core::meta::{MetadataOptions, StandardTagKey, Value};
    use symphonia::core::probe::Hint;
    use symphonia::default::get_probe;

    let mut hint = Hint::new();
    if let Some(ext) = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
    {
        hint.with_extension(ext);
    }

    let source = std::fs::File::open(path)?;
    let mss = symphonia::core::io::MediaSourceStream::new(Box::new(source), Default::default());

    let probe = get_probe();
    let mut probed = probe.format(&hint, mss, &Default::default(), &MetadataOptions::default())?;

    // Get duration from default track
    let duration = probed
        .format
        .default_track()
        .and_then(|track| track.codec_params.time_base)
        .and_then(|tb| {
            probed
                .format
                .default_track()
                .and_then(|t| t.codec_params.n_frames)
                .map(|frames| {
                    std::time::Duration::from_secs_f64(
                        frames as f64 * tb.numer as f64 / tb.denom as f64,
                    )
                })
        })
        .unwrap_or_default();

    // Collect tags from all metadata sources (upsert merge)
    let mut title: Option<String> = None;
    let mut artist: Option<String> = None;
    let mut album: Option<String> = None;

    // Helper to extract string value from tag
    let get_string = |tag: &symphonia::core::meta::Tag| -> Option<String> {
        match &tag.value {
            Value::String(s) => Some(s.clone()),
            _ => None,
        }
    };

    // 1. Read probed metadata (e.g., ID3v2 tags in MP3 files - stored BEFORE container)
    if let Some(probed_meta) = probed.metadata.get() {
        if let Some(rev) = probed_meta.current() {
            for tag in rev.tags() {
                if let Some(std_key) = tag.std_key {
                    match std_key {
                        StandardTagKey::TrackTitle if title.is_none() => title = get_string(tag),
                        StandardTagKey::Artist if artist.is_none() => artist = get_string(tag),
                        StandardTagKey::Album if album.is_none() => album = get_string(tag),
                        _ => {}
                    }
                }
            }
        }
    }

    // 2. Read container metadata (e.g., Vorbis Comments in FLAC, iTunes metadata in M4A)
    let mut container_meta = probed.format.metadata();
    while !container_meta.is_latest() {
        container_meta.pop();
    }
    if let Some(rev) = container_meta.current() {
        for tag in rev.tags() {
            if let Some(std_key) = tag.std_key {
                match std_key {
                    StandardTagKey::TrackTitle if title.is_none() => title = get_string(tag),
                    StandardTagKey::Artist if artist.is_none() => artist = get_string(tag),
                    StandardTagKey::Album if album.is_none() => album = get_string(tag),
                    _ => {}
                }
            }
        }
    }

    Ok(Song {
        path: path.to_string(),
        title: title.unwrap_or_else(|| stem.to_string()),
        artist: artist.unwrap_or_else(|| "未知歌手".to_string()),
        album: album.unwrap_or_else(|| "未知专辑".to_string()),
        duration,
        mtime,
    })
}
