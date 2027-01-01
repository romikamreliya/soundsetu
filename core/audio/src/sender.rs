//! From a microphone (or system sound) to audio packets.

use std::{
    f64::consts::TAU,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use soundsetu_protocol::{AudioPacket, Quality, SAMPLE_RATE};

use crate::{
    codec::Encoder,
    device::{self, Input},
    playout::Peak,
    resample::Resampler,
};

/// Silence is sent when system sound gives nothing for this long, which happens when no app
/// plays anything. The other side then keeps its timing and never has to start again.
/// Microphones never stop, but phones may deliver their sound in lumps, so this is not for them.
const QUIET: Duration = Duration::from_millis(30);
/// Usual time between two blocks of a device.
const BLOCK: Duration = Duration::from_millis(10);

/// What to send.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Device(Input),
    /// For tests. `level` 1.0 is as loud as possible.
    Tone {
        hz: f64,
        level: f64,
    },
}

/// Cuts samples into frames, encodes and numbers them.
struct Packer {
    stream_id: u8,
    encoder: Encoder,
    resampler: Resampler,
    rate: u32,
    mono: bool,
    pcm: Vec<f32>,
    payload: Vec<u8>,
    packet: Vec<u8>,
    sequence: u32,
    timestamp: u32,
    /// Sound up to this moment has been handled.
    until: Instant,
    /// The device gives nothing at the moment.
    quiet: bool,
    peak: Arc<Peak>,
}

impl Packer {
    fn new(quality: Quality, stream_id: u8, rate: u32, now: Instant) -> Result<Self> {
        Ok(Self {
            stream_id,
            encoder: Encoder::new(quality)?,
            resampler: Resampler::new(rate as f64 / SAMPLE_RATE as f64),
            rate,
            mono: quality.format().channels == 1,
            pcm: Vec::with_capacity(4096),
            payload: Vec::with_capacity(AudioPacket::MAX_PAYLOAD),
            packet: Vec::with_capacity(AudioPacket::MAX_PAYLOAD + AudioPacket::HEADER),
            sequence: 0,
            timestamp: 0,
            until: now,
            quiet: false,
            peak: Arc::default(),
        })
    }

    /// Sound that was just recorded.
    fn add(&mut self, sound: &[[f32; 2]], now: Instant, emit: &mut dyn FnMut(&[u8])) {
        let length = Duration::from_secs_f64(sound.len() as f64 / self.rate as f64);
        if self.quiet {
            self.silence(now.saturating_duration_since(self.until + length), emit);
        }
        self.pack(sound.iter().copied(), emit);
        self.until = now;
        self.quiet = false;
    }

    /// Nothing was recorded lately.
    fn idle(&mut self, now: Instant, emit: &mut dyn FnMut(&[u8])) {
        let gap = now.saturating_duration_since(self.until);
        if gap > QUIET || (self.quiet && gap > BLOCK) {
            self.quiet = true;
            self.silence(gap - BLOCK, emit);
        }
    }

    fn silence(&mut self, length: Duration, emit: &mut dyn FnMut(&[u8])) {
        let samples = (length.as_secs_f64() * self.rate as f64) as usize;
        // exactly what is sent, or the rounding would add up to a slow clock
        self.until += Duration::from_secs_f64(samples as f64 / self.rate as f64);
        // after a long sleep of the device there is no point in sending all of it
        let samples = samples.min(self.rate as usize);
        self.pack(std::iter::repeat_n([0.0; 2], samples), emit);
    }

    fn pack(&mut self, sound: impl Iterator<Item = [f32; 2]>, emit: &mut dyn FnMut(&[u8])) {
        let mut sound = sound;
        while let Some([left, right]) = self.resampler.next(|| sound.next()) {
            if self.mono {
                self.pcm.push((left + right) / 2.0);
            } else {
                self.pcm.extend([left, right]);
            }
            if self.pcm.len() == self.encoder.samples() {
                self.finish(emit);
            }
        }
    }

    fn finish(&mut self, emit: &mut dyn FnMut(&[u8])) {
        self.peak
            .add(self.pcm.iter().fold(0.0, |loudest, s| s.abs().max(loudest)));
        if self.encoder.encode(&self.pcm, &mut self.payload).is_ok() {
            AudioPacket {
                stream_id: self.stream_id,
                sequence: self.sequence,
                timestamp: self.timestamp,
                payload: &self.payload,
            }
            .encode_into(&mut self.packet);
            emit(&self.packet);
        }
        self.sequence = self.sequence.wrapping_add(1);
        let frame = self.pcm.len() / if self.mono { 1 } else { 2 };
        self.timestamp = self.timestamp.wrapping_add(frame as u32);
        self.pcm.clear();
    }
}

/// A running sender. Dropping it stops the recording.
pub struct Sender {
    stop: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    /// What is recorded.
    pub peak: Arc<Peak>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Sender {
    /// Record and give every finished packet to `emit`, on a thread of its own.
    pub fn start(
        source: Source,
        quality: Quality,
        stream_id: u8,
        emit: impl FnMut(&[u8]) + Send + 'static,
    ) -> Result<Self> {
        let job = Job {
            source,
            quality,
            stream_id,
            stop: Arc::default(),
            failed: Arc::default(),
            peak: Arc::default(),
        };
        let (stop, failed, peak) = (job.stop.clone(), job.failed.clone(), job.peak.clone());
        let (ready_tx, ready) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("soundsetu-send".into())
            .spawn(move || run(job, emit, &ready_tx))?;
        let sender = Self {
            stop,
            failed,
            peak,
            thread: Some(thread),
        };
        ready
            .recv()
            .map_err(|_| anyhow!("the recording thread stopped"))??;
        Ok(sender)
    }

    /// The microphone was unplugged or stopped working.
    pub fn failed(&self) -> bool {
        self.failed.load(Relaxed)
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

/// What the recording thread needs.
struct Job {
    source: Source,
    quality: Quality,
    stream_id: u8,
    stop: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    peak: Arc<Peak>,
}

fn run(job: Job, mut emit: impl FnMut(&[u8]), ready: &mpsc::Sender<Result<()>>) {
    let Job {
        source,
        quality,
        stream_id,
        stop,
        failed,
        peak,
    } = job;
    crate::urgent_thread();
    let stopped = || stop.load(Relaxed);
    match source {
        Source::Tone { hz, level } => {
            let start = Instant::now();
            let mut packer = match Packer::new(quality, stream_id, SAMPLE_RATE, start) {
                Ok(p) => p,
                Err(e) => return drop(ready.send(Err(e))),
            };
            packer.peak = peak;
            let _ = ready.send(Ok(()));
            let block = Duration::from_millis(5);
            for n in 1.. {
                if stopped() {
                    return;
                }
                thread::sleep((start + block * n).saturating_duration_since(Instant::now()));
                let samples = SAMPLE_RATE as u64 / 200;
                let first = (n as u64 - 1) * samples;
                let sound: Vec<_> = (first..first + samples)
                    .map(|i| {
                        let turns = (i as f64 * hz / SAMPLE_RATE as f64).fract();
                        [((turns * TAU).sin() * level) as f32; 2]
                    })
                    .collect();
                packer.pack(sound.into_iter(), &mut emit);
            }
        }
        Source::Device(input) => {
            let can_stop = matches!(input, Input::System(_));
            let me = thread::current();
            let opened = device::capture(&input, quality == Quality::Voice, move || me.unpark())
                .and_then(|(r, rx, rate)| {
                    Ok((
                        r,
                        rx,
                        Packer::new(quality, stream_id, rate, Instant::now())?,
                    ))
                });
            let (running, mut rx, mut packer) = match opened {
                Ok(all) => all,
                Err(e) => return drop(ready.send(Err(e))),
            };
            packer.peak = peak;
            let _ = ready.send(Ok(()));
            let mut sound = vec![[0.0; 2]; rx.buffer().capacity()];
            while !stopped() {
                if packer.quiet {
                    // more exact than park_timeout, so the silence flows evenly
                    thread::sleep(BLOCK / 2);
                } else {
                    thread::park_timeout(BLOCK);
                }
                let n = rx.pop_partial_slice(&mut sound).0.len();
                if n > 0 {
                    packer.add(&sound[..n], Instant::now(), &mut emit);
                } else if can_stop {
                    packer.idle(Instant::now(), &mut emit);
                }
                if running.failed() {
                    failed.store(true, Relaxed);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feed blocks as (time in ms, samples) and return the packet timestamps.
    fn pack(quality: Quality, rate: u32, blocks: &[(u64, usize)]) -> Vec<u32> {
        let start = Instant::now();
        let mut packer = Packer::new(quality, 7, rate, start).unwrap();
        let mut stamps = Vec::new();
        for &(ms, samples) in blocks {
            let now = start + Duration::from_millis(ms);
            let mut emit = |p: &[u8]| {
                let p = AudioPacket::decode(p).unwrap();
                assert_eq!((p.stream_id, p.sequence as usize), (7, stamps.len()));
                stamps.push(p.timestamp);
            };
            if samples > 0 {
                packer.add(&vec![[0.1; 2]; samples], now, &mut emit);
            } else {
                packer.idle(now, &mut emit);
            }
        }
        stamps
    }

    #[test]
    fn device_blocks_become_whole_frames() {
        for quality in Quality::ALL {
            let len = quality.format().frame_len();
            for rate in [44_100, 48_000, 96_000] {
                let block = rate as usize / 100;
                let blocks: Vec<_> = (1..=100).map(|i| (i * 10, block)).collect();
                let stamps = pack(quality, rate, &blocks);
                assert!(stamps.len().abs_diff(48_000 / len) <= 1, "{}", stamps.len());
                assert!(stamps.windows(2).all(|w| w[1] - w[0] == len as u32));
            }
        }
    }

    #[test]
    fn a_silent_device_still_sends_in_time() {
        let mut blocks: Vec<_> = (1..=10).map(|i| (i * 10, 480)).collect();
        blocks.extend((21..=1998).map(|i| (i * 5 + i % 3, 0)));
        blocks.push((10_000, 480));
        let stamps = pack(Quality::Balanced, 48_000, &blocks);
        // ten seconds of time give ten seconds of packets
        assert!(stamps.len().abs_diff(1000) <= 1, "{}", stamps.len());
    }

    #[test]
    fn uneven_wake_ups_add_no_silence() {
        // the same second of sound, delivered in lumps
        let mut blocks = Vec::new();
        for i in 1..=25 {
            blocks.extend([(i * 40, 64), (i * 40, 1856)]);
        }
        assert!(pack(Quality::Balanced, 48_000, &blocks).len() <= 100);
    }
}
