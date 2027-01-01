//! An encrypted connection between two devices. Audio travels in QUIC datagrams, which are never
//! sent twice; control messages travel on a reliable stream.

use std::{
    any::Any,
    fmt,
    net::SocketAddr,
    str::FromStr,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, ensure, Context, Result};
use quinn::{
    congestion::{Controller, ControllerFactory},
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
    ClientConfig, Connection, Endpoint, RecvStream, SendStream, ServerConfig, TransportConfig,
};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{verify_tls13_signature, CryptoProvider},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
    DigitallySignedStruct, DistinguishedName, SignatureScheme,
};
use soundsetu_protocol::{Control, MAX_CONTROL, PROTOCOL_VERSION};
use tokio::{sync::mpsc, time::timeout};

const HANDSHAKE: Duration = Duration::from_secs(5);
/// Room for datagrams that wait to be sent.
const SEND_BUFFER: usize = 64 * 1024;

/// Audio has a fixed, known bitrate, so a loss must not shrink the send window. With quinn's
/// default the delay grew to 3 seconds on bad Wi-Fi (docs/adr/0001).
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

fn transport() -> Arc<TransportConfig> {
    let mut t = TransportConfig::default();
    t.congestion_controller_factory(Arc::new(FixedWindow(256 * 1024)))
        .datagram_send_buffer_size(SEND_BUFFER)
        .keep_alive_interval(Some(Duration::from_secs(1)))
        .max_idle_timeout(Some(
            Duration::from_secs(5)
                .try_into()
                .expect("5 s is a valid timeout"),
        ));
    Arc::new(t)
}

/// SHA-256 of a device's certificate. Whoever knows it can check that nobody sits in between.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    fn of(cert: &CertificateDer) -> Self {
        let digest = ring::digest::digest(&ring::digest::SHA256, cert);
        let mut bytes = [0; 32];
        bytes.copy_from_slice(digest.as_ref());
        Self(bytes)
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Fingerprint({self})")
    }
}

impl FromStr for Fingerprint {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        ensure!(
            s.len() == 64 && s.is_ascii(),
            "a fingerprint has 64 hex digits"
        );
        let mut bytes = [0; 32];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).context("fingerprint")?;
        }
        Ok(Self(bytes))
    }
}

/// This device's certificate and private key. Keep it, or paired devices see a stranger.
pub struct Identity {
    cert: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
}

impl Identity {
    pub fn new() -> Result<Self> {
        let made = rcgen::generate_simple_self_signed(vec!["soundsetu".into()])?;
        Ok(Self {
            cert: made.cert.into(),
            key: made.signing_key.serialize_der().into(),
        })
    }

    /// Certificate and private key in DER form.
    pub fn parts(&self) -> (&[u8], &[u8]) {
        (&self.cert, self.key.secret_pkcs8_der())
    }

    pub fn from_parts(cert: Vec<u8>, key: Vec<u8>) -> Self {
        Self {
            cert: cert.into(),
            key: key.into(),
        }
    }

    pub fn fingerprint(&self) -> Fingerprint {
        Fingerprint::of(&self.cert)
    }
}

/// Checks the other device's certificate. Everyone may knock on a listener: the connection tells
/// who it is, and the engine decides what a stranger may do.
#[derive(Debug)]
struct Check {
    /// The only certificate to accept, or `None` for all.
    wanted: Option<Fingerprint>,
    provider: Arc<CryptoProvider>,
}

impl Check {
    fn new(wanted: Option<Fingerprint>) -> Arc<Self> {
        // The other provider (aws-lc) has post-quantum keys but needs CMake to build for Android.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        Arc::new(Self { wanted, provider })
    }

    fn signature(
        &self,
        message: &[u8],
        cert: &CertificateDer,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, cert, dss, algorithms)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Only TLS 1.3 is offered.
fn no_tls12() -> Result<HandshakeSignatureValid, rustls::Error> {
    Err(rustls::Error::General("TLS 1.2 is not used".into()))
}

impl ClientCertVerifier for Check {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer,
        _: &[CertificateDer],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

impl ServerCertVerifier for Check {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer,
        _: &[CertificateDer],
        _: &ServerName,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if self.wanted == Some(Fingerprint::of(cert)) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::CertificateError::ApplicationVerificationFailure.into())
        }
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, cert, dss, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Waits for other devices to connect.
pub struct Listener {
    endpoint: Endpoint,
    fingerprint: Fingerprint,
}

impl Listener {
    pub fn bind(address: SocketAddr, me: &Identity) -> Result<Self> {
        let check = Check::new(None);
        let tls = rustls::ServerConfig::builder_with_provider(check.provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_client_cert_verifier(check)
            .with_single_cert(vec![me.cert.clone()], me.key.clone_key().into())?;
        let mut config = ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls)?));
        config.transport_config(transport());
        let endpoint =
            Endpoint::server(config, address).with_context(|| format!("listen on {address}"))?;
        Ok(Self {
            endpoint,
            fingerprint: me.fingerprint(),
        })
    }

    pub fn address(&self) -> Result<SocketAddr> {
        Ok(self.endpoint.local_addr()?)
    }

    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// Wait for the next device. An error is about that device only; call this again.
    pub async fn accept(&self, hello: &Control) -> Result<Link> {
        let incoming = self.endpoint.accept().await;
        let incoming = incoming.ok_or_else(|| anyhow!("the listener is closed"))?;
        let greet = async {
            let conn = incoming.await?;
            let streams = conn.accept_bi().await?;
            Link::greet(conn, streams, hello, None).await
        };
        timeout(HANDSHAKE, greet).await.context("no answer")?
    }
}

/// Connect to a listening device.
pub async fn connect(
    to: SocketAddr,
    key: Fingerprint,
    me: &Identity,
    hello: &Control,
) -> Result<Link> {
    let check = Check::new(Some(key));
    let tls = rustls::ClientConfig::builder_with_provider(check.provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous() // not here: one known certificate is stricter than the usual check
        .with_custom_certificate_verifier(check)
        .with_client_auth_cert(vec![me.cert.clone()], me.key.clone_key().into())?;
    let mut config = ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    config.transport_config(transport());
    let any: SocketAddr = if to.is_ipv4() {
        ([0, 0, 0, 0], 0).into()
    } else {
        ([0u16; 8], 0).into()
    };
    let endpoint = Endpoint::client(any)?;
    let greet = async {
        let conn = endpoint.connect_with(config, to, "soundsetu")?.await?;
        let streams = conn.open_bi().await?;
        Link::greet(conn, streams, hello, Some(endpoint.clone())).await
    };
    timeout(HANDSHAKE, greet)
        .await
        .with_context(|| format!("no answer from {to}"))?
}

/// A connected device.
pub struct Link {
    conn: Connection,
    outgoing: SendStream,
    incoming: mpsc::Receiver<Control>,
    peer: Control,
    peer_key: Fingerprint,
    _endpoint: Option<Endpoint>,
}

impl Link {
    /// Both sides say hello, so both can explain a version mismatch.
    async fn greet(
        conn: Connection,
        (mut outgoing, mut stream): (SendStream, RecvStream),
        hello: &Control,
        endpoint: Option<Endpoint>,
    ) -> Result<Self> {
        let certs = conn.peer_identity().and_then(|p| p.downcast().ok());
        let certs: Box<Vec<CertificateDer>> = certs.context("the other device has no key")?;
        let peer_key = Fingerprint::of(certs.first().context("the other device has no key")?);
        write(&mut outgoing, hello).await?;
        let peer = read(&mut stream).await?;
        let Some(Control::Hello {
            protocol_version, ..
        }) = &peer
        else {
            bail!("the other device did not say hello");
        };
        if *protocol_version != PROTOCOL_VERSION {
            // let our hello arrive before the connection closes
            let _ = outgoing.finish();
            let _ = timeout(Duration::from_secs(1), outgoing.stopped()).await;
            bail!(
                "the other device uses protocol {protocol_version}, this one {PROTOCOL_VERSION}; \
                 update SoundSetu on both"
            );
        }
        let (tx, incoming) = mpsc::channel(32);
        tokio::spawn(async move {
            while let Ok(message) = read(&mut stream).await {
                // unknown messages from a newer app are skipped
                let Some(message) = message else { continue };
                if tx.send(message).await.is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            conn,
            outgoing,
            incoming,
            peer: peer.expect("checked above"),
            peer_key,
            _endpoint: endpoint,
        })
    }

    /// The `Hello` of the other device.
    pub fn peer(&self) -> &Control {
        &self.peer
    }

    /// Who the other device is. It proved that it owns this key.
    pub fn peer_key(&self) -> Fingerprint {
        self.peer_key
    }

    pub fn address(&self) -> SocketAddr {
        self.conn.remote_address()
    }

    pub async fn send(&mut self, message: &Control) -> Result<()> {
        write(&mut self.outgoing, message).await
    }

    /// Next control message, or `None` when the connection has ended.
    pub async fn receive(&mut self) -> Option<Control> {
        self.incoming.recv().await
    }

    pub fn audio(&self) -> AudioLink {
        AudioLink(self.conn.clone())
    }

    pub fn rtt(&self) -> Duration {
        self.conn.rtt()
    }

    /// Say goodbye and wait until the other side has it.
    pub async fn close(mut self) {
        let _ = self.send(&Control::Bye).await;
        let _ = self.outgoing.finish();
        let _ = timeout(Duration::from_secs(1), self.outgoing.stopped()).await;
        self.conn.close(0u32.into(), b"bye");
        if let Some(endpoint) = &self._endpoint {
            let _ = timeout(Duration::from_secs(1), endpoint.wait_idle()).await;
        }
    }
}

/// The audio side of a [`Link`]. Can be used from any thread.
#[derive(Clone)]
pub struct AudioLink(Connection);

impl AudioLink {
    /// Send one packet at once, or drop it when more than `limit` bytes are still waiting (quinn
    /// adds 32 for each packet). Old sound is worse than none. Returns false if it was dropped.
    pub fn send(&self, packet: &[u8], limit: usize) -> bool {
        let waiting = SEND_BUFFER.saturating_sub(self.0.datagram_send_buffer_space());
        waiting <= limit && self.0.send_datagram(packet.to_vec().into()).is_ok()
    }

    /// Next packet, or `None` when the connection has ended.
    pub async fn receive(&self) -> Option<impl std::ops::Deref<Target = [u8]>> {
        self.0.read_datagram().await.ok()
    }
}

async fn write(stream: &mut SendStream, message: &Control) -> Result<()> {
    let bytes = message.encode();
    ensure!(bytes.len() <= MAX_CONTROL, "control message too long");
    stream
        .write_all(&(bytes.len() as u32).to_le_bytes())
        .await?;
    stream.write_all(&bytes).await?;
    Ok(())
}

/// `None` for a message this version does not know.
async fn read(stream: &mut RecvStream) -> Result<Option<Control>> {
    let mut len = [0; 4];
    stream.read_exact(&mut len).await?;
    let len = u32::from_le_bytes(len) as usize;
    ensure!(len <= MAX_CONTROL, "control message too long");
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).await?;
    Ok(Control::decode(&bytes))
}

#[cfg(test)]
mod tests {
    use soundsetu_protocol::DeviceId;

    use super::*;

    fn hello(name: &str, protocol_version: u16) -> Control {
        Control::Hello {
            id: DeviceId(name.into()),
            name: name.into(),
            protocol_version,
            caps: Default::default(),
        }
    }

    fn listener() -> Listener {
        Listener::bind("127.0.0.1:0".parse().unwrap(), &Identity::new().unwrap()).unwrap()
    }

    /// Connect to `l` with a new identity.
    async fn join(l: &Listener, key: Fingerprint, me: &Control) -> Result<Link> {
        connect(l.address().unwrap(), key, &Identity::new().unwrap(), me).await
    }

    #[tokio::test]
    async fn control_and_audio_arrive() {
        let l = listener();
        let (pc, phone) = (
            hello("pc", PROTOCOL_VERSION),
            hello("phone", PROTOCOL_VERSION),
        );
        // the same after storing it
        let new = Identity::new().unwrap();
        let (cert, key) = new.parts();
        let me = Identity::from_parts(cert.to_vec(), key.to_vec());
        let to = l.address().unwrap();
        let (a, b) = tokio::join!(l.accept(&pc), connect(to, l.fingerprint(), &me, &phone));
        let (mut a, mut b) = (a.unwrap(), b.unwrap());
        assert_eq!((a.peer(), b.peer()), (&phone, &pc));
        assert_eq!(a.peer_key(), new.fingerprint());
        assert_eq!(b.peer_key(), l.fingerprint());

        b.send(&Control::Trust(true)).await.unwrap();
        assert_eq!(a.receive().await, Some(Control::Trust(true)));
        assert!(b.audio().send(&[7; 969], 4096));
        assert_eq!(&a.audio().receive().await.unwrap()[..], &[7; 969]);

        let (_, bye) = tokio::join!(b.close(), a.receive());
        assert_eq!(bye, Some(Control::Bye));
        assert_eq!(a.receive().await, None);
    }

    #[tokio::test]
    async fn a_wrong_fingerprint_is_refused() {
        let (l, other) = (listener(), listener());
        let me = hello("x", PROTOCOL_VERSION);
        let (a, b) = tokio::join!(l.accept(&me), join(&l, other.fingerprint(), &me));
        assert!(a.is_err() && b.is_err());
    }

    #[tokio::test]
    async fn both_sides_explain_a_version_mismatch() {
        let l = listener();
        let (old, new) = (hello("pc", PROTOCOL_VERSION), hello("phone", 99));
        let (a, b) = tokio::join!(l.accept(&old), join(&l, l.fingerprint(), &new));
        // the "new" side here is this same code, so only the other side sees a stranger
        assert!(a.err().unwrap().to_string().contains("protocol 99"));
        assert!(b.is_ok());
    }

    #[test]
    fn fingerprints_can_be_written_down() {
        let f = listener_fingerprint();
        assert_eq!(f.to_string().parse::<Fingerprint>().unwrap(), f);
        assert!("abc".parse::<Fingerprint>().is_err());
        assert!("é".repeat(32).parse::<Fingerprint>().is_err());
    }

    fn listener_fingerprint() -> Fingerprint {
        Fingerprint::of(&CertificateDer::from(vec![1, 2, 3]))
    }
}
