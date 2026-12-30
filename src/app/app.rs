use super::*;
use crate::{
    audio::AudioPlayer,
    config::Config,
    ui::{Action, Ui},
};
use anyhow::{ensure, Result};
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::{backend::CrosstermBackend, layout::Rect, Terminal};
use std::io::stdout;
use std::{
    collections::HashMap,
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Default, Debug, Clone, Copy, Eq, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Playing,
    Paused,
    Ended,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Intent {
    Pick,
    LibraryPick,
    Previous,
    Next,
    Jump,
    Results,
}
pub struct Pending {
    pub id: usize,
    pub at: Duration,
    pub why: Intent,
    pub replace: Option<Vec<usize>>,
}
#[derive(Default)]
pub struct App {
    pub config: Config,
    pub quit: bool,
    pub mode: Mode,
    pub view: View,
    pub dirty: bool,
    pub songs: Songs,
    pub sorted_indices: Vec<usize>,
    pub combined_order: Vec<usize>,
    pub external_count: usize,
    pub offline_count: usize,
    pub filtered_indices: Vec<usize>,
    pub favorites: Favorites,
    pub title_artist_masks: Vec<u64>,
    pub search_hits: Vec<u8>,
    pub initials: Initials,
    pub selected_index: usize,
    pub scroll_offset: usize,
    pub playlist_visible_height: usize,
    pub saved_focus: Option<usize>,
    pub favorite_focus: Option<usize>,
    pub search_origin: Option<usize>,
    pub sort_mode: SortMode,
    pub search_mode: SearchMode,
    pub search_query: String,
    pub search_cursor: usize,
    pub count: Option<usize>,
    pub play_mode: PlayMode,
    pub current: Option<usize>,
    pub state: State,
    pub duration: Duration,
    pub pos: Duration,
    pub rate: u32,
    pub queue: Vec<usize>,
    pub queue_pos: Option<usize>,
    pub limited: bool,
    pub history: Vec<usize>,
    pub forced: Option<usize>,
    pub shuffled: Option<usize>,
    pub failed_next: Option<usize>,
    pub pending: Option<Pending>,
    pub audio: AudioPlayer,
    pub release_at: Option<Instant>,
    pub preview: Option<Duration>,
    pub jump_at: Option<Instant>,
    pub details: Details,
    // Invalidate delayed system seek requests when the active song changes.
    pub media_epoch: u64,
    pub details_rx: Option<Receiver<Details>>,
    pub volume: u16,
    pub unmute: u16,
    pub scan: Option<Scan>,
    pub progress: String,
    pub restore: bool,
    pub open_file: Option<String>,
    pub message: String,
    pub expiry: Option<Instant>,
    pub modal_index: usize,
    pub modal_offset: usize,
    pub editor: String,
    pub hits: Vec<(Rect, Action)>,
    pub drag: Option<(Rect, Action)>,
    pub last_click: Option<(usize, Instant)>,
    pub width: u16,
    pub height: u16,
    pub mouse: bool,
    pub no_color: bool,
    pub song_rows: Rect,
    pub lyric_area: Rect,
    pub(crate) lyric_browse: Option<effects::LyricBrowse>,
}
impl App {
    pub fn new(folder: Option<String>, file: Option<String>, no_mouse: bool) -> Result<Self> {
        let mut c = Config::load()?;
        let target = folder.unwrap_or_else(|| {
            if c.music_folder.is_empty() {
                dirs::audio_dir()
                    .unwrap_or_else(|| ".".into())
                    .to_string_lossy()
                    .into_owned()
            } else {
                c.music_folder.clone()
            }
        });
        let root = normal(Path::new(&target));
        if !c.music_folder.is_empty() && normal(Path::new(&c.music_folder)) != root {
            let prev = c.music_folder.clone();
            let count = c
                .recent
                .iter()
                .find(|r| r.folder == prev)
                .map_or(0, |r| r.count);
            c.remember(&prev, count);
            c.last_song_path.clear();
            c.last_position_secs = 0;
        }
        c.music_folder = root;
        if c.last_song_path.is_empty() {
            if let Some(r) = c.recent.iter().find(|r| r.folder == c.music_folder) {
                c.last_song_path = r.track.clone();
                c.last_position_secs = r.seconds;
            }
        }
        let mut app = Self {
            volume: c.volume,
            unmute: if c.volume == 0 { 80 } else { c.volume },
            play_mode: c.play_mode,
            sort_mode: c.sort_mode,
            mouse: c.mouse && !no_mouse,
            no_color: std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()),
            favorites: Favorites::open(crate::config::state_dir().join("favorites.json")),
            config: c,
            restore: true,
            open_file: file,
            dirty: true,
            ..Self::default()
        };
        if let Err(e) = app.favorites.load() {
            app.status(format!("{e}，已保留收藏文件"));
        }
        app.start_scan(true);
        Ok(app)
    }
    pub fn list(&self) -> &[usize] {
        if self.view == View::Queue {
            &self.queue
        } else {
            &self.filtered_indices
        }
    }
    pub fn selected(&self) -> Option<usize> {
        self.list().get(self.selected_index).copied()
    }
    pub fn adjust_scroll(&mut self) {
        let len = self.list().len();
        let h = self.playlist_visible_height.max(1);
        self.selected_index = self.selected_index.min(len.saturating_sub(1));
        self.scroll_offset = self
            .scroll_offset
            .min(len.saturating_sub(h))
            .min(self.selected_index);
        if self.selected_index - self.scroll_offset >= h {
            self.scroll_offset = self.selected_index + 1 - h
        }
    }
    pub fn focus(&mut self, target: Option<usize>) {
        self.selected_index = target
            .and_then(|id| self.list().iter().position(|&v| v == id))
            .unwrap_or(0);
        self.adjust_scroll();
    }
    pub fn move_by(&mut self, n: isize) {
        self.selected_index = self.selected_index.saturating_add_signed(n);
        self.adjust_scroll()
    }
    pub fn set_view(&mut self, v: View) {
        let previous = self.view;
        let selected = self.selected();
        match previous {
            View::Library => self.saved_focus = selected,
            View::Favorites => self.favorite_focus = selected,
            _ => {}
        }
        self.last_click = None;
        self.mode = Mode::Normal;
        self.view = v;
        // The two catalog pages share the search query, but each has its
        // own selection. Rebuild the result list only at their boundary.
        if previous != v && (previous == View::Favorites || v == View::Favorites) {
            self.refresh_view();
        }
        let focus = match v {
            View::Library => self.saved_focus.or(self.current),
            View::Favorites => self
                .favorite_focus
                .or_else(|| self.saved_focus.filter(|&id| self.is_favorite(id)))
                .or(self.current),
            _ => self.current,
        };
        self.focus(focus);
        self.dirty = true;
    }
    pub fn locate(&mut self) {
        if let Some(id) = self.current {
            if self.view == View::Lyrics || !self.list().contains(&id) {
                if !self.queue.contains(&id) && self.is_favorite(id) {
                    self.search_query.clear();
                    self.search_cursor = 0;
                    self.search_origin = None;
                    self.show_favorites(true);
                } else {
                    self.set_view(View::Queue)
                }
            }
            self.focus(Some(id));
        } else {
            self.status("尚未播放歌曲")
        }
    }
    pub fn sort(&mut self, s: SortMode) {
        let selected = self.selected();
        self.sort_mode = s;
        self.sort_songs();
        self.focus(selected);
        if self.current.is_none()
            && self.pending.is_none()
            && !self.limited
            && self.forced.is_none()
        {
            self.queue.clone_from(&self.sorted_indices);
            self.sync_queue()
        }
        self.status(format!("按{}排序", s.as_str()))
    }
    pub fn status(&mut self, text: impl Into<String>) {
        self.message = text.into();
        self.expiry = Some(Instant::now() + Duration::from_millis(2600));
        self.dirty = true;
    }
    pub fn start_scan(&mut self, initial: bool) {
        if self.scan.is_some() {
            self.status("曲库正在更新");
            return;
        }
        self.progress = "正在扫描曲库…".into();
        self.dirty = true;
        self.scan = Some(Scan::spawn(
            self.config.music_folder.clone(),
            if initial {
                None
            } else {
                Some(self.songs.clone())
            },
            if initial { 0 } else { self.external_count },
            self.scan_paths(),
        ));
    }
    pub fn snapshot(&mut self) {
        self.config.play_mode = self.play_mode;
        self.config.sort_mode = self.sort_mode;
        self.config.volume = self.volume;
        if let Some(i) = self.current {
            self.config.last_song_path = self.songs[i].path.clone();
            self.config.last_position_secs = if self.state == State::Ended {
                0
            } else {
                self.shown_pos().as_secs()
            };
        } else if !self.restore {
            self.config.last_song_path.clear();
            self.config.last_position_secs = 0;
        }
        self.config
            .remember(&self.config.music_folder.clone(), self.local_count());
    }
    pub fn switch(&mut self, folder: &str) -> Result<()> {
        let folder = normal(Path::new(folder.trim().trim_matches('"')));
        ensure!(
            std::fs::read_dir(&folder).is_ok(),
            "无法打开目录，已保留当前曲库"
        );
        self.mode = Mode::Normal;
        if folder == self.config.music_folder {
            self.start_scan(self.songs.is_empty());
            return Ok(());
        }
        self.snapshot();
        self.config.save()?;
        self.scan = None;
        self.stop_playback();
        let c = &mut self.config;
        c.music_folder = folder;
        let r = c.recent.iter().find(|v| v.folder == c.music_folder);
        c.last_song_path = r.map(|v| v.track.clone()).unwrap_or_default();
        c.last_position_secs = r.map_or(0, |v| v.seconds);
        self.songs = Songs::default();
        self.initials = Initials::default();
        self.sorted_indices.clear();
        self.combined_order.clear();
        self.external_count = 0;
        self.offline_count = 0;
        self.filtered_indices.clear();
        self.search_hits.clear();
        self.title_artist_masks.clear();
        self.queue.clear();
        self.queue_pos = None;
        self.history.clear();
        self.forced = None;
        self.shuffled = None;
        self.limited = false;
        self.saved_focus = None;
        self.favorite_focus = None;
        self.search_query.clear();
        self.search_cursor = 0;
        self.search_origin = None;
        self.view = View::Library;
        self.focus(None);
        self.restore = true;
        self.open_file = None;
        self.start_scan(true);
        Ok(())
    }
    pub fn install_library(&mut self, songs: Songs, final_scan: bool) {
        self.install_catalog(songs.into(), final_scan)
    }
    pub(super) fn install_catalog(&mut self, catalog: Catalog, final_scan: bool) {
        let Catalog {
            songs,
            external,
            offline,
        } = catalog;
        let playable = songs.len() - offline;
        let old_len = self.songs.len();
        self.last_click = None;
        let by_path: HashMap<_, _> = songs
            .iter()
            .enumerate()
            .map(|(i, s)| (s.path.as_str(), i))
            .collect();
        let map: Vec<_> = self
            .songs
            .iter()
            .map(|s| by_path.get(s.path.as_str()).copied())
            .collect();
        let row = |old: usize| map.get(old).copied().flatten();
        let id = |old: usize| row(old).filter(|&i| i < playable);
        let focus = self.selected().and_then(row);
        self.saved_focus = self.saved_focus.and_then(row);
        self.favorite_focus = self.favorite_focus.and_then(row);
        self.search_origin = self.search_origin.and_then(row);
        let playing = self.current.and_then(id);
        if self.current.is_some() && playing.is_none() {
            self.stop_playback();
            self.status("当前文件已从曲库移除")
        }
        self.current = playing;
        if playing.is_some() {
            // The scanner may have refreshed title/artist tags without
            // replacing the playing file.
            self.media_epoch = self.media_epoch.wrapping_add(1);
        }
        if let Some(req) = &mut self.pending {
            if let Some(i) = id(req.id) {
                req.id = i;
                if let Some(q) = &mut req.replace {
                    *q = q.iter().copied().filter_map(id).collect()
                }
            } else {
                self.pending = None;
                self.audio.invalidate()
            }
        }
        self.queue = self.queue.iter().copied().filter_map(id).collect();
        self.history = self.history.iter().copied().filter_map(id).collect();
        self.forced = self.forced.and_then(id);
        let planned = self.shuffled.and_then(id);
        self.failed_next = self.failed_next.and_then(id);
        let file = self
            .open_file
            .as_ref()
            .and_then(|s| by_path.get(s.as_str()).copied());
        let restore = by_path
            .get(self.config.last_song_path.as_str())
            .copied()
            .filter(|&i| i < playable);
        drop(by_path);
        self.songs = songs;
        self.external_count = external;
        self.offline_count = offline;
        self.initials = Initials::default();
        self.sort_songs();
        if self.queue.is_empty() || old_len == 0 {
            self.queue.clone_from(&self.sorted_indices);
            self.limited = false
        } else if !self.limited {
            let mut seen = vec![false; self.songs.len()];
            for &i in &self.queue {
                seen[i] = true
            }
            self.queue
                .extend(self.sorted_indices.iter().copied().filter(|&i| !seen[i]));
        }
        self.sync_queue();
        if self.play_mode == PlayMode::Shuffle
            && planned.is_some_and(|i| Some(i) != self.current && self.queue.contains(&i))
        {
            self.shuffled = planned;
        }
        self.focus(focus.or(self.current));
        if self.restore && self.current.is_none() && self.pending.is_none() {
            if let Some(i) = file {
                self.restore = false;
                self.open_file = None;
                self.focus(Some(i));
                self.request(i, Duration::ZERO, Intent::Pick)
            } else if self.open_file.is_none() {
                if let Some(i) = restore {
                    self.current = Some(i);
                    self.state = State::Paused;
                    self.duration = self.songs[i].duration;
                    self.pos = Duration::from_secs(self.config.last_position_secs);
                    if self.pos >= self.duration && !self.duration.is_zero() {
                        self.pos = Duration::ZERO
                    }
                    self.restore = false;
                    if i >= self.local_count() {
                        // Reopen a saved cross-library song in its actual context.
                        self.queue = self
                            .combined_order
                            .iter()
                            .copied()
                            .filter(|&j| self.available(j) && self.is_favorite(j))
                            .collect();
                        self.limited = true;
                        if self.mode == Mode::Normal
                            && self.view == View::Library
                            && self.search_query.is_empty()
                        {
                            self.view = View::Favorites;
                            self.refresh_view();
                        }
                    }
                    self.sync_queue();
                    self.focus(Some(i));
                    self.load_details(i);
                }
            }
        }
        if final_scan && self.restore {
            self.restore = false;
            if self.open_file.take().is_some() {
                self.status("指定的文件不在支持的曲库中")
            }
        }
        self.dirty = true;
    }
    pub fn poll_scan(&mut self) {
        while let Some(scan) = &self.scan {
            match scan.rx.try_recv() {
                Ok(Update::Seed(s)) => self.install_library(s, false),
                Ok(Update::Progress(n, total)) => {
                    self.progress = if total == 0 {
                        format!("已发现 {n} 首")
                    } else {
                        format!("解析 {n}/{total}")
                    };
                    self.dirty = true
                }
                Ok(Update::Done(s, errors)) => {
                    self.scan = None;
                    self.progress.clear();
                    if let Some(s) = s {
                        self.install_catalog(s, true)
                    } else if self.restore {
                        self.restore = false;
                        if self.open_file.take().is_some() {
                            self.status("无法解析指定的文件")
                        }
                    }
                    if errors > 0 {
                        self.status(format!("已跳过 {errors} 个文件或缓存错误"))
                    }
                    self.dirty = true;
                    break;
                }
                Ok(Update::Failure(msg, fallback)) => {
                    if let Some(catalog) = fallback {
                        self.install_catalog(catalog, true);
                        self.show_favorites(true);
                    }
                    self.scan = None;
                    self.progress.clear();
                    self.status(msg);
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.scan = None;
                    self.progress.clear();
                    self.status("扫描中断，已保留原曲库");
                    break;
                }
            }
        }
    }
    pub fn run(&mut self) -> Result<()> {
        let mut term = Terminal::new(CrosstermBackend::new(stdout()))?;
        #[cfg(windows)]
        let mut controls = media::win::Controls::default();
        while !self.quit {
            self.poll_scan();
            self.poll_audio();
            #[cfg(windows)]
            if self.config.smtc {
                controls.sync(self);
            }
            self.expire_lyric_browse(Instant::now());
            if self.expiry.is_some_and(|t| t <= Instant::now()) {
                self.message.clear();
                self.expiry = None;
                self.dirty = true
            }
            if self.dirty {
                term.draw(|f| Ui::render(f, self))?;
                self.dirty = false
            }
            let mut wait = Duration::from_millis(i32::MAX as u64);
            if self.state == State::Playing {
                wait = self.playback_poll_delay();
            }
            if self.scan.is_some() {
                wait = wait.min(Duration::from_millis(70))
            }
            if self.pending.is_some() || self.details_rx.is_some() {
                wait = wait.min(Duration::from_millis(22))
            }
            for deadline in [
                self.expiry,
                self.release_at,
                self.jump_at,
                self.lyric_browse.map(|b| b.until),
            ]
            .into_iter()
            .flatten()
            {
                wait = wait.min(deadline.saturating_duration_since(Instant::now()))
            }
            // Terminal input cannot wake on WinRT callbacks. Bound the wait
            // only for a live session, including when audio has been released.
            #[cfg(windows)]
            if controls.active() {
                wait = wait.min(Duration::from_millis(85));
            }
            if event::poll(wait)? {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => {
                        self.dirty = true;
                        self.key(key)
                    }
                    Event::Mouse(m) if self.mouse => self.mouse_event(m),
                    Event::Paste(s) => {
                        self.paste(&s);
                        self.dirty = true
                    }
                    Event::Resize(_, _) | Event::FocusGained | Event::FocusLost => {
                        self.cancel_drag();
                        self.dirty = true
                    }
                    _ => {}
                }
            }
        }
        self.snapshot();
        self.audio.stop();
        self.scan = None;
        self.config.save()
    }
}
#[cfg(test)]
#[path = "checks.rs"]
mod checks;
