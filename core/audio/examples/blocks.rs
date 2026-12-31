//! How the default microphone delivers its sound: block sizes and the time between them.
//! Big gaps mean more delay. Run it on every new phone model (docs/adr/0002).
use cpal::{traits::*, BufferSize, StreamConfig};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
fn main() {
    let device = cpal::default_host().default_input_device().unwrap();
    println!("default {:?}", device.default_input_config());
    for (channels, size) in [
        (1, BufferSize::Default),
        (2, BufferSize::Default),
        (1, BufferSize::Fixed(96)),
        (1, BufferSize::Fixed(192)),
        (1, BufferSize::Fixed(480)),
    ] {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l2 = log.clone();
        let errors = Arc::new(Mutex::new(Vec::new()));
        let e2 = errors.clone();
        let s = device.build_input_stream::<f32, _, _>(
            StreamConfig {
                channels,
                sample_rate: 48_000,
                buffer_size: size,
            },
            move |d, _| {
                l2.lock()
                    .unwrap()
                    .push((Instant::now(), d.len() / channels as usize))
            },
            move |e| e2.lock().unwrap().push(e.to_string()),
            None,
        );
        let s = match s {
            Ok(s) => s,
            Err(e) => {
                println!("{channels} {size:?}: {e}");
                continue;
            }
        };
        s.play().unwrap();
        std::thread::sleep(Duration::from_secs(3));
        println!("buffer {:?}", s.buffer_size());
        drop(s);
        let log = log.lock().unwrap();
        let mut gaps: Vec<f64> = log
            .windows(2)
            .skip(5)
            .map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1e3)
            .collect();
        gaps.sort_by(f64::total_cmp);
        let at = |p: f64| {
            gaps.get(((gaps.len().max(1) - 1) as f64 * p) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        println!("{channels} ch {size:?}: {} blocks, sizes {:?}, gap p50 {:.1} p90 {:.1} p99 {:.1} max {:.1} ms, {:?}", log.len(),
            log.iter().map(|x| x.1).collect::<std::collections::BTreeSet<_>>(), at(0.5), at(0.9), at(0.99), at(1.0), errors.lock().unwrap());
    }
}
