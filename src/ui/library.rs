use super::*;
impl Paint<'_> {
    pub(super) fn library(&mut self, a: &mut App, r: Rect) {
        let wide = r.width >= 60;
        let queue = a.view == View::Queue;
        let w = r.width;
        let right = w - 2;
        let head = r.y + u16::from(r.height >= 9);
        let header = head + if r.height >= 12 { 2 } else { 1 };
        let y = if r.height < 4 {
            r.y
        } else {
            header + 1 + u16::from(r.height >= 10)
        };
        let n = r.bottom().saturating_sub(y);
        a.song_rows = Rect::new(0, y, w, n);
        a.playlist_visible_height = n as usize;
        a.adjust_scroll();
        let count = a.list().len();
        let fav = a.view == View::Favorites;
        let search = !queue && !a.search_query.is_empty();
        if r.height >= 4 {
            let name = if queue {
                "播放队列"
            } else if fav {
                "我的收藏"
            } else if search {
                "搜索结果"
            } else {
                "本地音乐"
            };
            self.button(
                2,
                head,
                name,
                TEXT,
                if queue {
                    Action::Locate
                } else if fav {
                    Action::View(View::Library)
                } else {
                    Action::Library
                },
            );
            let size = if search && !fav {
                format!("{count} / {}", a.local_count())
            } else if fav && w >= 56 {
                format!("{count} 首 · 跨曲库")
            } else {
                format!("{count} 首")
            };
            let size_width = if !queue && w >= 51 {
                w - 36
            } else {
                w.saturating_sub(25)
            };
            self.txt(12, head, size_width, &size, MUTED, false);
            if queue {
                self.button(right - 10, head, "F 恢复全库", self.c, Action::Reset)
            } else {
                let sort = format!("t ↑ {}", a.sort_mode.as_str());
                let start = right - sort.width() as u16;
                self.button(start, head, &sort, MUTED, Action::SortNext);
                if w >= 51 {
                    if fav && count > 0 {
                        self.button(start - 13, head, "A 播放收藏", GOLD, Action::Results)
                    } else if search {
                        self.button(start - 13, head, "A 播放结果", self.c, Action::Results)
                    } else if count > 0 {
                        self.button(start - 13, head, "a 排到下首", self.c, Action::Add)
                    }
                }
            }
        }
        let digits = count.to_string().len().min(8) as u16;
        let title = if wide {
            8.max(4 + digits)
        } else {
            5.max(3 + digits)
        };
        let duration = right - 6;
        let star = duration - 2;
        let show_artist = w >= 45;
        let show_album = w >= 66;
        let artist = if show_album {
            (w as u32 * 45 / 100) as u16
        } else if show_artist {
            (w as u32 * 56 / 100) as u16
        } else {
            star - 1
        };
        let album = if show_album {
            (w as u32 * 70 / 100) as u16
        } else {
            star - 1
        };
        if r.height >= 4 {
            self.txt(2, header, 2, "#", SOFT, false);
            for (x, s) in [
                (title, SortMode::Title),
                (artist, SortMode::Artist),
                (
                    album,
                    if fav {
                        SortMode::Folder
                    } else {
                        SortMode::Album
                    },
                ),
            ] {
                if x >= star - 1 {
                    continue;
                }
                let active = !queue && s == a.sort_mode;
                let label = format!(
                    "{}{}",
                    s.as_str(),
                    if active && x + 6 <= duration {
                        " ↑"
                    } else {
                        ""
                    }
                );
                self.txt(
                    x,
                    header,
                    6,
                    &label,
                    if active { self.c } else { MUTED },
                    false,
                );
                if !queue {
                    self.hit(Rect::new(x, header, 6, 1), Action::Sort(s))
                }
            }
            self.button(
                star,
                header,
                "★",
                if fav { GOLD } else { MUTED },
                Action::Favorites,
            );
            self.txt(right - 4, header, 4, "时长", MUTED, false);
            if header + 1 < y {
                self.hline(1, header + 1, w - 2)
            }
        }
        if count == 0 {
            let row = y + n.saturating_sub(2) / 2;
            let (label, btn, action) = if a.scan.is_some() {
                ("正在读取音乐目录…", "", Action::Library)
            } else if search {
                ("没有找到匹配的歌曲", "清除筛选  Esc", Action::Clear)
            } else if fav {
                (
                    "还没有收藏，按 s 收藏歌曲",
                    "b  回到曲库",
                    Action::View(View::Library),
                )
            } else if queue {
                ("队列为空", "回到曲库", Action::View(View::Library))
            } else {
                ("这里还没有音乐", "o  打开音乐目录", Action::Path)
            };
            self.center(0, row, w, label, TEXT, true);
            if row + 1 < r.bottom() && !btn.is_empty() {
                let row = (row + 2).min(r.bottom() - 1);
                self.button((w - btn.width() as u16) / 2, row, btn, self.c, action)
            }
            return;
        }
        for (j, &id) in a
            .list()
            .iter()
            .enumerate()
            .skip(a.scroll_offset)
            .take(n as usize)
        {
            let y = y + (j - a.scroll_offset) as u16;
            let selected = j == a.selected_index;
            let playing = Some(id) == a.current;
            let s = &a.songs[id];
            if selected {
                self.fill(Rect::new(1, y, w - 2, 1), self.sel);
                // The row background already shows focus in color terminals.
                if a.no_color {
                    self.txt(1, y, 1, "›", self.c, true);
                }
            }
            let primary = if playing { self.c } else { TEXT };
            let secondary = if selected { TEXT } else { MUTED };
            let number;
            let mark = if playing {
                if a.state == State::Playing {
                    "▶"
                } else {
                    PAUSE_MARK
                }
            } else if Some(id) == a.forced {
                "↳"
            } else {
                number = format!("{:02}", j + 1);
                &number
            };
            self.txt(
                if wide { 3 } else { 2 },
                y,
                title - if wide { 3 } else { 2 },
                mark,
                if playing || Some(id) == a.forced {
                    self.c
                } else {
                    SOFT
                },
                false,
            );
            self.txt(
                title,
                y,
                artist - title - 1,
                &s.title,
                primary,
                selected || playing,
            );
            if show_artist {
                self.txt(artist, y, album - artist - 1, &s.artist, secondary, false)
            }
            if show_album {
                let label = if fav {
                    std::path::Path::new(&s.path)
                        .parent()
                        .and_then(|dir| dir.file_name())
                        .and_then(|name| name.to_str())
                        .unwrap_or(&s.album)
                } else {
                    &s.album
                };
                self.txt(album, y, star - album - 2, label, secondary, false)
            }
            let d = if !a.available(id) {
                "离线".into()
            } else if s.duration.is_zero() {
                "--:--".into()
            } else {
                time(s.duration)
            };
            self.txt(
                right - (d.width() as u16).min(6),
                y,
                6,
                &d,
                if !a.available(id) {
                    GOLD
                } else if playing {
                    self.c
                } else {
                    secondary
                },
                false,
            );
            self.hit(Rect::new(0, y, w, 1), Action::Row(j));
            self.star(a, id, star, y, selected || playing);
        }
        if count > n as usize && n > 0 {
            let handle = (n as usize * n as usize / count).max(1);
            let top = (n as usize - handle) * a.scroll_offset / (count - n as usize);
            for i in top..top + handle {
                self.b[(w - 1, y + i as u16)].set_symbol("▏").set_fg(TRACK);
            }
        }
    }
}
