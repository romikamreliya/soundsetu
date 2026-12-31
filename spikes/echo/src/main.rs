//! Phase 0 spike: does `sonora` remove PC speaker echo from a phone mic?
//! Synthetic test: speech-like noise through a decaying room response plus a delay.
use sonora::config::EchoCanceller;
use sonora::{AudioProcessing, Config, StreamConfig};
use std::time::Instant;

const RATE: usize = 48_000;
const FRAME: usize = 480;

struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Low-passed noise with a syllable-like 4 Hz envelope.
fn speech(len: usize, seed: u32, amp: f32, rate_hz: f32) -> Vec<f32> {
    let mut r = Rng(seed);
    let mut lp = 0.0;
    (0..len)
        .map(|i| {
            lp += 0.25 * (r.next() - lp);
            let env = (std::f32::consts::PI * rate_hz * i as f32 / RATE as f32)
                .sin()
                .powi(2);
            lp * env * amp * 3.0
        })
        .collect()
}

fn db(x: &[f32]) -> f32 {
    10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32)
        .max(1e-12)
        .log10()
}

fn run(delay_ms: usize) {
    let secs = 14;
    let len = RATE * secs;
    let far = speech(len, 1, 0.3, 4.0);
    // room: 40 ms exponentially decaying taps
    let mut r = Rng(7);
    let room: Vec<(usize, f32)> = (0..60)
        .map(|k| (k * 32, r.next() * 0.35 * (-(k as f32) / 15.0).exp()))
        .collect();
    let d = delay_ms * RATE / 1000;
    let echo: Vec<f32> = (0..len)
        .map(|i| {
            room.iter()
                .map(|(t, g)| if i >= d + t { far[i - d - t] * g } else { 0.0 })
                .sum()
        })
        .collect();
    // near-end talker only in the last 4 seconds
    let mut near = speech(len, 99, 0.3, 3.1);
    near[..RATE * 10].fill(0.0);

    let mut apm = AudioProcessing::builder()
        .config(Config {
            echo_canceller: Some(EchoCanceller::default()),
            ..Default::default()
        })
        .capture_config(StreamConfig::new(RATE as u32, 1))
        .render_config(StreamConfig::new(RATE as u32, 1))
        .build();
    let mut out = vec![0.0f32; len];
    let mut scratch = vec![0.0f32; FRAME];
    let t = Instant::now();
    for i in (0..len).step_by(FRAME) {
        let mic: Vec<f32> = (i..i + FRAME).map(|k| echo[k] + near[k]).collect();
        apm.process_render_f32(&[&far[i..i + FRAME]], &mut [&mut scratch])
            .unwrap();
        apm.process_capture_f32(&[&mic], &mut [&mut out[i..i + FRAME]])
            .unwrap();
    }
    let per_frame = t.elapsed().as_secs_f32() * 1e6 / (len / FRAME) as f32;
    let (a, b) = (RATE * 6, RATE * 10);
    println!(
        "delay {delay_ms:>3} ms | echo in {:.1} dB -> out {:.1} dB (removed {:.1} dB) | both talking: my voice in {:.1} dB -> out {:.1} dB | {per_frame:.0} us per 10 ms frame",
        db(&echo[a..b]), db(&out[a..b]), db(&echo[a..b]) - db(&out[a..b]),
        db(&near[RATE * 11..]), db(&out[RATE * 11..]),
    );
}

fn main() {
    let h: Vec<_> = [20, 80, 150, 250]
        .map(|d| std::thread::spawn(move || run(d)))
        .into();
    for t in h {
        t.join().unwrap();
    }
}
