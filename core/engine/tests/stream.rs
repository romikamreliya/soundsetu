//! A tone through the real sender, a real QUIC connection with 2% loss, and the real playout.

use std::{
    net::{SocketAddr, UdpSocket},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use soundsetu_engine::{
    connect, receive_audio, send_audio, testing::tone_quality, Control, DeviceId, Identity,
    Listener, Quality, Snapshot, Source, PROTOCOL_VERSION,
};

fn hello() -> Control {
    Control::Hello {
        id: DeviceId("test".into()),
        name: "Test".into(),
        protocol_version: PROTOCOL_VERSION,
        caps: Default::default(),
    }
}

/// Forwards UDP both ways and drops packets of the sender after the first second.
fn bad_network(to: SocketAddr, loss: f64) -> SocketAddr {
    let front = UdpSocket::bind("127.0.0.1:0").unwrap();
    let back = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = front.local_addr().unwrap();
    let client = Arc::new(Mutex::new(None));
    let (front2, back2, client2) = (
        front.try_clone().unwrap(),
        back.try_clone().unwrap(),
        client.clone(),
    );
    thread::spawn(move || {
        let (mut buf, mut seed, start) = ([0; 2048], 1u32, Instant::now());
        while let Ok((n, from)) = front.recv_from(&mut buf) {
            *client.lock().unwrap() = Some(from);
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let lost = (seed >> 8) as f64 / (1 << 24) as f64 <= loss;
            if !lost || start.elapsed() < Duration::from_secs(1) {
                let _ = back.send_to(&buf[..n], to);
            }
        }
    });
    thread::spawn(move || {
        let mut buf = [0; 2048];
        while let Ok(n) = back2.recv(&mut buf) {
            if let Some(client) = *client2.lock().unwrap() {
                let _ = front2.send_to(&buf[..n], client);
            }
        }
    });
    address
}

async fn play(quality: Quality, loss: f64) -> (Vec<f32>, Snapshot) {
    let listener =
        Listener::bind("127.0.0.1:0".parse().unwrap(), &Identity::new().unwrap()).unwrap();
    let mut to = listener.address().unwrap();
    if loss > 0.0 {
        to = bad_network(to, loss);
    }
    let (me, id) = (hello(), Identity::new().unwrap());
    let (a, b) = tokio::join!(
        listener.accept(&me),
        connect(to, listener.fingerprint(), &id, &me)
    );
    let (mut player, mut recorder) = (a.unwrap(), b.unwrap());
    let tone = Source::Tone {
        hz: 1000.0,
        level: 0.3,
    };
    let sender = send_audio(&mut recorder, 1, tone, quality).await.unwrap();
    let Some(Control::StreamStart { stream_id, format }) = player.receive().await else {
        panic!("no stream was announced");
    };
    let (mut playout, stats) = receive_audio(&player, stream_id, format).unwrap();
    // a speaker with 10 ms blocks that keeps everything it plays
    let heard = tokio::task::spawn_blocking(move || {
        let (start, mut heard, mut block) = (Instant::now(), Vec::new(), [0.0; 960]);
        for n in 1..=800 {
            let due = start + Duration::from_millis(10) * n;
            thread::sleep(due.saturating_duration_since(Instant::now()));
            playout.fill(&mut block, Instant::now());
            heard.extend(block.as_chunks::<2>().0.iter().map(|s| s[0]));
        }
        heard
    })
    .await
    .unwrap();
    drop(sender);
    recorder.close().await;
    (heard, stats.get())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tone_arrives_clean() {
    let (a, b) = tokio::join!(
        tokio::spawn(play(Quality::Balanced, 0.0)),
        tokio::spawn(play(Quality::Lossless, 0.0))
    );
    for (heard, stats) in [a.unwrap(), b.unwrap()] {
        let snr = tone_quality(&heard[2 * 48_000..], 1000.0);
        println!("{snr:.1} dB, {stats:?}");
        // a busy PC can make a few packets late; the exact timing is tested in `playout`
        assert!(stats.invented <= 10 && stats.restarts == 0, "{stats:?}");
        assert!(snr > 15.0, "{snr} dB, {stats:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_percent_loss_is_hidden() {
    let (a, b) = tokio::join!(
        tokio::spawn(play(Quality::Balanced, 0.02)),
        tokio::spawn(play(Quality::Lossless, 0.02))
    );
    for (heard, stats) in [a.unwrap(), b.unwrap()] {
        let snr = tone_quality(&heard[2 * 48_000..], 1000.0);
        println!("{snr:.1} dB, {stats:?}");
        assert!(stats.lost > 3, "the loss did not happen: {stats:?}");
        assert_eq!(stats.restarts, 0);
        assert!(snr > 10.0, "{snr} dB, {stats:?}");
    }
}
