use super::{App, Mode, State, View};
use crate::lyrics::LyricsLine;
use serde::{Deserialize, Serialize};
use std::{
    ops::Bound::{Excluded, Unbounded},
    time::{Duration, Instant},
};

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricEffects {
    #[default]
    Full,
    Fade,
    Off,
}
impl LyricEffects {
    pub fn next(self) -> Self {
        match self {
            Self::Full => Self::Fade,
            Self::Fade => Self::Off,
            Self::Off => Self::Full,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "流光",
            Self::Fade => "渐变",
            Self::Off => "静态",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Full => "景深 + 渐变 + 流光",
            Self::Fade => "景深 + 渐变",
            Self::Off => "静态高亮",
        }
    }
}

// This is both a render key and the animation state. It uses media time only.
// A value of +/-500 means that adjacent lines share the emphasis equally.
// Quantization avoids extra redraws from mouse movement during playback.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LyricMotion {
    pub shift: i16,
    pub shine: Option<u16>,
}
const FADE_MS: u128 = 300;
const FADE_TICK: u128 = 33;
const SHINE_TICK: u128 = 85;
const MAX_SWEEP_MS: u128 = 7500;

// Pin a lyric timestamp, never a relative offset from the advancing player.
// Expiry uses the UI clock so it works even while playback is paused.
const BROWSE_IDLE: Duration = Duration::from_secs(5);
#[derive(Clone, Copy)]
pub(crate) struct LyricBrowse {
    pub anchor: Duration,
    pub until: Instant,
}
impl App {
    pub(crate) fn browse_lyrics(&mut self, down: bool, now: Instant) {
        if self.preview.is_some() {
            return;
        }
        let from = self
            .lyric_browse
            .filter(|b| b.until > now)
            .map_or_else(|| self.shown_pos(), |b| b.anchor);
        if let Some(anchor) = self.details.lyrics.browse_step(from, down) {
            self.dirty |= self.lyric_browse.map(|b| b.anchor) != Some(anchor);
            self.lyric_browse = Some(LyricBrowse {
                anchor,
                until: now + BROWSE_IDLE,
            });
        }
    }
    pub(super) fn expire_lyric_browse(&mut self, now: Instant) {
        if self.lyric_browse.is_some_and(|b| now >= b.until) {
            self.lyric_browse = None;
            self.dirty = true;
        }
    }
    pub(super) fn following_lyrics(&self) -> bool {
        self.lyric_browse.is_none() && self.lyrics_visible()
    }
    pub(crate) fn lyrics_visible(&self) -> bool {
        if self.mode == Mode::Focus {
            return self.width >= 36 && self.height >= 10;
        }
        self.width >= 36
            && !self.modal()
            && if self.view == View::Lyrics {
                self.height >= 14
            } else {
                self.config.sidebar && self.height >= 20
            }
    }
    pub fn lyric_motion(&self, pos: Duration) -> LyricMotion {
        let still = LyricMotion::default();
        let style = self.config.lyric_effects;
        if self.state != State::Playing
            || style == LyricEffects::Off
            || self.no_color
            || !self.following_lyrics()
            || self.seek_target().is_some()
            || self.details.lyrics.is_empty()
        {
            return still;
        }
        let lm = &self.details.lyrics;
        let Some(line) = lm.current(pos) else {
            return still;
        };
        let start = line.time();
        let next = lm
            .lyrics
            .range((Excluded(start), Unbounded))
            .next()
            .map(|(t, _)| *t);
        let stop = next.unwrap_or(self.duration);
        let elapsed = pos.saturating_sub(start).as_millis();
        let span = if stop > start {
            (stop - start).as_millis()
        } else {
            MAX_SWEEP_MS + FADE_MS
        };
        // A new timestamp always wins, even for rapid or nearly coincident lines.
        if span < 120 || elapsed >= span {
            return still;
        }
        let edge = FADE_MS.min(span / 3);
        let left = span - elapsed;
        let phase = |ms: u128| -> i16 {
            let t = ((ms / FADE_TICK) * FADE_TICK) as f32 / edge as f32;
            ((1.0 - t * t * (3.0 - 2.0 * t)) * 500.0).round() as i16
        };
        if elapsed < edge {
            return LyricMotion {
                shift: -phase(elapsed),
                shine: None,
            };
        }
        if next.is_some() && left < edge {
            return LyricMotion {
                shift: phase(left),
                shine: None,
            };
        }

        // One restrained sweep for ordinary LRC. Never substitute a simulated
        // timing for actual enhanced LRC words, or loop over a long interlude.
        if style == LyricEffects::Full
            && span >= 950
            && matches!(line,LyricsLine::Plain{text,..} if text.first().is_some_and(|s|s.chars().take(2).count()==2))
        {
            let len = (span - 2 * edge).min(MAX_SWEEP_MS);
            let travel = elapsed - edge;
            if travel < len {
                let step = (travel / SHINE_TICK) * SHINE_TICK;
                return LyricMotion {
                    shift: 0,
                    shine: Some((step * 1000 / len) as u16),
                };
            }
        }
        still
    }

    pub fn playback_poll_delay(&self) -> Duration {
        let frame = self.lyric_motion(self.pos);
        let timed = self.following_lyrics()
            && matches!(
                self.details.lyrics.current(self.pos),
                Some(LyricsLine::Timed { .. })
            );
        let ms = if frame.shift != 0 {
            FADE_TICK as u64
        } else if timed {
            48
        } else if frame.shine.is_some() {
            SHINE_TICK as u64
        } else {
            115
        };
        Duration::from_millis(ms)
    }
}
