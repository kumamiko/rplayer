use crate::{
    app::*,
    ui::{HELP, THEMES},
};
use crossterm::event::{
    KeyCode as K, KeyEvent, KeyModifiers as Mods, MouseButton, MouseEvent, MouseEventKind as M,
};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    View(View),
    Row(usize),
    Sort(SortMode),
    SortNext,
    Favorite(usize),
    Star,
    Favorites,
    Search,
    Field,
    Clear,
    Results,
    Reset,
    Add,
    Play,
    Empty,
    Exit,
    Toggle,
    Next,
    Prev,
    Repeat,
    Mute,
    Seek,
    Volume,
    Cue(Duration),
    Locate,
    Effects,
    Cover,
    Focus,
    Sidebar,
    Theme,
    Help,
    Library,
    Path,
    Rescan,
    Confirm,
    Choose(usize),
    Back,
}
fn left(s: &str, i: usize) -> usize {
    s[..i]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(x, _)| x)
}
fn right(s: &str, i: usize) -> usize {
    i + s[i..].graphemes(true).next().map_or(0, str::len)
}
impl App {
    pub fn modal(&self) -> bool {
        !matches!(self.mode, Mode::Normal | Mode::Search)
    }
    fn open_modal(&mut self, mode: Mode) {
        self.mode = mode;
        self.modal_offset = 0;
        self.modal_index = 0;
        self.editor.clear();
        if mode == Mode::Theme {
            self.modal_index = THEMES
                .iter()
                .position(|&(_, v)| {
                    v.eq_ignore_ascii_case(self.config.themecolor.trim_start_matches('#'))
                })
                .unwrap_or(THEMES.len())
        }
        if mode == Mode::Custom {
            self.editor = self.config.themecolor.trim_start_matches('#').into()
        }
        self.message.clear();
        self.expiry = None;
    }
    fn change_modal_row(&mut self, n: isize) {
        let last = match self.mode {
            Mode::Library => self.config.recent.len(),
            Mode::Help => HELP.len() - 1,
            Mode::Theme => THEMES.len(),
            _ => return,
        };
        self.modal_index = self.modal_index.saturating_add_signed(n).min(last);
    }
    fn accept(&mut self) {
        match self.mode {
            Mode::Confirm => {
                self.mode = Mode::Normal;
                self.start_scan(false)
            }
            Mode::Library | Mode::Path => {
                let folder = if self.mode == Mode::Path {
                    self.editor.trim().trim_matches('"').to_owned()
                } else if self.modal_index == 0 {
                    self.open_modal(Mode::Path);
                    return;
                } else if let Some(r) = self.config.recent.get(self.modal_index - 1) {
                    r.folder.clone()
                } else {
                    return;
                };
                if folder.is_empty() {
                    self.status("请输入音乐目录");
                    return;
                }
                if let Err(e) = self.switch(&folder) {
                    self.status(e.to_string())
                }
            }
            Mode::Theme | Mode::Custom => {
                let color = if self.mode == Mode::Custom {
                    self.editor.trim().trim_start_matches('#')
                } else if let Some((_, s)) = THEMES.get(self.modal_index) {
                    *s
                } else {
                    self.open_modal(Mode::Custom);
                    return;
                };
                if color.len() != 6 || !color.bytes().all(|c| c.is_ascii_hexdigit()) {
                    self.status("请输入 6 位十六进制色值");
                    return;
                }
                self.config.themecolor = color.to_ascii_uppercase();
                self.mode = Mode::Normal;
                self.status("主题色已更新")
            }
            _ => self.mode = Mode::Normal,
        }
    }
    pub fn paste(&mut self, text: &str) {
        let clean: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(4096)
            .collect();
        match self.mode {
            Mode::Path => self.editor.push_str(&clean),
            Mode::Custom => self.editor = clean,
            Mode::Search => {
                self.search_query.insert_str(self.search_cursor, &clean);
                self.search_cursor += clean.len();
                self.apply_filter()
            }
            _ => {}
        }
    }
    fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_cursor = 0;
        self.mode = Mode::Normal;
        self.apply_filter();
        let target = self.search_origin.take().or(self.current);
        self.focus(target);
    }
    pub fn action(&mut self, action: Action) {
        use Action::*;
        self.dirty = true;
        self.count = None;
        match action {
            View(v) => self.set_view(v),
            Row(n) => {
                if n >= self.list().len() {
                    return;
                }
                self.selected_index = n;
                self.adjust_scroll();
                let id = self.list()[n];
                if self
                    .last_click
                    .is_some_and(|(i, t)| id == i && t.elapsed() < Duration::from_millis(420))
                {
                    self.last_click = None;
                    self.play_selected()
                } else {
                    self.last_click = Some((id, Instant::now()))
                }
            }
            Favorite(id) => self.toggle_favorite(id),
            Star => {
                if let Some(id) = self.favorite_target() {
                    self.toggle_favorite(id);
                } else {
                    self.status("请先选择要收藏的歌曲");
                }
            }
            Favorites => self.show_favorites(self.view != crate::app::View::Favorites),
            Sort(s) => self.sort(s),
            SortNext => self.sort(self.sort_mode.next()),
            Search => {
                if !self.view.is_catalog() {
                    self.set_view(crate::app::View::Library)
                }
                if self.search_query.is_empty() {
                    self.search_origin = self.selected()
                }
                self.mode = Mode::Search;
                self.search_cursor = self.search_query.len();
            }
            Field => {
                if !self.view.is_catalog() {
                    self.set_view(crate::app::View::Library)
                }
                self.search_mode = self.search_mode.next();
                self.apply_filter();
                self.status(format!("搜索范围  {}", self.search_mode.as_str()))
            }
            Clear => self.clear_search(),
            Results => self.use_results(),
            Reset => self.reset_queue(),
            Add => {
                if let Some(i) = self.selected() {
                    self.insert_next(i)
                }
            }
            Play if self.mode == Mode::Search && !self.config.search_enter_plays => {
                self.mode = Mode::Normal
            }
            Play => self.play_selected(),
            Empty => {
                self.search_query.clear();
                self.search_cursor = 0;
                self.apply_filter()
            }
            Exit => self.quit = true,
            Toggle => self.toggle(),
            Next => self.next(false),
            Prev => self.previous(),
            Repeat => {
                self.play_mode = self.play_mode.next();
                self.sync_queue();
                self.status(self.play_mode.as_str())
            }
            Mute => self.set_volume(if self.volume == 0 {
                self.unmute.max(1)
            } else {
                0
            }),
            Cue(at) => {
                self.preview_seek(at, false);
                self.apply_seek()
            }
            Locate => self.locate(),
            Effects => {
                let effect = self.config.lyric_effects.next();
                self.config.lyric_effects = effect;
                self.status(format!("歌词效果  ·  {}    E 切换", effect.description()))
            }
            Theme => self.open_modal(Mode::Theme),
            Help => self.open_modal(Mode::Help),
            Cover => self.open_modal(Mode::Cover),
            Focus if self.current.is_some() => self.open_modal(Mode::Focus),
            Focus => self.status("请先选择歌曲，播放后按 v 进入专注模式"),
            Sidebar => {
                self.config.sidebar = !self.config.sidebar;
                self.last_click = None;
                self.status(if self.config.sidebar {
                    "已展开播放详情  ·  i 收起"
                } else {
                    "已收起播放详情  ·  i 展开"
                });
            }
            Library => self.open_modal(Mode::Library),
            Path => self.open_modal(Mode::Path),
            Rescan => self.open_modal(Mode::Confirm),
            Confirm => self.accept(),
            Choose(i) => {
                self.modal_index = i;
                self.accept()
            }
            Back => {
                self.mode = Mode::Normal;
                self.message.clear();
                self.expiry = None
            }
            Seek | Volume => {}
        }
    }
    fn search_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(Mods::CONTROL);
        match key.code {
            K::Esc => self.clear_search(),
            K::Enter if ctrl => self.use_results(),
            K::Enter if self.config.search_enter_plays => self.play_selected(),
            K::Enter | K::Tab | K::BackTab => self.mode = Mode::Normal,
            K::Up => self.move_by(-1),
            K::Down => self.move_by(1),
            K::Left => self.search_cursor = left(&self.search_query, self.search_cursor),
            K::Right => self.search_cursor = right(&self.search_query, self.search_cursor),
            K::Home => self.search_cursor = 0,
            K::End => self.search_cursor = self.search_query.len(),
            K::Char('f') if ctrl => self.action(Action::Field),
            K::Char('u') if ctrl => {
                self.search_query.clear();
                self.search_cursor = 0;
                self.apply_filter()
            }
            K::Backspace | K::Delete => {
                let i = self.search_cursor;
                let (lo, hi) = if key.code == K::Backspace {
                    (left(&self.search_query, i), i)
                } else {
                    (i, right(&self.search_query, i))
                };
                self.search_query.replace_range(lo..hi, "");
                self.search_cursor = lo;
                self.apply_filter();
            }
            K::Char(c) if !ctrl => self.paste(&c.to_string()),
            _ => {}
        }
    }
    pub fn cancel_drag(&mut self) {
        if let Some((_, Action::Seek)) = self.drag.take() {
            self.preview = None;
            self.jump_at = None;
            self.dirty = true;
        }
    }
    fn step_lyric(&mut self, forward: bool) {
        use std::ops::Bound::{Excluded, Unbounded};
        let lm = &self.details.lyrics;
        let pos = self.shown_pos();
        let time = if forward {
            lm.lyrics
                .range((Excluded(pos), Unbounded))
                .next()
                .map(|(t, _)| *t)
        } else {
            lm.current(pos)
                .and_then(|l| lm.lyrics.range(..l.time()).next_back().map(|(t, _)| *t))
        };
        if let Some(t) = time {
            self.preview_seek(t, true)
        }
    }
    pub fn key(&mut self, key: KeyEvent) {
        self.cancel_drag();
        self.last_click = None;
        let k = key.code;
        let ctrl = key.modifiers.contains(Mods::CONTROL);
        if k == K::Char('c') && ctrl {
            self.quit = true;
            return;
        }
        if self.mode == Mode::Search {
            self.search_key(key);
            return;
        }
        if self.mode == Mode::Focus {
            // Stay in the listening view even when changing tracks or volume.
            // Don't let list navigation or text input reach the underlying view.
            match k {
                K::Char('v' | 'V') | K::F(11) | K::Esc => self.action(Action::Back),
                K::Char(' ') | K::Enter => self.action(Action::Toggle),
                K::Char('n') => self.action(Action::Next),
                K::Char('p') => self.action(Action::Prev),
                K::Char('s') => self.action(Action::Star),
                K::Char('e' | 'E') => self.action(Action::Effects),
                K::Char('+' | '=') => self.set_volume(self.volume + 5),
                K::Char('-') => self.set_volume(self.volume.saturating_sub(5)),
                K::Char('m') => self.action(Action::Mute),
                K::Char('q') => self.action(Action::Exit),
                _ => {}
            }
            return;
        }
        if self.mode == Mode::Cover {
            match k {
                K::Esc | K::Enter | K::Char('z' | 'Z') => self.action(Action::Back),
                K::Char(' ') => self.action(Action::Toggle),
                K::Char('s') => self.action(Action::Star),
                K::Char('n') => self.action(Action::Next),
                K::Char('p') => self.action(Action::Prev),
                K::Char('q') => self.action(Action::Exit),
                _ => {}
            }
            return;
        }
        if self.modal() {
            match k {
                K::Esc => self.action(Action::Back),
                K::Enter => self.accept(),
                K::Char('y' | 'Y') if self.mode == Mode::Confirm => self.accept(),
                K::Char('n' | 'N') if self.mode == Mode::Confirm => self.action(Action::Back),
                K::Char('u') if ctrl => self.editor.clear(),
                K::Backspace => self.editor.truncate(left(&self.editor, self.editor.len())),
                K::Char(c) if self.mode == Mode::Path => self.paste(&c.to_string()),
                K::Char(c) if self.mode == Mode::Custom && (c == '#' || c.is_ascii_hexdigit()) => {
                    if self.editor.trim_start_matches('#').len() >= 6 {
                        self.editor.clear()
                    }
                    self.editor.push(c)
                }
                K::Down | K::Char('j') => self.change_modal_row(1),
                K::Up | K::Char('k') => self.change_modal_row(-1),
                K::PageDown => self.change_modal_row(7),
                K::PageUp => self.change_modal_row(-7),
                K::Char('?' | 'q') if self.mode == Mode::Help => self.action(Action::Back),
                _ => {}
            }
            return;
        }
        if let K::Char(c) = k {
            if let Some(n) = c.to_digit(10) {
                self.count = Some((self.count.unwrap_or(0) * 10 + n as usize).min(999999));
                return;
            }
        }
        if k == K::Backspace {
            self.count = self.count.map(|n| n / 10).filter(|n| *n != 0);
            return;
        }
        let count = self.count.take();
        let n = count.unwrap_or(1).max(1) as isize;
        let page = self.playlist_visible_height.max(1) as isize;
        match k {
            K::Char('q') => self.quit = true,
            K::Esc => {
                if count.is_some() {
                    return;
                }
                if self.pending.is_some() {
                    self.cancel_request()
                } else if self.view.is_catalog() && !self.search_query.is_empty() {
                    self.clear_search()
                } else if self.view != View::Library {
                    self.set_view(View::Library)
                }
            }
            K::Tab | K::BackTab => {
                let backwards = k == K::BackTab || key.modifiers.contains(Mods::SHIFT);
                self.set_view(self.view.cycle(backwards))
            }
            K::Char('j' | 'k') | K::Down | K::Up if self.view == View::Lyrics => {
                self.step_lyric(matches!(k, K::Down | K::Char('j')))
            }
            K::Char('j') | K::Down => self.move_by(n),
            K::Char('k') | K::Up => self.move_by(-n),
            K::Char('d') | K::PageDown | K::Right => self.move_by(n * page),
            K::Char('u') | K::PageUp | K::Left => self.move_by(-n * page),
            K::Char('g') | K::Home => {
                self.selected_index = n as usize - 1;
                self.adjust_scroll()
            }
            K::Char('G') | K::End => {
                self.selected_index = count.map_or(usize::MAX, |n| n.saturating_sub(1));
                self.adjust_scroll()
            }
            K::Char('\'' | '\x60') => self.locate(),
            K::Enter if self.view == View::Lyrics => self.toggle(),
            K::Enter => {
                if let Some(i) = count {
                    if i == 0 || i > self.list().len() {
                        self.status(format!("超出范围，共 {} 首", self.list().len()));
                        return;
                    }
                    self.selected_index = i - 1;
                    self.adjust_scroll()
                }
                self.play_selected()
            }
            K::Char(' ') => self.toggle(),
            K::Char('l' | 'h') => {
                let d = Duration::from_secs(count.unwrap_or(5) as u64);
                let p = self.shown_pos();
                self.preview_seek(
                    if k == K::Char('l') {
                        p.saturating_add(d)
                    } else {
                        p.saturating_sub(d)
                    },
                    true,
                )
            }
            K::Char('+' | '=' | '-') => {
                let step = count.unwrap_or(5).min(200) as u16;
                self.set_volume(if k == K::Char('-') {
                    self.volume.saturating_sub(step)
                } else {
                    self.volume + step
                })
            }
            K::Char('m') => self.action(Action::Mute),
            K::Char('n') => self.next(false),
            K::Char('p') => self.previous(),
            K::Char('f') if ctrl => self.action(Action::Field),
            K::Char('/' | 'f') => self.action(Action::Search),
            K::Char('F') if self.view == View::Queue => self.reset_queue(),
            K::Char('F') => {
                self.set_view(View::Library);
                self.clear_search()
            }
            K::Char('s') => self.action(Action::Star),
            K::Char('b' | 'B') => self.action(Action::Favorites),
            K::Char('r') => self.action(Action::Repeat),
            K::Char('t') if self.view.is_catalog() => self.action(Action::SortNext),
            K::Char('a') if self.view != View::Lyrics => self.action(Action::Add),
            K::Char('A') if self.view.is_catalog() => self.use_results(),
            K::Char('e' | 'E') => self.action(Action::Effects),
            K::Char('z' | 'Z') => self.action(Action::Cover),
            K::Char('v' | 'V') | K::F(11) => self.action(Action::Focus),
            K::Char('i' | 'I') if self.view != View::Lyrics => self.action(Action::Sidebar),
            K::Char('T') => self.action(Action::Theme),
            K::Char('S') => self.action(Action::Library),
            K::Char('R') => self.action(Action::Rescan),
            K::Char('o') => self.action(Action::Path),
            K::Char('?') | K::F(1) => self.action(Action::Help),
            _ => {}
        }
    }
    fn slider(&mut self, r: Rect, act: Action, x: u16) {
        let range = r.width.saturating_sub(1).max(1) as u64;
        let v = (x.saturating_sub(r.x) as u64).min(range);
        match act {
            Action::Seek if !self.duration.is_zero() => self.preview_seek(
                Duration::from_millis(
                    (self.duration.as_millis() * v as u128 / range as u128) as u64,
                ),
                false,
            ),
            Action::Volume => self.set_volume(((100 * v + range / 2) / range) as u16),
            _ => {}
        }
    }
    pub fn mouse_event(&mut self, m: MouseEvent) {
        let x = m.column;
        let y = m.row;
        let hit = self
            .hits
            .iter()
            .rev()
            .copied()
            .find(|(r, _)| r.contains((x, y).into()));
        match m.kind {
            M::ScrollUp | M::ScrollDown => {
                // Increasing row indices move down, just like the Down key.
                // The volume slider is the one control that increases on wheel-up.
                let down = m.kind == M::ScrollDown;
                let rows = if down { 1 } else { -1 };
                self.last_click = None;
                // The whole lyric panel accepts the wheel, including whitespace.
                // Only the individual text hitboxes below can trigger a seek.
                if self.lyric_area.contains((x, y).into()) && self.lyrics_visible() {
                    self.browse_lyrics(down, Instant::now());
                    return;
                }
                if self.modal() {
                    self.change_modal_row(rows)
                } else if matches!(hit, Some((_, Action::Volume | Action::Mute))) {
                    self.set_volume(if down {
                        self.volume.saturating_sub(5)
                    } else {
                        self.volume.saturating_add(5)
                    })
                } else if self.view == View::Lyrics
                    || (!self.song_rows.is_empty() && !self.song_rows.contains((x, y).into()))
                    || matches!(hit, Some((_, Action::Cue(_))))
                {
                    // Scrolling lyrics is never a seek or a hidden list move.
                    return;
                } else {
                    self.move_by(3 * rows)
                }
                self.dirty = true;
            }
            M::Down(MouseButton::Left) => {
                self.cancel_drag();
                if let Some((r, act)) = hit {
                    if matches!(act, Action::Seek | Action::Volume) {
                        self.drag = Some((r, act));
                        self.slider(r, act, x)
                    } else {
                        self.action(act)
                    }
                }
            }
            M::Drag(MouseButton::Left) => {
                if let Some((r, act)) = self.drag {
                    self.slider(r, act, x)
                }
            }
            M::Up(MouseButton::Left) => {
                if let Some((r, act)) = self.drag.take() {
                    self.slider(r, act, x);
                    if act == Action::Seek {
                        self.apply_seek()
                    }
                }
            }
            M::Down(MouseButton::Right) => {
                if let Some((_, Action::Row(i))) = hit {
                    if let Some(&id) = self.list().get(i) {
                        self.insert_next(id)
                    }
                }
            }
            _ => {}
        }
    }
}
