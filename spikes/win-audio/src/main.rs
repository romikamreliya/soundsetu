//! Phase 0 spikes for Windows audio.
//!   list             list audio devices
//!   tone <secs>      play a quiet 1 kHz tone on the default speaker
//!   mute-test        while `tone` runs in another process, check whether system
//!                    sound can still be captured when the speaker is silent
//!   defaults         show the default speaker, mic and volume
//!   phone-test [secs] [loudness 0-1]   beep on the PC speaker, listen through the android-mic app
//!   direct-test [queue] [speaker name|-] [loudness] [play ms] [mic ms]   VB-CABLE latency using WASAPI directly
//!   cable-test [frames|0] [play|rec] [tap]   play a tone into VB-CABLE and record it from
//!                    the virtual mic; buffer size and which side starts first
use std::{
    collections::VecDeque,
    env,
    io::Read,
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
use windows::Win32::{
    Media::Audio::{
        eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator,
    },
    System::Com::{CoCreateInstance, CLSCTX_ALL},
};

const RATE: usize = 48_000;
const TONE_HZ: f32 = 1000.0;
const TONE_AMP: f32 = 0.05;

fn list() -> Result<()> {
    for d in cpal::default_host().devices()? {
        let name = d.description().map(|x| x.to_string()).unwrap_or_default();
        println!(
            "{name}\n   in={:?}\n   out={:?}",
            d.default_input_config().ok(),
            d.default_output_config().ok()
        );
    }
    Ok(())
}

fn tone(secs: u64) -> Result<()> {
    let dev = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| anyhow!("no output device"))?;
    let cfg = dev.default_output_config()?.config();
    let (ch, rate) = (cfg.channels as usize, cfg.sample_rate as f32);
    let mut n = 0u64;
    let stream = dev.build_output_stream(
        cfg,
        move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            for frame in out.chunks_mut(ch) {
                let t = n as f32 / rate;
                frame.fill(TONE_AMP * (std::f32::consts::TAU * TONE_HZ * t.fract()).sin());
                n += 1;
            }
        },
        |e| eprintln!("{e}"),
        None,
    )?;
    stream.play()?;
    thread::sleep(Duration::from_secs(secs));
    Ok(())
}

/// Amplitude of the test tone in dBFS; other sounds on the PC are ignored.
fn tone_db(samples: &[f32]) -> f32 {
    let (mut re, mut im) = (0f64, 0f64);
    for (i, s) in samples.iter().enumerate() {
        let a = std::f64::consts::TAU * TONE_HZ as f64 * i as f64 / RATE as f64;
        re += *s as f64 * a.cos();
        im += *s as f64 * a.sin();
    }
    let amp = 2.0 * (re * re + im * im).sqrt() / samples.len().max(1) as f64;
    20.0 * (amp.max(1e-7)).log10() as f32
}

#[derive(Clone, Copy)]
enum Method {
    Endpoint,
    ProcessExcludeSelf,
}

fn capture(method: Method, dur: Duration) -> Result<Vec<f32>> {
    let _ = windows_core::init_mta();
    let fmt = WaveFormat::new(32, 32, SampleType::Float, RATE, 2, None);
    let mut client = match method {
        Method::Endpoint => DeviceEnumerator::new()?
            .get_default_device(Direction::Render)?
            .get_iaudioclient()?,
        Method::ProcessExcludeSelf => {
            AudioClient::new_application_loopback_client(std::process::id(), false).join()?
        }
    };
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: 1_000_000,
    };
    client.initialize_client(&fmt, Direction::Capture, mode, None)?;
    let cap = client.get_audiocaptureclient()?;
    let mut q: VecDeque<u8> = VecDeque::new();
    client.start_stream()?;
    let end = Instant::now() + dur;
    while Instant::now() < end {
        while cap.get_next_packet_size()?.unwrap_or(0) > 0 {
            cap.read_from_device_to_deque(&mut q)?;
        }
        thread::sleep(Duration::from_millis(5));
    }
    client.stop_stream()?;
    let bytes: Vec<u8> = q.into();
    // left channel only
    Ok(bytes
        .chunks_exact(8)
        .map(|f| f32::from_le_bytes([f[0], f[1], f[2], f[3]]))
        .collect())
}

struct Volume {
    v: IAudioEndpointVolume,
    mute: bool,
    level: f32,
}

impl Volume {
    fn open() -> Result<Self> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let v: IAudioEndpointVolume = e
                .GetDefaultAudioEndpoint(eRender, eConsole)?
                .Activate(CLSCTX_ALL, None)?;
            let mute = v.GetMute()?.as_bool();
            let level = v.GetMasterVolumeLevelScalar()?;
            Ok(Self { v, mute, level })
        }
    }
    fn set(&self, mute: bool, level: f32) -> Result<()> {
        unsafe {
            self.v.SetMute(mute, std::ptr::null())?;
            self.v.SetMasterVolumeLevelScalar(level, std::ptr::null())?;
        }
        Ok(())
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        let _ = self.set(self.mute, self.level);
    }
}

fn defaults() -> Result<()> {
    let _ = windows_core::init_mta();
    for (what, dir) in [("speaker", Direction::Render), ("mic", Direction::Capture)] {
        let d = DeviceEnumerator::new()?.get_default_device(dir)?;
        println!("{what}: {}", d.get_friendlyname()?);
    }
    let v = Volume::open()?;
    println!("volume {:.0}% mute={}", v.level * 100.0, v.mute);
    Ok(())
}

fn mute_test() -> Result<()> {
    let _ = windows_core::init_mta();
    let dev = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
    println!("speaker: {}", dev.get_friendlyname()?);
    let vol = Volume::open()?;
    println!("original: mute={} volume={:.2}", vol.mute, vol.level);
    println!(
        "{:<22} {:>16} {:>22}",
        "speaker state", "endpoint loopback", "process loopback"
    );
    let base = vol.level.max(0.2);
    for (name, mute, level) in [
        ("normal", false, base),
        ("muted", true, base),
        ("volume 0", false, 0.0),
        ("half volume", false, base / 2.0),
        ("normal again", false, base),
    ] {
        vol.set(mute, level)?;
        thread::sleep(Duration::from_millis(300));
        let d = Duration::from_millis(1500);
        let a = thread::spawn(move || capture(Method::Endpoint, d));
        let b = thread::spawn(move || capture(Method::ProcessExcludeSelf, d));
        let show = |r: thread::Result<Result<Vec<f32>>>| match r {
            Ok(Ok(s)) if s.len() < RATE / 2 => format!("only {} frames", s.len()),
            // skip the first 200 ms (start-up)
            Ok(Ok(s)) => format!("{:.1} dB", tone_db(&s[RATE / 5..])),
            Ok(Err(e)) => format!("error: {e}"),
            Err(_) => "panic".into(),
        };
        println!("{name:<22} {:>16} {:>22}", show(a.join()), show(b.join()));
    }
    Ok(())
}

/// Same measurement with WASAPI directly: keep only `target` frames queued for playback and
/// empty the capture buffer every millisecond.
/// `play_ms` / `rec_ms`: ask Windows for a shorter engine period on that side; 0 = normal.
fn direct_test(
    target: usize,
    tap: Option<&str>,
    amp: f32,
    play_ms: f32,
    rec_ms: f32,
) -> Result<()> {
    let small = |c: &mut AudioClient, ms: f32| -> Result<u32> {
        let f = c.get_mixformat()?;
        let p = c.get_shared_mode_engine_period(&f)?;
        let want = (ms * RATE as f32 / 1000.0) as u32 / p.fundamental * p.fundamental;
        let period = want.clamp(p.min, p.max);
        anyhow::ensure!(f.get_blockalign() == 8, "unexpected mix format {f:?}");
        c.initialize_shared_audio_stream(&f, wasapi::TimingMode::Polling, period)?;
        Ok(period)
    };
    #[link(name = "winmm")]
    extern "system" {
        fn timeBeginPeriod(ms: u32) -> u32;
    }
    unsafe { timeBeginPeriod(1) };
    let _ = windows_core::init_mta();
    let open = |name: &str, dir: Direction| -> Result<wasapi::Device> {
        let all = DeviceEnumerator::new()?.get_device_collection(dir)?;
        for i in 0..all.get_nbr_devices()? {
            let d = all.get_device_at_index(i)?;
            if d.get_friendlyname()?.contains(name) {
                return Ok(d);
            }
        }
        Err(anyhow!("device not found: {name}"))
    };
    let fmt = WaveFormat::new(32, 32, SampleType::Float, RATE, 2, None);
    let mode = || StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: 1_000_000,
    };
    let play_dev = open(tap.unwrap_or("CABLE Input"), Direction::Render)?;
    let mut play = play_dev.get_iaudioclient()?;
    let mut periods = [480; 2];
    if play_ms > 0.0 {
        periods[0] = small(&mut play, play_ms)?;
    } else {
        play.initialize_client(&fmt, Direction::Render, mode(), None)?;
    }
    let render = play.get_audiorenderclient()?;
    let target = target.min(play.get_buffer_size()? as usize);
    let mut rec = match tap {
        Some(name) => open(name, Direction::Render)?,
        None => open("CABLE Output", Direction::Capture)?,
    }
    .get_iaudioclient()?;
    if rec_ms > 0.0 {
        periods[1] = small(&mut rec, rec_ms)?;
    } else {
        rec.initialize_client(&fmt, Direction::Capture, mode(), None)?;
    }
    let cap = rec.get_audiocaptureclient()?;

    rec.start_stream()?;
    let (mut n, mut sent, mut heard) = (0usize, Vec::new(), Vec::new());
    let (mut hold, mut starved, mut started) = (0usize, 0, false);
    let mut q: VecDeque<u8> = VecDeque::new();
    let end = Instant::now() + Duration::from_secs(6);
    while Instant::now() < end {
        let queued = play.get_current_padding()? as usize;
        if queued == 0 && started {
            starved += 1;
        }
        if queued < target {
            let frames = target - queued;
            let mut b = Vec::with_capacity(frames * 8);
            for _ in 0..frames {
                let k = n % (RATE / 4);
                if k == 0 {
                    sent.push(Instant::now());
                }
                let v: f32 = if k < 24 { amp } else { 0.0 };
                b.extend_from_slice(&v.to_le_bytes());
                b.extend_from_slice(&v.to_le_bytes());
                n += 1;
            }
            render.write_to_device(&b, None)?;
        }
        if !started {
            play.start_stream()?;
            started = true;
        }
        while cap.get_next_packet_size()?.unwrap_or(0) > 0 {
            cap.read_from_device_to_deque(&mut q)?;
        }
        let now = Instant::now();
        while q.len() >= 8 {
            let f: Vec<u8> = q.drain(..8).collect();
            if f32::from_le_bytes([f[0], f[1], f[2], f[3]]) > amp / 2.0 && hold == 0 {
                heard.push(now);
                hold = RATE / 10;
            }
            hold = hold.saturating_sub(1);
        }
        thread::sleep(Duration::from_millis(1));
    }
    let mut lat: Vec<f32> = sent
        .iter()
        .filter_map(|t| {
            heard
                .iter()
                .find(|h| *h > t)
                .map(|h| (*h - *t).as_secs_f32() * 1000.0)
        })
        .filter(|ms| *ms < 240.0)
        .collect();
    lat.sort_by(f32::total_cmp);
    if lat.is_empty() {
        return Err(anyhow!("no clicks heard"));
    }
    println!(
        "{:<34} queue {target:>4} | ms: min {:.1} median {:.1} max {:.1} | queue empty {starved}x | periods {periods:?} frames",
        tap.map_or("virtual mic".into(), |n| format!("loopback of {n}")),
        lat[0], lat[lat.len() / 2], lat[lat.len() - 1],
    );
    Ok(())
}

fn find(name: &str, input: bool) -> Result<cpal::Device> {
    cpal::default_host()
        .devices()?
        .find(|d| {
            let n = d.description().map(|x| x.to_string()).unwrap_or_default();
            n.contains(name)
                && if input {
                    d.default_input_config().is_ok()
                } else {
                    d.default_output_config().is_ok()
                }
        })
        .ok_or_else(|| anyhow!("device not found: {name}"))
}

/// A click every 250 ms gives latency; the tone between clicks gives level.
fn cable_test(frames: u32, play_first: bool, tap: bool) -> Result<()> {
    use std::sync::{Arc, Mutex};
    let out = find("CABLE Input", false)?;
    // `tap` records what Windows sends into the cable: our own delay, without the driver
    let mic = if tap {
        find("CABLE Input", false)?
    } else {
        find("CABLE Output", true)?
    };
    let (oc, ic) = (
        out.default_output_config()?,
        if tap {
            mic.default_output_config()?
        } else {
            mic.default_input_config()?
        },
    );
    let fix = |mut c: cpal::StreamConfig| {
        if frames > 0 {
            c.buffer_size = cpal::BufferSize::Fixed(frames);
        }
        c
    };
    let clicks: Arc<Mutex<Vec<Instant>>> = Default::default();
    let heard: Arc<Mutex<(Vec<Instant>, Vec<f32>)>> = Default::default();
    let (och, ich) = (oc.channels() as usize, ic.channels() as usize);
    let (orate, irate) = (oc.sample_rate() as u64, ic.sample_rate() as usize);

    let c2 = clicks.clone();
    let mut n = 0u64;
    let play = out.build_output_stream(
        fix(oc.config()),
        move |b: &mut [f32], _: &cpal::OutputCallbackInfo| {
            for f in b.chunks_mut(och) {
                let k = n % (orate / 4);
                let v = if k < 24 {
                    if k == 0 {
                        c2.lock().unwrap().push(Instant::now());
                    }
                    0.9
                } else {
                    let t = (n % orate) as f32 / orate as f32;
                    TONE_AMP * (std::f32::consts::TAU * TONE_HZ * t).sin()
                };
                f.fill(v);
                n += 1;
            }
        },
        |e| eprintln!("{e}"),
        None,
    )?;
    let h2 = heard.clone();
    let mut hold = 0usize;
    let rec = mic.build_input_stream(
        fix(ic.config()),
        move |b: &[f32], _: &cpal::InputCallbackInfo| {
            let now = Instant::now();
            let mut h = h2.lock().unwrap();
            for f in b.chunks(ich) {
                if f[0] > 0.5 && hold == 0 {
                    h.0.push(now);
                    hold = irate / 10;
                }
                hold = hold.saturating_sub(1);
                h.1.push(if f[0].abs() > 0.2 { 0.0 } else { f[0] });
            }
        },
        |e| eprintln!("{e}"),
        None,
    )?;
    if play_first {
        play.play()?;
        thread::sleep(Duration::from_millis(500));
        rec.play()?;
    } else {
        rec.play()?;
        thread::sleep(Duration::from_millis(500));
        play.play()?;
    }
    thread::sleep(Duration::from_secs(4));
    drop((play, rec));
    let (c, h) = (clicks.lock().unwrap(), heard.lock().unwrap());
    let mut lat: Vec<f32> = c
        .iter()
        .filter_map(|t| {
            h.0.iter()
                .find(|x| *x > t)
                .map(|x| (*x - *t).as_secs_f32() * 1000.0)
        })
        .filter(|ms| *ms < 200.0)
        .collect();
    lat.sort_by(f32::total_cmp);
    print!(
        "{} buffer {frames:>4} {:<10} tone {:.1} dB | clicks sent {} heard {}",
        if tap {
            "before driver"
        } else {
            "virtual mic  "
        },
        if play_first {
            "play first"
        } else {
            "mic first"
        },
        tone_db(&h.1),
        c.len(),
        h.0.len()
    );
    if !lat.is_empty() {
        print!(
            " | latency ms: min {:.1} median {:.1} max {:.1}",
            lat[0],
            lat[lat.len() / 2],
            lat[lat.len() - 1]
        );
    }
    println!();
    Ok(())
}

/// Beep on the PC speaker every 500 ms and find the beeps in the phone's mic stream.
/// The result includes the PC speaker's own delay, so the real mic path is faster.
fn phone_test(secs: u64, amp: f32) -> Result<()> {
    use std::sync::{Arc, Mutex};
    let mut sock = std::net::TcpStream::connect("127.0.0.1:4010")?;
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(Duration::from_secs(3)))?;
    let dev = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| anyhow!("no output device"))?;
    let cfg = dev.default_output_config()?.config();
    let (ch, rate) = (cfg.channels as usize, cfg.sample_rate as u64);
    let beeps: Arc<Mutex<Vec<Instant>>> = Default::default();
    let b2 = beeps.clone();
    let mut n = 0u64;
    let stream = dev.build_output_stream(
        cfg,
        move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let now = Instant::now();
            for (i, f) in out.chunks_mut(ch).enumerate() {
                let k = n % (rate / 2);
                if k == 0 {
                    b2.lock()
                        .unwrap()
                        .push(now + Duration::from_secs_f64(i as f64 / rate as f64));
                }
                let on = k < rate / 50;
                let v = (std::f32::consts::TAU * 3000.0 * k as f32 / rate as f32).sin();
                f.fill(if on { amp * v } else { 0.0 });
                n += 1;
            }
        },
        |e| eprintln!("{e}"),
        None,
    )?;

    let start = Instant::now();
    let mut block = [0u8; 8 + 960];
    let (mut blocks, mut pcm, mut delays) = (Vec::new(), Vec::<f32>::new(), Vec::<i64>::new());
    let mut playing = false;
    while start.elapsed() < Duration::from_secs(secs) {
        sock.read_exact(&mut block)?;
        blocks.push(Instant::now());
        let d = i64::from_le_bytes(block[..8].try_into()?);
        if d >= 0 {
            delays.push(d);
        }
        pcm.extend(
            block[8..]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0),
        );
        if !playing {
            stream.play()?;
            playing = true;
        }
    }
    drop(stream);
    let first = blocks[0].duration_since(start).as_millis();
    let zero = pcm.iter().filter(|v| **v == 0.0).count() as f32 / pcm.len() as f32;
    let rms = (pcm.iter().map(|v| v * v).sum::<f32>() / pcm.len() as f32).sqrt();
    println!(
        "first audio after {first} ms | {} blocks in {secs} s | level {:.1} dB | exact zeros {:.0}%",
        blocks.len(),
        20.0 * rms.max(1e-7).log10(),
        zero * 100.0
    );
    // 3 kHz energy in 1 ms steps
    let e: Vec<f32> = pcm
        .chunks_exact(48)
        .map(|c| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in c.iter().enumerate() {
                let a = std::f32::consts::TAU * 3000.0 * i as f32 / 48000.0;
                re += v * a.cos();
                im += v * a.sin();
            }
            (re * re + im * im).sqrt() / 24.0
        })
        .collect();
    // Line up every beep and average, so quiet beeps still stand out from room noise.
    let beeps = beeps.lock().unwrap();
    let fold = |set: &[Instant]| -> Option<(usize, f32)> {
        let mut sum = vec![0.0f32; 450];
        let mut cnt = vec![0u32; 450];
        for t in set {
            let from = blocks.partition_point(|b| b < t);
            for (bi, at) in blocks.iter().enumerate().skip(from) {
                let ms = at.duration_since(*t).as_millis() as usize;
                if ms >= 440 {
                    break;
                }
                // a block arrives when its last sample is ready
                for k in 0..10 {
                    if ms + k >= 9 {
                        sum[ms + k - 9] += e[bi * 10 + k];
                        cnt[ms + k - 9] += 1;
                    }
                }
            }
        }
        let avg: Vec<f32> = sum
            .iter()
            .zip(&cnt)
            .map(|(s, c)| s / (*c).max(1) as f32)
            .collect();
        let mut sorted = avg.clone();
        sorted.sort_by(f32::total_cmp);
        let (floor, top) = (sorted[sorted.len() / 2], sorted[sorted.len() - 5]);
        let onset = avg.iter().position(|v| *v > floor + (top - floor) * 0.5)?;
        Some((onset, top / floor.max(1e-9)))
    };
    let all: Vec<Instant> = beeps.iter().copied().skip(2).collect();
    let half = all.len() / 2;
    for (name, set) in [
        ("all", &all[..]),
        ("first half", &all[..half]),
        ("second half", &all[half..]),
    ] {
        if let Some((ms, snr)) = fold(set) {
            println!(
                "speaker + air + mic + USB, {name}: {ms} ms ({} beeps, {snr:.1}x over background)",
                set.len()
            );
        }
    }
    delays.sort();
    if !delays.is_empty() {
        println!(
            "phone mic delay reported by Android: median {:.1} ms, p95 {:.1} ms",
            delays[delays.len() / 2] as f32 / 1000.0,
            delays[delays.len() * 95 / 100] as f32 / 1000.0
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("tone") => tone(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5)),
        Some("mute-test") => mute_test(),
        Some("phone-test") => phone_test(
            args.get(1).and_then(|s| s.parse().ok()).unwrap_or(12),
            args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.05),
        ),
        Some("direct-test") => direct_test(
            args.get(1).and_then(|s| s.parse().ok()).unwrap_or(960),
            args.get(2).map(String::as_str).filter(|s| *s != "-"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0.9),
            args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            args.get(5).and_then(|s| s.parse().ok()).unwrap_or(0.0),
        ),
        Some("defaults") => defaults(),
        Some("cable-test") => cable_test(
            args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0),
            args.get(2).is_some_and(|s| s == "play"),
            args.get(3).is_some_and(|s| s == "tap"),
        ),
        _ => list(),
    }
}
