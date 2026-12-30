//! The audio worker and the application remain the only playback authority.
//! Windows event callbacks only enqueue commands. Test the state machine on any OS.
use super::{App, State};
use std::time::Duration;

#[cfg(windows)]
pub(super) mod win;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek { epoch: u64, at: Duration },
}

pub(super) fn handle(a: &mut App, cmd: Command) {
    if a.current.is_none() {
        return;
    }
    match cmd {
        Command::Play if a.state != State::Playing && a.pending.is_none() => a.toggle(),
        Command::Pause => {
            // A pause during an in-flight seek keeps its target. Cancel
            // other loads before pausing so they cannot restart playback.
            if a.pending_seek().is_none() {
                a.cancel_request();
            }
            a.cancel_drag();
            if a.state == State::Playing {
                a.toggle();
            }
        }
        Command::Stop => {
            a.cancel_request();
            a.cancel_drag();
            a.audio.stop();
            a.release_at = None;
            a.lyric_browse = None;
            a.state = State::Ended;
            a.pos = Duration::ZERO;
            a.dirty = true;
        }
        Command::Next => a.next(false),
        Command::Previous => a.previous(),
        Command::Seek { epoch, at } if epoch == a.media_epoch && !a.duration.is_zero() => {
            if a.pending.as_ref().is_some_and(|p| Some(p.id) != a.current) {
                return;
            }
            a.cancel_drag();
            a.preview_seek(at, false);
            a.apply_seek();
        }
        _ => {}
    }
}

// A clock tick is enough for regular playback. A skip, late cover, pause,
// queue change or paused seek must update immediately, independent of lyric FPS.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Stamp {
    epoch: u64,
    id: usize,
    state: State,
    position: Duration,
    duration: Duration,
    next: bool,
    artwork: bool,
}
impl Stamp {
    pub(super) fn read(a: &App) -> Option<Self> {
        let id = a.current?;
        let position = if a.state == State::Playing {
            Duration::from_secs(a.pos.as_secs())
        } else {
            a.pos
        };
        Some(Self {
            epoch: a.media_epoch,
            id,
            state: a.state,
            position,
            duration: a.duration,
            // Avoid an O(n) pending queue lookup on every lyric frame.
            next: a.pending.is_some() || a.upcoming(false).is_some(),
            // The terminal may be keeping the previous raster through a load.
            // It must never be sent as the next song's cover.
            artwork: a.details_rx.is_none() && a.details.art.is_some(),
        })
    }
}

pub(super) fn ticks(d: Duration) -> i64 {
    (d.as_nanos() / 100).min(i64::MAX as u128) as i64
}
pub(super) fn from_ticks(t: i64) -> Duration {
    let t = t.max(0) as u64;
    Duration::new(t / 10_000_000, ((t % 10_000_000) * 100) as u32)
}
