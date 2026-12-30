use crate::app::{LyricEffects, PlayMode, SortMode};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub folder: String,
    pub track: String,
    pub seconds: u64,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub music_folder: String,
    pub last_song_path: String,
    pub last_position_secs: u64,
    pub themecolor: String,
    pub volume: u16,
    pub play_mode: PlayMode,
    pub sort_mode: SortMode,
    pub recent: Vec<Recent>,
    pub mouse: bool,
    pub smtc: bool,
    pub sidebar: bool,
    pub cover: bool,
    pub cover_quadrants: bool,
    pub lyric_effects: LyricEffects,
    pub pinyin: bool,
    pub search_enter_plays: bool,
    pub pause_release_ms: u64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            music_folder: String::new(),
            last_song_path: String::new(),
            last_position_secs: 0,
            themecolor: "81E4C6".into(),
            volume: 80,
            play_mode: PlayMode::None,
            sort_mode: SortMode::Title,
            recent: vec![],
            mouse: true,
            smtc: true,
            sidebar: true,
            cover: true,
            cover_quadrants: true,
            lyric_effects: LyricEffects::default(),
            pinyin: true,
            search_enter_plays: true,
            pause_release_ms: 2500,
        }
    }
}

#[cfg(test)]
pub fn state_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().unwrap())
        .path()
        .to_owned()
}
#[cfg(not(test))]
pub fn state_dir() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        if let Some(path) = std::env::var_os("RPLAYER_HOME").filter(|v| !v.is_empty()) {
            return path.into();
        }
        #[cfg(windows)]
        {
            if let Some(dir) = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_owned))
            {
                if tempfile::NamedTempFile::new_in(&dir).is_ok() {
                    return dir;
                }
            }
            dirs::data_local_dir()
                .unwrap_or_else(|| ".".into())
                .join("RPlayer")
        }
        #[cfg(not(windows))]
        {
            dirs::home_dir()
                .unwrap_or_else(|| ".".into())
                .join(".rplayer")
        }
    })
    .clone()
}
pub fn atomic_write(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<&mut std::fs::File>) -> Result<()>,
) -> Result<()> {
    let parent = path.parent().context("缺少目录")?;
    std::fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut out = BufWriter::new(tmp.as_file_mut());
        write(&mut out)?;
        out.flush()?;
    }
    tmp.persist(path)?;
    Ok(())
}
impl Config {
    pub fn load() -> Result<Self> {
        let path = state_dir().join("config.toml");
        if !path.is_file() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path)?;
        let mut cfg: Self = toml::from_str(content.trim_start_matches('\u{feff}'))
            .with_context(|| format!("无法读取配置 {}", path.display()))?;
        cfg.volume = cfg.volume.min(200);
        cfg.pause_release_ms = cfg.pause_release_ms.min(60000);
        Ok(cfg)
    }
    pub fn save(&self) -> Result<()> {
        let body = toml::to_string_pretty(self)?;
        atomic_write(&state_dir().join("config.toml"), |w| {
            Ok(w.write_all(body.as_bytes())?)
        })
    }
    pub fn remember(&mut self, folder: &str, count: usize) {
        self.recent.retain(|r| r.folder != folder);
        self.recent.insert(
            0,
            Recent {
                folder: folder.into(),
                track: self.last_song_path.clone(),
                seconds: self.last_position_secs,
                count,
            },
        );
        self.recent.truncate(30);
    }
}
