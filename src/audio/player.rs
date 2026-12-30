use super::SeekableSource;
use anyhow::{anyhow, Result};
use rodio::{OutputStream, OutputStreamHandle, Sink, Source};
use std::{sync::mpsc, time::Duration};

/// The output stream stays on its owner thread. Preparation is serialized,
/// coalescing queued commands and discarding results with an obsolete ticket.
struct Job {
    ticket: u64,
    path: String,
    to: Duration,
}
type Reply = (u64, Result<SeekableSource>);
#[derive(Default)]
pub struct AudioPlayer {
    stream: Option<(OutputStream, OutputStreamHandle)>,
    sink: Option<Sink>,
    offset: Duration,
    worker: Option<(mpsc::Sender<Job>, mpsc::Receiver<Reply>)>,
    ticket: u64,
}
impl AudioPlayer {
    fn worker() -> (mpsc::Sender<Job>, mpsc::Receiver<Reply>) {
        let (tx, rx) = mpsc::channel::<Job>();
        let (done, out) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(mut job) = rx.recv() {
                while let Ok(next) = rx.try_recv() {
                    job = next
                }
                let result = std::panic::catch_unwind(|| SeekableSource::open(&job.path, job.to))
                    .unwrap_or_else(|_| Err(anyhow!("解码器无法打开这首歌曲")));
                if done.send((job.ticket, result)).is_err() {
                    break;
                }
            }
        });
        (tx, out)
    }
    pub fn prepare(&mut self, path: String, to: Duration) {
        self.invalidate();
        let job = Job {
            ticket: self.ticket,
            path,
            to,
        };
        let worker = self.worker.get_or_insert_with(Self::worker);
        if let Err(e) = worker.0.send(job) {
            *worker = Self::worker();
            let _ = worker.0.send(e.0);
        }
    }
    pub fn invalidate(&mut self) {
        self.ticket = self.ticket.wrapping_add(1);
        if let Some((_, rx)) = &self.worker {
            while rx.try_recv().is_ok() {}
        }
    }
    pub fn poll(&mut self) -> Option<Result<SeekableSource>> {
        let rx = &self.worker.as_ref()?.1;
        loop {
            match rx.try_recv() {
                Ok((id, res)) if self.ticket == id => return Some(res),
                Ok(_) => continue,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => {
                    self.worker = None;
                    return Some(Err(anyhow!("解码任务中断")));
                }
            }
        }
    }
    pub fn commit(
        &mut self,
        src: SeekableSource,
        at: Duration,
        vol: u16,
    ) -> Result<(u32, Option<Duration>)> {
        let info = (src.sample_rate(), src.total_duration());
        if self.stream.is_none() {
            self.stream = Some(OutputStream::try_default()?)
        }
        let next = Sink::try_new(&self.stream.as_ref().unwrap().1)?;
        next.set_volume(vol as f32 / 100.);
        if let Some(old) = self.sink.take() {
            old.stop()
        }
        self.offset = at;
        next.append(src);
        self.sink = Some(next);
        Ok(info)
    }
    pub fn position(&self) -> Duration {
        self.sink
            .as_ref()
            .map_or(self.offset, |s| self.offset.saturating_add(s.get_pos()))
    }
    pub fn volume(&self, pct: u16) {
        if let Some(s) = &self.sink {
            s.set_volume(pct as f32 / 100.)
        }
    }
    pub fn pause(&self) {
        if let Some(s) = &self.sink {
            s.pause()
        }
    }
    pub fn resume(&self) -> bool {
        if let Some(s) = self.sink.as_ref().filter(|s| !s.empty()) {
            s.play();
            true
        } else {
            false
        }
    }
    pub fn finished(&self) -> bool {
        self.sink.as_ref().is_none_or(Sink::empty)
    }
    pub fn release(&mut self) {
        if let Some(s) = self.sink.take() {
            s.stop()
        }
        self.stream = None;
        self.offset = Duration::ZERO
    }
    pub fn stop(&mut self) {
        self.invalidate();
        self.release();
        self.worker = None
    }
}
impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stop()
    }
}
