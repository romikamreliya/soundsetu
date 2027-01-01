//! Finding the other device. PCs ask the whole network once a second, phones answer. The phone is
//! the one that listens, so no hole in the PC's firewall is needed.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;

/// Where phones wait for questions.
pub const PORT: u16 = 47810;

/// Question and answer look the same. Nothing in it is trusted: the connection checks the key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beacon {
    /// Protocol version. The name marks the packet as ours.
    pub soundsetu: u16,
    /// Fingerprint of the device's certificate.
    pub id: String,
    pub name: String,
    pub is_pc: bool,
    /// Where the phone accepts connections. 0 for PCs.
    pub port: u16,
    /// The device this one wants to be connected to.
    pub wants: Option<String>,
}

pub struct Finder(UdpSocket);

impl Finder {
    pub async fn new(address: SocketAddr) -> Result<Self> {
        let socket = UdpSocket::bind(address)
            .await
            .with_context(|| format!("listen on {address}"))?;
        socket.set_broadcast(true)?;
        Ok(Self(socket))
    }

    /// Failures do not matter: it is repeated every second.
    pub async fn send(&self, beacon: &Beacon, to: SocketAddr) {
        if let Ok(bytes) = serde_json::to_vec(beacon) {
            let _ = self.0.send_to(&bytes, to).await;
        }
    }

    pub async fn receive(&self) -> (Beacon, SocketAddr) {
        let mut buffer = [0; 1500];
        loop {
            match self.0.recv_from(&mut buffer).await {
                Ok((n, from)) => {
                    if let Ok(beacon) = serde_json::from_slice(&buffer[..n]) {
                        return (beacon, from);
                    }
                }
                // Windows reports here that nobody listened at an address we asked
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            }
        }
    }
}

/// Address and broadcast address of every network this device is in.
pub fn networks() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    all.iter()
        // rmnet and ccmni are mobile data
        .filter(|i| !i.name.starts_with("rmnet") && !i.name.starts_with("ccmni"))
        .filter_map(|i| match &i.addr {
            if_addrs::IfAddr::V4(a) if !a.ip.is_loopback() && !a.ip.is_link_local() => {
                Some((a.ip, a.broadcast.unwrap_or(Ipv4Addr::BROADCAST)))
            }
            _ => None,
        })
        .collect()
}

/// The address people should type on the other device.
pub fn own_address() -> Option<IpAddr> {
    let all = networks();
    let home = |ip: &Ipv4Addr| ip.octets()[0] == 192;
    all.iter()
        .map(|(ip, _)| *ip)
        .find(home)
        .or_else(|| all.first().map(|(ip, _)| *ip))
        .map(IpAddr::V4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn questions_arrive_and_noise_is_skipped() {
        let local: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let (pc, phone) = (
            Finder::new(local).await.unwrap(),
            Finder::new(local).await.unwrap(),
        );
        let to = phone.0.local_addr().unwrap();
        pc.0.send_to(b"hello?", to).await.unwrap();
        pc.0.send_to(&[0xff; 1400], to).await.unwrap();
        let question = Beacon {
            soundsetu: 1,
            id: "ab".into(),
            name: "My PC".into(),
            is_pc: true,
            port: 0,
            wants: None,
        };
        pc.send(&question, to).await;
        let (got, from) = phone.receive().await;
        assert_eq!((got, from), (question, pc.0.local_addr().unwrap()));
    }
}
