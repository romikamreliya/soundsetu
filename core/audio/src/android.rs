//! Android's AAudio, used directly.

use std::{
    ffi::{c_void, CStr},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::Instant,
};

use anyhow::{bail, ensure, Result};
use ndk_sys as ffi;
use rtrb::{Consumer, RingBuffer};
use soundsetu_protocol::SAMPLE_RATE;

use super::{Input, Running};
use crate::playout::Playout;

/// What runs for every block of `frames` samples per channel.
type OnBlock = Box<dyn FnMut(*mut ffi::AAudioStream, *mut c_void, usize) + Send>;

struct Callbacks {
    on_block: OnBlock,
    failed: Arc<AtomicBool>,
}

/// An open stream. Closed on drop, before the callbacks are freed.
struct Stream {
    stream: *mut ffi::AAudioStream,
    callbacks: *mut Callbacks,
}
// SAFETY: only `drop` uses the pointers after construction, and AAudio allows closing a stream
// from any thread except its own callback.
unsafe impl Send for Stream {}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: both pointers come from `open`. After closing, no callback runs anymore.
        unsafe {
            ffi::AAudioStream_requestStop(self.stream);
            ffi::AAudioStream_close(self.stream);
            drop(Box::from_raw(self.callbacks));
        }
    }
}

unsafe extern "C" fn on_data(
    stream: *mut ffi::AAudioStream,
    callbacks: *mut c_void,
    data: *mut c_void,
    frames: i32,
) -> ffi::aaudio_data_callback_result_t {
    // SAFETY: `open` passed this pointer, and it lives until the stream is closed.
    let callbacks = unsafe { &mut *callbacks.cast::<Callbacks>() };
    (callbacks.on_block)(stream, data, frames.max(0) as usize);
    ffi::AAUDIO_CALLBACK_RESULT_CONTINUE as _
}

unsafe extern "C" fn on_error(
    _: *mut ffi::AAudioStream,
    callbacks: *mut c_void,
    _: ffi::aaudio_result_t,
) {
    // Only the shared flag is touched, because `on_data` may be running.
    // SAFETY: as in `on_data`.
    let failed = unsafe { &(*callbacks.cast::<Callbacks>()).failed };
    failed.store(true, Relaxed);
}

fn check(result: i32, what: &str) -> Result<()> {
    ensure!(result >= 0, "{what}: AAudio error {result}");
    Ok(())
}

/// `voice` is for the echo removal of a microphone, and for a speaker that plays like a call.
fn open(
    port: Option<&str>,
    channels: i32,
    is_mic: bool,
    voice: bool,
    on_block: OnBlock,
) -> Result<Running> {
    // ports are named like "aaudio:12"
    let device = match port {
        Some(p) => p.rsplit(':').next().unwrap_or(p).parse::<i32>()?,
        None => 0,
    };
    let failed = Arc::new(AtomicBool::new(false));
    let callbacks = Box::into_raw(Box::new(Callbacks {
        on_block,
        failed: failed.clone(),
    }));
    // SAFETY: documented AAudio calls with valid pointers. The builder is deleted once, and the
    // callbacks are freed here if there is no stream to own them.
    unsafe {
        let mut builder = std::ptr::null_mut();
        let made = ffi::AAudio_createStreamBuilder(&mut builder);
        if made < 0 {
            drop(Box::from_raw(callbacks));
            bail!("no audio system: AAudio error {made}");
        }
        let direction = if is_mic {
            ffi::AAUDIO_DIRECTION_INPUT
        } else {
            ffi::AAUDIO_DIRECTION_OUTPUT
        };
        ffi::AAudioStreamBuilder_setDirection(builder, direction as _);
        ffi::AAudioStreamBuilder_setDeviceId(builder, device);
        ffi::AAudioStreamBuilder_setSampleRate(builder, SAMPLE_RATE as i32);
        ffi::AAudioStreamBuilder_setChannelCount(builder, channels);
        ffi::AAudioStreamBuilder_setFormat(builder, ffi::AAUDIO_FORMAT_PCM_FLOAT as _);
        let fast = ffi::AAUDIO_PERFORMANCE_MODE_LOW_LATENCY;
        ffi::AAudioStreamBuilder_setPerformanceMode(builder, fast as _);
        if voice && is_mic {
            set(
                builder,
                c"AAudioStreamBuilder_setInputPreset",
                ffi::AAUDIO_INPUT_PRESET_VOICE_COMMUNICATION as i32,
            );
        } else if voice {
            set(
                builder,
                c"AAudioStreamBuilder_setUsage",
                ffi::AAUDIO_USAGE_VOICE_COMMUNICATION as i32,
            );
        }
        ffi::AAudioStreamBuilder_setDataCallback(builder, Some(on_data), callbacks.cast());
        ffi::AAudioStreamBuilder_setErrorCallback(builder, Some(on_error), callbacks.cast());
        let mut stream = std::ptr::null_mut();
        let opened = ffi::AAudioStreamBuilder_openStream(builder, &mut stream);
        ffi::AAudioStreamBuilder_delete(builder);
        if opened < 0 {
            drop(Box::from_raw(callbacks));
            bail!("open the audio device: AAudio error {opened}");
        }
        let owner = Stream { stream, callbacks };
        if !is_mic {
            // two bursts is the usual start for low delay; `play` adds more when it stutters
            let burst = ffi::AAudioStream_getFramesPerBurst(stream);
            ffi::AAudioStream_setBufferSizeInFrames(stream, burst * 2);
        }
        check(
            ffi::AAudioStream_requestStart(stream),
            "start the audio device",
        )?;
        Ok(Running {
            _stream: Mutex::new(Box::new(owner)),
            failed,
        })
    }
}

/// Call one of AAudio's functions that are missing before Android 9. So they are looked up instead
/// of linked.
///
/// # Safety
/// `builder` must be a valid stream builder, and the function must take it and a number.
unsafe fn set(builder: *mut ffi::AAudioStreamBuilder, function: &CStr, value: i32) {
    type Set = unsafe extern "C" fn(*mut ffi::AAudioStreamBuilder, i32);
    // SAFETY: the caller promises that the type is right.
    unsafe {
        let found = libc::dlsym(libc::RTLD_DEFAULT, function.as_ptr());
        if !found.is_null() {
            std::mem::transmute::<*mut c_void, Set>(found)(builder, value);
        }
    }
}

pub fn capture(
    input: &Input,
    voice: bool,
    wake: impl Fn() + Send + 'static,
) -> Result<(Running, Consumer<[f32; 2]>, u32)> {
    let Input::Mic(port) = input else {
        bail!("system sound can only be captured on Windows for now");
    };
    let (mut tx, rx) = RingBuffer::new(SAMPLE_RATE as usize / 2);
    let on_block = move |_, data: *mut c_void, frames| {
        // SAFETY: AAudio gives `frames` mono float samples that stay valid during the callback.
        let samples = unsafe { std::slice::from_raw_parts(data.cast::<f32>(), frames) };
        for s in samples {
            // when nobody reads, the newest samples are dropped
            let _ = tx.push([*s; 2]);
        }
        wake();
    };
    let running = open(port.as_deref(), 1, true, voice, Box::new(on_block))?;
    Ok((running, rx, SAMPLE_RATE))
}

pub fn play(port: Option<&str>, call: bool, mut playout: Playout) -> Result<Running> {
    let mut stutters = 0;
    let on_block = move |stream, data: *mut c_void, frames| {
        // SAFETY: AAudio gives room for `frames` stereo float samples during the callback.
        let out = unsafe { std::slice::from_raw_parts_mut(data.cast::<f32>(), frames * 2) };
        playout.fill(out, Instant::now());
        // SAFETY: AAudio allows these calls inside the callback.
        unsafe {
            let now = ffi::AAudioStream_getXRunCount(stream);
            if now > stutters {
                stutters = now;
                let size = ffi::AAudioStream_getBufferSizeInFrames(stream);
                let burst = ffi::AAudioStream_getFramesPerBurst(stream);
                ffi::AAudioStream_setBufferSizeInFrames(stream, size + burst);
            }
        }
    };
    open(port, 2, false, call, Box::new(on_block))
}
