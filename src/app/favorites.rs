use super::{App, Mode, View};
use crate::config::atomic_write;
use anyhow::{Context, Result};
use std::{collections::BTreeSet, io::ErrorKind, path::PathBuf};

/// Persist paths, never row numbers or titles. Missing tracks may belong to
/// another library or an unplugged drive and must survive a partial scan.
#[derive(Default)]
pub struct Favorites {
    path: PathBuf,
    paths: BTreeSet<String>,
}
impl Favorites {
    pub fn open(path: PathBuf) -> Self {
        Self {
            path,
            paths: BTreeSet::new(),
        }
    }
    fn read(&self) -> Result<BTreeSet<String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
                .context("收藏文件格式有误"),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeSet::new()),
            Err(e) => Err(e).context("无法读取收藏文件"),
        }
    }
    pub fn load(&mut self) -> Result<()> {
        self.paths = self.read()?;
        Ok(())
    }
    pub fn contains(&self, path: &str) -> bool {
        self.paths.contains(path)
    }
    fn toggle(&mut self, path: &str) -> Result<bool> {
        // Read again first so a broken file is never replaced with an empty
        // list, and keep changes already saved by another running instance.
        let mut updated = self.read()?;
        let add = !self.contains(path);
        if add {
            updated.insert(path.to_string());
        } else {
            updated.remove(path);
        }
        atomic_write(&self.path, |w| {
            serde_json::to_writer_pretty(w, &updated)?;
            Ok(())
        })
        .context("无法保存收藏")?;
        self.paths = updated;
        Ok(add)
    }
}

impl App {
    pub fn local_count(&self) -> usize {
        self.songs.len() - self.external_count
    }
    pub fn available(&self, id: usize) -> bool {
        id < self.songs.len() - self.offline_count
    }
    pub(super) fn scan_paths(&self) -> BTreeSet<String> {
        let mut wanted = self.favorites.paths.clone();
        // An unstarred track can still be playing or in a previously
        // committed queue. Do not silently drop it on the next rescan.
        if self.external_count > 0 {
            let local = self.local_count();
            for id in self
                .queue
                .iter()
                .copied()
                .chain(self.current)
                .chain(self.pending.as_ref().map(|p| p.id))
                .chain(self.history.iter().copied())
                .filter(|&id| id >= local)
            {
                wanted.insert(self.songs[id].path.clone());
            }
        }
        wanted
    }
    pub fn is_favorite(&self, id: usize) -> bool {
        self.songs
            .get(id)
            .is_some_and(|s| self.favorites.contains(&s.path))
    }
    pub fn favorite_target(&self) -> Option<usize> {
        if self.view == View::Lyrics || matches!(self.mode, Mode::Cover | Mode::Focus) {
            self.current
        } else {
            self.selected()
        }
    }
    pub fn toggle_favorite(&mut self, id: usize) {
        let Some(song) = self.songs.get(id) else {
            return;
        };
        let message = match self.favorites.toggle(&song.path) {
            Ok(true) => format!("★ 已收藏  {}", song.title),
            Ok(false) => format!("已取消收藏  {}", song.title),
            Err(e) => {
                self.status(format!("收藏未更改  ·  {e}"));
                return;
            }
        };
        self.last_click = None;
        if self.view == View::Favorites {
            let focus = self.selected();
            self.refresh_view();
            if focus.is_some_and(|id| self.filtered_indices.contains(&id)) {
                self.focus(focus);
            } else {
                // Stay at this position, or move up after removing the last row.
                self.adjust_scroll();
            }
        }
        self.status(message);
    }
    pub fn show_favorites(&mut self, only: bool) {
        self.set_view(if only { View::Favorites } else { View::Library });
    }
}
