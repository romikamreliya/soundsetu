//! Microphones, speakers and system sound of this device.
//!
//! Android has its own code in `android.rs`: cpal cannot turn on the phone's echo cancellation,
//! and it needs an app context even for the default speaker.

#[cfg(target_os = "android")]
#[path = "android.rs"]
mod android;

use std::{
    any::Any,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::Instant,
};

use anyhow::{anyhow, bail, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    BufferSize, Device, ErrorKind, FromSample, InterfaceType, Sample, SampleFormat, SizedSample,
    StreamConfig, SupportedStreamConfig,
};
use rtrb::{Consumer, RingBuffer};
use soundsetu_protocol::{AudioPort, SAMPLE_RATE};

use crate::playout::Playout;

/// Where captured sound comes from. `None` is the device the user chose in the OS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Mic(Option<String>),
    /// Everything played on a speaker of this device. Windows only for now.
    System(Option<String>),
}

/// An open device. Dropping it stops the sound.
pub struct Running {
    /// Never locked: it only lets other threads hold a reference to this.
    _stream: Mutex<Box<dyn Any + Send>>,
    failed: Arc<AtomicBool>,
}

impl Running {
    /// The device was unplugged or stopped working. Open it again to go on.
    pub fn failed(&self) -> bool {
        self.failed.load(Relaxed)
    }
}

/// Id of the microphone or speaker the user chose in the OS.
pub fn default_port(input: bool) -> Option<String> {
    let host = cpal::default_host();
    let device = if input {
        host.default_input_device()
    } else {
        host.default_output_device()
    };
    Some(device?.id().ok()?.to_string())
}

/// All microphones and speakers. `chosen` is left for the caller. Android lists them in Kotlin.
pub fn ports() -> Result<Vec<AudioPort>> {
    let host = cpal::default_host();
    let mut ports = Vec::new();
    for device in host.devices().context("list audio devices")? {
        // a device can disappear while the list is read
        let (Ok(id), Ok(about)) = (device.id(), device.description()) else {
            continue;
        };
        for (is_input, supported) in [
            (true, device.supports_input()),
            (false, device.supports_output()),
        ] {
            if supported {
                ports.push(AudioPort {
                    id: id.to_string(),
                    name: about.name().to_string(),
                    is_input,
                    bluetooth: about.interface_type() == InterfaceType::Bluetooth,
                    chosen: false,
                });
            }
        }
    }
    Ok(ports)
}

impl Running {
    /// For `testing`.
    pub(crate) fn from_parts(stream: Box<dyn Any + Send>, failed: Arc<AtomicBool>) -> Self {
        Self {
            _stream: Mutex::new(stream),
            failed,
        }
    }
}

/// Find a device by its id, or by part of its name.
fn find(port: Option<&str>, input: bool) -> Result<Device> {
    let host = cpal::default_host();
    let Some(wanted) = port else {
        let device = if input {
            host.default_input_device()
        } else {
            host.default_output_device()
        };
        return device
            .ok_or_else(|| anyhow!("no {} found", if input { "microphone" } else { "speaker" }));
    };
    let mut by_name = None;
    for device in host.devices()? {
        let right_way = if input {
            device.supports_input()
        } else {
            device.supports_output()
        };
        if !right_way {
            continue;
        }
        if device.id().is_ok_and(|id| id.to_string() == wanted) {
            return Ok(device);
        }
        let matches = device.description().is_ok_and(|d| {
            let name = d.name().to_lowercase();
            name.contains(&wanted.to_lowercase())
        });
        if matches && by_name.is_none() {
            by_name = Some(device);
        }
    }
    by_name.ok_or_else(|| anyhow!("audio device \"{wanted}\" not found"))
}

fn on_error(failed: &Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    let failed = failed.clone();
    move |e| {
        // after these the stream goes on by itself
        let harmless = matches!(
            e.kind(),
            ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied | ErrorKind::Xrun
        );
        if !harmless {
            failed.store(true, Relaxed);
        }
    }
}

/// Start recording. Returns the samples and their rate. `wake` runs after every block, on the
/// audio thread, so it must not wait for anything. `voice` asks the device to remove echo and
/// noise, where the OS can do that.
#[allow(unreachable_code, unused_variables)] // Android returns early, others ignore `voice`
pub fn capture(
    input: &Input,
    voice: bool,
    wake: impl Fn() + Send + 'static,
) -> Result<(Running, Consumer<[f32; 2]>, u32)> {
    #[cfg(target_os = "android")]
    return android::capture(input, voice, wake);
    let (device, config) = match input {
        Input::Mic(port) => {
            let device = find(port.as_deref(), true)?;
            let config = device.default_input_config().context("microphone format")?;
            (device, config)
        }
        // recording from an output device gives what it plays
        Input::System(port) if cfg!(windows) => {
            let device = find(port.as_deref(), false)?;
            let config = device.default_output_config().context("speaker format")?;
            (device, config)
        }
        Input::System(_) => bail!("system sound can only be captured on Windows for now"),
    };
    let rate = config.sample_rate();
    let (tx, rx) = RingBuffer::new(rate as usize / 2);
    let failed = Arc::new(AtomicBool::new(false));
    let build = match config.sample_format() {
        SampleFormat::F32 => record::<f32>,
        SampleFormat::I16 => record::<i16>,
        SampleFormat::I32 => record::<i32>,
        other => bail!("microphone format {other} is not supported"),
    };
    let stream = build(&device, &config, rate, tx, Box::new(wake), &failed)?;
    stream.play().context("start recording")?;
    let running = Running {
        _stream: Mutex::new(Box::new(stream)),
        failed,
    };
    Ok((running, rx, rate))
}

fn record<T: SizedSample>(
    device: &Device,
    config: &SupportedStreamConfig,
    rate: u32,
    mut tx: rtrb::Producer<[f32; 2]>,
    wake: Box<dyn Fn() + Send>,
    failed: &Arc<AtomicBool>,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let channels = config.channels() as usize;
    let config = StreamConfig {
        channels: config.channels(),
        sample_rate: rate,
        buffer_size: BufferSize::Default,
    };
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data, _| {
                for frame in data.chunks_exact(channels) {
                    // when nobody reads, the newest samples are dropped
                    let _ = tx.push(to_stereo(frame.len(), |c| f32::from_sample(frame[c])));
                }
                wake();
            },
            on_error(failed),
            None,
        )
        .context("open the microphone")
}

/// Mix any number of channels to two. From six channels on, the order is front left, front
/// right, center, bass, then left and right pairs.
fn to_stereo(channels: usize, get: impl Fn(usize) -> f32) -> [f32; 2] {
    match channels {
        1 => [get(0); 2],
        2..=5 => [get(0), get(1)],
        _ => {
            const SIDE: f32 = std::f32::consts::FRAC_1_SQRT_2;
            let pairs = (channels - 4) / 2;
            let scale = 1.0 / (1.0 + SIDE * (1 + pairs) as f32);
            let mix = |front: usize| {
                let around: f32 = (0..pairs).map(|p| get(4 + p * 2 + front)).sum();
                (get(front) + SIDE * (get(2) + around)) * scale
            };
            [mix(0), mix(1)]
        }
    }
}

/// Start playing. `call` plays like a phone call, which Android needs while the microphone of a
/// Bluetooth headset is on.
#[allow(unreachable_code, unused_variables)] // Android returns early, others ignore `call`
pub fn play(port: Option<&str>, call: bool, playout: Playout) -> Result<Running> {
    #[cfg(target_os = "android")]
    return android::play(port, call, playout);
    let device = find(port, false)?;
    let mut playout = playout;
    // Windows converts this to what the speaker needs
    let config = StreamConfig {
        channels: 2,
        sample_rate: SAMPLE_RATE,
        buffer_size: BufferSize::Default,
    };
    let failed = Arc::new(AtomicBool::new(false));
    let stream = device
        .build_output_stream::<f32, _, _>(
            config,
            move |out, _| playout.fill(out, Instant::now()),
            on_error(&failed),
            None,
        )
        .context("open the speaker")?;
    stream.play().context("start playing")?;
    Ok(Running {
        _stream: Mutex::new(Box::new(stream)),
        failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_are_mixed_without_clipping() {
        assert_eq!(to_stereo(1, |_| 0.5), [0.5, 0.5]);
        assert_eq!(to_stereo(2, |c| c as f32), [0.0, 1.0]);
        for channels in [6, 8] {
            let loud = to_stereo(channels, |_| 1.0);
            assert!((loud[0] - 1.0).abs() < 1e-6 && loud[0] == loud[1]);
            // a voice in the center is heard on both sides, the right front only on the right
            assert!(to_stereo(channels, |c| (c == 2) as u8 as f32)[0] > 0.2);
            assert_eq!(to_stereo(channels, |c| (c == 1) as u8 as f32)[0], 0.0);
        }
    }
}
