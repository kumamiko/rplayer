use anyhow::{ensure, Context, Result};
use rodio::Source;
use std::{fs::File, path::Path, time::Duration};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{Decoder, CODEC_TYPE_NULL},
    errors::Error,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo},
    io::MediaSourceStream,
    probe::Hint,
    units::TimeBase,
};
use symphonia::default::{get_codecs, get_probe};

/// The same f32 path handles the initial start, restored tracks and seeks.
/// Decode at least one frame before publishing it, so a failed open cannot
/// displace the old sink. Capacity is reused across packets.
pub struct SeekableSource {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    buf: Option<SampleBuffer<f32>>,
    index: usize,
    rate: u32,
    channels: u16,
    duration: Option<Duration>,
}
impl SeekableSource {
    pub fn open(path: &str, pos: Duration) -> Result<Self> {
        let mut hint = Hint::new();
        if let Some(ext) = Path::new(path).extension().and_then(|s| s.to_str()) {
            hint.with_extension(ext);
        }
        let input = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
        let format = FormatOptions {
            enable_gapless: true,
            ..Default::default()
        };
        let mut reader = get_probe()
            .format(&hint, input, &format, &Default::default())?
            .format;
        let (track, mut decoder, tb, duration) = reader
            .tracks()
            .iter()
            .find_map(|t| {
                let p = &t.codec_params;
                if p.codec == CODEC_TYPE_NULL {
                    return None;
                }
                let decoder = get_codecs().make(p, &Default::default()).ok()?;
                let time = p.time_base.or_else(|| {
                    p.sample_rate
                        .filter(|r| *r > 0)
                        .map(|r| TimeBase::new(1, r))
                });
                Some((
                    t.id,
                    decoder,
                    time,
                    time.zip(p.n_frames)
                        .map(|(b, n)| Duration::from(b.calc_time(n))),
                ))
            })
            .context("没有可解码的音轨")?;
        let mut skip = Duration::ZERO;
        if !pos.is_zero() {
            let r = reader.seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: pos.into(),
                    track_id: Some(track),
                },
            )?;
            if let Some(base) = tb {
                skip = base
                    .calc_time(r.required_ts.saturating_sub(r.actual_ts))
                    .into()
            }
            decoder.reset();
        }
        let mut s = Self {
            reader,
            decoder,
            track,
            buf: None,
            index: 0,
            rate: 0,
            channels: 0,
            duration,
        };
        ensure!(s.packet(), "音频为空或首帧解码失败");
        let mut frames = (skip.as_secs_f64() * s.rate as f64).round() as usize;
        while frames > 0 {
            let n = s.buf.as_ref().unwrap().len() / s.channels as usize;
            if frames < n {
                s.index = frames * s.channels as usize;
                break;
            }
            frames -= n;
            ensure!(s.packet(), "已到达音频末尾");
        }
        Ok(s)
    }
    fn packet(&mut self) -> bool {
        let mut retries = 0;
        loop {
            let pkt = match self.reader.next_packet() {
                Ok(p) => p,
                Err(_) => return false,
            };
            if pkt.track_id() != self.track {
                continue;
            }
            let d = match self.decoder.decode(&pkt) {
                Ok(a) => a,
                Err(Error::DecodeError(_) | Error::IoError(_) | Error::ResetRequired)
                    if retries < 5 =>
                {
                    retries += 1;
                    self.decoder.reset();
                    continue;
                }
                Err(_) => return false,
            };
            let spec = *d.spec();
            let ch = spec.channels.count();
            if ch == 0 || spec.rate == 0 {
                return false;
            }
            if self.rate != 0 && (self.rate != spec.rate || self.channels != ch as u16) {
                return false;
            }
            self.rate = spec.rate;
            self.channels = ch as u16;
            if d.frames() == 0 {
                continue;
            }
            if self
                .buf
                .as_ref()
                .is_none_or(|b| b.capacity() < d.frames().saturating_mul(ch))
            {
                self.buf = Some(SampleBuffer::new(d.capacity() as u64, spec))
            }
            self.buf.as_mut().unwrap().copy_interleaved_ref(d);
            self.index = 0;
            return true;
        }
    }
}
impl Iterator for SeekableSource {
    type Item = f32;
    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self.index == self.buf.as_ref()?.len() && !self.packet() {
            return None;
        }
        let v = self.buf.as_ref()?.samples()[self.index];
        self.index += 1;
        Some(v)
    }
}
impl Source for SeekableSource {
    fn channels(&self) -> u16 {
        self.channels
    }
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_stereo_seek_preserves_channels_and_duration() {
        // One second of zeros and a single pair of markers, no device needed.
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("验证.wav");
        let mut data = b"RIFF".to_vec();
        data.extend(32036u32.to_le_bytes());
        data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        data.extend(8000u32.to_le_bytes());
        data.extend(32000u32.to_le_bytes());
        data.extend(b"\x04\0\x10\0data");
        data.extend(32000u32.to_le_bytes());
        data.resize(32044, 0);
        data[16044..16048].copy_from_slice(&[0, 64, 0, 192]);
        std::fs::write(&path, data).unwrap();
        let open = |t| SeekableSource::open(path.to_str().unwrap(), t).unwrap();
        let mut entire = open(Duration::ZERO);
        assert_eq!(entire.sample_rate(), 8000);
        assert_eq!(entire.channels(), 2);
        assert_eq!(entire.total_duration(), Some(Duration::from_secs(1)));
        assert_eq!(entire.nth(8000), Some(0.5));
        assert_eq!(entire.next(), Some(-0.5));
        assert_eq!(entire.count(), 7998);
        let mut tail = open(Duration::from_millis(500));
        assert_eq!(tail.next(), Some(0.5));
        assert_eq!(tail.next(), Some(-0.5));
        assert_eq!(tail.count(), 7998);
    }
    #[test]
    fn invalid_file_is_rejected_before_playback() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        assert!(SeekableSource::open(tmp.path().to_str().unwrap(), Duration::ZERO).is_err())
    }
    #[test]
    #[ignore = "additional codec check, requires FFmpeg"]
    fn decode_format_matrix() {
        let dir = tempfile::tempdir().unwrap();
        let mut failures = vec![];
        for ext in ["wav", "mp3", "flac", "ogg", "aac", "m4a", "aiff"] {
            let file = dir.path().join(format!("silent.{ext}"));
            assert!(std::process::Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc=channel_layout=stereo:sample_rate=44100",
                    "-t",
                    "4"
                ])
                .arg(&file)
                .status()
                .unwrap()
                .success());
            for ms in [0, 1200, 3300] {
                let at = Duration::from_millis(ms);
                match SeekableSource::open(file.to_str().unwrap(), at) {
                    Err(e) => {
                        println!("{ext}  {ms} ms  {e}");
                        failures.push((ext, ms))
                    }
                    Ok(src) => {
                        let seconds = src.sample_rate() as f64 * src.channels() as f64;
                        let len = src.total_duration();
                        let decoded = src.count() as f64 / seconds;
                        println!("{ext}  {ms} ms  length {len:?}  decoded {decoded:.3} seconds");
                        if (decoded + at.as_secs_f64() - 4.).abs() > 0.14 {
                            failures.push((ext, ms))
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}")
    }
}
