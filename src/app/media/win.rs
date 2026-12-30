//! One WinRT session on a private thread. The console window may belong to
//! Windows Terminal, so GetForWindow needs a top-level HWND owned by us.
use super::{from_ticks, handle, ticks, App, Command, Stamp, State};
use image::RgbImage;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::{
    core::{factory, w, Error, Result, HSTRING},
    Foundation::{EventRegistrationToken, TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus as Status, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls as Smtc, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
        SystemMediaTransportControlsTimelineProperties as Timeline,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RoInitialize, RoUninitialize,
            RO_INIT_MULTITHREADED,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, TranslateMessage, MSG,
            PM_REMOVE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
};

#[cfg_attr(test, derive(Clone))]
struct Frame {
    key: Stamp,
    title: String,
    artist: String,
    album: String,
    cover: Option<Arc<RgbImage>>,
    pos: Duration,
}

enum Event {
    Input(Command),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Controls {
    worker: Option<Worker>,
    disabled: bool,
}
impl Controls {
    pub(crate) fn active(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| worker.last.is_some())
    }

    pub(crate) fn sync(&mut self, app: &mut App) {
        // Start lazily, but keep the same HWND, callbacks and WinRT session
        // when a library switch temporarily clears the current song.
        if self.disabled || (self.worker.is_none() && app.current.is_none()) {
            return;
        }
        if self.worker.is_none() {
            match Worker::start() {
                Ok(worker) => self.worker = Some(worker),
                Err(e) => {
                    self.disabled = true;
                    app.status(format!("无法启动 SMTC  ·  {e}"));
                    return;
                }
            }
        }
        let Some(worker) = self.worker.as_mut() else {
            return;
        };
        while let Ok(event) = worker.events.try_recv() {
            match event {
                Event::Input(input) => handle(app, input),
                Event::Failed(reason) => {
                    app.status(format!("SMTC 不可用，播放器仍可用  ·  {reason}"));
                    self.disabled = true;
                    self.worker = None;
                    return;
                }
            }
        }
        let key = Stamp::read(app);
        if worker.last == key {
            return;
        }
        let frame = key.map(|key| {
            let song = &app.songs[key.id];
            Frame {
                key,
                title: song.title.clone(),
                artist: song.artist.clone(),
                album: song.album.clone(),
                cover: if key.artwork {
                    app.details.art.clone()
                } else {
                    None
                },
                pos: app.pos.min(app.duration),
            }
        });
        if let Some(tx) = &worker.frames {
            match tx.try_send(frame) {
                Ok(()) => worker.last = key,
                // Don't block decoding or redraws on a slow Windows shell.
                // Retry with the latest state on the next UI iteration.
                Err(TrySendError::Full(_)) => {}
                Err(TrySendError::Disconnected(_)) => {
                    self.disabled = true;
                    self.worker = None;
                    app.status("SMTC 已断开，播放器仍可用");
                }
            }
        }
    }
}

struct Worker {
    frames: Option<SyncSender<Option<Frame>>>,
    events: Receiver<Event>,
    last: Option<Stamp>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    fn start() -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let (send, events) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("rplayer-smtc".into())
            .spawn(move || {
                if let Err(e) = run(rx, send.clone()) {
                    let _ = send.send(Event::Failed(format!("0x{:08X}", e.code().0)));
                }
            })?;
        Ok(Self {
            frames: Some(tx),
            events,
            last: None,
            thread: Some(thread),
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.frames.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: instantiated only after RoInitialize succeeds on this thread.
        unsafe { RoUninitialize() }
    }
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the worker is the only owner and destroys its own window.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn with_session<T>(
    events: Sender<Event>,
    body: impl FnOnce(&mut Session) -> Result<T>,
) -> Result<T> {
    // SAFETY: this fresh thread owns the apartment, HWND and message pump.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _apartment = Apartment;
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("RPlayer"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
    };
    if hwnd.0 == 0 {
        return Err(Error::from_win32());
    }
    let window = Window(hwnd);
    let interop = factory::<Smtc, ISystemMediaTransportControlsInterop>()?;
    let smtc: Smtc = unsafe { interop.GetForWindow(window.0)? };
    let mut session = Session::new(smtc, events)?;
    body(&mut session)
}

fn run(frames: Receiver<Option<Frame>>, events: Sender<Event>) -> Result<()> {
    with_session(events, |session| {
        loop {
            // Service window messages even when playback is paused. WinRT events
            // can also arrive on other threads and only enqueue immutable inputs.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            match frames.recv_timeout(Duration::from_millis(125)) {
                Ok(Some(frame)) => session.publish(frame)?,
                Ok(None) => session.idle()?,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        Ok(())
    })
}

struct Session {
    smtc: Smtc,
    pressed: EventRegistrationToken,
    seek: Option<EventRegistrationToken>,
    epoch: Arc<AtomicU64>,
    last: Option<Stamp>,
    thumbnail: Option<RandomAccessStreamReference>,
}
impl Session {
    fn new(smtc: Smtc, events: Sender<Event>) -> Result<Self> {
        let inputs = events.clone();
        let pressed =
            smtc.ButtonPressed(&TypedEventHandler::<Smtc, Pressed>::new(move |_, args| {
                if let Some(args) = args {
                    let command = match args.Button()? {
                        Button::Play => Command::Play,
                        Button::Pause => Command::Pause,
                        Button::Next => Command::Next,
                        Button::Previous => Command::Previous,
                        Button::Stop => Command::Stop,
                        _ => return Ok(()),
                    };
                    let _ = inputs.send(Event::Input(command));
                }
                Ok(())
            }))?;
        let epoch = Arc::new(AtomicU64::new(0));
        let active = epoch.clone();
        let seek = smtc
            .PlaybackPositionChangeRequested(&TypedEventHandler::<
                Smtc,
                PlaybackPositionChangeRequestedEventArgs,
            >::new(move |_, args| {
                if let Some(args) = args {
                    let epoch = active.load(Ordering::Acquire);
                    let at = from_ticks(args.RequestedPlaybackPosition()?.Duration);
                    let _ = events.send(Event::Input(Command::Seek { epoch, at }));
                }
                Ok(())
            }))
            .ok();
        Ok(Self {
            smtc,
            pressed,
            seek,
            epoch,
            last: None,
            thumbnail: None,
        })
    }
    fn transport(&self, enabled: bool) -> Result<()> {
        self.smtc.SetIsPlayEnabled(enabled)?;
        self.smtc.SetIsPauseEnabled(enabled)?;
        self.smtc.SetIsStopEnabled(enabled)?;
        self.smtc.SetIsPreviousEnabled(enabled)
    }
    fn idle(&mut self) -> Result<()> {
        self.epoch.store(u64::MAX, Ordering::Release);
        self.smtc.SetPlaybackStatus(Status::Stopped)?;
        self.transport(false)?;
        self.smtc.SetIsNextEnabled(false)?;
        let update = self.smtc.DisplayUpdater()?;
        update.ClearAll()?;
        update.SetType(MediaPlaybackType::Music)?;
        update
            .MusicProperties()?
            .SetTitle(&HSTRING::from("RPlayer"))?;
        update.Update()?;
        self.thumbnail = None;
        self.last = None;
        let _ = self.timeline(Duration::ZERO, Duration::ZERO);
        Ok(())
    }

    fn publish(&mut self, frame: Frame) -> Result<()> {
        let key = frame.key;
        let changed = self
            .last
            .is_none_or(|s| s.epoch != key.epoch || s.id != key.id);
        if self.last.is_none() {
            self.transport(true)?;
            if !self.smtc.IsEnabled()? {
                self.smtc.SetIsEnabled(true)?;
            }
            let _ = self.smtc.SetPlaybackRate(1.0);
        }
        if self.last.is_none_or(|s| s.next != key.next) {
            self.smtc.SetIsNextEnabled(key.next)?;
        }
        if changed || self.last.is_none_or(|s| s.artwork != key.artwork) {
            let update = self.smtc.DisplayUpdater()?;
            update.ClearAll()?;
            update.SetType(MediaPlaybackType::Music)?;
            let fields = update.MusicProperties()?;
            fields.SetTitle(&HSTRING::from(&frame.title))?;
            fields.SetArtist(&HSTRING::from(&frame.artist))?;
            let _ = fields.SetAlbumTitle(&HSTRING::from(&frame.album));
            // The real cover, never the terminal fallback. ClearAll also
            // clears the last track's thumbnail before asynchronous loading.
            self.thumbnail = frame.cover.as_deref().and_then(thumbnail);
            if let Some(reference) = &self.thumbnail {
                let _ = update.SetThumbnail(reference);
            }
            update.Update()?;
            self.epoch.store(key.epoch, Ordering::Release);
        }
        if changed || self.last.is_none_or(|s| s.state != key.state) {
            self.smtc.SetPlaybackStatus(match key.state {
                State::Playing => Status::Playing,
                State::Paused => Status::Paused,
                State::Ended => Status::Stopped,
                State::Idle => Status::Closed,
            })?;
        }
        // A Windows version without timeline support can still run buttons.
        let _ = self.timeline(frame.pos, key.duration);
        self.last = Some(key);
        Ok(())
    }

    fn timeline(&self, pos: Duration, len: Duration) -> Result<()> {
        let line = Timeline::new()?;
        let zero = TimeSpan { Duration: 0 };
        let end = TimeSpan {
            Duration: ticks(len),
        };
        line.SetStartTime(zero)?;
        line.SetMinSeekTime(zero)?;
        line.SetEndTime(end)?;
        line.SetMaxSeekTime(end)?;
        line.SetPosition(TimeSpan {
            Duration: ticks(pos),
        })?;
        self.smtc.UpdateTimelineProperties(&line)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.smtc.RemoveButtonPressed(self.pressed);
        if let Some(token) = self.seek {
            let _ = self.smtc.RemovePlaybackPositionChangeRequested(token);
        }
        let _ = self.smtc.SetPlaybackStatus(Status::Closed);
        let _ = self.smtc.SetIsEnabled(false);
        if let Ok(updater) = self.smtc.DisplayUpdater() {
            let _ = updater.ClearAll();
            let _ = updater.Update();
        }
    }
}

fn thumbnail(art: &RgbImage) -> Option<RandomAccessStreamReference> {
    // No disk cache or temp file to clean up. Only encode on cover changes.
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(art)
        .ok()?;
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0).ok()?).ok()?;
    writer.WriteBytes(&jpeg).ok()?;
    writer.StoreAsync().ok()?.get().ok()?;
    writer.DetachStream().ok()?;
    stream.Seek(0).ok()?;
    RandomAccessStreamReference::CreateFromStream(&stream).ok()
}

/// Run explicitly on an interactive Windows desktop. This opens our own
/// session, checks its properties, then unregisters it without playing audio.
#[test]
#[ignore = "requires an interactive Windows desktop with SMTC"]
fn windows_smtc_session_smoke() -> Result<()> {
    let (tx, _rx) = mpsc::channel();
    with_session(tx, |session| {
        let mut frame = Frame {
            key: Stamp {
                id: 0,
                epoch: 1,
                state: State::Paused,
                position: Duration::from_secs(20),
                duration: Duration::from_secs(80),
                next: true,
                artwork: true,
            },
            title: "RPlayer 测试".into(),
            artist: "SMTC".into(),
            album: "本地测试".into(),
            cover: Some(Arc::new(RgbImage::new(64, 64))),
            pos: Duration::from_secs(20),
        };
        session.publish(frame.clone())?;
        assert!(session.smtc.IsEnabled()? && session.smtc.IsPlayEnabled()?);
        assert_eq!(session.smtc.PlaybackStatus()?, Status::Paused);
        let update = session.smtc.DisplayUpdater()?;
        assert_eq!(
            update.MusicProperties()?.Title()?.to_string_lossy(),
            frame.title
        );
        assert_eq!(
            update.MusicProperties()?.Artist()?.to_string_lossy(),
            frame.artist
        );
        assert!(update.Thumbnail().is_ok());
        assert!(session.seek.is_some());
        session.timeline(frame.pos, frame.key.duration)?;
        // The old and new tracks must use the same enabled session.
        session.idle()?;
        assert!(session.smtc.IsEnabled()?);
        assert!(!session.smtc.IsPlayEnabled()?);
        assert_eq!(session.smtc.PlaybackStatus()?, Status::Stopped);
        assert!(session.thumbnail.is_none());
        frame.key.epoch += 1;
        frame.key.next = false;
        frame.key.artwork = false;
        frame.key.state = State::Playing;
        frame.cover = None;
        frame.title = "第二首".into();
        session.publish(frame)?;
        assert!(session.smtc.IsEnabled()? && session.smtc.IsPlayEnabled()?);
        assert!(!session.smtc.IsNextEnabled()?);
        assert_eq!(session.smtc.PlaybackStatus()?, Status::Playing);
        assert_eq!(
            update.MusicProperties()?.Title()?.to_string_lossy(),
            "第二首"
        );
        assert!(session.thumbnail.is_none());
        Ok(())
    })
}
