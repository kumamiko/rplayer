mod parser;

pub use parser::*;

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::time::Duration;

pub struct LyricsManager {
    pub lyrics: BTreeMap<Duration, LyricsLine>,
    loaded_path: Option<String>,
}

impl Default for LyricsManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LyricsManager {
    pub fn new() -> Self {
        Self {
            lyrics: BTreeMap::new(),
            loaded_path: None,
        }
    }

    pub fn load(&mut self, song_path: &str) {
        // Don't reload if same song
        if self.loaded_path.as_deref() == Some(song_path) {
            return;
        }

        let new_lyrics = self.load_lyrics(song_path);
        self.lyrics = new_lyrics;
        self.loaded_path = Some(song_path.to_string());
    }

    fn load_lyrics(&self, song_path: &str) -> BTreeMap<Duration, LyricsLine> {
        // 1. Try external .lrc file first
        let lrc_path = format!(
            "{}.lrc",
            song_path
                .rsplit_once('.')
                .map(|(p, _)| p)
                .unwrap_or(song_path)
        );

        if let Ok(content) = std::fs::read_to_string(&lrc_path) {
            let lyrics = parse_lrc(&content);
            if !lyrics.is_empty() {
                return lyrics;
            }
        }

        // 2. Try embedded lyrics from audio file (must be LRC format)
        if let Some(embedded) = self.load_embedded_lyrics(song_path) {
            let lyrics = parse_lrc(&embedded);
            if !lyrics.is_empty() {
                return lyrics;
            }
        }

        // 3. No lyrics available
        BTreeMap::new()
    }

    fn load_embedded_lyrics(&self, song_path: &str) -> Option<String> {
        use symphonia::core::meta::{MetadataOptions, StandardTagKey, Value};
        use symphonia::core::probe::Hint;
        use symphonia::default::get_probe;

        let path = std::path::Path::new(song_path);
        let file = std::fs::File::open(path).ok()?;
        let mss = symphonia::core::io::MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let mut probed = get_probe()
            .format(&hint, mss, &Default::default(), &MetadataOptions::default())
            .ok()?;
        let mut format_reader = probed.format;

        // 1. Check probed metadata first (e.g., ID3v2 tags in MP3 files)
        if let Some(probed_meta) = probed.metadata.get() {
            if let Some(rev) = probed_meta.current() {
                for tag in rev.tags() {
                    if tag.std_key == Some(StandardTagKey::Lyrics) {
                        if let Value::String(text) = &tag.value {
                            return Some(text.clone());
                        }
                    }
                }
            }
        }

        // 2. Check container metadata (e.g., Vorbis Comments in FLAC)
        let mut metadata = format_reader.metadata();
        while !metadata.is_latest() {
            metadata.pop();
        }

        if let Some(rev) = metadata.current() {
            for tag in rev.tags() {
                if tag.std_key == Some(StandardTagKey::Lyrics) {
                    if let Value::String(text) = &tag.value {
                        return Some(text.clone());
                    }
                }
            }
        }

        None
    }

    pub fn is_empty(&self) -> bool {
        self.lyrics.is_empty()
    }

    pub fn current(&self, pos: Duration) -> Option<&LyricsLine> {
        self.lyrics.range(..=pos).next_back().map(|(_, line)| line)
    }
    pub fn cue(&self, pos: Duration) -> (Option<Duration>, usize) {
        let Some(line) = self.current(pos) else {
            return (None, 0);
        };
        let word = match line {
            LyricsLine::Timed { words, .. } => words.partition_point(|w| w.start <= pos),
            _ => 0,
        };
        (Some(line.time()), word)
    }
    // One wheel notch moves by one visible timestamp, keeping a translation
    // with its primary line. At either end stay on the nearest readable line.
    pub fn browse_step(&self, pos: Duration, down: bool) -> Option<Duration> {
        let at = self
            .current(pos)
            .map(LyricsLine::time)
            .or_else(|| self.lyrics.first_key_value().map(|(&t, _)| t))?;
        let mut next = self
            .lyrics
            .range((Excluded(at), Unbounded))
            .map(|(_, l)| l)
            .filter(|l| l.has_text());
        let mut prev = self
            .lyrics
            .range(..at)
            .rev()
            .map(|(_, l)| l)
            .filter(|l| l.has_text());
        let here = || self.lyrics.get(&at).filter(|l| l.has_text());
        if down {
            next.next().or_else(here).or_else(|| prev.next())
        } else {
            prev.next().or_else(here).or_else(|| next.next())
        }
        .map(LyricsLine::time)
    }
    pub fn around(&self, pos: Duration, n: usize, browsing: bool) -> Vec<&LyricsLine> {
        let visible = |(_, line): &(&Duration, &LyricsLine)| !browsing || line.has_text();
        let mut past: Vec<_> = self
            .lyrics
            .range(..=pos)
            .rev()
            .filter(visible)
            .take(n + 1)
            .map(|(_, v)| v)
            .collect();
        past.reverse();
        past.extend(
            self.lyrics
                .range((Excluded(pos), Unbounded))
                .filter(visible)
                .take(n + 1)
                .map(|(_, v)| v),
        );
        past
    }
}
