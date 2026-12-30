use super::*;
use rand::Rng;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
impl App {
    // A playing seek changes hands from mouse/keyboard preview to the
    // decoder. Keep the same target on screen until the new sink is ready.
    // The old sink still owns pos, so cancellation or failure rolls back.
    pub(super) fn pending_seek(&self) -> Option<Duration> {
        self.pending
            .as_ref()
            .filter(|p| {
                p.why == Intent::Jump && Some(p.id) == self.current && self.state == State::Playing
            })
            .map(|p| p.at)
    }
    pub(super) fn seek_target(&self) -> Option<Duration> {
        self.preview.or_else(|| self.pending_seek())
    }
    pub fn loading_track(&self) -> bool {
        self.pending.is_some() && self.pending_seek().is_none()
    }
    pub fn shown_pos(&self) -> Duration {
        self.seek_target().unwrap_or(self.pos)
    }
    pub fn sync_queue(&mut self) {
        self.queue_pos = self
            .current
            .and_then(|i| self.queue.iter().position(|&x| x == i));
        self.shuffled = None;
        if self.play_mode == PlayMode::Shuffle && !self.queue.is_empty() {
            let n = self.queue.len();
            let current = self.queue_pos.unwrap_or(n);
            let mut ix = rand::rng().random_range(0..if n > 1 && current < n { n - 1 } else { n });
            if n > 1 && ix >= current {
                ix += 1
            }
            self.shuffled = Some(self.queue[ix])
        }
    }
    pub fn upcoming(&self, automatic: bool) -> Option<usize> {
        if self.forced.is_some()
            && !self
                .pending
                .as_ref()
                .is_some_and(|p| Some(p.id) == self.forced)
        {
            return self.forced;
        }
        if automatic && self.play_mode == PlayMode::Single && self.current.is_some() {
            return self.current;
        }
        if self.play_mode == PlayMode::Shuffle {
            return self.shuffled;
        }
        let base = self
            .pending
            .as_ref()
            .map(|p| p.id)
            .or(self.failed_next)
            .and_then(|id| self.queue.iter().position(|&s| s == id))
            .or(self.queue_pos);
        self.queue
            .get(base.map_or(0, |i| i + 1))
            .copied()
            .or_else(|| {
                if self.play_mode == PlayMode::All {
                    self.queue.first().copied()
                } else {
                    None
                }
            })
    }
    pub fn insert_next(&mut self, id: usize) {
        if !self.available(id) {
            self.status("歌曲离线，重新连接后按 R 扫描");
            return;
        }
        if Some(id) == self.current {
            self.status("已是当前曲目");
            return;
        }
        let selected = self.selected();
        self.queue.retain(|&s| s != id);
        let pos = self
            .current
            .and_then(|i| self.queue.iter().position(|&s| s == i))
            .map_or(0, |p| p + 1);
        self.failed_next = None;
        self.queue.insert(pos, id);
        self.forced = Some(id);
        self.sync_queue();
        self.focus(selected);
        self.status(format!("已排到下一首  ·  {}", self.songs[id].title));
    }
    pub fn reset_queue(&mut self) {
        let focus = self.selected();
        self.queue.clone_from(&self.sorted_indices);
        self.limited = false;
        self.forced = None;
        self.failed_next = None;
        self.history.clear();
        self.sync_queue();
        self.focus(focus);
        if self.pending.as_ref().is_some_and(|p| p.replace.is_some()) {
            self.cancel_request()
        }
        self.status("已恢复全库队列")
    }
    pub fn use_results(&mut self) {
        if let Some(id) = self
            .filtered_indices
            .iter()
            .copied()
            .find(|&id| self.available(id))
        {
            self.mode = Mode::Normal;
            self.request(id, Duration::ZERO, Intent::Results);
            self.replace_from_visible()
        } else if !self.filtered_indices.is_empty() {
            self.status("歌曲均离线，重新连接后按 R 扫描")
        } else {
            self.status("没有匹配的歌曲")
        }
    }
    fn replace_from_visible(&mut self) {
        let end = self.songs.len() - self.offline_count;
        if let Some(p) = &mut self.pending {
            p.replace = Some(
                self.filtered_indices
                    .iter()
                    .copied()
                    .filter(|&id| id < end)
                    .collect(),
            );
        }
    }
    pub fn load_details(&mut self, i: usize) {
        self.media_epoch = self.media_epoch.wrapping_add(1);
        self.lyric_browse = None;
        // Retain the displayed raster while decoding. Only the newest receiver
        // can replace it, including a definitive miss. Never seek stale lyrics.
        self.details.lyrics = Default::default();
        let path = self.songs[i].path.clone();
        let album = self.songs[i].album.clone();
        let cover = self.config.cover;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Details::load(&path, &album, cover));
        });
        self.details_rx = Some(rx)
    }
    pub fn stop_playback(&mut self) {
        self.media_epoch = self.media_epoch.wrapping_add(1);
        self.audio.stop();
        self.pending = None;
        self.failed_next = None;
        self.details_rx = None;
        self.details = Details::default();
        self.lyric_browse = None;
        self.state = State::Idle;
        self.current = None;
        self.pos = Duration::ZERO;
        self.duration = Duration::ZERO;
        self.rate = 0;
        self.preview = None;
        self.jump_at = None;
        self.release_at = None;
        self.dirty = true;
    }
    pub fn cancel_request(&mut self) {
        self.pending = None;
        self.audio.invalidate();
        self.jump_at = None;
        self.preview = None;
        self.dirty = true
    }
    pub fn request(&mut self, id: usize, to: Duration, why: Intent) {
        let Some(song) = self.songs.get(id) else {
            return;
        };
        self.preview = None;
        self.jump_at = None;
        self.restore = false;
        self.open_file = None;
        self.audio.prepare(song.path.clone(), to);
        self.pending = Some(Pending {
            id,
            at: to,
            why,
            replace: None,
        });
        self.dirty = true
    }
    pub(crate) fn commit_request(&mut self, req: Pending, rate: u32, len: Option<Duration>) {
        let last = self.current;
        let id = req.id;
        let follow = matches!(self.mode, Mode::Normal | Mode::Focus)
            && (self.view == View::Queue || self.selected() == last || last.is_none());
        if let Some(q) = req.replace {
            self.queue = q;
            self.limited = req.why != Intent::LibraryPick;
            self.forced = None;
            self.history.clear();
            if req.why == Intent::Results {
                self.set_view(View::Queue);
            }
        } else {
            if !self.queue.contains(&id) {
                self.queue.insert(self.queue_pos.map_or(0, |x| x + 1), id)
            }
            if req.why == Intent::Previous {
                if self.history.last() == Some(&id) {
                    self.history.pop();
                }
            } else if last != Some(id) {
                if let Some(old) = last {
                    if self.history.len() >= 512 {
                        self.history.drain(..128);
                    }
                    self.history.push(old)
                }
            }
        }
        if req.why != Intent::Jump {
            self.lyric_browse = None;
            self.failed_next = None
        }
        if Some(id) == self.forced
            || matches!(req.why, Intent::Pick | Intent::LibraryPick | Intent::Next)
        {
            self.forced = None
        }
        self.rate = rate;
        self.pos = req.at;
        self.release_at = None;
        self.duration = len
            .filter(|d| !d.is_zero())
            .unwrap_or(self.songs[id].duration);
        self.current = Some(id);
        self.state = State::Playing;
        if last != self.current {
            self.load_details(id)
        }
        if req.why != Intent::Jump || self.queue_pos.is_none() {
            self.sync_queue()
        }
        if req.why == Intent::Results
            || (follow && req.why != Intent::Jump && self.list().contains(&id))
        {
            self.focus(Some(id))
        }
        self.dirty = true
    }
    pub fn play_selected(&mut self) {
        if let Some(i) = self.selected() {
            self.mode = Mode::Normal;
            if !self.available(i) {
                self.status("歌曲离线，重新连接后按 R 扫描");
                return;
            }
            let restore =
                self.view == View::Library && self.search_query.is_empty() && self.limited;
            let why = if restore {
                Intent::LibraryPick
            } else {
                Intent::Pick
            };
            self.request(i, Duration::ZERO, why);
            if restore
                || self.view == View::Favorites
                || (self.view == View::Library && !self.search_query.is_empty())
            {
                // Pin the visible order at selection time. Only a successful
                // decode replaces the queue, even if the filter changes.
                self.replace_from_visible()
            }
        } else {
            self.status("没有可播放的歌曲")
        }
    }
    // A second transport key may arrive before a search/favorites pick
    // finishes opening. Do not let it escape to the previous queue.
    fn step_opening_queue(&mut self, forward: bool) -> bool {
        let Some(p) = self.pending.as_mut() else {
            return false;
        };
        let Some(q) = p.replace.as_ref() else {
            return false;
        };
        let Some(i) = q.iter().position(|&id| id == p.id) else {
            return true;
        };
        let index = if forward && self.play_mode == PlayMode::Shuffle && q.len() > 1 {
            Some((i + rand::rng().random_range(1..q.len())) % q.len())
        } else if forward {
            (i + 1 < q.len())
                .then_some(i + 1)
                .or_else(|| (self.play_mode == PlayMode::All).then_some(0))
        } else {
            i.checked_sub(1)
                .or_else(|| (self.play_mode == PlayMode::All).then_some(q.len() - 1))
        };
        if let Some(j) = index {
            p.id = q[j];
            self.audio.prepare(self.songs[p.id].path.clone(), p.at);
            self.dirty = true;
        } else {
            self.status(if forward {
                "已到队列末尾"
            } else {
                "已到队列开头"
            });
        }
        true
    }
    pub fn next(&mut self, auto: bool) {
        if self.step_opening_queue(true) {
            return;
        }
        if let Some(i) = self.upcoming(auto) {
            self.request(i, Duration::ZERO, Intent::Next)
        } else if auto {
            self.finish()
        } else {
            self.status("已到队列末尾")
        }
    }
    fn finish(&mut self) {
        self.state = State::Ended;
        if !self.duration.is_zero() {
            self.pos = self.duration
        }
        self.audio.release();
        self.release_at = None;
        self.dirty = true
    }
    pub fn previous(&mut self) {
        if self.step_opening_queue(false) {
            return;
        }
        let pending = self
            .pending
            .as_ref()
            .and_then(|p| self.queue.iter().position(|&s| s == p.id));
        let fallback = || {
            self.queue_pos
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| self.queue.get(i).copied())
                .or_else(|| {
                    if self.play_mode == PlayMode::All {
                        self.queue.last().copied()
                    } else {
                        self.current.or_else(|| self.queue.first().copied())
                    }
                })
        };
        if let Some(i) = pending
            .and_then(|p| self.queue.get(p.saturating_sub(1)).copied())
            .or_else(|| self.history.last().copied())
            .or_else(fallback)
        {
            self.request(i, Duration::ZERO, Intent::Previous)
        }
    }
    pub fn toggle(&mut self) {
        if let Some(at) = self.pending_seek() {
            self.cancel_request();
            self.pause_at(at);
            return;
        }
        if self.pending.is_some() {
            self.cancel_request();
            self.status("已取消加载");
            return;
        }
        let Some(i) = self.current else {
            self.play_selected();
            return;
        };
        match self.state {
            State::Playing => {
                self.audio.pause();
                self.pos = self.audio.position();
                self.state = State::Paused;
                self.release_at =
                    Some(Instant::now() + Duration::from_millis(self.config.pause_release_ms));
            }
            State::Paused if self.audio.resume() => {
                self.state = State::Playing;
                self.release_at = None
            }
            _ => {
                let at = if self.state == State::Ended {
                    Duration::ZERO
                } else {
                    self.pos
                };
                self.request(i, at, Intent::Jump)
            }
        }
        self.dirty = true
    }
    pub fn preview_seek(&mut self, at: Duration, delay: bool) {
        self.lyric_browse = None;
        if self.current.is_none() {
            self.status("请先选择歌曲，按 Enter 播放");
            return;
        }
        if self.pending.is_some() {
            self.cancel_request()
        }
        let at = if self.duration.is_zero() {
            at
        } else {
            at.min(self.duration.saturating_sub(Duration::from_millis(40)))
        };
        self.dirty |= self.preview != Some(at);
        self.preview = Some(at);
        self.jump_at = delay.then(|| Instant::now() + Duration::from_millis(120));
    }
    pub fn apply_seek(&mut self) {
        self.jump_at = None;
        if let (Some(i), Some(at)) = (self.current, self.preview.take()) {
            if self.state == State::Playing {
                self.request(i, at, Intent::Jump)
            } else {
                self.pause_at(at)
            }
        }
        self.dirty = true;
    }
    fn pause_at(&mut self, at: Duration) {
        self.audio.release();
        self.release_at = None;
        self.state = State::Paused;
        self.pos = at;
        self.dirty = true;
    }
    pub fn set_volume(&mut self, v: u16) {
        self.volume = v.min(200);
        if self.volume > 0 {
            self.unmute = self.volume
        }
        self.audio.volume(self.volume);
        self.dirty = true
    }
    pub fn poll_audio(&mut self) {
        let now = Instant::now();
        if self.jump_at.is_some_and(|d| now >= d) {
            self.apply_seek()
        }
        if self.release_at.is_some_and(|d| now >= d) {
            self.release_at = None;
            if self.state == State::Paused {
                self.audio.release()
            }
        }
        if let Some(rx) = &self.details_rx {
            match rx.try_recv() {
                Ok(details) => {
                    self.details = details;
                    self.details_rx = None;
                    self.dirty = true
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.details_rx = None;
                    self.details = Details::default();
                    self.dirty = true;
                }
                _ => {}
            }
        }
        if let Some(result) = self.audio.poll() {
            if let Some(req) = self.pending.take() {
                match result.and_then(|src| self.audio.commit(src, req.at, self.volume)) {
                    Ok((rate, len)) => self.commit_request(req, rate, len),
                    Err(e) => {
                        if self.state == State::Playing && self.audio.finished() {
                            self.finish()
                        }
                        if req.why == Intent::Next {
                            self.failed_next = Some(req.id);
                            if self.forced == Some(req.id) {
                                self.forced = None
                            }
                            if self.play_mode == PlayMode::Shuffle {
                                self.shuffled = self
                                    .queue
                                    .iter()
                                    .copied()
                                    .find(|&id| Some(id) != self.current && id != req.id);
                            }
                        }
                        self.status(format!("播放失败  {}  ·  {e}", self.songs[req.id].title));
                    }
                }
            }
        }
        if self.state == State::Playing {
            if self.audio.finished() {
                if self.pending.is_none() && self.preview.is_none() {
                    self.next(true)
                }
            } else {
                let old = self.pos;
                self.pos = self.audio.position();
                if self.seek_target().is_none() {
                    let lyrics = &self.details.lyrics;
                    let column = |d: Duration| {
                        d.as_millis() * self.width as u128 / self.duration.as_millis().max(1)
                    };
                    if old.as_secs() != self.pos.as_secs()
                        || (self.following_lyrics()
                            && (lyrics.cue(old) != lyrics.cue(self.pos)
                                || self.lyric_motion(old) != self.lyric_motion(self.pos)))
                        || (!self.duration.is_zero() && column(old) != column(self.pos))
                    {
                        self.dirty = true
                    }
                }
            }
        }
    }
}
