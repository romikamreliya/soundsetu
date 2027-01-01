//! Test tones and a way to measure how clean they are. The CLI uses these too.

use std::{
    f64::consts::TAU,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use crate::{device::Running, playout::Playout};

struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

/// Ask for sound like a speaker would, without making any.
pub fn play_silently(mut playout: Playout) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    thread::spawn(move || {
        let (start, mut block) = (Instant::now(), [0.0; 960]);
        for n in 1.. {
            let due = start + Duration::from_millis(10) * n;
            thread::sleep(due.saturating_duration_since(Instant::now()));
            if stopped.load(Relaxed) {
                return;
            }
            playout.fill(&mut block, Instant::now());
        }
    });
    Running::from_parts(Box::new(Stop(stop)), Arc::new(AtomicBool::new(false)))
}

/// Sample `i` of a tone. `cycles` is the frequency divided by the sample rate.
pub fn sine_at(cycles: f64, level: f64, i: u64) -> f32 {
    ((i as f64 * cycles).fract() * TAU).sin() as f32 * level as f32
}

/// A 48 kHz tone.
pub fn sine(hz: f64, level: f64, samples: usize) -> Vec<f32> {
    (0..samples as u64)
        .map(|i| sine_at(hz / 48_000.0, level, i))
        .collect()
}

/// Tone level compared with everything else in the signal, in dB. The tone is fitted again for
/// every 100 ms, so a slow change of speed does not count as noise.
pub fn tone_quality(samples: &[f32], hz: f64) -> f64 {
    let (mut tone, mut rest) = (0.0, 0.0);
    for part in samples.as_chunks::<4800>().0 {
        let (t, r) = split_tone(part, hz);
        tone += t;
        rest += r;
    }
    10.0 * (tone / rest.max(1e-20)).log10()
}

/// Energy of the best fitting tone near `hz`, and of what is left.
pub fn split_tone(part: &[f32], hz: f64) -> (f64, f64) {
    let total: f64 = part.iter().map(|s| (*s as f64).powi(2)).sum();
    let fit = |hz: f64| {
        let w = TAU * hz / 48_000.0;
        let (mut cc, mut ss, mut cs, mut xc, mut xs) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, x) in part.iter().enumerate() {
            let (s, c) = (w * i as f64).sin_cos();
            cc += c * c;
            ss += s * s;
            cs += c * s;
            xc += *x as f64 * c;
            xs += *x as f64 * s;
        }
        let det = cc * ss - cs * cs;
        (xc * xc * ss + xs * xs * cc - 2.0 * xc * xs * cs) / det
    };
    // playback runs up to 0.5% fast or slow, so search around the frequency
    let (mut low, mut high) = (hz * 0.992, hz * 1.008);
    for _ in 0..40 {
        let (a, b) = (low + (high - low) / 3.0, high - (high - low) / 3.0);
        if fit(a) < fit(b) {
            low = a
        } else {
            high = b
        }
    }
    let tone = fit((low + high) / 2.0).min(total);
    (tone, total - tone)
}
