//! SoundSetu engine: everything behind the UI.

pub mod finder;
pub mod journal;
pub mod node;
pub mod pairing;
pub mod pc;
pub mod ports;
pub mod store;
pub mod update;

use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
pub use soundsetu_audio::{
    device::{self, Input},
    playout::{Playout, Snapshot, Stats},
    sender::{Sender, Source},
    testing, urgent_thread,
};
pub use soundsetu_net::{connect, AudioLink, Fingerprint, Identity, Link, Listener};
pub use soundsetu_protocol::{
    AudioPacket, AudioPort, Capabilities, Codec, Control, DeviceId, Quality, StreamFormat,
    PROTOCOL_VERSION, SAMPLE_RATE,
};

/// Version text shown in the app.
pub fn version() -> String {
    format!(
        "{} (protocol {PROTOCOL_VERSION})",
        env!("CARGO_PKG_VERSION")
    )
}

/// Threads for the network. Packets must not wait behind other apps.
pub fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("soundsetu-net")
        .on_thread_start(urgent_thread)
        .enable_all()
        .build()
}

/// Announce a stream and start sending it. Drop the result to stop recording.
pub async fn send_audio(
    link: &mut Link,
    stream_id: u8,
    source: Source,
    quality: Quality,
) -> Result<Sender> {
    let format = quality.format();
    link.send(&Control::StreamStart { stream_id, format })
        .await?;
    let audio = link.audio();
    // about 60 ms of sound; bitrates vary, so leave some room
    let bits_per_second = match format.codec {
        Codec::Opus => quality.bitrate() as usize + 32_000,
        Codec::Pcm16 => SAMPLE_RATE as usize * 16 * format.channels as usize,
    };
    let limit = bits_per_second / 8 * 60 / 1000;
    // opening a device can take a moment
    let start = tokio::task::spawn_blocking(move || {
        Sender::start(source, quality, stream_id, move |packet| {
            audio.send(packet, limit);
        })
    });
    let started = tokio::time::timeout(Duration::from_secs(5), start).await;
    started.context("the audio system does not answer")??
}

/// Prepare to play a stream the other device announced. Packets flow in until the connection
/// ends or the playout is dropped; give the playout to a speaker.
pub fn receive_audio(
    link: &Link,
    stream_id: u8,
    format: StreamFormat,
) -> Result<(Playout, std::sync::Arc<Stats>)> {
    if !format.is_supported() {
        bail!("this version cannot play {format:?}");
    }
    let (mut sink, playout, stats) = Playout::new(format)?;
    let audio = link.audio();
    tokio::spawn(async move {
        while let Some(bytes) = audio.receive().await {
            match AudioPacket::decode(&bytes) {
                Some(p) if p.stream_id == stream_id => sink.push(p, Instant::now()),
                _ => {}
            }
            if sink.is_closed() {
                break;
            }
        }
    });
    Ok((playout, stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_names_the_protocol() {
        assert!(version().ends_with(" (protocol 1)"));
    }
}
