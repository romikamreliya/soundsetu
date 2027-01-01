//! This device in the network: finds the other one, pairs, connects, and keeps the right sound
//! going both ways. One task owns everything; the app sends [`Command`]s and shows [`State`]s.
//!
//! The PC is the Main device: it connects to the phone and decides the route. The phone listens
//! and asks for changes. How the code is typed and checked is in [`crate::pairing`].

use std::{
    collections::HashMap,
    future::pending,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use soundsetu_audio::{
    device::{self, Input, Running},
    playout::Stats,
    sender::{Sender, Source},
    testing,
};
use soundsetu_net::{connect, Fingerprint, Identity, Link, Listener};
use soundsetu_protocol::{
    Control, DeviceId, Endpoint, Quality, Route, StreamFormat, PROTOCOL_VERSION,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{interval, MissedTickBehavior},
};

use crate::{
    finder::{self, Beacon, Finder},
    pairing::{self, Agreement, Try},
    receive_audio, send_audio, silence,
    store::{Store, Trusted},
};

/// PC apps hear what is played here through "CABLE Output".
const VIRTUAL_MIC: &str = "CABLE Input";
const TICK: Duration = Duration::from_millis(500);
/// A device that has not answered for this long is not nearby anymore.
const FORGET_NEARBY: Duration = Duration::from_secs(5);
/// Searching longer than this is shown as a lost connection. The search goes on.
const GIVE_UP: Duration = Duration::from_secs(6);
/// Wrong codes before the pairing starts over.
const TRIES: u32 = 5;
const RETRY_SOUND: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkState {
    /// Not connected, and the user does not want to be.
    #[default]
    Idle,
    Connecting,
    Pairing,
    Connected,
    Reconnecting,
    Lost,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LostReason {
    /// This device has no network at all.
    Offline,
    /// The other device does not answer on this network.
    #[default]
    NotFound,
    /// The other device said goodbye.
    Closed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Health {
    #[default]
    Good,
    Fair,
    Poor,
}

/// Why there is no sound although the devices are connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// This device's microphone cannot be opened, often because the permission is missing.
    Microphone,
    /// This device cannot play sound.
    Speaker,
    /// PC: VB-CABLE is not installed.
    VirtualMic,
    /// PC: Windows plays into the virtual microphone instead of a speaker.
    SpeakerIsVirtualMic,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub is_pc: bool,
    pub paired: bool,
    /// It answers on this network right now.
    pub nearby: bool,
}

/// Everything the app shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub link: LinkState,
    pub lost: LostReason,
    /// Paired devices and new ones nearby.
    pub peers: Vec<Peer>,
    /// The device this is about when `link` is not idle.
    pub peer: Option<Peer>,
    /// The pairing code to show. Only the PC has it.
    pub code: Option<String>,
    /// The last code that was typed was wrong.
    pub wrong_code: bool,
    pub mic_on_phone: bool,
    pub speaker_on_phone: bool,
    pub muted: bool,
    pub quality: Option<Quality>,
    pub clean_voice: bool,
    pub health: Health,
    pub problem: Option<Problem>,
    pub virtual_mic_ready: bool,
    /// SoundSetu keeps this PC's own speaker muted.
    pub speaker_silent: bool,
    /// This device's address in the network.
    pub address: String,
    pub theme: String,
}

#[derive(Debug)]
pub enum Command {
    /// Connect to a device from `State::peers`.
    Open(String),
    /// Look for a phone at this address.
    Ask(IpAddr),
    /// Phone: the number the PC shows.
    EnterCode(String),
    Route {
        mic_on_phone: bool,
        speaker_on_phone: bool,
    },
    Mute(bool),
    Quality(Quality),
    CleanVoice(bool),
    Retry,
    /// Also cancels pairing and searching.
    Disconnect,
    Forget(String),
    Theme(String),
    /// Say goodbye before the app ends.
    Quit(oneshot::Sender<()>),
}

pub struct Config {
    /// Where the settings are kept.
    pub dir: PathBuf,
    pub name: String,
    pub is_pc: bool,
    /// Tests: stay on this device, look for the phone at this port, send tones and play silently.
    pub test_port: Option<u16>,
}

/// Handle to the task. The task ends with the runtime.
#[derive(Clone)]
pub struct Node {
    commands: mpsc::UnboundedSender<Command>,
    pub state: watch::Receiver<State>,
}

impl Node {
    pub async fn start(config: Config) -> Result<Self> {
        let store = Store::open(&config.dir)?;
        let me = Arc::new(store.saved.identity());
        let ip = match config.test_port {
            Some(_) => Ipv4Addr::LOCALHOST,
            None => Ipv4Addr::UNSPECIFIED,
        };
        let (events_tx, events) = mpsc::unbounded_channel();
        let port = config.test_port.unwrap_or(finder::PORT);
        let (finder, mut listening) = if config.is_pc {
            (Finder::new((ip, 0).into()).await?, 0)
        } else {
            (Finder::new((ip, port).into()).await?, 0)
        };
        if !config.is_pc {
            let listener = Listener::bind((ip, 0).into(), &me)?;
            listening = listener.address()?.port();
            tokio::spawn(accept(
                listener,
                hello(&config, &me, false),
                events_tx.clone(),
            ));
        }
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (state_tx, state) = watch::channel(State::default());
        let saved = &store.saved;
        let mut actor = Actor {
            route: Wish {
                mic_on_phone: saved.mic_on_phone,
                speaker_on_phone: saved.speaker_on_phone,
                quality: saved.quality,
                clean_voice: saved.clean_voice,
                muted: false,
            },
            target: saved.last.clone(),
            link: LinkState::Idle,
            lost: LostReason::NotFound,
            since: Instant::now(),
            other: None,
            seen: HashMap::new(),
            ask: Vec::new(),
            connecting: false,
            active: None,
            wrong_code: false,
            revision: 0,
            silenced: false,
            problem: None,
            virtual_mic: false,
            address: String::new(),
            my_id: me.fingerprint().to_string(),
            me,
            port,
            listening,
            config,
            store,
            events: events_tx,
            state: state_tx,
        };
        actor.first_steps().await;
        tokio::spawn(actor.run(finder, command_rx, events));
        Ok(Self { commands, state })
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

fn hello(config: &Config, me: &Identity, virtual_mic_ready: bool) -> Control {
    Control::Hello {
        id: DeviceId(me.fingerprint().to_string()),
        name: config.name.clone(),
        protocol_version: PROTOCOL_VERSION,
        caps: soundsetu_protocol::Capabilities {
            can_be_main: config.is_pc,
            can_capture_system: config.is_pc,
            virtual_mic_ready,
            ports: Vec::new(),
        },
    }
}

async fn accept(listener: Listener, hello: Control, events: mpsc::UnboundedSender<Event>) {
    loop {
        match listener.accept(&hello).await {
            Ok(link) => {
                if events.send(Event::Accepted(link)).is_err() {
                    return;
                }
            }
            // about one visitor only, but never spin if the network is gone
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

enum Event {
    Command(Command),
    Beacon(Beacon, SocketAddr),
    /// The result of our own try to connect.
    Connected(Result<Link>),
    Accepted(Link),
    /// From the other device. `None`: the connection is gone.
    Message(Option<Control>),
    Tick,
}

/// What the user chose.
#[derive(Clone, Copy, PartialEq)]
struct Wish {
    mic_on_phone: bool,
    speaker_on_phone: bool,
    quality: Quality,
    clean_voice: bool,
    muted: bool,
}

struct Seen {
    peer: Peer,
    /// Phones: where to connect. PCs: where the question came from.
    address: SocketAddr,
    at: Instant,
}

enum Phase {
    /// Waiting for the other side's `Trust`.
    Greeting,
    Pairing(Box<Pairing>),
    Up,
}

#[derive(Default)]
struct Pairing {
    /// PC: the code on the screen.
    code: String,
    tries: u32,
    /// PC: waits for the phone's message.
    mine: Option<Try>,
    /// Phone: the PC's message, waits for the user's code.
    theirs: Option<Vec<u8>>,
    agreement: Option<Agreement>,
}

struct Active {
    link: Link,
    key: Fingerprint,
    id: String,
    trusted: bool,
    phase: Phase,
    sending: Option<Sending>,
    playing: Option<Playing>,
    next_stream: u8,
    retry_at: Instant,
    checked_at: Instant,
    /// From this device's own stream, and what the other device reports about ours.
    health: (Health, Health),
}

struct Sending {
    source: Source,
    quality: Quality,
    stream_id: u8,
    sender: Sender,
    /// The speaker whose sound is recorded.
    speaker: Option<String>,
}

struct Playing {
    stream_id: u8,
    format: StreamFormat,
    /// `None` when the speaker could not be opened. It is tried again.
    open: Option<(Running, Arc<Stats>)>,
    counted: (u32, u32),
}

struct Actor {
    config: Config,
    store: Store,
    me: Arc<Identity>,
    my_id: String,
    port: u16,
    listening: u16,
    events: mpsc::UnboundedSender<Event>,
    state: watch::Sender<State>,

    /// The device the user wants to be connected to.
    target: Option<String>,
    link: LinkState,
    lost: LostReason,
    /// When `link` changed.
    since: Instant,
    other: Option<Peer>,
    seen: HashMap<String, Seen>,
    /// Addresses typed by the user.
    ask: Vec<IpAddr>,
    connecting: bool,
    active: Option<Active>,
    wrong_code: bool,

    route: Wish,
    revision: u64,
    silenced: bool,
    problem: Option<Problem>,
    virtual_mic: bool,
    /// This device's address, empty without a network.
    address: String,
}

async fn next_message(active: &mut Option<Active>) -> Option<Control> {
    match active {
        Some(a) => a.link.receive().await,
        None => pending().await,
    }
}

/// Run something slow that must not block the network.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    Ok(tokio::task::spawn_blocking(f).await?)
}

impl Actor {
    async fn first_steps(&mut self) {
        if self.config.is_pc && self.config.test_port.is_none() {
            // left over from a crash
            self.sound_on().await;
        }
        self.look_for_driver().await;
        self.address = own_address();
        if let Some(id) = self.target.take() {
            if self.store.saved.trusts(&id) {
                self.open(id);
            }
        }
        self.publish();
    }

    async fn look_for_driver(&mut self) {
        if !self.config.is_pc {
            return;
        }
        let ports = blocking(device::ports).await.and_then(|p| p);
        let ports = ports.unwrap_or_default();
        self.virtual_mic = self.config.test_port.is_some()
            || ports
                .iter()
                .any(|p| !p.is_input && p.name.contains(VIRTUAL_MIC));
    }

    async fn run(
        mut self,
        finder: Finder,
        mut commands: mpsc::UnboundedReceiver<Command>,
        mut events: mpsc::UnboundedReceiver<Event>,
    ) {
        let mut tick = interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let event = tokio::select! {
                command = commands.recv() => match command {
                    Some(c) => Event::Command(c),
                    None => return,
                },
                Some(e) = events.recv() => e,
                (beacon, from) = finder.receive() => Event::Beacon(beacon, from),
                message = next_message(&mut self.active) => Event::Message(message),
                _ = tick.tick() => Event::Tick,
            };
            match event {
                Event::Command(Command::Quit(done)) => {
                    self.goodbye(true).await;
                    self.sound_on().await;
                    self.publish();
                    let _ = done.send(());
                    return;
                }
                Event::Command(c) => self.command(c).await,
                Event::Beacon(b, from) => self.beacon(b, from, &finder).await,
                Event::Connected(result) => {
                    self.connecting = false;
                    if let Ok(link) = result {
                        self.greet(link).await;
                    }
                }
                Event::Accepted(link) => self.greet(link).await,
                Event::Message(Some(m)) => self.message(m).await,
                Event::Message(None) => self.dropped().await,
                Event::Tick => self.tick(&finder).await,
            }
            self.publish();
        }
    }

    fn set(&mut self, link: LinkState) {
        if self.link != link {
            self.link = link;
            self.since = Instant::now();
        }
    }

    fn publish(&mut self) {
        let saved = &self.store.saved;
        let nearby = |id: &str| self.seen.contains_key(id);
        let mut peers: Vec<Peer> = saved
            .trusted
            .iter()
            .map(|t| Peer {
                id: t.id.clone(),
                name: t.name.clone(),
                is_pc: !self.config.is_pc,
                paired: true,
                nearby: nearby(&t.id),
            })
            .collect();
        let new = self.seen.values().filter(|s| !saved.trusts(&s.peer.id));
        let mut new: Vec<Peer> = new.map(|s| s.peer.clone()).collect();
        new.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        peers.extend(new);
        let code = match &self.active {
            Some(Active {
                phase: Phase::Pairing(p),
                ..
            }) if self.config.is_pc => Some(p.code.clone()),
            _ => None,
        };
        let health = self.active.as_ref().map(|a| a.health.0.max(a.health.1));
        let state = State {
            link: self.link,
            lost: self.lost,
            peers,
            peer: self.other.clone(),
            code,
            wrong_code: self.wrong_code,
            mic_on_phone: self.route.mic_on_phone,
            speaker_on_phone: self.route.speaker_on_phone,
            muted: self.route.muted,
            quality: Some(self.route.quality),
            clean_voice: self.route.clean_voice,
            health: health.unwrap_or_default(),
            problem: self.problem.filter(|_| self.link == LinkState::Connected),
            virtual_mic_ready: self.virtual_mic,
            speaker_silent: saved.silenced.is_some(),
            address: self.address.clone(),
            theme: saved.theme.clone(),
        };
        self.state.send_if_modified(|old| {
            let changed = *old != state;
            if changed {
                *old = state;
            }
            changed
        });
    }

    // ---- finding and connecting ----

    fn peer(&self, id: &str) -> Option<Peer> {
        let trusted = self.store.saved.trusted.iter().find(|t| t.id == id);
        let seen = self.seen.get(id).map(|s| s.peer.clone());
        seen.or_else(|| {
            trusted.map(|t| Peer {
                id: t.id.clone(),
                name: t.name.clone(),
                is_pc: !self.config.is_pc,
                paired: true,
                nearby: false,
            })
        })
    }

    fn open(&mut self, id: String) {
        if let Some(peer) = self.peer(&id) {
            self.other = Some(peer);
            self.target = Some(id);
            self.wrong_code = false;
            self.set(LinkState::Connecting);
            self.try_connect();
        }
    }

    /// PC: connect as soon as the wanted phone has answered.
    fn try_connect(&mut self) {
        if !self.config.is_pc || self.connecting || self.active.is_some() {
            return;
        }
        let Some(seen) = self.target.as_ref().and_then(|id| self.seen.get(id)) else {
            return;
        };
        let Ok(key) = seen.peer.id.parse::<Fingerprint>() else {
            return;
        };
        self.connecting = true;
        let (to, me, events) = (seen.address, self.me.clone(), self.events.clone());
        let hello = hello(&self.config, &self.me, self.virtual_mic);
        tokio::spawn(async move {
            let result = connect(to, key, &me, &hello).await;
            let _ = events.send(Event::Connected(result));
        });
    }

    fn my_beacon(&self) -> Beacon {
        let wants = self.target.clone().filter(|_| self.active.is_none());
        Beacon {
            soundsetu: PROTOCOL_VERSION,
            id: self.my_id.clone(),
            name: self.config.name.clone(),
            is_pc: self.config.is_pc,
            port: self.listening,
            wants,
        }
    }

    async fn beacon(&mut self, beacon: Beacon, from: SocketAddr, finder: &Finder) {
        if beacon.is_pc == self.config.is_pc || beacon.id.parse::<Fingerprint>().is_err() {
            return;
        }
        if !self.config.is_pc {
            finder.send(&self.my_beacon(), from).await;
        }
        let address = SocketAddr::new(from.ip(), if self.config.is_pc { beacon.port } else { 0 });
        // somebody shouting many names must not fill the memory
        if self.seen.len() >= 64 && !self.seen.contains_key(&beacon.id) {
            return;
        }
        let peer = Peer {
            paired: self.store.saved.trusts(&beacon.id),
            id: beacon.id.clone(),
            name: beacon.name.chars().take(64).collect(),
            is_pc: beacon.is_pc,
            nearby: true,
        };
        let seen = Seen {
            peer,
            address,
            at: Instant::now(),
        };
        self.seen.insert(beacon.id.clone(), seen);
        let wants_me = beacon.wants.as_ref() == Some(&self.my_id);
        // searching for a phone that is gone must not keep another one out
        let free = matches!(self.link, LinkState::Idle | LinkState::Lost);
        if self.config.is_pc && wants_me && free {
            // the user tapped this PC on the phone
            self.open(beacon.id);
        } else {
            self.try_connect();
        }
    }

    /// PC: ask everywhere for phones.
    async fn search(&self, finder: &Finder) {
        let mut to: Vec<IpAddr> = Vec::new();
        if self.config.test_port.is_some() {
            to.push(Ipv4Addr::LOCALHOST.into());
        } else {
            to.push(Ipv4Addr::BROADCAST.into());
            to.extend(finder::networks().iter().map(|(_, b)| IpAddr::from(*b)));
            // phones that sleep may not hear a question to everyone
            to.extend(self.store.saved.trusted.iter().filter_map(|t| t.address));
            to.extend(&self.ask);
        }
        to.sort();
        to.dedup();
        let beacon = self.my_beacon();
        for ip in to {
            finder.send(&beacon, (ip, self.port).into()).await;
        }
    }

    /// A new connection, from us or to us.
    async fn greet(&mut self, mut link: Link) {
        let key = link.peer_key();
        let id = key.to_string();
        let trusted = self.store.saved.trusts(&id);
        let (name, is_pc) = match link.peer() {
            Control::Hello { name, caps, .. } => {
                (name.chars().take(64).collect::<String>(), caps.can_be_main)
            }
            _ => return,
        };
        let same = self.active.as_ref().is_some_and(|a| a.id == id);
        let welcome = is_pc != self.config.is_pc
            && if self.config.is_pc {
                self.target.as_ref() == Some(&id)
            } else if self.active.is_some() {
                // only the same device may replace a connection, for example after Wi-Fi was gone
                same && trusted
            } else {
                // strangers only while the app is on the list of devices, or if the user tapped it
                trusted || self.link == LinkState::Idle || self.target.as_ref() == Some(&id)
            };
        if !welcome {
            tokio::spawn(link.close());
            return;
        }
        if link.send(&Control::Trust(trusted)).await.is_err() {
            return;
        }
        self.other = Some(Peer {
            id: id.clone(),
            name,
            is_pc,
            paired: trusted,
            nearby: true,
        });
        self.target = Some(id.clone());
        if matches!(self.link, LinkState::Idle) {
            self.set(LinkState::Connecting);
        }
        self.active = Some(Active {
            link,
            key,
            id,
            trusted,
            phase: Phase::Greeting,
            sending: None,
            playing: None,
            next_stream: 1,
            retry_at: Instant::now(),
            checked_at: Instant::now(),
            health: Default::default(),
        });
    }

    /// The connection broke. Keep trying until the user says otherwise.
    async fn dropped(&mut self) {
        let Some(active) = self.active.take() else {
            return;
        };
        let was_up = matches!(active.phase, Phase::Up);
        let _ = blocking(move || drop((active.sending, active.playing))).await;
        if was_up {
            self.set(LinkState::Reconnecting);
        } else if !active.trusted {
            // pairing was cancelled on the other side
            self.leave();
        }
    }

    fn leave(&mut self) {
        self.target = None;
        self.other = None;
        self.set(LinkState::Idle);
    }

    async fn goodbye(&mut self, wait: bool) {
        if let Some(active) = self.active.take() {
            let _ = blocking(move || drop((active.sending, active.playing))).await;
            if wait {
                active.link.close().await;
            } else {
                tokio::spawn(active.link.close());
            }
        }
    }

    // ---- commands and messages ----

    async fn command(&mut self, command: Command) {
        match command {
            Command::Open(id) => {
                self.look_for_driver().await;
                self.open(id);
            }
            Command::Ask(ip) => self.ask = vec![ip],
            Command::EnterCode(code) => self.enter_code(&code).await,
            Command::Route {
                mic_on_phone,
                speaker_on_phone,
            } => {
                let wish = Wish {
                    mic_on_phone,
                    speaker_on_phone,
                    ..self.route
                };
                self.wish(wish).await;
            }
            Command::Mute(muted) => {
                self.wish(Wish {
                    muted,
                    ..self.route
                })
                .await
            }
            Command::Quality(quality) => {
                let wish = Wish {
                    quality,
                    ..self.route
                };
                self.wish(wish).await;
            }
            Command::CleanVoice(clean_voice) => {
                let wish = Wish {
                    clean_voice,
                    ..self.route
                };
                self.wish(wish).await;
            }
            Command::Retry => {
                if let Some(other) = &self.other {
                    self.target = Some(other.id.clone());
                    self.link = LinkState::Lost; // so that the time starts again
                    self.set(LinkState::Reconnecting);
                    self.try_connect();
                }
            }
            Command::Disconnect => {
                self.goodbye(false).await;
                self.leave();
                self.store.change(|s| s.last = None);
                self.sound_on().await;
            }
            Command::Forget(id) => {
                if self.other.as_ref().is_some_and(|o| o.id == id) {
                    self.goodbye(false).await;
                    self.leave();
                    self.sound_on().await;
                }
                if let Some(seen) = self.seen.get_mut(&id) {
                    seen.peer.paired = false;
                }
                self.store.change(|s| {
                    s.trusted.retain(|t| t.id != id);
                    s.last = s.last.take().filter(|l| *l != id);
                });
            }
            Command::Theme(theme) => self.store.change(|s| s.theme = theme),
            Command::Quit(_) => {} // handled by `run`
        }
    }

    async fn message(&mut self, message: Control) {
        let Some(active) = &mut self.active else {
            return;
        };
        let up = matches!(active.phase, Phase::Up);
        match message {
            Control::Trust(trusts_us) if matches!(active.phase, Phase::Greeting) => {
                if trusts_us && active.trusted {
                    self.up().await;
                } else {
                    // pair again, also when only one side forgot the other
                    active.trusted = false;
                    active.phase = Phase::Pairing(Box::default());
                    self.set(LinkState::Pairing);
                    if self.config.is_pc && self.offer_code(true).await.is_err() {
                        self.goodbye(false).await;
                        self.leave();
                    }
                }
            }
            Control::Pair(theirs) => self.pair(theirs).await,
            Control::PairProof(proof) => self.proof(&proof).await,
            Control::PairFailed => self.wrong_code = true,
            Control::RequestRoute(route) if up && self.config.is_pc => {
                let wish = self.read(&route);
                self.wish(wish).await;
            }
            Control::RouteApplied(route) if up && !self.config.is_pc => {
                self.route = self.read(&route);
                self.save_route();
                self.sound().await;
            }
            Control::StreamStart { stream_id, format } if up => {
                self.stop_playing().await;
                if let Some(active) = &mut self.active {
                    active.playing = Some(Playing {
                        stream_id,
                        format,
                        open: None,
                        counted: (0, 0),
                    });
                    active.retry_at = Instant::now();
                }
                self.sound().await;
            }
            Control::StreamStop { stream_id } if up => {
                if active.playing.as_ref().map(|p| p.stream_id) == Some(stream_id) {
                    self.stop_playing().await;
                }
            }
            Control::Stats { loss_pct, .. } if up => active.health.1 = health(loss_pct),
            Control::Bye => {
                let trusted = active.trusted;
                self.goodbye(false).await;
                self.target = None;
                if trusted {
                    self.lost = LostReason::Closed;
                    self.set(LinkState::Lost);
                } else {
                    self.leave();
                }
            }
            _ => {}
        }
    }

    /// Paired and connected.
    async fn up(&mut self) {
        self.look_for_driver().await;
        let Some(active) = &mut self.active else {
            return;
        };
        active.phase = Phase::Up;
        active.trusted = true;
        let (id, address) = (active.id.clone(), active.link.address().ip());
        if let Some(other) = &mut self.other {
            other.paired = true;
            let name = other.name.clone();
            if let Some(seen) = self.seen.get_mut(&id) {
                seen.peer.paired = true;
            }
            self.store.change(|s| {
                s.trusted.retain(|t| t.id != id);
                let trusted = Trusted {
                    id: id.clone(),
                    name,
                    address: Some(address),
                };
                s.trusted.insert(0, trusted);
                s.last = Some(id);
            });
        }
        self.wrong_code = false;
        self.route.muted = false;
        self.set(LinkState::Connected);
        if self.config.is_pc {
            self.wish(self.route).await;
        }
    }

    // ---- pairing ----

    /// PC: start a round of pairing, with a new code or the same one.
    async fn offer_code(&mut self, new: bool) -> Result<()> {
        let Some(active) = &mut self.active else {
            return Ok(());
        };
        let Phase::Pairing(p) = &mut active.phase else {
            return Ok(());
        };
        if new {
            p.code = pairing::new_code()?;
        }
        let one = Try::new(&p.code, self.me.fingerprint(), active.key, true);
        let message = Control::Pair(one.message.clone());
        p.mine = Some(one);
        p.agreement = None;
        active.link.send(&message).await
    }

    async fn pair(&mut self, theirs: Vec<u8>) {
        let Some(Active {
            phase: Phase::Pairing(p),
            ..
        }) = &mut self.active
        else {
            return;
        };
        if self.config.is_pc {
            p.agreement = p.mine.take().and_then(|mine| mine.finish(&theirs));
        } else {
            p.theirs = Some(theirs);
        }
    }

    /// Phone: the user typed the number.
    async fn enter_code(&mut self, code: &str) {
        let main = self.active.as_ref().map(|a| a.key);
        let Some(Active {
            phase: Phase::Pairing(p),
            link,
            ..
        }) = &mut self.active
        else {
            return;
        };
        let (Some(main), Some(theirs)) = (main, p.theirs.take()) else {
            return;
        };
        self.wrong_code = false;
        let one = Try::new(code, main, self.me.fingerprint(), false);
        let mine = Control::Pair(one.message.clone());
        let Some(agreement) = one.finish(&theirs) else {
            return;
        };
        let proof = Control::PairProof(agreement.proof());
        p.agreement = Some(agreement);
        // a broken connection is noticed by the loop
        let _ = link.send(&mine).await;
        let _ = link.send(&proof).await;
    }

    async fn proof(&mut self, proof: &[u8]) {
        let Some(Active {
            phase: Phase::Pairing(p),
            link,
            ..
        }) = &mut self.active
        else {
            return;
        };
        let right = p.agreement.take().filter(|a| a.check(proof));
        match right {
            Some(agreement) => {
                if self.config.is_pc {
                    let _ = link.send(&Control::PairProof(agreement.proof())).await;
                }
                self.up().await;
            }
            // the phone cannot be wrong about a PC that accepted its proof
            None if !self.config.is_pc => {
                self.goodbye(false).await;
                self.leave();
            }
            None => {
                p.tries += 1;
                if p.tries >= TRIES {
                    self.goodbye(false).await;
                    self.leave();
                    return;
                }
                let _ = link.send(&Control::PairFailed).await;
                let _ = self.offer_code(false).await;
            }
        }
    }

    // ---- route and sound ----

    fn read(&self, route: &Route) -> Wish {
        let pc = &route.main;
        Wish {
            mic_on_phone: route.input.device != *pc,
            speaker_on_phone: route.output.device != *pc,
            quality: route.quality,
            clean_voice: route.clean_voice,
            muted: route.muted,
        }
    }

    fn write(&self, wish: Wish) -> Option<Route> {
        let other = DeviceId(self.active.as_ref()?.id.clone());
        let me = DeviceId(self.my_id.clone());
        let (main, phone) = if self.config.is_pc {
            (me, other)
        } else {
            (other, me)
        };
        let end = |on_phone| Endpoint {
            device: if on_phone { &phone } else { &main }.clone(),
            port: None,
        };
        Some(Route {
            revision: self.revision,
            input: end(wish.mic_on_phone),
            output: end(wish.speaker_on_phone),
            quality: wish.quality,
            muted: wish.muted,
            clean_voice: wish.clean_voice,
            main,
        })
    }

    fn save_route(&mut self) {
        let r = self.route;
        self.store.change(|s| {
            s.mic_on_phone = r.mic_on_phone;
            s.speaker_on_phone = r.speaker_on_phone;
            s.quality = r.quality;
            s.clean_voice = r.clean_voice;
        });
    }

    /// The user wants something else. The PC decides and tells the phone.
    async fn wish(&mut self, wish: Wish) {
        let up = matches!(
            self.active,
            Some(Active {
                phase: Phase::Up,
                ..
            })
        );
        // the phone does not wait for the answer: mute works at once, and a second tap builds on
        // the first
        self.route = wish;
        self.save_route();
        if up && !self.config.is_pc {
            let request = self.write(wish).map(Control::RequestRoute);
            if let (Some(active), Some(request)) = (&mut self.active, request) {
                let _ = active.link.send(&request).await;
            }
        } else if up {
            self.revision += 1;
            let applied = self.write(wish).map(Control::RouteApplied);
            if let (Some(active), Some(applied)) = (&mut self.active, applied) {
                let _ = active.link.send(&applied).await;
            }
        }
        if !wish.speaker_on_phone {
            self.sound_on().await;
        }
        self.sound().await;
    }

    async fn stop_playing(&mut self) {
        if let Some(playing) = self.active.as_mut().and_then(|a| a.playing.take()) {
            let _ = blocking(move || drop(playing)).await;
        }
    }

    /// What this device should send now.
    fn wanted(&self) -> Option<(Source, Quality)> {
        let r = self.route;
        let test = self.config.test_port.is_some();
        let tone = |hz| Source::Tone { hz, level: 0.1 };
        if self.config.is_pc {
            let system = Source::Device(Input::System(None));
            r.speaker_on_phone
                .then(|| (if test { tone(500.0) } else { system }, r.quality))
        } else {
            // voice quality also turns on the phone's echo and noise removal
            let quality = if r.clean_voice {
                Quality::Voice
            } else {
                r.quality
            };
            let mic = Source::Device(Input::Mic(None));
            (r.mic_on_phone && !r.muted).then(|| (if test { tone(400.0) } else { mic }, quality))
        }
    }

    /// Start, stop and repair streams until they match the route.
    async fn sound(&mut self) {
        let wanted = self.wanted();
        let is_pc = self.config.is_pc;
        let test = self.config.test_port.is_some();
        let Some(active) = &mut self.active else {
            return;
        };
        if !matches!(active.phase, Phase::Up) {
            return;
        }
        // Windows does not follow a change of the default speaker while recording it
        let speaker = match &wanted {
            Some((Source::Device(Input::System(_)), _)) => {
                blocking(device::default_speaker).await.ok().flatten()
            }
            _ => None,
        };
        let is_virtual = speaker
            .as_ref()
            .is_some_and(|(_, name)| name.contains("CABLE"));
        let speaker = speaker.map(|(id, _)| id);

        let fits = match (&active.sending, &wanted) {
            (None, None) => true,
            (Some(s), Some((source, quality))) => {
                s.source == *source
                    && s.quality == *quality
                    && s.speaker == speaker
                    && !s.sender.failed()
            }
            _ => false,
        };
        if !fits {
            if let Some(old) = active.sending.take() {
                let stop = Control::StreamStop {
                    stream_id: old.stream_id,
                };
                let _ = blocking(move || drop(old.sender)).await;
                let _ = active.link.send(&stop).await;
            }
        }
        let now = Instant::now();
        let mut problem = None;
        let again = now >= active.retry_at;
        if let (None, Some((source, quality))) = (&active.sending, wanted) {
            if is_virtual {
                // recording this would send the phone its own microphone
                problem = Some(Problem::SpeakerIsVirtualMic);
            } else if again {
                let stream_id = active.next_stream;
                active.next_stream = active.next_stream.wrapping_add(1).max(1);
                match send_audio(&mut active.link, stream_id, source.clone(), quality).await {
                    Ok(sender) => {
                        active.sending = Some(Sending {
                            source,
                            quality,
                            stream_id,
                            sender,
                            speaker,
                        });
                    }
                    Err(e) => {
                        log::warn!("cannot send sound: {e:#}");
                        let _ = active.link.send(&Control::StreamStop { stream_id }).await;
                        active.retry_at = now + RETRY_SOUND;
                        problem = Some(if is_pc {
                            Problem::Speaker
                        } else {
                            Problem::Microphone
                        });
                    }
                }
            } else {
                problem = self.problem;
            }
        }
        if let Some(p) = &mut active.playing {
            if p.open.as_ref().is_some_and(|(r, _)| r.failed()) {
                let old = p.open.take();
                let _ = blocking(move || drop(old)).await;
            }
            if p.open.is_none() && is_pc && !self.virtual_mic {
                problem = Some(Problem::VirtualMic);
            } else if p.open.is_none() && again {
                let port = is_pc.then_some(VIRTUAL_MIC);
                match play(&active.link, p.stream_id, p.format, port, test).await {
                    Ok(open) => {
                        p.open = Some(open);
                        p.counted = (0, 0);
                    }
                    Err(e) => {
                        log::warn!("cannot play sound: {e:#}");
                        active.retry_at = now + RETRY_SOUND;
                        problem = Some(if is_pc {
                            Problem::VirtualMic
                        } else {
                            Problem::Speaker
                        });
                    }
                }
            } else if p.open.is_none() {
                problem = self.problem;
            }
        }
        let sends_pc_sound = is_pc && active.sending.is_some();
        self.problem = problem;
        if sends_pc_sound && !self.silenced && !test {
            self.sound_off().await;
        }
    }

    /// Make the PC's own speaker silent. It stays silent when the connection breaks: nobody
    /// should suddenly hear a private call.
    async fn sound_off(&mut self) {
        self.silenced = true;
        match blocking(silence::mute).await.and_then(|r| r) {
            Ok(id) => self.store.change(|s| s.silenced = id),
            Err(e) => log::warn!("cannot mute the speaker: {e:#}"),
        }
    }

    async fn sound_on(&mut self) {
        self.silenced = false;
        if let Some(id) = self.store.saved.silenced.clone() {
            if let Err(e) = blocking(move || silence::unmute(&id)).await.and_then(|r| r) {
                log::warn!("cannot unmute the speaker: {e:#}");
            }
            self.store.change(|s| s.silenced = None);
        }
    }

    // ---- time ----

    async fn tick(&mut self, finder: &Finder) {
        self.seen.retain(|_, s| s.at.elapsed() < FORGET_NEARBY);
        self.address = own_address();
        if self.config.is_pc && self.active.is_none() {
            self.search(finder).await;
        }
        let searching = matches!(self.link, LinkState::Connecting | LinkState::Reconnecting);
        if searching && self.active.is_none() && self.since.elapsed() > GIVE_UP {
            self.set(LinkState::Lost);
            self.lost = LostReason::NotFound;
        }
        if self.link == LinkState::Lost && self.lost != LostReason::Closed {
            let offline = self.config.test_port.is_none() && self.address.is_empty();
            self.lost = if offline {
                LostReason::Offline
            } else {
                LostReason::NotFound
            };
        }
        self.measure().await;
        self.sound().await;
    }

    /// Every two seconds: how well does the sound arrive?
    async fn measure(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        if active.checked_at.elapsed() < Duration::from_secs(2) {
            return;
        }
        active.checked_at = Instant::now();
        let rtt_ms = active.link.rtt().as_secs_f32() * 1000.0;
        let Some(p) = &mut active.playing else {
            return;
        };
        let Some((_, stats)) = &p.open else { return };
        let s = stats.get();
        let bad = s.invented.saturating_sub(p.counted.0);
        let all = s.received.saturating_sub(p.counted.1).max(1);
        p.counted = (s.invented, s.received);
        let loss_pct = (bad as f32 * 100.0 / all as f32).min(100.0);
        active.health.0 = health(loss_pct);
        let stats = Control::Stats {
            rtt_ms,
            loss_pct,
            buffer_ms: s.buffer_ms,
        };
        let _ = active.link.send(&stats).await;
    }
}

fn own_address() -> String {
    finder::own_address().map_or(String::new(), |a| a.to_string())
}

fn health(loss_pct: f32) -> Health {
    match loss_pct {
        l if l < 3.0 => Health::Good,
        l if l < 10.0 => Health::Fair,
        _ => Health::Poor,
    }
}

async fn play(
    link: &Link,
    stream_id: u8,
    format: StreamFormat,
    port: Option<&'static str>,
    test: bool,
) -> Result<(Running, Arc<Stats>)> {
    let (playout, stats) = receive_audio(link, stream_id, format)?;
    let running = blocking(move || {
        if test {
            Ok(testing::play_silently(playout))
        } else {
            device::play(port, playout)
        }
    })
    .await?
    .map_err(|e| anyhow!("{e:#}"))?;
    Ok((running, stats))
}
