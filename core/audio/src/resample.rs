//! Sample rate converter with a speed that can change at any moment. It converts device rates to
//! 48 kHz and makes playback a tiny bit faster or slower, so two devices' clocks stay together.

const PHASES: usize = 512;
/// Input samples combined into each output sample when no rate change is needed.
const TAPS: usize = 32;

/// Pulls stereo input samples and produces stereo output samples.
pub struct Resampler {
    /// Input samples per output sample.
    step: f64,
    /// Position between two input samples, 0..1.
    at: f64,
    taps: usize,
    /// `PHASES + 1` filters of `taps` weights.
    table: Box<[f32]>,
    /// The newest `taps` input samples, stored twice so they can be read in one piece.
    history: Box<[[f32; 2]]>,
    write: usize,
}

impl Resampler {
    pub fn new(step: f64) -> Self {
        assert!(
            (0.05..=8.0).contains(&step),
            "unsupported rate change {step}"
        );
        // going down in rate needs a lower cutoff and a longer filter
        let shrink = step.max(1.0);
        let taps = ((TAPS as f64 * shrink).ceil() as usize).next_multiple_of(2);
        let mut table = Vec::with_capacity((PHASES + 1) * taps);
        for phase in 0..=PHASES {
            let start = table.len();
            for k in 0..taps {
                // distance from the output sample, in input samples
                let x = k as f64 - (taps / 2 - 1) as f64 - phase as f64 / PHASES as f64;
                table.push(sinc(x / shrink) * kaiser(x / (taps / 2) as f64));
            }
            let sum: f64 = table[start..].iter().sum();
            table[start..].iter_mut().for_each(|w| *w /= sum);
        }
        Self {
            step,
            at: 0.0,
            taps,
            table: table.into_iter().map(|w| w as f32).collect(),
            history: vec![[0.0; 2]; taps * 2].into(),
            write: 0,
        }
    }

    /// Change the speed slightly. The filter is not rebuilt, so stay within about 1%.
    pub fn set_step(&mut self, step: f64) {
        self.step = step;
    }

    /// Next output sample. `input` is called for each input sample needed; when it returns
    /// `None` nothing is lost and the same output sample can be asked for again later.
    pub fn next(&mut self, mut input: impl FnMut() -> Option<[f32; 2]>) -> Option<[f32; 2]> {
        while self.at >= 1.0 {
            let sample = input()?;
            self.history[self.write] = sample;
            self.history[self.write + self.taps] = sample;
            self.write = (self.write + 1) % self.taps;
            self.at -= 1.0;
        }
        let phase = self.at * PHASES as f64;
        let (row, mix) = (phase as usize, phase.fract() as f32);
        let weights = &self.table[row * self.taps..(row + 2) * self.taps];
        let (a, b) = weights.split_at(self.taps);
        let mut out = [0.0; 2];
        for ((s, a), b) in self.history[self.write..].iter().zip(a).zip(b) {
            let w = a + (b - a) * mix;
            out[0] += s[0] * w;
            out[1] += s[1] * w;
        }
        self.at += self.step;
        Some(out)
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        let x = x * std::f64::consts::PI;
        x.sin() / x
    }
}

/// Window for about 80 dB of rejection. `x` runs from -1 to 1.
fn kaiser(x: f64) -> f64 {
    const BETA: f64 = 7.86;
    fn i0(x: f64) -> f64 {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..40 {
            term *= (x / 2.0 / k as f64).powi(2);
            sum += term;
        }
        sum
    }
    if x.abs() >= 1.0 {
        0.0
    } else {
        i0(BETA * (1.0 - x * x).sqrt()) / i0(BETA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{sine_at, tone_quality};

    fn convert(from: f64, hz: f64) -> Vec<f32> {
        let mut r = Resampler::new(from / 48_000.0);
        let mut input = (0..).map(|i| sine_at(hz / from, 0.5, i));
        (0..48_000)
            .map(|_| r.next(|| input.next().map(|s| [s, s])).unwrap()[0])
            .collect()
    }

    #[test]
    fn tones_stay_clean() {
        for from in [
            44_100.0,
            48_000.0,
            48_000.0 * 1.0003,
            96_000.0,
            192_000.0,
            16_000.0,
        ] {
            for hz in [100.0, 1000.0, 6000.0] {
                let snr = tone_quality(&convert(from, hz)[4800..], hz);
                assert!(snr > 70.0, "{from} Hz, tone {hz} Hz: {snr} dB");
            }
        }
        let snr = tone_quality(&convert(44_100.0, 17_000.0)[4800..], 17_000.0);
        assert!(snr > 60.0, "17 kHz: {snr} dB");
    }

    #[test]
    fn sound_above_the_limit_is_removed() {
        let loudest = convert(96_000.0, 35_000.0)[4800..]
            .iter()
            .fold(0f32, |m, s| m.max(s.abs()));
        assert!(loudest < 0.001, "{loudest}");
    }

    #[test]
    fn running_out_of_input_loses_nothing() {
        let mut whole = Resampler::new(1.1);
        let mut parts = Resampler::new(1.1);
        let mut a = (0..).map(|i| [sine_at(0.02, 0.5, i); 2]);
        let mut b = (0..).map(|i| [sine_at(0.02, 0.5, i); 2]);
        let mut calls = 0;
        for _ in 0..1000 {
            let want = whole.next(|| a.next());
            let got = loop {
                let try_once = parts.next(|| {
                    calls += 1;
                    if calls % 3 == 0 {
                        None
                    } else {
                        b.next()
                    }
                });
                if try_once.is_some() {
                    break try_once;
                }
            };
            assert_eq!(want, got);
        }
    }
}
