//! What two SoundSetu devices say to each other.
//!
//! `Control` messages travel as JSON on a reliable stream, so an old and a new app can still
//! understand each other's `Hello` and explain a version mismatch. Audio travels as small binary
//! datagrams.

use serde::{Deserialize, Serialize};

/// Raised when two app versions can no longer talk to each other.
pub const PROTOCOL_VERSION: u16 = 1;

/// Every stream is 48 kHz. Devices with another rate are converted on their own side.
pub const SAMPLE_RATE: u32 = 48_000;

/// Largest accepted control message.
pub const MAX_CONTROL: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Codec {
    Opus,
    Pcm16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Voice,
    Balanced,
    Music,
    Lossless,
}

impl Quality {
    pub const ALL: [Quality; 4] = [
        Quality::Voice,
        Quality::Balanced,
        Quality::Music,
        Quality::Lossless,
    ];

    pub fn format(self) -> StreamFormat {
        let (codec, channels, frame_ms) = match self {
            Quality::Voice => (Codec::Opus, 1, 10),
            Quality::Balanced | Quality::Music => (Codec::Opus, 2, 10),
            // a 10 ms PCM frame would not fit in one packet
            Quality::Lossless => (Codec::Pcm16, 2, 5),
        };
        StreamFormat {
            codec,
            channels,
            frame_ms,
        }
    }

    /// Opus bitrate in bits per second. Not used for lossless.
    pub fn bitrate(self) -> i32 {
        match self {
            Quality::Voice => 64_000,
            Quality::Balanced => 160_000,
            Quality::Music | Quality::Lossless => 256_000,
        }
    }
}

/// How one audio stream is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamFormat {
    pub codec: Codec,
    pub channels: u8,
    pub frame_ms: u8,
}

impl StreamFormat {
    /// Samples per channel in one packet.
    pub fn frame_len(self) -> usize {
        SAMPLE_RATE as usize / 1000 * self.frame_ms as usize
    }

    /// Reject formats this version cannot play, whatever the other side claims.
    pub fn is_supported(self) -> bool {
        matches!(self.channels, 1 | 2)
            && match self.codec {
                Codec::Opus => matches!(self.frame_ms, 5 | 10 | 20),
                Codec::Pcm16 => {
                    self.frame_ms > 0
                        && self.frame_len() * self.channels as usize * 2 <= AudioPacket::MAX_PAYLOAD
                }
            }
    }
}

/// The device whose mic or speaker is used. Which one of its mics or speakers is that device's own
/// choice, see [`AudioPort::chosen`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub device: DeviceId,
}

/// Which mic and speaker are in use. Only the Main device changes it and raises `revision`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub revision: u64,
    pub main: DeviceId,
    pub input: Endpoint,
    pub output: Endpoint,
    pub quality: Quality,
    /// The microphone sends nothing.
    pub muted: bool,
    /// Remove echo and noise from the microphone, where the device can.
    pub clean_voice: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioPort {
    pub id: String,
    pub name: String,
    pub is_input: bool,
    #[serde(default)]
    pub bluetooth: bool,
    /// The one its device uses now.
    #[serde(default)]
    pub chosen: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capabilities {
    pub can_be_main: bool,
    /// The virtual mic driver is installed.
    pub virtual_mic_ready: bool,
    pub can_capture_system: bool,
    pub ports: Vec<AudioPort>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Control {
    Hello {
        id: DeviceId,
        name: String,
        protocol_version: u16,
        #[serde(default)]
        caps: Capabilities,
    },
    /// The first message after `Hello`: whether the sender was paired with the receiver before.
    /// Unless both say yes, pairing follows.
    Trust(bool),
    /// SPAKE2 message of the pairing code. The Main device starts.
    Pair(Vec<u8>),
    /// Shows that the sender used the same code.
    PairProof(Vec<u8>),
    /// The code was wrong. A new `Pair` follows.
    PairFailed,
    /// A headset was plugged in, another port was chosen, or the driver was installed.
    CapabilitiesChanged(Capabilities),
    /// Use this microphone or speaker of yours, by [`AudioPort::id`].
    UsePort(String),
    /// How loud the phone plays, 0 to 100. From the phone: it is so now. From the PC: make it so.
    /// Versions before 0.1.3 skip it.
    Volume(u8),
    /// Any device may send this.
    RequestRoute(Route),
    /// Only the Main device sends this.
    RouteApplied(Route),
    StreamStart {
        stream_id: u8,
        format: StreamFormat,
    },
    StreamStop {
        stream_id: u8,
    },
    Stats {
        rtt_ms: f32,
        loss_pct: f32,
        buffer_ms: f32,
    },
    Error {
        code: String,
        message: String,
    },
    Bye,
}

impl Control {
    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("control messages always convert to JSON")
    }

    /// `None` for damaged messages and for messages added by a newer version.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }
}

/// One datagram of audio, borrowed from the received bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioPacket<'a> {
    /// New for every `StreamStart`, so packets of an old stream are never played.
    pub stream_id: u8,
    /// Counts packets. Used to measure loss.
    pub sequence: u32,
    /// Position of the first sample, always a whole number of frames after the stream's start.
    /// Wraps around after 24 hours.
    pub timestamp: u32,
    pub payload: &'a [u8],
}

impl<'a> AudioPacket<'a> {
    pub const HEADER: usize = 9;
    /// Header and payload stay below the smallest datagram QUIC promises on normal networks.
    pub const MAX_PAYLOAD: usize = 1100;

    pub fn encode_into(&self, out: &mut Vec<u8>) {
        out.clear();
        out.push(self.stream_id);
        out.extend_from_slice(&self.sequence.to_le_bytes());
        out.extend_from_slice(&self.timestamp.to_le_bytes());
        out.extend_from_slice(self.payload);
    }

    pub fn decode(bytes: &'a [u8]) -> Option<Self> {
        let (header, payload) = bytes.split_at_checked(Self::HEADER)?;
        if payload.is_empty() || payload.len() > Self::MAX_PAYLOAD {
            return None;
        }
        Some(Self {
            stream_id: header[0],
            sequence: u32::from_le_bytes(header[1..5].try_into().ok()?),
            timestamp: u32::from_le_bytes(header[5..9].try_into().ok()?),
            payload,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello() -> Control {
        Control::Hello {
            id: DeviceId("pc-1".into()),
            name: "My PC".into(),
            protocol_version: PROTOCOL_VERSION,
            caps: Capabilities {
                ports: vec![AudioPort {
                    id: "a".into(),
                    name: "Mic".into(),
                    is_input: true,
                    bluetooth: false,
                    chosen: true,
                }],
                ..Default::default()
            },
        }
    }

    #[test]
    fn control_survives_the_trip() {
        let endpoint = Endpoint {
            device: DeviceId("phone".into()),
        };
        let route = Route {
            revision: 7,
            main: DeviceId("pc-1".into()),
            input: endpoint.clone(),
            output: endpoint,
            quality: Quality::Lossless,
            muted: true,
            clean_voice: true,
        };
        for c in [
            hello(),
            Control::RouteApplied(route),
            Control::StreamStart {
                stream_id: 3,
                format: Quality::Voice.format(),
            },
            Control::Volume(80),
            Control::Bye,
        ] {
            assert_eq!(Control::decode(&c.encode()), Some(c));
        }
    }

    #[test]
    fn hello_from_another_version_is_still_readable() {
        let future = br#"{"Hello":{"id":"x","name":"New","protocol_version":9,"color":"red"}}"#;
        assert!(matches!(
            Control::decode(future),
            Some(Control::Hello {
                protocol_version: 9,
                ..
            })
        ));
        assert_eq!(Control::decode(br#"{"Teleport":{}}"#), None);
    }

    #[test]
    fn packet_survives_the_trip() {
        let p = AudioPacket {
            stream_id: 2,
            sequence: u32::MAX,
            timestamp: 480,
            payload: &[1, 2, 3],
        };
        let mut bytes = Vec::new();
        p.encode_into(&mut bytes);
        assert_eq!(AudioPacket::decode(&bytes), Some(p));
    }

    #[test]
    fn damaged_input_is_refused_without_a_crash() {
        let mut bytes = hello().encode();
        for cut in 0..bytes.len() {
            assert_eq!(Control::decode(&bytes[..cut]), None);
        }
        for i in 0..bytes.len() {
            for flip in 0..8 {
                bytes[i] ^= 1 << flip;
                let _ = Control::decode(&bytes);
                bytes[i] ^= 1 << flip;
            }
        }
        for len in 0..=AudioPacket::HEADER {
            assert_eq!(AudioPacket::decode(&vec![0xAA; len]), None);
        }
        let too_long = vec![0; AudioPacket::HEADER + AudioPacket::MAX_PAYLOAD + 1];
        assert_eq!(AudioPacket::decode(&too_long), None);
    }

    #[test]
    fn every_quality_is_supported_and_odd_formats_are_not() {
        assert!(Quality::ALL.iter().all(|q| q.format().is_supported()));
        let bad = |codec, channels, frame_ms| {
            !StreamFormat {
                codec,
                channels,
                frame_ms,
            }
            .is_supported()
        };
        assert!(bad(Codec::Opus, 0, 10));
        assert!(bad(Codec::Opus, 2, 7));
        assert!(bad(Codec::Pcm16, 2, 0));
        assert!(bad(Codec::Pcm16, 2, 10));
    }
}
