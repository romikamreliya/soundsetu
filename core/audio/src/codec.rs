//! Opus and 16-bit PCM behind one small safe interface.

use anyhow::{ensure, Result};
use soundsetu_protocol::{AudioPacket, Codec, Quality, StreamFormat};
use unsafe_libopus::{self as opus};

/// Samples per channel in the longest frame (20 ms).
pub const MAX_FRAME: usize = 960;

/// Turns one frame of `f32` samples into a packet payload.
pub struct Encoder {
    format: StreamFormat,
    opus: Option<OpusEnc>,
}

struct OpusEnc(*mut opus::OpusEncoder);
// SAFETY: the encoder state is plain memory owned by this value alone.
unsafe impl Send for OpusEnc {}
impl Drop for OpusEnc {
    fn drop(&mut self) {
        // SAFETY: created by opus_encoder_create and freed only here.
        unsafe { opus::opus_encoder_destroy(self.0) }
    }
}

impl Encoder {
    pub fn new(quality: Quality) -> Result<Self> {
        let format = quality.format();
        let opus = match format.codec {
            Codec::Pcm16 => None,
            Codec::Opus => {
                // Low-delay mode uses only Opus' CELT part. That saves 4 ms, and the SILK part
                // of unsafe-libopus 0.2 hides losses with noise at full volume.
                let use_case = opus::OPUS_APPLICATION_RESTRICTED_LOWDELAY;
                let mut error = 0;
                // SAFETY: plain constructor; the result is checked before use.
                let enc = unsafe {
                    opus::opus_encoder_create(48_000, format.channels.into(), use_case, &mut error)
                };
                ensure!(
                    error == opus::OPUS_OK && !enc.is_null(),
                    "opus encoder: {error}"
                );
                let enc = OpusEnc(enc);
                // SAFETY: valid encoder, documented request and value pairs.
                unsafe {
                    opus::opus_encoder_ctl!(
                        enc.0,
                        opus::OPUS_SET_BITRATE_REQUEST,
                        quality.bitrate()
                    );
                    opus::opus_encoder_ctl!(enc.0, opus::OPUS_SET_COMPLEXITY_REQUEST, 10);
                }
                Some(enc)
            }
        };
        Ok(Self { format, opus })
    }

    /// Samples in one frame, all channels together.
    pub fn samples(&self) -> usize {
        self.format.frame_len() * self.format.channels as usize
    }

    /// `pcm` holds exactly one interleaved frame.
    pub fn encode(&mut self, pcm: &[f32], out: &mut Vec<u8>) -> Result<()> {
        ensure!(pcm.len() == self.samples(), "wrong frame length");
        out.clear();
        let Some(enc) = &self.opus else {
            for s in pcm {
                let s = (s * 32768.0).round() as i16; // `as` saturates
                out.extend_from_slice(&s.to_le_bytes());
            }
            return Ok(());
        };
        out.resize(AudioPacket::MAX_PAYLOAD, 0);
        // SAFETY: `pcm` holds one full frame (checked above) and `out` has the given length.
        let n = unsafe {
            opus::opus_encode_float(
                enc.0,
                pcm.as_ptr(),
                self.format.frame_len() as i32,
                out.as_mut_ptr(),
                out.len() as i32,
            )
        };
        ensure!(n > 0, "opus encode: {n}");
        out.truncate(n as usize);
        Ok(())
    }
}

/// Turns packet payloads back into stereo frames. Never allocates after `new`, so it can run
/// inside an audio callback.
pub struct Decoder {
    format: StreamFormat,
    opus: Option<OpusDec>,
    /// Last PCM frame that was played, for hiding losses.
    last: Vec<[f32; 2]>,
    /// Invented frames since the last real one.
    hidden: u32,
    /// Opus volume, lowered during long losses.
    volume: f32,
}

struct OpusDec(*mut opus::OpusDecoder);
// SAFETY: the decoder state is plain memory owned by this value alone.
unsafe impl Send for OpusDec {}
impl Drop for OpusDec {
    fn drop(&mut self) {
        // SAFETY: created by opus_decoder_create and freed only here.
        unsafe { opus::opus_decoder_destroy(self.0) }
    }
}

/// Fade between a hidden loss and real PCM again.
const PCM_FADE: usize = 96;

impl Decoder {
    pub fn new(format: StreamFormat) -> Result<Self> {
        ensure!(format.is_supported(), "unsupported format {format:?}");
        let opus = match format.codec {
            Codec::Pcm16 => None,
            Codec::Opus => {
                let mut error = 0;
                // SAFETY: plain constructor; the result is checked before use. Opus itself
                // turns a mono stream into stereo.
                let dec = unsafe { opus::opus_decoder_create(48_000, 2, &mut error) };
                ensure!(
                    error == opus::OPUS_OK && !dec.is_null(),
                    "opus decoder: {error}"
                );
                Some(OpusDec(dec))
            }
        };
        Ok(Self {
            format,
            opus,
            last: vec![[0.0; 2]; format.frame_len()],
            hidden: 0,
            volume: 1.0,
        })
    }

    /// Fill `out` (one frame) from a payload, or hide the loss when there is none.
    /// Returns false if the frame had to be invented.
    pub fn decode(&mut self, payload: Option<&[u8]>, out: &mut [[f32; 2]]) -> bool {
        debug_assert_eq!(out.len(), self.format.frame_len());
        let ok = if self.opus.is_some() {
            let real = payload.is_some_and(|p| self.opus_frame(Some(p), out));
            if !real {
                self.opus_frame(None, out);
            }
            self.fade(real, out);
            real
        } else {
            self.pcm_frame(payload, out)
        };
        self.hidden = if ok { 0 } else { self.hidden + 1 };
        ok
    }

    fn opus_frame(&mut self, payload: Option<&[u8]>, out: &mut [[f32; 2]]) -> bool {
        let Some(dec) = &self.opus else { return false };
        let (data, len) = payload.map_or((std::ptr::null(), 0), |p| (p.as_ptr(), p.len() as i32));
        // SAFETY: `out` has room for `out.len()` stereo samples; the payload is a valid slice,
        // or null, which asks Opus to hide a loss.
        let n = unsafe {
            opus::opus_decode_float(
                dec.0,
                data,
                len,
                out.as_mut_ptr().cast(),
                out.len() as i32,
                0,
            )
        };
        let ok = n == out.len() as i32;
        if !ok {
            out.fill([0.0; 2]);
        }
        ok
    }

    /// Opus keeps a quiet noise going when packets are missing. Turn it down to silence during
    /// longer losses, and back up when the sound returns.
    fn fade(&mut self, real: bool, out: &mut [[f32; 2]]) {
        let (target, frames) = if real {
            (1.0, 1.0)
        } else if self.hidden >= 4 {
            (0.0, 4.0)
        } else {
            return;
        };
        if self.volume == target && target == 1.0 {
            return;
        }
        let step = 1.0 / (frames * out.len() as f32);
        for o in out {
            self.volume += (target - self.volume).clamp(-step, step);
            *o = o.map(|s| s * self.volume);
        }
    }

    fn pcm_frame(&mut self, payload: Option<&[u8]>, out: &mut [[f32; 2]]) -> bool {
        let channels = self.format.channels as usize;
        let payload = payload.filter(|p| p.len() == out.len() * channels * 2);
        // The last frame played backwards joins on without a click. Fade it within 4 frames.
        let n = self.last.len();
        let start = self.hidden;
        let invented = |i: usize| {
            let gain = (1.0 - (start as f32 + i as f32 / n as f32) / 4.0).max(0.0);
            (gain, n - 1 - i)
        };
        if let Some(p) = payload {
            for (o, s) in out.iter_mut().zip(p.chunks_exact(channels * 2)) {
                let get = |c: usize| i16::from_le_bytes([s[c * 2], s[c * 2 + 1]]) as f32 / 32768.0;
                *o = [get(0), get(channels - 1)];
            }
            if start > 0 {
                for (i, o) in out.iter_mut().enumerate().take(PCM_FADE) {
                    let (gain, from) = invented(i);
                    let real = i as f32 / PCM_FADE as f32;
                    for (c, o) in o.iter_mut().enumerate() {
                        *o = *o * real + self.last[from][c] * gain * (1.0 - real);
                    }
                }
            }
            self.last.copy_from_slice(out);
        } else {
            for (i, o) in out.iter_mut().enumerate() {
                let (gain, from) = invented(i);
                *o = self.last[from].map(|s| s * gain);
            }
            // keep unfaded samples, so the next invented frame joins this one
            self.last.reverse();
        }
        payload.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{sine, tone_quality};

    fn play(quality: Quality, lost: impl Fn(usize) -> bool) -> Vec<f32> {
        let mut enc = Encoder::new(quality).unwrap();
        let mut dec = Decoder::new(quality.format()).unwrap();
        let channels = quality.format().channels as usize;
        let len = quality.format().frame_len();
        let input = sine(1000.0, 0.3, 48_000);
        let (mut bytes, mut frame, mut out) = (Vec::new(), vec![[0.0; 2]; len], Vec::new());
        for (i, chunk) in input.chunks_exact(len).enumerate() {
            let pcm: Vec<f32> = chunk.iter().flat_map(|s| vec![*s; channels]).collect();
            enc.encode(&pcm, &mut bytes).unwrap();
            assert!(bytes.len() <= AudioPacket::MAX_PAYLOAD);
            assert_eq!(
                dec.decode((!lost(i)).then_some(&bytes), &mut frame),
                !lost(i)
            );
            out.extend(frame.iter().map(|f| f[0]));
        }
        out
    }

    #[test]
    fn every_quality_keeps_a_clean_tone() {
        for q in Quality::ALL {
            let snr = tone_quality(&play(q, |_| false)[4800..], 1000.0);
            assert!(
                snr > if q == Quality::Lossless { 80.0 } else { 25.0 },
                "{q:?}: {snr} dB"
            );
        }
    }

    #[test]
    fn a_lost_frame_makes_no_loud_click() {
        for q in Quality::ALL {
            let out = play(q, |i| i % 20 == 13);
            let step = out
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            // the tone itself moves 0.04 per sample; a hard cut would jump up to 0.6
            assert!(step < 0.12, "{q:?}: jump {step}");
        }
    }

    #[test]
    fn a_long_loss_fades_to_silence() {
        for q in Quality::ALL {
            let out = play(q, |i| i > 20);
            let end = out[out.len() - 480..]
                .iter()
                .fold(0f32, |m, s| m.max(s.abs()));
            assert!(end == 0.0, "{q:?}: {end}");
        }
    }

    #[test]
    fn damaged_payloads_do_not_crash() {
        let mut seed = 7u32;
        for q in Quality::ALL {
            let mut dec = Decoder::new(q.format()).unwrap();
            let mut out = vec![[0.0; 2]; q.format().frame_len()];
            for len in 0..2000 {
                let junk: Vec<u8> = (0..len % 700)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (seed >> 24) as u8
                    })
                    .collect();
                dec.decode(Some(&junk), &mut out);
                assert!(out.iter().flatten().all(|s| s.is_finite()));
            }
        }
    }
}
