//! Phase 0 spike: 10 ms audio packets over QUIC datagrams on this PC.
//! A UDP proxy between the two ends adds loss and jitter to imitate Wi-Fi.
//!   net-spike <seconds>
use std::{
    any::Any,
    collections::BinaryHeap,
    net::{SocketAddr, UdpSocket},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use quinn::{
    congestion::{Controller, ControllerFactory},
    ClientConfig, Endpoint, ServerConfig, TransportConfig,
};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
}

/// Audio has a fixed, known bitrate, so a loss must not shrink the send window.
/// The app lowers the bitrate itself when the network is bad.
#[derive(Clone)]
struct FixedWindow(u64);
impl Controller for FixedWindow {
    fn on_congestion_event(&mut self, _: Instant, _: Instant, _: bool, _: u64) {}
    fn on_mtu_update(&mut self, _: u16) {}
    fn window(&self) -> u64 {
        self.0
    }
    fn initial_window(&self) -> u64 {
        self.0
    }
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
impl ControllerFactory for FixedWindow {
    fn build(self: Arc<Self>, _: Instant, _: u16) -> Box<dyn Controller> {
        self.clone_box()
    }
}

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Forward packets both ways with loss and 0..jitter_ms extra delay.
fn proxy(server: SocketAddr, loss: f64, jitter_ms: f64) -> Result<SocketAddr> {
    let front = UdpSocket::bind("127.0.0.1:0")?;
    let back = UdpSocket::bind("127.0.0.1:0")?;
    // poll: on Windows a blocking recv that times out can lose a datagram
    front.set_nonblocking(true)?;
    back.set_nonblocking(true)?;
    let addr = front.local_addr()?;
    let client: Arc<Mutex<Option<SocketAddr>>> = Default::default();
    for to_server in [true, false] {
        let (rx, tx) = if to_server {
            (&front, &back)
        } else {
            (&back, &front)
        };
        let (rx, tx, client) = (rx.try_clone()?, tx.try_clone()?, client.clone());
        thread::spawn(move || {
            let mut rng = Rng(if to_server {
                0x9E3779B97F4A7C15
            } else {
                0xD1B54A32D192ED03
            });
            let mut q: BinaryHeap<std::cmp::Reverse<(Instant, u64, Vec<u8>)>> = BinaryHeap::new();
            let (mut buf, mut id) = (vec![0u8; 2048], 0u64);
            loop {
                let mut idle = true;
                while let Ok((n, from)) = rx.recv_from(&mut buf) {
                    idle = false;
                    if to_server {
                        *client.lock().unwrap() = Some(from);
                    }
                    if rng.unit() >= loss {
                        let at = Instant::now()
                            + Duration::from_secs_f64(rng.unit() * jitter_ms / 1000.0);
                        q.push(std::cmp::Reverse((at, id, buf[..n].to_vec())));
                        id += 1;
                    }
                }
                while q.peek().is_some_and(|p| p.0 .0 <= Instant::now()) {
                    let p = q.pop().unwrap().0 .2;
                    let dst = if to_server {
                        Some(server)
                    } else {
                        *client.lock().unwrap()
                    };
                    if let Some(d) = dst {
                        let _ = tx.send_to(&p, d);
                    }
                }
                if idle {
                    thread::sleep(Duration::from_millis(1));
                }
            }
        });
    }
    Ok(addr)
}

fn pct(v: &[f64], p: f64) -> f64 {
    v[((v.len() - 1) as f64 * p) as usize]
}

async fn run(
    name: &str,
    secs: u64,
    loss: f64,
    jitter_ms: f64,
    payload: usize,
    frame_ms: u64,
    tuned: bool,
) -> Result<String> {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
    let der = CertificateDer::from(cert.cert);
    let key = PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der());
    let server = Endpoint::server(
        ServerConfig::with_single_cert(vec![der.clone()], key.into())?,
        "127.0.0.1:0".parse()?,
    )?;
    let via = if loss + jitter_ms > 0.0 {
        proxy(server.local_addr()?, loss, jitter_ms)?
    } else {
        server.local_addr()?
    };
    let mut roots = rustls::RootCertStore::empty();
    roots.add(der)?;
    let mut client = Endpoint::client("127.0.0.1:0".parse()?)?;
    let mut cfg = ClientConfig::with_root_certificates(Arc::new(roots))?;
    if tuned {
        let mut t = TransportConfig::default();
        t.congestion_controller_factory(Arc::new(FixedWindow(256 * 1024)));
        // room for about 40 ms of audio; older packets are dropped, not queued
        t.datagram_send_buffer_size((payload + 12) * (40 / frame_ms as usize));
        cfg.transport_config(Arc::new(t));
    }
    client.set_default_client_config(cfg);

    let epoch = Instant::now();
    let recv = tokio::spawn(async move {
        let conn = server.accept().await.unwrap().await.unwrap();
        let mut got: Vec<(u32, f64)> = Vec::new();
        while let Ok(d) = conn.read_datagram().await {
            let seq = u32::from_le_bytes(d[..4].try_into().unwrap());
            let sent = f64::from_le_bytes(d[4..12].try_into().unwrap());
            got.push((seq, (epoch.elapsed().as_secs_f64() - sent) * 1000.0));
        }
        got
    });
    let conn = client.connect(via, "localhost")?.await?;
    let max = conn.max_datagram_size();
    let c2 = conn.clone();
    let total = (secs * 1000 / frame_ms) as u32;
    // audio callbacks run on their own thread, so send from one too
    let refused = tokio::task::spawn_blocking(move || {
        let start = Instant::now();
        let mut refused = 0;
        for i in 0..total {
            let at = start + Duration::from_millis(frame_ms) * i;
            thread::sleep(at.saturating_duration_since(Instant::now()));
            let mut p = vec![0u8; payload + 12];
            p[..4].copy_from_slice(&i.to_le_bytes());
            p[4..12].copy_from_slice(&epoch.elapsed().as_secs_f64().to_le_bytes());
            if c2.send_datagram(p.into()).is_err() {
                refused += 1;
            }
        }
        refused
    })
    .await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let rtt = conn.rtt();
    conn.close(0u32.into(), b"done");
    let got = recv.await?;
    let have: std::collections::HashSet<u32> = got.iter().map(|g| g.0).collect();
    let missing: Vec<u32> = (0..total).filter(|i| !have.contains(i)).take(8).collect();
    let mut lat: Vec<f64> = got.iter().map(|g| g.1).collect();
    lat.sort_by(f64::total_cmp);
    if lat.is_empty() {
        return Ok(format!("{name}: nothing received, refused {refused}"));
    }
    Ok(format!(
        "{name}: sent {total} lost {:.2}% refused {refused} | delay ms p50 {:.1} p95 {:.1} p99 {:.1} max {:.1} | rtt {:.1} ms | max datagram {max:?} | first missing {missing:?}",
        100.0 * (total as usize - got.len()) as f64 / total as f64,
        pct(&lat, 0.5), pct(&lat, 0.95), pct(&lat, 0.99), lat[lat.len() - 1],
        rtt.as_secs_f64() * 1000.0
    ))
}

#[tokio::main]
async fn main() -> Result<()> {
    unsafe { timeBeginPeriod(1) };
    let secs = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(45);
    let (a, b, c, d) = tokio::join!(
        run("direct, PCM, tuned", secs, 0.0, 0.0, 960, 5, true),
        run("bad Wi-Fi, Opus, tuned", secs, 0.02, 15.0, 320, 10, true),
        run("bad Wi-Fi, PCM, default", secs, 0.02, 15.0, 960, 5, false),
        run("bad Wi-Fi, PCM, tuned", secs, 0.02, 15.0, 960, 5, true),
    );
    println!("{}\n{}\n{}\n{}", a?, b?, c?, d?);
    Ok(())
}
