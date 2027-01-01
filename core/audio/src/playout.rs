//! From network packets to a steady flow of samples: ordering, hiding losses, choosing how much
//! to buffer, and following the sender's clock.
//!
//! The speaker's own clock drives everything: the audio callback calls [`Playout::fill`], which
//! picks up new packets, decodes what is due and adjusts itself. Nothing in it waits or
//! allocates.
//!
//! How it chooses the delay. For every packet we note its timestamp minus the number of samples
//! played when it arrived. If the network and both clocks were perfect this would never change.
//! Late packets lower it, and clock drift moves it slowly. Playing with `lead` (stream position
//! minus samples played) a little below the lowest recent value means almost every packet arrives
//! just in time, so the delay is as small as the network allows.
//!
//! Wi-Fi also stops completely now and then, often for 50 to 200 ms. The delay such a break needs
//! is given back slowly, so the next break is not heard, but it never grows past [`MAX_EXTRA`].
//!
//! Packets can only be picked up when the speaker asks for sound, so one callback of extra delay
//! is needed. Leaving it out seems to work until clock drift moves the arrivals past a callback.

use std::{
    sync::{
        atomic::{AtomicU32, Ordering::Relaxed},
        Arc,
    },
    time::Instant,
};

use anyhow::Result;
use rtrb::{Consumer, Producer, RingBuffer};
use soundsetu_protocol::{AudioPacket, StreamFormat};

use crate::{codec::Decoder, loudness::Loudness, resample::Resampler};

const MS: i64 = 48;
/// Packets remembered while they wait to be played. More than enough for one second.
const SLOTS: usize = 256;
/// Packets looked at when choosing the delay: 5 s of 10 ms frames.
const WINDOW: usize = 512;
/// This many of the latest packets in the window may miss their turn.
const IGNORED: usize = 1;
/// Extra time between a packet's arrival and its turn.
const SAFETY: i64 = 2 * MS;
/// More buffering at the start, until enough packets have been seen.
const START_EXTRA: i64 = 25 * MS;
/// If packets come this much too late, a missing frame is waited for instead of skipped.
const WAIT_ABOVE: i64 = 8 * MS;
/// How fast a delay that is no longer needed is given back: 1 ms per second.
const RELAX: f64 = 0.001;
/// Longest break to buffer for. Hearing the few longer ones is better than always being late.
const MAX_EXTRA: i64 = 150 * MS;
/// With more delay than this, skip ahead at once.
const SKIP_ABOVE: i64 = 100 * MS;
/// Largest speed change. 0.5% is too small to hear as a change of pitch.
const MAX_SPEED: f64 = 0.005;
/// Start again if nothing could be played for this long.
const GIVE_UP: i64 = 500 * MS;

struct Packet {
    arrived: Instant,
    sequence: u32,
    timestamp: u32,
    len: u16,
    data: [u8; AudioPacket::MAX_PAYLOAD],
}

/// The network side of a [`Playout`].
pub struct PacketSink(Producer<Packet>);

impl PacketSink {
    /// Hand over a packet. If the speaker has stopped asking for sound, it is dropped.
    pub fn push(&mut self, p: AudioPacket, arrived: Instant) {
        let mut data = [0; AudioPacket::MAX_PAYLOAD];
        let Some(room) = data.get_mut(..p.payload.len()) else {
            return;
        };
        room.copy_from_slice(p.payload);
        let _ = self.0.push(Packet {
            arrived,
            sequence: p.sequence,
            timestamp: p.timestamp,
            len: p.payload.len() as u16,
            data,
        });
    }

    /// The playout is gone.
    pub fn is_closed(&self) -> bool {
        self.0.is_abandoned()
    }
}

/// The loudest sample since somebody looked. For level meters.
#[derive(Default)]
pub struct Peak(AtomicU32);

impl Peak {
    pub fn add(&self, sample: f32) {
        self.0.fetch_max((sample * 32768.0) as u32, Relaxed);
    }

    /// 0 to 1, and start again.
    pub fn take(&self) -> f32 {
        (self.0.swap(0, Relaxed) as f32 / 32768.0).min(1.0)
    }
}

/// Live numbers, readable from any thread.
#[derive(Default)]
pub struct Stats {
    received: AtomicU32,
    lost: AtomicU32,
    invented: AtomicU32,
    restarts: AtomicU32,
    buffer_us: AtomicU32,
    speed: AtomicU32,
    /// What was played.
    pub peak: Peak,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// Packets that arrived.
    pub received: u32,
    /// Packets that never arrived.
    pub lost: u32,
    /// Frames made up because their packet was lost or late.
    pub invented: u32,
    /// Times playback had to start again after a long break.
    pub restarts: u32,
    /// Average time a packet waits before it is played.
    pub buffer_ms: f32,
    /// Speed change that keeps the clocks together, in parts per million.
    pub speed_ppm: f32,
}

impl Stats {
    pub fn get(&self) -> Snapshot {
        Snapshot {
            received: self.received.load(Relaxed),
            lost: self.lost.load(Relaxed),
            invented: self.invented.load(Relaxed),
            restarts: self.restarts.load(Relaxed),
            buffer_ms: self.buffer_us.load(Relaxed) as f32 / 1000.0,
            speed_ppm: f32::from_bits(self.speed.load(Relaxed)),
        }
    }
}

pub struct Playout {
    source: Source,
    resampler: Resampler,
    /// Samples given to the speaker so far.
    clock: i64,
    /// Loudness, 0 to 1.
    pub volume: f32,
    /// Makes quiet sound louder. Off at first.
    pub loudness: Option<Loudness>,
}

/// Everything before the resampler.
struct Source {
    packets: Consumer<Packet>,
    decoder: Decoder,
    frame_len: i64,
    slots: Box<[Slot]>,
    /// Frame to decode next. `None` until the first packet arrives.
    next: Option<i64>,
    /// The frame being played and the position in it.
    pcm: Box<[[f32; 2]]>,
    used: usize,
    /// Silence still to play before the first frame.
    silence: i64,
    arrivals: Arrivals,
    /// Newest timestamp without wrap-around.
    newest: i64,
    /// Timestamp of the first packet. Positions are counted from here.
    origin: u32,
    wait: bool,
    /// Samples per callback, the largest seen recently.
    callback: i64,
    sequences: Option<(i64, i64)>,
    received: u32,
    invented_in_a_row: i64,
    stats: Arc<Stats>,
}

struct Slot {
    /// Frame number stored here, or -1.
    frame: i64,
    len: usize,
    data: [u8; AudioPacket::MAX_PAYLOAD],
}

/// Recent values of "packet timestamp minus samples played".
struct Arrivals {
    values: [i64; WINDOW],
    sorted: [i64; WINDOW],
    count: usize,
    average: f64,
    /// Lowest value that is still remembered.
    held: f64,
}

impl Arrivals {
    fn add(&mut self, value: i64) {
        self.average = if self.count == 0 {
            value as f64
        } else {
            self.average + (value as f64 - self.average) / 64.0
        };
        self.values[self.count % WINDOW] = value;
        self.count += 1;
    }

    /// The value that nearly all packets reach. `played` is the time since the last call.
    fn floor(&mut self, played: i64) -> i64 {
        let n = self.count.min(WINDOW);
        let sorted = &mut self.sorted[..n];
        sorted.copy_from_slice(&self.values[..n]);
        let usual = *sorted.select_nth_unstable(n / 2).1;
        // with few packets every one of them counts
        let rank = IGNORED * n / WINDOW;
        let recent = *sorted.select_nth_unstable(rank).1;
        self.held = (self.held + played as f64 * RELAX)
            .min(recent as f64)
            .max((usual - MAX_EXTRA) as f64);
        self.held as i64
    }

    /// Forget everything.
    fn clear(&mut self) {
        self.count = 0;
        self.held = f64::INFINITY;
    }

    /// Extra delay while we know little about the network.
    fn caution(&self) -> i64 {
        START_EXTRA * (WINDOW - self.count.min(WINDOW)) as i64 / WINDOW as i64
    }
}

impl Playout {
    pub fn new(format: StreamFormat) -> Result<(PacketSink, Playout, Arc<Stats>)> {
        let decoder = Decoder::new(format)?;
        let (tx, packets) = RingBuffer::new(SLOTS);
        let stats = Arc::new(Stats::default());
        let frame_len = format.frame_len();
        let source = Source {
            packets,
            decoder,
            frame_len: frame_len as i64,
            slots: (0..SLOTS)
                .map(|_| Slot {
                    frame: -1,
                    len: 0,
                    data: [0; AudioPacket::MAX_PAYLOAD],
                })
                .collect(),
            next: None,
            pcm: vec![[0.0; 2]; frame_len].into(),
            used: frame_len,
            silence: 0,
            arrivals: Arrivals {
                values: [0; WINDOW],
                sorted: [0; WINDOW],
                count: 0,
                average: 0.0,
                held: f64::INFINITY,
            },
            newest: 0,
            origin: 0,
            wait: false,
            callback: 0,
            sequences: None,
            received: 0,
            invented_in_a_row: 0,
            stats: stats.clone(),
        };
        let playout = Playout {
            source,
            resampler: Resampler::new(1.0),
            clock: 0,
            volume: 1.0,
            loudness: None,
        };
        Ok((PacketSink(tx), playout, stats))
    }

    /// Write the next interleaved stereo samples at 48 kHz. `now` is the current time.
    pub fn fill(&mut self, out: &mut [f32], now: Instant) {
        let frames = out.len() as i64 / 2;
        self.source.callback = frames.max(self.source.callback - 1);
        self.source.collect(self.clock, now);
        if self.source.next.is_some() {
            let speed = self.source.steer(self.clock, frames);
            self.resampler.set_step(1.0 + speed);
            let ppm = (speed * 1e6) as f32;
            self.source.stats.speed.store(ppm.to_bits(), Relaxed);
        }
        let mut peak = 0f32;
        for frame in out.as_chunks_mut::<2>().0 {
            let sample = self.resampler.next(|| Some(self.source.sample()));
            let sample = sample.unwrap_or_default();
            peak = peak.max(sample[0].abs()).max(sample[1].abs());
            let sample = match &mut self.loudness {
                Some(l) => l.next(sample),
                None => sample,
            };
            *frame = sample.map(|s| s * self.volume);
        }
        self.source.stats.peak.add(peak);
        self.clock += frames;
    }
}

impl Source {
    /// Take the packets that arrived since the last call.
    fn collect(&mut self, clock: i64, now: Instant) {
        while let Ok(p) = self.packets.pop() {
            let next = *self.next.get_or_insert_with(|| {
                self.origin = p.timestamp;
                self.newest = 0;
                self.silence = self.callback + SAFETY + START_EXTRA;
                0
            });
            // undo wrap-around: the position nearest to the newest one
            let newest = self.origin.wrapping_add(self.newest as u32);
            let position = self.newest + p.timestamp.wrapping_sub(newest) as i32 as i64;
            if position % self.frame_len != 0 {
                continue; // not from a SoundSetu sender
            }
            self.newest = self.newest.max(position);
            self.count(p.sequence);
            let ago = now.saturating_duration_since(p.arrived).as_micros() as i64 * MS / 1000;
            self.arrivals.add(position - (clock - ago));
            let frame = position / self.frame_len;
            if frame < next || frame >= next + SLOTS as i64 {
                continue; // too late, or absurdly early
            }
            let slot = &mut self.slots[frame as usize % SLOTS];
            slot.frame = frame;
            slot.len = p.len as usize;
            slot.data[..slot.len].copy_from_slice(&p.data[..slot.len]);
        }
    }

    fn count(&mut self, sequence: u32) {
        let (start, last) = self.sequences.unwrap_or((sequence as i64, sequence as i64));
        let now = last + sequence.wrapping_sub(last as u32) as i32 as i64;
        let last = last.max(now);
        self.sequences = Some((start, last));
        self.received += 1;
        let expected = last - start + 1;
        self.stats.received.store(self.received, Relaxed);
        let lost = (expected - self.received as i64).max(0) as u32;
        self.stats.lost.store(lost, Relaxed);
    }

    /// Stream position of the next sample minus samples played.
    fn lead(&self, clock: i64) -> i64 {
        let waiting = (self.pcm.len() - self.used) as i64 + self.silence;
        self.next.unwrap_or(0) * self.frame_len - waiting - clock
    }

    /// Compare the delay with what the network needs. Returns the speed change.
    fn steer(&mut self, clock: i64, played: i64) -> f64 {
        let lead = self.lead(clock);
        let reserve = self.callback + SAFETY + self.arrivals.caution();
        let wanted = self.arrivals.floor(played) - reserve;
        let too_late = wanted - lead;
        let buffer = (self.arrivals.average - lead as f64).max(0.0);
        self.stats
            .buffer_us
            .store((buffer * 1000.0 / MS as f64) as u32, Relaxed);
        if self.silence > 0 {
            // still starting: more or less silence costs nothing
            // packets that piled up while the speaker was opening are too old already
            let too_old = (too_late - self.silence).max(0) / self.frame_len;
            self.silence = (self.silence - too_late).max(0);
            self.next = self.next.map(|n| n + too_old);
            return 0.0;
        }
        if too_late > SKIP_ABOVE {
            self.next = self.next.map(|n| n + too_late / self.frame_len);
        }
        self.wait = too_late < -WAIT_ABOVE;
        // reach the wanted delay with a time constant of 2.5 seconds
        (too_late as f64 / (2.5 * 48_000.0)).clamp(-MAX_SPEED, MAX_SPEED)
    }

    fn sample(&mut self) -> [f32; 2] {
        if self.silence > 0 {
            self.silence -= 1;
            return [0.0; 2];
        }
        if self.used == self.pcm.len() {
            let Some(next) = self.next else {
                return [0.0; 2];
            };
            self.decode(next);
        }
        self.used += 1;
        self.pcm[self.used - 1]
    }

    fn decode(&mut self, frame: i64) {
        self.used = 0;
        let slot = &self.slots[frame as usize % SLOTS];
        let payload = (slot.frame == frame).then(|| &slot.data[..slot.len]);
        // a missing frame is probably on its way: fill the time and ask for it again
        let wait = self.wait && payload.is_none();
        if self.decoder.decode(payload, &mut self.pcm) {
            self.invented_in_a_row = 0;
        } else {
            self.invented_in_a_row += 1;
            self.stats.invented.fetch_add(1, Relaxed);
        }
        if wait {
            self.wait = false; // `steer` decides again with the new delay
        } else {
            self.next = Some(frame + 1);
        }
        if self.invented_in_a_row * self.frame_len > GIVE_UP {
            self.next = None;
            self.invented_in_a_row = 0;
            self.arrivals.clear();
            self.slots.iter_mut().for_each(|s| s.frame = -1);
            self.stats.restarts.fetch_add(1, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use soundsetu_protocol::Quality;

    use super::*;
    use crate::{
        codec::Encoder,
        testing::{sine_at, tone_quality},
    };

    struct Rng(u32);
    impl Rng {
        fn unit(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 as f64 / u32::MAX as f64
        }
    }

    /// A sender, a network and a speaker in simulated time.
    struct Sim {
        quality: Quality,
        seconds: f64,
        /// The sender's clock compared with the speaker's.
        drift_ppm: f64,
        /// Samples per audio callback.
        callback: usize,
        first_timestamp: u32,
        /// Seconds until the speaker is open.
        opening: f64,
    }

    struct Heard {
        samples: Vec<f32>,
        /// Milliseconds from microphone to speaker at every callback, without device delays.
        delay_ms: Vec<f64>,
        stats: Snapshot,
    }

    impl Heard {
        fn quality(&self, from_s: usize) -> f64 {
            tone_quality(&self.samples[from_s * 48_000..], 1000.0)
        }
        fn delay(&self, part: std::ops::Range<f64>) -> f64 {
            let n = self.delay_ms.len() as f64;
            let v = &self.delay_ms[(n * part.start) as usize..(n * part.end) as usize];
            v.iter().sum::<f64>() / v.len() as f64
        }
    }

    impl Sim {
        fn new(quality: Quality) -> Self {
            Self {
                quality,
                seconds: 20.0,
                drift_ppm: 0.0,
                callback: 480,
                first_timestamp: 0,
                opening: 0.0,
            }
        }

        /// `network` gets the send time in seconds and returns the travel time in ms, or `None`
        /// for a lost packet.
        fn run(&self, mut network: impl FnMut(f64) -> Option<f64>) -> Heard {
            let format = self.quality.format();
            let (len, channels) = (format.frame_len(), format.channels as usize);
            let (mut sink, mut playout, stats) = Playout::new(format).unwrap();
            let mut enc = Encoder::new(self.quality).unwrap();
            let sender_rate = 48_000.0 * (1.0 + self.drift_ppm / 1e6);
            let mut mail: Vec<(f64, u32, Vec<u8>)> = Vec::new();
            for i in 0..(self.seconds * sender_rate) as usize / len {
                let pcm: Vec<f32> = (0..len)
                    .flat_map(|k| vec![sine_at(1.0 / 48.0, 0.3, (i * len + k) as u64); channels])
                    .collect();
                let mut bytes = Vec::new();
                enc.encode(&pcm, &mut bytes).unwrap();
                // a frame is sent when its last sample has been recorded
                let sent = ((i + 1) * len) as f64 / sender_rate;
                if let Some(ms) = network(sent) {
                    mail.push((sent + ms / 1000.0, i as u32, bytes));
                }
            }
            mail.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut mail = mail.into_iter().peekable();
            let (mut samples, mut delay_ms) = (Vec::new(), Vec::new());
            let mut out = vec![0.0; self.callback * 2];
            let epoch = Instant::now();
            let at = |s: f64| epoch + std::time::Duration::from_secs_f64(s);
            let first = (self.opening * 48_000.0) as usize / self.callback;
            for c in first..(self.seconds * 48_000.0) as usize / self.callback {
                // 0.37 ms: callbacks and packets do not line up
                let now = (c * self.callback) as f64 / 48_000.0 + 0.00037;
                while let Some((arrived, i, bytes)) = mail.next_if(|m| m.0 <= now) {
                    let packet = AudioPacket {
                        stream_id: 0,
                        sequence: i.wrapping_add(u32::MAX - 100),
                        timestamp: (i * len as u32).wrapping_add(self.first_timestamp),
                        payload: &bytes,
                    };
                    sink.push(packet, at(arrived));
                }
                playout.fill(&mut out, at(now));
                samples.extend(out.chunks(2).map(|s| s[0]));
                if playout.source.next.is_some() && playout.source.silence == 0 {
                    let started = playout.source.origin.wrapping_sub(self.first_timestamp) as i64;
                    let position = started + playout.source.lead(playout.clock) + playout.clock;
                    let after = now + self.callback as f64 / 48_000.0;
                    delay_ms.push((after - position as f64 / sender_rate) * 1000.0);
                }
            }
            Heard {
                samples,
                delay_ms,
                stats: stats.get(),
            }
        }
    }

    #[test]
    fn a_good_network_gives_clean_sound_and_low_delay() {
        for quality in Quality::ALL {
            let h = Sim::new(quality).run(|_| Some(2.0));
            assert_eq!(
                (h.stats.lost, h.stats.invented, h.stats.restarts),
                (0, 0, 0)
            );
            // the delay settles during the first seconds
            let (early, late) = (h.quality(1), h.quality(10));
            println!(
                "{quality:?}: {early} dB, then {late} dB, {} ms",
                h.delay(0.8..1.0)
            );
            let lossless = quality == Quality::Lossless;
            assert!(early > if lossless { 50.0 } else { 25.0 });
            assert!(late > if lossless { 70.0 } else { 25.0 });
            // one frame, one callback to pick it up and one to play it, 2 ms of network and 2 ms
            // of safety
            assert!(h.delay(0.8..1.0) < 35.0);
        }
    }

    #[test]
    fn follows_the_senders_clock_for_a_long_time() {
        for drift_ppm in [-300.0, 300.0] {
            let sim = Sim {
                drift_ppm,
                seconds: 180.0,
                ..Sim::new(Quality::Lossless)
            };
            let h = sim.run(|_| Some(2.0));
            assert_eq!((h.stats.invented, h.stats.restarts), (0, 0));
            assert!(h.quality(10) > 65.0, "{} dB", h.quality(10));
            let change = h.delay(0.9..1.0) - h.delay(0.3..0.4);
            assert!(change.abs() < 1.0, "delay moved {change} ms");
            assert!((h.stats.speed_ppm as f64 - drift_ppm).abs() < 150.0);
        }
    }

    #[test]
    fn jitter_raises_the_delay_only_as_much_as_needed() {
        let mut rng = Rng(5);
        let h = Sim::new(Quality::Balanced).run(|_| Some(2.0 + rng.unit() * 15.0));
        // reordered packets are not lost packets
        assert_eq!((h.stats.lost, h.stats.restarts), (0, 0));
        assert!(h.stats.invented <= 3, "{:?}", h.stats);
        let delay = h.delay(0.8..1.0);
        assert!((25.0..45.0).contains(&delay), "{delay} ms");
    }

    #[test]
    fn two_percent_loss_is_hidden() {
        for quality in Quality::ALL {
            let mut rng = Rng(9);
            let h = Sim::new(quality).run(|_| (rng.unit() > 0.02).then_some(2.0));
            let frames = 20_000 / quality.format().frame_ms as u32;
            assert!((frames / 100..frames * 3 / 100).contains(&h.stats.lost));
            assert!(
                h.stats.invented.abs_diff(h.stats.lost) <= 2,
                "{:?}",
                h.stats
            );
            let step = h.samples.windows(2).map(|w| (w[1] - w[0]).abs());
            let jump = step.fold(0.0, f32::max);
            assert!(jump < 0.15, "{quality:?}: jump {jump}");
        }
    }

    #[test]
    fn gets_over_a_worse_network_and_recovers_the_delay() {
        let mut rng = Rng(3);
        let sim = Sim {
            seconds: 80.0,
            ..Sim::new(Quality::Balanced)
        };
        let h = sim.run(|t| {
            let jitter = if (15.0..30.0).contains(&t) { 40.0 } else { 3.0 };
            Some(2.0 + rng.unit() * jitter)
        });
        assert!(h.stats.invented < 40, "{:?}", h.stats);
        assert_eq!(h.stats.restarts, 0);
        assert!(h.delay(0.3..0.37) > 45.0, "{}", h.delay(0.3..0.37));
        assert!(h.delay(0.95..1.0) < 32.0, "{}", h.delay(0.95..1.0));
    }

    #[test]
    fn starts_again_after_a_long_break_even_when_the_timestamp_wraps() {
        for first_timestamp in [0, u32::MAX - 480 * 1000] {
            let sim = Sim {
                first_timestamp,
                ..Sim::new(Quality::Balanced)
            };
            let h = sim.run(|t| (!(8.0..10.0).contains(&t)).then_some(2.0));
            assert_eq!(h.stats.restarts, 1);
            assert!(h.quality(11) > 25.0);
            assert!(h.delay(0.9..1.0) < 30.0, "{}", h.delay(0.9..1.0));
        }
    }

    /// A network that stops for `ms` at every multiple of `every` seconds.
    fn breaks(every: f64, ms: f64) -> impl FnMut(f64) -> Option<f64> {
        move |t| Some(2.0 + (ms - t % every * 1000.0).max(0.0) * f64::from(t > every))
    }

    #[test]
    fn regular_breaks_are_heard_only_once() {
        let sim = Sim {
            seconds: 60.0,
            ..Sim::new(Quality::Music)
        };
        let h = sim.run(breaks(8.0, 70.0));
        assert_eq!(h.stats.restarts, 0);
        // about 7 frames in the first break, and at most one well hidden frame in the next six
        assert!(h.stats.invented <= 14, "{:?}", h.stats);
        assert!(h.quality(20) > 25.0, "{} dB", h.quality(20));
    }

    #[test]
    fn a_very_long_break_leaves_no_long_delay() {
        for ms in [400.0, 700.0] {
            let h = Sim::new(Quality::Music).run(breaks(11.0, ms));
            // soon after the break: MAX_EXTRA, the normal delay and the caution of a new start
            let after = h.delay(0.65..0.7);
            assert!(after < 240.0, "{ms}: {after} ms");
        }
    }

    #[test]
    fn packets_from_before_the_start_add_no_delay() {
        let sim = Sim {
            opening: 0.4,
            ..Sim::new(Quality::Balanced)
        };
        let h = sim.run(|_| Some(2.0));
        assert_eq!(h.stats.invented, 0);
        assert!(
            h.delay_ms[5..].iter().all(|d| *d < 70.0),
            "{:?}",
            &h.delay_ms[..20]
        );
    }

    #[test]
    fn works_with_any_callback_size() {
        for callback in [96, 144, 441, 1024] {
            let sim = Sim {
                callback,
                ..Sim::new(Quality::Balanced)
            };
            let h = sim.run(|_| Some(2.0));
            assert_eq!(h.stats.invented, 0, "{callback}");
            assert!(h.quality(1) > 25.0);
        }
    }

    #[test]
    fn nothing_to_play_is_silence() {
        let (_sink, mut playout, _) = Playout::new(Quality::Voice.format()).unwrap();
        let mut out = [1.0; 960];
        playout.fill(&mut out, Instant::now());
        assert!(out.iter().all(|s| *s == 0.0));
    }
}
