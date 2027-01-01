//! Try the engine without the app.

use std::{
    collections::HashMap,
    net::SocketAddr,
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use soundsetu_engine::{
    connect, device, receive_audio, send_audio, testing::split_tone, urgent_thread, version,
    Capabilities, Control, DeviceId, Identity, Input, Link, Listener, Playout, Quality, Source,
    PROTOCOL_VERSION,
};
use tokio::time::{interval, sleep_until};

const HELP: &str = "\
soundsetu-cli devices
soundsetu-cli send     (--listen ADDRESS | --connect ADDRESS#KEY) [options]
soundsetu-cli receive  (--listen ADDRESS | --connect ADDRESS#KEY) [options]

One side listens and prints the ADDRESS#KEY for the other side. Use 127.0.0.1:47800 on one PC,
or 0.0.0.0:47800 to be reachable from the network. Nothing asks for a password yet, so stop the
listener when you are done.

  --from mic|mic:NAME|system|system:NAME|tone:HZ   what to send (default: mic)
  --quality voice|balanced|music|lossless          default: balanced
  --to speaker|speaker:NAME|none|gaps              where to play it (default: speaker);
                                                   gaps only shows breaks in the network
  --level 0.05                                     loudness of the test tone, up to 1
  --volume 1                                       loudness of the speaker, 0 to 1
  --check HZ                                       with '--to none': expect this tone, report flaws
  --seconds N                                      stop after this time
";

fn main() -> Result<()> {
    soundsetu_engine::runtime()?.block_on(run())
}

async fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let mut options = HashMap::new();
    while let Some(name) = args.next() {
        let name = name.strip_prefix("--").unwrap_or_default().to_string();
        let known = [
            "listen", "connect", "from", "quality", "to", "level", "volume", "check", "seconds",
        ];
        if !known.contains(&name.as_str()) {
            bail!("unknown option\n\n{HELP}");
        }
        let value = args
            .next()
            .with_context(|| format!("--{name} needs a value"))?;
        options.insert(name, value);
    }
    let get = |name: &str| options.get(name).map(String::as_str);
    let stop = match get("seconds") {
        Some(s) => Instant::now() + Duration::from_secs(s.parse().context("--seconds")?),
        None => Instant::now() + Duration::from_secs(365 * 24 * 3600),
    };
    match command.as_str() {
        "devices" => {
            for port in device::ports()? {
                let kind = if port.is_input { "mic    " } else { "speaker" };
                println!("{kind}  {}\n         {}", port.name, port.id);
            }
            Ok(())
        }
        "send" => {
            let level = get("level").unwrap_or("0.05").parse().context("--level")?;
            let source = source(get("from").unwrap_or("mic"), level)?;
            let quality = match get("quality").unwrap_or("balanced") {
                "voice" => Quality::Voice,
                "balanced" => Quality::Balanced,
                "music" => Quality::Music,
                "lossless" => Quality::Lossless,
                other => bail!("unknown quality {other}"),
            };
            send(link(&get).await?, source, quality, stop).await
        }
        "receive" => {
            let to = get("to").unwrap_or("speaker");
            let volume = get("volume").unwrap_or("1").parse().context("--volume")?;
            let check = get("check")
                .map(str::parse)
                .transpose()
                .context("--check")?;
            receive(link(&get).await?, to, volume, check, stop).await
        }
        _ => {
            println!("SoundSetu {}\n\n{HELP}", version());
            Ok(())
        }
    }
}

fn source(text: &str, level: f64) -> Result<Source> {
    let (kind, name) = match text.split_once(':') {
        Some((kind, name)) => (kind, Some(name.to_string())),
        None => (text, None),
    };
    Ok(match (kind, name) {
        ("mic", name) => Source::Device(Input::Mic(name)),
        ("system", name) => Source::Device(Input::System(name)),
        ("tone", Some(hz)) => Source::Tone {
            hz: hz.parse().context("tone:HZ")?,
            level,
        },
        _ => bail!("unknown source {text}"),
    })
}

async fn link<'a>(get: &impl Fn(&str) -> Option<&'a str>) -> Result<Link> {
    let hello = Control::Hello {
        id: DeviceId(format!("cli-{}", std::process::id())),
        name: "SoundSetu CLI".into(),
        protocol_version: PROTOCOL_VERSION,
        caps: Capabilities::default(),
    };
    let link = match (get("listen"), get("connect")) {
        (Some(address), None) => {
            let listener = Listener::bind(address.parse().context("--listen")?, &Identity::new()?)?;
            println!(
                "listening on {}#{}",
                listener.address()?,
                listener.fingerprint()
            );
            loop {
                match listener.accept(&hello).await {
                    Ok(link) => break link,
                    Err(e) => println!("a connection failed: {e:#}"),
                }
            }
        }
        (None, Some(target)) => {
            let (address, key) = target
                .split_once('#')
                .ok_or_else(|| anyhow!("--connect needs ADDRESS#KEY"))?;
            let address: SocketAddr = address.parse().context("--connect")?;
            connect(address, key.parse()?, &Identity::new()?, &hello).await?
        }
        _ => bail!("use either --listen or --connect"),
    };
    println!("connected to {}", link.address());
    Ok(link)
}

async fn send(mut link: Link, source: Source, quality: Quality, stop: Instant) -> Result<()> {
    let sender = send_audio(&mut link, 1, source, quality).await?;
    println!("sending, {quality:?}");
    let mut tick = interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            message = link.receive() => match message {
                None | Some(Control::Bye) => bail!("the other device left"),
                Some(Control::Stats { rtt_ms, loss_pct, buffer_ms }) => println!(
                    "round trip {rtt_ms:.1} ms, lost {loss_pct:.2}%, buffer {buffer_ms:.0} ms"
                ),
                Some(_) => {}
            },
            _ = tick.tick() => if sender.failed() {
                bail!("the sound device stopped working");
            },
            _ = sleep_until(stop.into()) => break,
        }
    }
    drop(sender);
    link.close().await;
    Ok(())
}

async fn receive(
    mut link: Link,
    to: &str,
    volume: f32,
    check: Option<f64>,
    stop: Instant,
) -> Result<()> {
    let (stream_id, format) = loop {
        match link.receive().await {
            Some(Control::StreamStart { stream_id, format }) => break (stream_id, format),
            Some(_) => {}
            None => bail!("the other device left"),
        }
    };
    println!("receiving {format:?}");
    if to == "gaps" {
        return show_gaps(&link, stop).await;
    }
    let (mut playout, stats) = receive_audio(&link, stream_id, format)?;
    playout.volume = volume.clamp(0.0, 1.0);
    let running = match to.split_once(':').unwrap_or((to, "")) {
        ("none", _) => {
            thread::spawn(move || pretend_to_play(playout, check));
            None
        }
        ("speaker", name) => {
            let name = (!name.is_empty()).then(|| name.to_string());
            let open = move || device::play(name.as_deref(), false, playout);
            Some(tokio::task::spawn_blocking(open).await??)
        }
        _ => bail!("unknown output {to}"),
    };
    let mut tick = interval(Duration::from_secs(2));
    let (start, mut flaws) = (Instant::now(), 0);
    loop {
        tokio::select! {
            message = link.receive() => if matches!(message, None | Some(Control::Bye)) {
                break;
            },
            _ = tick.tick() => {
                if running.as_ref().is_some_and(|r| r.failed()) {
                    bail!("the speaker stopped working");
                }
                let s = stats.get();
                // -96 dB is complete silence, normal speech is about -30 to -10
                let level = 20.0 * stats.peak.take().max(1.6e-5).log10();
                println!(
                    "{:>5} s  level {:>3.0} dB  packets {}  lost {}  invented {} (+{})  restarts {}  \
                     buffer {:.1} ms  speed {:+.0} ppm  round trip {:.1} ms",
                    start.elapsed().as_secs(), level, s.received, s.lost, s.invented,
                    s.invented - flaws, s.restarts, s.buffer_ms, s.speed_ppm,
                    link.rtt().as_secs_f64() * 1000.0,
                );
                flaws = s.invented;
                let sent = Control::Stats {
                    rtt_ms: link.rtt().as_secs_f32() * 1000.0,
                    loss_pct: s.lost as f32 * 100.0 / (s.lost + s.received).max(1) as f32,
                    buffer_ms: s.buffer_ms,
                };
                if link.send(&sent).await.is_err() {
                    break;
                }
            },
            _ = sleep_until(stop.into()) => break,
        }
    }
    println!("finished: {:?}", stats.get());
    link.close().await;
    Ok(())
}

/// Print every time no sound arrived for a while.
async fn show_gaps(link: &Link, stop: Instant) -> Result<()> {
    let (audio, start) = (link.audio(), Instant::now());
    let mut last = start;
    let (mut packets, mut gaps) = (0, 0);
    while let Ok(Some(_)) = tokio::time::timeout_at(stop.into(), audio.receive()).await {
        let gap = last.elapsed();
        if packets > 0 && gap > Duration::from_millis(40) {
            gaps += 1;
            let at = start.elapsed().as_secs_f32();
            println!("{at:>7.2} s  nothing for {} ms", gap.as_millis());
        }
        last = Instant::now();
        packets += 1;
    }
    println!("finished: {packets} packets, {gaps} gaps");
    Ok(())
}

/// Ask for sound like a speaker would, without making any.
fn pretend_to_play(mut playout: Playout, check: Option<f64>) {
    urgent_thread();
    let (start, mut block, mut heard) = (Instant::now(), [0.0; 960], Vec::new());
    for n in 1..=u32::MAX {
        let due = start + Duration::from_millis(10) * n;
        thread::sleep(due.saturating_duration_since(Instant::now()));
        playout.fill(&mut block, Instant::now());
        let Some(hz) = check else { continue };
        heard.extend(block.as_chunks::<2>().0.iter().map(|s| s[0]));
        if heard.len() == 4800 {
            let (tone, rest) = split_tone(&heard, hz);
            let quality = 10.0 * (tone / rest.max(1e-12)).log10();
            // the first seconds are used to find the right delay
            if n > 500 && quality < 25.0 {
                println!("flaw at {:.1} s: {quality:.0} dB", n as f32 / 100.0);
            }
            heard.clear();
        }
    }
}
