use super::*;
impl Paint<'_> {
    pub(super) fn modal(&mut self, a: &mut App) {
        self.hits.clear();
        let (title, count) = match a.mode {
            Mode::Help => ("快捷键与鼠标", HELP.len()),
            Mode::Theme => ("主题色", THEMES.len() + 1),
            Mode::Custom => ("自定义主题色", 0),
            Mode::Library => ("音乐目录", a.config.recent.len() + 1),
            Mode::Path => ("打开音乐目录", 0),
            Mode::Confirm => ("重新扫描", 0),
            _ => return,
        };
        let w = (self.w - 4).min(if a.mode == Mode::Library || a.mode == Mode::Path {
            80
        } else {
            64
        });
        let h = (count.max(2) as u16 + 7).min(if self.h < 12 { self.h } else { self.h - 2 });
        let r = Rect::new((self.w - w) / 2, (self.h - h) / 2, w, h);
        let x = r.x + 2;
        let right = r.right() - 2;
        let y = r.y + 1;
        self.fill(Rect::new(r.x + 1, r.y + 1, w, h), Color::Black);
        self.fill(r, BAR);
        self.hline(r.x, r.y, w);
        self.txt(x, y, w - 10, title, self.c, true);
        self.button(right - 3, y, " × ", MUTED, Action::Back);
        let n = (h - 7) as usize;
        if count > 0 {
            a.modal_index = a.modal_index.min(count - 1);
            a.modal_offset = a
                .modal_offset
                .min(a.modal_index)
                .max((a.modal_index + 1).saturating_sub(n))
                .min(count.saturating_sub(n));
            if count > n {
                self.txt(
                    right - 12,
                    y,
                    9,
                    &format!("{}/{}", a.modal_index + 1, count),
                    MUTED,
                    false,
                )
            }
            for i in a.modal_offset..(a.modal_offset + n).min(count) {
                let row = y + 2 + (i - a.modal_offset) as u16;
                let selected = a.modal_index == i;
                let fg = if selected { self.c } else { TEXT };
                if selected {
                    self.fill(Rect::new(x - 1, row, w - 2, 1), self.sel)
                }
                match a.mode {
                    Mode::Help => {
                        let (key, label) = HELP[i];
                        let pad = if w >= 54 { 17 } else { 12 };
                        self.txt(x, row, pad - 1, key, self.c, true);
                        self.txt(x + pad, row, w - 4 - pad, label, TEXT, false);
                    }
                    Mode::Theme => {
                        if let Some(&(name, v)) = THEMES.get(i) {
                            self.txt(x, row, 4, "██", accent(v), true);
                            self.txt(x + 5, row, w - 16, name, fg, selected);
                            self.txt(right - 8, row, 8, &format!("#{v}"), MUTED, false);
                        } else {
                            self.txt(x, row, w - 4, "+ 自定义颜色", fg, selected)
                        }
                    }
                    Mode::Library => {
                        if i == 0 {
                            self.txt(x, row, w - 4, "+ 打开其他目录", fg, true)
                        } else {
                            let item = &a.config.recent[i - 1];
                            self.txt(
                                x,
                                row,
                                w - 14,
                                &shorten_path(&item.folder, (w - 14) as usize),
                                fg,
                                selected,
                            );
                            self.txt(
                                right - 9,
                                row,
                                9,
                                &format!("{} 首", item.count),
                                MUTED,
                                false,
                            )
                        }
                    }
                    _ => {}
                }
                if a.mode != Mode::Help {
                    self.hit(Rect::new(x - 1, row, w - 2, 1), Action::Choose(i))
                }
            }
        } else if a.mode == Mode::Confirm {
            self.txt(
                x,
                y + 2,
                w - 4,
                "检查新增和移除的歌曲，保持当前播放。",
                TEXT,
                false,
            );
        } else {
            self.fill(Rect::new(x, y + 2, w - 4, 1), BG);
            let path = a.mode == Mode::Path;
            let hint = if path {
                "输入或粘贴目录路径"
            } else {
                "例如 81E4C6"
            };
            let content = if a.editor.is_empty() {
                format!("▏{hint}")
            } else {
                format!("{}▏", shorten_path(&a.editor, w as usize - 7))
            };
            self.txt(
                x + 1,
                y + 2,
                w - 6,
                &content,
                if a.editor.is_empty() { MUTED } else { TEXT },
                false,
            );
            self.txt(x, y + 3, w - 4, "Ctrl+U 清空输入", SOFT, false);
        }
        let footer = r.bottom() - 2;
        if !a.message.is_empty() {
            self.txt(x, footer - 2, w - 4, &a.message, self.c, false)
        }
        self.hline(x, footer - 1, w - 4);
        self.button(x, footer, "Esc 返回", MUTED, Action::Back);
        if a.mode == Mode::Help {
            let hint = if w < 50 {
                "↑ ↓ 滚动"
            } else {
                "↑ ↓ 或鼠标滚轮查看更多"
            };
            self.txt(
                right - hint.width() as u16,
                footer,
                hint.width() as u16,
                hint,
                MUTED,
                false,
            );
        } else {
            let s = if a.mode == Mode::Confirm {
                "Y 确认"
            } else {
                "Enter 确认"
            };
            self.button(right - s.width() as u16, footer, s, self.c, Action::Confirm);
        }
    }
}
