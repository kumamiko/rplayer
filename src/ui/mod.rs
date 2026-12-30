mod art;
pub(crate) use art::ArtCache;
mod controls;
mod library;
mod lyrics;
mod modal;
pub mod utils;

use crate::app::*;
pub use crate::input::Action;
use crate::lyrics::LyricsLine;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    Frame,
};
use unicode_width::UnicodeWidthStr;
use utils::{format_duration_compact as time, shorten_path, truncate_to_width as fit};

// Plain U+25A0 follows the theme without an emoji variation selector.
// This is a pause indicator only. The transport action remains Toggle.
const PAUSE_MARK: &str = "■";

const BG: Color = Color::Rgb(15, 22, 27);
const PANEL: Color = Color::Rgb(20, 30, 36);
const BAR: Color = Color::Rgb(23, 35, 43);
const TRACK: Color = Color::Rgb(59, 79, 91);
const EDGE: Color = Color::Rgb(40, 58, 68);
const TEXT: Color = Color::Rgb(226, 237, 240);
const MUTED: Color = Color::Rgb(154, 177, 189);
const GOLD: Color = Color::Rgb(255, 205, 124);
const SOFT: Color = Color::Rgb(123, 148, 161);
pub const THEMES: &[(&str, &str)] = &[
    ("潮汐绿", "81E4C6"),
    ("晴空蓝", "89C5FF"),
    ("暮光紫", "C7B1FF"),
    ("杏子橙", "FFBD83"),
    ("樱花粉", "FFA9C2"),
];
pub const HELP: &[(&str, &str)] = &[
    ("Enter / 双击", "播放选中歌曲，数字加 Enter 播放指定行"),
    ("Space", "播放或暂停，加载时取消"),
    ("j k / ↑ ↓", "移动选择，支持数字前缀"),
    ("d u / ← →", "向下或向上翻页"),
    ("g / G", "首行或末行，数字加 g 定位"),
    ("'", "定位到当前歌曲"),
    ("n / p", "立即切到下一首 / 上一首"),
    ("h / l", "后退 / 前进 5 秒，可加秒数前缀"),
    ("+ - / m", "调节音量 / 静音"),
    ("r", "顺序、单曲、列表循环、随机"),
    ("a / 右键", "排到下一首，当前歌曲继续播放"),
    ("s / 单击星标", "收藏或取消，歌词和封面页操作当前歌曲"),
    ("b / 收藏", "查看跨曲库收藏，再按 b 返回"),
    ("收藏页 Enter", "从选中歌曲开始播放当前收藏列表"),
    (
        "Tab / Shift+Tab",
        "正向或反向切换曲库、播放队列、歌词、收藏",
    ),
    ("/ 或 f", "搜索标题或歌手，支持拼音首字母"),
    ("Ctrl+F", "切换搜索字段"),
    ("Ctrl+U", "清空输入"),
    ("搜索中 Tab", "保留筛选，返回列表"),
    ("F", "清除筛选，队列页恢复全库"),
    ("A", "用当前搜索结果替换队列并播放"),
    ("t / 单击列名", "按歌曲、歌手、专辑或目录排序"),
    ("o / S", "打开音乐目录 / 最近曲库"),
    ("R", "重新扫描当前曲库"),
    ("T", "主题色或自定义色值"),
    ("i", "在列表中收起或展开封面和歌词详情"),
    ("v / F11", "只看封面和歌词，再按一次或 Esc 返回"),
    ("Z / 单击封面", "放大封面，再按 Z 或 Esc 返回"),
    ("E", "歌词效果 · 流光 / 渐变 / 静态"),
    ("歌词区滚轮", "逐句浏览，停滚 5 秒后自动跟随播放"),
    ("单击歌词", "点击原文或译文跳到该句"),
    ("滚轮", "上下浏览，指向音量时上滚增大、下滚减小"),
    ("拖动", "调节进度或音量"),
    ("Esc", "返回或取消"),
    ("q / Ctrl+C", "保存并退出"),
];
fn accent(s: &str) -> Color {
    let s = s.trim_start_matches('#');
    let n = if s.len() == 6 {
        u32::from_str_radix(s, 16).unwrap_or(0x81e4c6)
    } else {
        0x81e4c6
    };
    Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
fn blend(c: Color) -> Color {
    if let Color::Rgb(r, g, b) = c {
        Color::Rgb(12 + r / 7, 19 + g / 7, 23 + b / 7)
    } else {
        BAR
    }
}
fn ink(c: Color) -> Color {
    if let Color::Rgb(r, g, b) = c {
        if r as u32 * 3 + g as u32 * 6 + (b as u32) < 1280 {
            return TEXT;
        }
    }
    BG
}
struct Paint<'a> {
    b: &'a mut Buffer,
    w: u16,
    h: u16,
    c: Color,
    sel: Color,
    hits: Vec<(Rect, Action)>,
}
impl Paint<'_> {
    fn fill(&mut self, r: Rect, bg: Color) {
        let r = r.intersection(self.b.area);
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                self.b[(x, y)].reset();
                self.b[(x, y)].set_bg(bg);
            }
        }
    }
    fn txt(&mut self, x: u16, y: u16, w: u16, s: &str, fg: Color, bold: bool) {
        let width = w.min(self.w.saturating_sub(x)) as usize;
        if width == 0 || y >= self.h {
            return;
        }
        let clean;
        let s = if s.chars().any(char::is_control) {
            clean = s.replace(char::is_control, " ");
            &clean
        } else {
            s
        };
        let short;
        let s = if s.width() > width {
            short = fit(s, width);
            &short
        } else {
            s
        };
        let st = Style::default().fg(fg);
        self.b.set_stringn(
            x,
            y,
            s,
            width,
            if bold {
                st.add_modifier(Modifier::BOLD)
            } else {
                st
            },
        );
    }
    fn center(&mut self, x: u16, y: u16, w: u16, s: &str, fg: Color, bold: bool) {
        let dx = w.saturating_sub(s.width().min(u16::MAX as usize) as u16) / 2;
        self.txt(x + dx, y, w - dx, s, fg, bold)
    }
    fn hit(&mut self, r: Rect, a: Action) {
        let r = r.intersection(self.b.area);
        if !r.is_empty() {
            self.hits.push((r, a))
        }
    }
    fn button(&mut self, x: u16, y: u16, s: &str, fg: Color, a: Action) {
        let n = s.width() as u16;
        self.txt(x, y, n, s, fg, true);
        self.hit(Rect::new(x, y, n, 1), a)
    }
    fn star(&mut self, a: &App, id: usize, x: u16, y: u16, focus: bool) {
        let on = a.is_favorite(id);
        let color = if on {
            GOLD
        } else if focus {
            TEXT
        } else {
            Color::Rgb(89, 115, 128)
        };
        self.txt(x, y, 1, if on { "★" } else { "☆" }, color, false);
        self.hit(Rect::new(x - 1, y, 3, 1), Action::Favorite(id));
    }
    fn hline(&mut self, x: u16, y: u16, n: u16) {
        for i in x..x + n {
            self.b[(i, y)].set_symbol("─").set_fg(EDGE);
        }
    }
    fn header(&mut self, a: &App) {
        let w = self.w;
        self.fill(Rect::new(0, 0, w, 3), PANEL);
        self.hline(0, 2, w);
        let compact = w < 82;
        let mut x = if compact { 1 } else { 2 };
        if !compact {
            self.txt(x, 1, 5, "▂▆█▅▂", self.c, true);
            x += 7;
            self.txt(x, 1, 8, "RPlayer", TEXT, true);
            x += 11
        }
        if w >= 62 || a.mode != Mode::Search {
            for v in View::TABS {
                let (s, accent) = match v {
                    View::Library => ("曲库", self.c),
                    View::Queue => (if compact { "队列" } else { "播放队列" }, self.c),
                    View::Lyrics => ("歌词", self.c),
                    View::Favorites => (if compact { "收藏" } else { "★ 收藏" }, GOLD),
                };
                let n = s.width() as u16;
                let active = a.view == v;
                self.button(
                    x,
                    1,
                    s,
                    if active { accent } else { MUTED },
                    Action::View(v),
                );
                if active {
                    self.txt(x, 2, n, &"━".repeat(n as usize), accent, false)
                }
                x += n + if compact || v == View::Favorites {
                    2
                } else {
                    3
                }
            }
        }
        let rhs = if w >= 100 && self.h >= 20 && a.view != View::Lyrics {
            self.button(
                w - 33,
                1,
                if a.config.sidebar {
                    "i 收起详情"
                } else {
                    "i 展开详情"
                },
                if a.config.sidebar { MUTED } else { self.c },
                Action::Sidebar,
            );
            35
        } else if w >= 70 {
            22
        } else {
            5
        };
        if w >= 70 {
            self.button(w - 20, 1, "S 目录", MUTED, Action::Library);
            self.button(w - 11, 1, "T 主题", MUTED, Action::Theme);
        }
        self.button(w - 3, 1, "?", self.c, Action::Help);
        let end = w - rhs;
        let x = x.max(end.saturating_sub(if a.mode == Mode::Search { 60 } else { 38 }));
        let n = end.saturating_sub(x);
        if n < 4 {
            return;
        }
        let active = a.mode == Mode::Search;
        self.fill(Rect::new(x, 1, n, 1), if active { self.sel } else { BG });
        self.hit(Rect::new(x, 1, n, 1), Action::Search);
        self.txt(x + 1, 1, 1, "/", self.c, true);
        let mut stop = end;
        if !a.search_query.is_empty() && n > 12 {
            stop -= 3;
            self.button(stop, 1, "×", TEXT, Action::Clear)
        }
        if active || !a.search_query.is_empty() {
            let field = a.search_mode.as_str();
            let size = field.width() as u16 + 2;
            if n >= size + 15 {
                self.button(x + 3, 1, field, self.c, Action::Field)
            }
            let start = if n >= size + 15 { x + 3 + size } else { x + 3 };
            let room = stop.saturating_sub(start);
            let s = if active {
                let (left, right) = a.search_query.split_at(a.search_cursor);
                format!(
                    "{}▏{}",
                    shorten_path(left, room.saturating_sub(1) as usize),
                    right
                )
            } else {
                a.search_query.clone()
            };
            self.txt(start, 1, room, &s, TEXT, false)
        } else if n > 10 {
            self.txt(
                x + 3,
                1,
                n - 3,
                if n >= 18 {
                    "搜索歌曲或歌手"
                } else {
                    "搜索"
                },
                MUTED,
                false,
            )
        }
    }
}
pub struct Ui;
impl Ui {
    pub fn render(f: &mut Frame, a: &mut App) {
        let area = f.area();
        let (w, h) = (area.width, area.height);
        a.width = w;
        a.height = h;
        a.song_rows = Rect::default();
        a.lyric_area = Rect::default();
        let c = accent(&a.config.themecolor);
        let mut p = Paint {
            b: f.buffer_mut(),
            w,
            h,
            c,
            sel: blend(c),
            hits: std::mem::take(&mut a.hits),
        };
        p.hits.clear();
        p.b.set_style(area, Style::default().bg(BG).fg(TEXT));
        if w < 36 || h < 10 {
            if h > 0 {
                p.center(0, h / 2, w, "RPlayer  ·  请放大终端  ·  q 退出", c, true)
            }
        } else if a.mode == Mode::Focus {
            p.focus_view(a);
        } else if a.mode == Mode::Cover {
            p.cover_preview(a);
        } else {
            p.header(a);
            let bottom = h - 5;
            if a.view == View::Lyrics {
                p.full_lyrics(a, Rect::new(0, 3, w, bottom - 3));
            } else {
                let split = a.config.sidebar && w >= 108 && h >= 24;
                let mini = a.config.sidebar && !split && h >= 20 && a.current.is_some();
                let col = if split {
                    (w / 5 * 3 + (w % 5) * 3 / 5).max(64)
                } else {
                    w
                };
                let rows = bottom - 3 - if mini { 3 } else { 0 };
                p.library(a, Rect::new(0, 3, col, rows));
                if split {
                    p.sidebar(a, Rect::new(col, 3, w - col, rows))
                }
                if mini {
                    p.mini(a, bottom - 3)
                }
            }
            p.controls(a);
            if a.modal() {
                p.modal(a)
            }
        }
        if a.lyric_area.is_empty() {
            a.lyric_browse = None;
        }
        a.hits = p.hits;
    }
}
