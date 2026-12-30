use super::*;
fn state(a: &App) -> &'static str {
    if a.loading_track() {
        return "▪ 准备播放";
    }
    match a.state {
        State::Playing => "▪ 正在播放",
        State::Idle => "▪ 等待播放",
        State::Paused => "▪ 已暂停",
        State::Ended => "▪ 已结束",
    }
}
impl Paint<'_> {
    pub(super) fn sidebar(&mut self, a: &mut App, r: Rect) {
        self.fill(r, PANEL);
        let x = r.x + 3;
        let w = r.width - 6;
        for y in r.y..r.bottom() {
            self.b[(r.x, y)].set_symbol("│").set_fg(EDGE);
        }
        // A real square cover gets the available height. Reserve two metadata
        // lines, one spacer, three lines for bilingual lyrics and the queue row.
        let pad = u16::from(r.height >= 25);
        let y = r.y + pad;
        let h = (r.height - 9 - 2 * pad).min(r.height * 3 / 5);
        let art = Rect::new(x, y + 1 + pad, w, h);
        let bottom = r.bottom() - 2;
        self.art(art, a);
        self.hit(art, Action::Cover);
        let track = a.current.or_else(|| a.selected()).map(|i| &a.songs[i]);
        self.button(x, y, state(a), self.c, Action::View(View::Lyrics));
        if let Some(s) = track {
            let info = if a.rate > 0 {
                format!("{} · {:.1} kHz", s.format(), a.rate as f64 / 1000.)
            } else {
                s.format()
            };
            let n = (info.width() as u16).min(w - if w >= 36 { 20 } else { 14 });
            self.txt(x + w - n, y, n, &info, MUTED, false);
        }
        if w >= 36 {
            self.button(x + 13, y, "Z 放大", MUTED, Action::Cover);
        }
        let y = art.bottom();
        if let Some(s) = track {
            self.txt(x, y, w, &s.title, TEXT, true);
            self.txt(
                x,
                y + 1,
                w,
                &format!("{}  ·  {}", s.artist, s.album),
                MUTED,
                false,
            );
            self.hit(Rect::new(x, y, w, 2), Action::Locate)
        } else {
            self.txt(x, y, w, "RPlayer", TEXT, true);
            self.txt(x, y + 1, w, "打开一个音乐目录开始聆听", MUTED, false);
        }
        self.hline(x, bottom, w);
        let y = y + 3;
        if y < bottom {
            let area = Rect::new(r.x, y, r.width, bottom - y);
            if a.current.is_some() {
                self.lines(a, area, 3, false)
            } else {
                self.txt(x, y, w, "Enter 播放   / 搜索", MUTED, false);
                if area.height > 1 {
                    self.button(x, y + 1, "o 打开音乐目录", self.c, Action::Path)
                }
            }
        }
        self.button(x, bottom + 1, "下一首", MUTED, Action::View(View::Queue));
        if let Some(id) = a.upcoming(true) {
            let s = &a.songs[id];
            self.txt(
                x + 8,
                bottom + 1,
                w - 10,
                &format!("{} · {}", s.title, s.artist),
                TEXT,
                false,
            );
            self.txt(x + w - 1, bottom + 1, 1, "›", self.c, false);
            self.hit(Rect::new(x + 7, bottom + 1, w - 7, 1), Action::Next)
        } else {
            self.txt(x + 8, bottom + 1, w - 8, "队列结束", SOFT, false)
        }
    }
    pub(super) fn mini(&mut self, a: &mut App, y: u16) {
        let w = self.w;
        self.fill(Rect::new(0, y, w, 3), PANEL);
        if a.details.lyrics.is_empty() {
            if let Some(i) = a.current {
                self.txt(2, y + 1, 12, state(a), self.c, true);
                self.txt(15, y + 1, w - 17, a.songs[i].file(), TEXT, false);
            }
            if let Some(id) = a.upcoming(true) {
                self.txt(
                    2,
                    y + 2,
                    w - 4,
                    &format!("下一首   {}", a.songs[id].title),
                    MUTED,
                    false,
                )
            }
            self.hit(Rect::new(0, y, w, 3), Action::View(View::Lyrics));
        } else {
            self.lines(a, Rect::new(0, y, w, 3), 2, true)
        }
    }
    pub(super) fn full_lyrics(&mut self, a: &mut App, r: Rect) {
        let Some(i) = a.current else {
            let y = r.y + r.height / 2;
            self.center(
                0,
                y,
                r.width,
                "选择一首歌，歌词会在这里同步显示",
                MUTED,
                false,
            );
            self.button(
                (r.width - 8) / 2,
                y + 1,
                "回到曲库",
                self.c,
                Action::View(View::Library),
            );
            return;
        };
        let mut start = 0;
        if r.width >= 100 && r.height >= 17 {
            let n = (r.width / 5).min(r.height - 2) * 2;
            let art = Rect::new(4, r.y + (r.height - n / 2) / 2, n, n / 2);
            self.art(art, a);
            self.hit(art, Action::Cover);
            start = n + 6;
        }
        let song = &a.songs[i];
        let w = r.width - start;
        self.center(start, r.y + 1, w, &song.title, TEXT, true);
        self.center(
            start,
            r.y + 2,
            w,
            &format!("{}  ·  {}", song.artist, song.album),
            MUTED,
            false,
        );
        self.lines(
            a,
            Rect::new(start, r.y + 4, w, r.height.saturating_sub(5)),
            2,
            true,
        )
    }
    // Pure listening view: no transport bar, metadata, prompts or modal chrome.
    pub(super) fn focus_view(&mut self, a: &mut App) {
        let (w, h) = (self.w, self.h);
        let (cover, lyrics) = if w >= 72 && w >= h.saturating_mul(2) {
            let side = ((w / 5) * 2).min((h - 4).saturating_mul(2));
            let x = ((w / 2).saturating_sub(side) / 2).max(2);
            let start = x + side + 3;
            (
                Rect::new(x, (h - side / 2) / 2, side, side / 2),
                Rect::new(start, 1, w - start - 2, h - 2),
            )
        } else {
            let side = ((u32::from(h) * 2 / 5) as u16).min((w - 6) / 2).max(2);
            (
                Rect::new((w - 2 * side) / 2, 1, 2 * side, side),
                Rect::new(1, side + 2, w - 2, h - side - 2),
            )
        };
        if a.details.lyrics.is_empty() && a.details_rx.is_none() {
            self.art(Rect::new(2, 1, w - 4, h - 2), a);
        } else {
            self.art(cover, a);
            self.lines(a, lyrics, 0, true);
        }
    }
    fn lines(&mut self, a: &mut App, area: Rect, padding: u16, center: bool) {
        let r = area.inner(ratatui::layout::Margin {
            horizontal: padding,
            vertical: 0,
        });
        if r.is_empty() {
            return;
        }
        let lm = &a.details.lyrics;
        let x = r.x;
        let w = r.width;
        if lm.is_empty() {
            if a.details_rx.is_some() || a.mode == Mode::Focus {
                return;
            }
            let s = "暂无同步歌词";
            let y = r.y + r.height.saturating_sub(2) / 2;
            if center {
                self.center(x, y, w, s, MUTED, false)
            } else {
                self.txt(x, y, w, s, MUTED, false)
            }
            if y + 1 < r.bottom() {
                let tip = "可在歌曲旁放置同名 .lrc 文件";
                if center {
                    self.center(x, y + 1, w, tip, SOFT, false)
                } else {
                    self.txt(x, y + 1, w, tip, SOFT, false)
                }
            }
            return;
        }
        // Keep the wheel area separate from text-sized click targets.
        a.lyric_area = area;
        let browsing = a.lyric_browse.is_some();
        let pos = a.lyric_browse.map_or_else(|| a.shown_pos(), |b| b.anchor);
        // On tall lyric pages keep a blank line between bilingual pairs.
        let step = if r.height >= 15 {
            3
        } else if r.height >= 8 {
            2
        } else {
            1
        };
        let effect = a.config.lyric_effects != LyricEffects::Off;
        let motion = a.lyric_motion(pos);
        let bg = if !center || (a.view != View::Lyrics && a.mode != Mode::Focus) {
            PANEL
        } else {
            BG
        };
        let palette = if browsing {
            // During reading, even distant lines stay legible. The centered
            // line stays bold without suggesting it is the current audio cue.
            Palette {
                primary: [TEXT; 4],
                translated: [MUTED; 4],
                shift: 0,
            }
        } else {
            Palette::new(self.c, bg, effect, motion)
        };
        let current = lm.current(pos).map(LyricsLine::time);
        let near = lm.around(pos, r.height as usize / step + 1, browsing);
        let idx = near
            .iter()
            .position(|l| Some(l.time()) == current)
            .unwrap_or(0);
        let show_translation = near
            .get(idx)
            .is_some_and(|line| line.translation().is_some())
            && r.height >= 2;
        let gap = i32::from(show_translation && step == 1);
        let cy = r.y as i32 + (r.height as i32 - 1 - gap) / 2;
        for (i, line) in near.iter().enumerate() {
            let distance = i as i32 - idx as i32;
            let y = cy + distance * step as i32 + if distance > 0 { gap } else { 0 };
            if y < r.y as i32 || y >= r.bottom() as i32 {
                continue;
            }
            let y = y as u16;
            let active = current == Some(line.time());
            let d = distance + if current.is_none() { 1 } else { 0 };
            let fg = palette.color(d, false);
            let cue = |paint: &mut Self, row, width: usize| {
                let width = width.min(w as usize) as u16;
                let start = x + if center { (w - width) / 2 } else { 0 };
                paint.hit(Rect::new(start, row, width, 1), Action::Cue(line.time()));
                start
            };
            if (step >= 2 || distance == 0) && y + 1 < r.bottom() {
                if let Some(sub) = line.translation() {
                    let color = palette.color(d, true);
                    if center {
                        self.center(x, y + 1, w, sub, color, false)
                    } else {
                        self.txt(x, y + 1, w, sub, color, false)
                    }
                    cue(self, y + 1, sub.width());
                }
            }
            match line {
                LyricsLine::Plain { text, .. } => {
                    let s = text.first().map_or("", String::as_str);
                    let width = s.width().min(w as usize) as u16;
                    let start = cue(self, y, width as usize);
                    self.txt(start, y, r.right() - start, s, fg, active);
                    if let Some(progress) = motion.shine.filter(|_| active) {
                        self.sweep(start, y, width, fg, progress)
                    }
                }
                LyricsLine::Timed { words, .. } => {
                    let width: usize = words.iter().map(|word| word.text.width()).sum();
                    let mut start = cue(self, y, width);
                    for word in words {
                        let n = r.right() - start;
                        self.txt(
                            start,
                            y,
                            n,
                            &word.text,
                            if !browsing && active && word.start > pos {
                                MUTED
                            } else {
                                fg
                            },
                            active,
                        );
                        let len = word.text.width();
                        if len >= n as usize {
                            break;
                        }
                        start += len as u16;
                    }
                }
            }
        }
    }

    // Recolor only the already-clipped cells. A double-width CJK glyph,
    // combining sequence or emoji keeps its original allocation and hitbox.
    fn sweep(&mut self, x: u16, y: u16, width: u16, base: Color, progress: u16) {
        if width < 2 {
            return;
        }
        let w = width as f32;
        let radius = (w * 0.24).clamp(2.4, 10.);
        let middle = (w + 2. * radius) * progress as f32 / 1000. - radius;
        let near = (middle - radius - 1.).max(0.) as u16;
        let far = (middle + radius + 1.).ceil().min(w) as u16;
        for offset in near..far {
            let cell = &mut self.b[(x + offset, y)];
            if cell.symbol() == " " {
                continue;
            }
            let center = offset as f32 + cell.symbol().width() as f32 * 0.5;
            let t = (1. - (center - middle).abs() / radius).clamp(0., 1.);
            let shine = 0.78 * t * t * (3. - 2. * t);
            if shine > 0.0 {
                cell.set_fg(mix(base, Color::Rgb(249, 255, 255), shine));
            }
        }
    }
}

// Crossfade the *colors* between the previous and next emphasis positions.
// Navigation, clicking a line and enhanced word timing remain on the LRC clock.
struct Palette {
    primary: [Color; 4],
    translated: [Color; 4],
    shift: i16,
}
impl Palette {
    fn new(accent: Color, bg: Color, depth: bool, motion: LyricMotion) -> Self {
        if !depth {
            return Self {
                primary: [accent, MUTED, SOFT, SOFT],
                translated: [TEXT, SOFT, SOFT, SOFT],
                shift: 0,
            };
        }
        // Lift very dark custom themes just enough to keep the foreground
        // legible against both the sidebar and the full-page background.
        let accent = if let Color::Rgb(r, g, b) = accent {
            let luma = 0.21 * r as f32 + 0.72 * g as f32 + 0.07 * b as f32;
            if luma < 159. {
                mix(accent, TEXT, (159. - luma) / (235. - luma))
            } else {
                accent
            }
        } else {
            accent
        };
        Self {
            primary: [
                accent,
                mix(bg, TEXT, 0.58),
                mix(bg, TEXT, 0.36),
                mix(bg, TEXT, 0.27),
            ],
            translated: [
                mix(bg, mix(TEXT, accent, 0.22), 0.72),
                mix(bg, TEXT, 0.45),
                mix(bg, TEXT, 0.30),
                mix(bg, TEXT, 0.23),
            ],
            shift: motion.shift,
        }
    }
    fn color(&self, distance: i32, translated: bool) -> Color {
        let ramp = if translated {
            &self.translated
        } else {
            &self.primary
        };
        let sample = |d: i32| ramp[d.unsigned_abs().min(3) as usize];
        let c = sample(distance);
        if self.shift == 0 {
            return c;
        }
        let other = sample(distance - i32::from(self.shift.signum()));
        mix(c, other, self.shift.unsigned_abs() as f32 / 1000.)
    }
}
fn mix(from: Color, to: Color, t: f32) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(rr, gg, bb)) = (from, to) else {
        return from;
    };
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color::Rgb(lerp(r, rr), lerp(g, gg), lerp(b, bb))
}
