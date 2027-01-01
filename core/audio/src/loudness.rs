//! Makes quiet sound louder, so that one volume fits everything: a voice chat is often much quieter
//! than a video, and Windows makes other apps quieter during calls.
//!
//! Sound that is loud already is not changed. Nothing here waits or allocates.

/// How loud the loud parts should be, in dB below the loudest possible (RMS of 10 ms). Videos and
/// music usually are there already.
const TARGET: f32 = -12.0;
/// Never add more than this many dB.
const MOST: f32 = 18.0;
/// Below this it is a pause or noise, and says nothing about how loud the app is.
const PAUSE: f32 = -55.0;
/// Samples measured together: 10 ms.
const BLOCK: u32 = 480;
/// How fast louder and quieter sound is believed, in dB per block: 30 and 6 dB per second. Slow
/// enough that the words of a sentence stay as different as they are.
const RISE: f32 = 0.3;
const FALL: f32 = 0.06;
/// Part of the way per sample: 10 ms for the gain, 100 ms until the limiter lets go.
const GLIDE: f32 = 1.0 / 480.0;
const LET_GO: f32 = 1.0 / 4800.0;

pub struct Loudness {
    energy: f32,
    count: u32,
    /// How loud the sound is, in dB.
    level: f32,
    wanted: f32,
    gain: f32,
    /// Keeps the sound from clipping. 1 does nothing.
    limit: f32,
}

impl Default for Loudness {
    fn default() -> Self {
        Self {
            energy: 0.0,
            count: 0,
            level: TARGET,
            wanted: 1.0,
            gain: 1.0,
            limit: 1.0,
        }
    }
}

impl Loudness {
    pub fn next(&mut self, sample: [f32; 2]) -> [f32; 2] {
        self.energy += (sample[0] * sample[0] + sample[1] * sample[1]) / 2.0;
        self.count += 1;
        if self.count == BLOCK {
            self.measure();
        }
        self.gain += (self.wanted - self.gain) * GLIDE;
        self.limit += (1.0 - self.limit) * LET_GO;
        let peak = sample[0].abs().max(sample[1].abs()) * self.gain;
        if peak * self.limit > 1.0 {
            self.limit = 1.0 / peak;
        }
        sample.map(|s| (s * self.gain * self.limit).clamp(-1.0, 1.0))
    }

    fn measure(&mut self) {
        let now = 10.0 * (self.energy / BLOCK as f32).max(1e-12).log10();
        (self.energy, self.count) = (0.0, 0);
        if now < PAUSE {
            return;
        }
        self.level += (now - self.level).clamp(-FALL, RISE);
        let more = (TARGET - self.level).clamp(0.0, MOST);
        self.wanted = 10f32.powf(more / 20.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::sine_at;

    /// Play a tone for some seconds. Returns the loudest sample, and the loudest of the last second.
    fn play(l: &mut Loudness, level: f64, seconds: usize) -> (f32, f32) {
        let (mut all, mut end) = (0f32, 0f32);
        for i in 0..seconds * 48_000 {
            let peak = l.next([sine_at(1.0 / 48.0, level, i as u64); 2])[0].abs();
            all = all.max(peak);
            if i >= (seconds - 1) * 48_000 {
                end = end.max(peak);
            }
        }
        (all, end)
    }

    #[test]
    fn loud_sound_is_not_changed() {
        let mut l = Loudness::default();
        for i in 0..96_000 {
            let s = [sine_at(0.01, 0.9, i), sine_at(0.02, 0.5, i)];
            assert_eq!(l.next(s), s);
        }
    }

    #[test]
    fn a_quiet_app_becomes_as_loud_as_a_loud_one() {
        let mut l = Loudness::default();
        let (_, video) = play(&mut l, 0.36, 3);
        // 14 dB less, which is what Windows does to other apps during a call
        let (_, chat) = play(&mut l, 0.072, 5);
        assert!((video / chat).log10().abs() * 20.0 < 1.0, "{video} {chat}");
    }

    #[test]
    fn pauses_and_noise_stay_quiet() {
        let mut l = Loudness::default();
        let (all, _) = play(&mut l, 0.001, 10);
        assert!(all < 0.0011, "{all}");
        // and a pause changes nothing for what comes after it
        play(&mut l, 0.072, 5);
        let before = l.wanted;
        play(&mut l, 0.0, 20);
        assert_eq!(l.wanted, before);
    }

    #[test]
    fn very_quiet_sound_has_a_limit_and_sudden_loud_sound_does_not_clip() {
        let mut l = Loudness::default();
        let (_, end) = play(&mut l, 0.01, 10);
        assert!((0.075..0.081).contains(&end), "{end}");
        let (all, end) = play(&mut l, 1.0, 3);
        assert!(all <= 1.0 && end > 0.95, "{all} {end}");
    }
}
