use super::*;
impl Paint<'_> {
    fn track(&mut self, x: u16, y: u16, n: u16, ratio: f64, act: Action) {
        let filled = ((n - 1) as f64 * ratio.clamp(0., 1.)).round() as u16;
        for i in 0..n {
            let symbol = if i == filled { "▮" } else { "━" };
            self.b[(x + i, y)]
                .set_symbol(symbol)
                .set_fg(if i <= filled { self.c } else { TRACK });
        }
        self.hit(Rect::new(x, y, n, 1), act)
    }
    pub(super) fn controls(&mut self, a: &App) {
        let w = self.w;
        let y = self.h - 5;
        self.fill(Rect::new(0, y, w, 4), BAR);
        self.hline(0, y, w);
        let pos = a.shown_pos();
        let dur = a.duration;
        let elapsed = time(pos);
        let length = if dur.is_zero() {
            "--:--".into()
        } else {
            time(dur)
        };
        let start = elapsed.len().max(length.len()).min(8) as u16 + 4;
        let end = w - (length.len() as u16).min(8) - 2;
        self.txt(2, y + 1, 8, &elapsed, self.c, true);
        self.txt(end, y + 1, 8, &length, MUTED, false);
        self.track(
            start,
            y + 1,
            end - start - 2,
            pos.as_secs_f64() / dur.as_secs_f64().max(0.001),
            Action::Seek,
        );
        let center = w / 2;
        let row = y + 3;
        let mode = a.play_mode.as_str();
        if w >= 44 {
            self.fill(Rect::new(2, row, 3, 1), EDGE);
            self.txt(3, row, 1, "r", TEXT, true);
            self.txt(6, row, 8, mode, self.c, true);
            self.hit(
                Rect::new(2, row, 4 + mode.width() as u16, 1),
                Action::Repeat,
            );
        } else {
            self.button(2, row, mode, self.c, Action::Repeat);
        }
        self.button(center - 8, row, " |◀ ", TEXT, Action::Prev);
        // Both transport glyphs occupy a single cell in a five-cell button.
        let toggle = Rect::new(center - 2, row, 5, 1);
        self.fill(toggle, self.c);
        let icon = if a.loading_track() {
            "…"
        } else if a.state == State::Playing {
            PAUSE_MARK
        } else {
            "▶"
        };
        self.center(toggle.x, row, toggle.width, icon, ink(self.c), true);
        self.hit(toggle, Action::Toggle);
        self.button(center + 5, row, " ▶| ", TEXT, Action::Next);
        let mut right = w - 2;
        let volume = format!("{:>3}%", a.volume);
        self.button(
            right - 4,
            row,
            &volume,
            if a.volume > 100 {
                Color::Rgb(255, 182, 115)
            } else {
                MUTED
            },
            Action::Mute,
        );
        right -= 5;
        if right >= center + 20 {
            self.track(right - 9, row, 9, a.volume as f64 / 100., Action::Volume);
            right -= 10;
        }
        if right >= center + 15 {
            self.button(
                right - 4,
                row,
                if a.volume == 0 { "静音" } else { "音量" },
                if a.volume == 0 { self.c } else { MUTED },
                Action::Mute,
            );
        }
        let row = self.h - 1;
        if !a.message.is_empty() && !a.modal() {
            self.txt(2, row, w - 3, &a.message, self.c, true);
            return;
        }
        if let Some(n) = a.count {
            self.txt(
                2,
                row,
                w - 3,
                &format!("次数  {n}     Esc 取消"),
                self.c,
                false,
            );
            return;
        }
        let mut end = w - 1;
        if !a.progress.is_empty() {
            let size = (a.progress.width() as u16).min(w / 2);
            end -= size + 1;
            self.txt(end, row, size, &a.progress, self.c, false);
        }
        let space = match a.state {
            State::Playing => "暂停",
            State::Paused => "继续",
            _ => "播放",
        };
        let keys: &[(&str, &str)] = if a.mode == Mode::Search {
            &[
                (
                    "Enter",
                    if a.config.search_enter_plays {
                        "播放"
                    } else {
                        "保留"
                    },
                ),
                ("Tab", "返回列表"),
                ("Ctrl+F", "范围"),
                ("Ctrl+U", "清空"),
                ("Esc", "取消"),
            ]
        } else if a.view == View::Lyrics {
            &[
                ("Tab", "收藏"),
                ("v", "专注"),
                ("E", a.config.lyric_effects.label()),
                (
                    "s",
                    if a.current.is_some_and(|i| a.is_favorite(i)) {
                        "取消收藏"
                    } else {
                        "收藏"
                    },
                ),
                ("Space", "播放/暂停"),
                ("h l", "快退/快进"),
                ("单击", "跳到该句"),
                ("?", "帮助"),
                ("q", "退出"),
            ]
        } else {
            &[
                ("j k", "选择"),
                ("Enter", "播放"),
                ("Space", space),
                ("/", "搜索"),
                (
                    "s",
                    if a.selected().is_some_and(|i| a.is_favorite(i)) {
                        "取消收藏"
                    } else {
                        "收藏"
                    },
                ),
                (
                    "b",
                    if a.view == View::Favorites {
                        "全部"
                    } else {
                        "我的收藏"
                    },
                ),
                ("v", "专注"),
                ("a", "排到下首"),
                ("n", "立即切歌"),
                ("Tab", "换页"),
                ("'", "定位"),
                ("o", "打开目录"),
                ("?", "帮助"),
                ("q", "退出"),
            ]
        };
        let mut x = 2;
        for &(k, v) in keys {
            let n = k.width() as u16 + 2;
            let m = v.width() as u16;
            if x + n + m >= end {
                break;
            }
            self.fill(Rect::new(x, row, n, 1), EDGE);
            self.txt(x + 1, row, n - 2, k, TEXT, false);
            self.txt(x + n + 1, row, m, v, MUTED, false);
            let target = match k {
                "Enter" => Some(Action::Play),
                "Tab" if a.mode == Mode::Search => Some(Action::Back),
                "Tab" => Some(Action::View(a.view.cycle(false))),
                "E" => Some(Action::Effects),
                "s" => Some(Action::Star),
                "b" => Some(Action::Favorites),
                "v" => Some(Action::Focus),
                "Space" => Some(Action::Toggle),
                "/" => Some(Action::Search),
                "a" => Some(Action::Add),
                "n" => Some(Action::Next),
                "'" => Some(Action::Locate),
                "o" => Some(Action::Path),
                "?" => Some(Action::Help),
                "Esc" => Some(Action::Clear),
                "Ctrl+F" => Some(Action::Field),
                "Ctrl+U" => Some(Action::Empty),
                "q" => Some(Action::Exit),
                _ => None,
            };
            if let Some(action) = target {
                self.hit(Rect::new(x, row, n + 1 + m, 1), action)
            }
            x += n + m + 3;
        }
    }
}
