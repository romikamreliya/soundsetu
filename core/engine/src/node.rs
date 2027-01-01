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
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{anyhow, Context, Result};
use soundsetu_audio::{
    device::{self, Input, Running},
    loudness::Loudness,
    playout::{Peak, Playout, Stats},
    sender::{Sender, Source},
    testing,
};
use soundsetu_net::{connect, Fingerprint, Identity, Link, Listener};
use soundsetu_protocol::{
    AudioPacket, AudioPort, Capabilities, Codec, Control, DeviceId, Endpoint, Quality, Route,
    StreamFormat, PROTOCOL_VERSION,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{interval, timeout, MissedTickBehavior},
};

use crate::{
    finder::{self, Beacon, Finder},
    pairing::{self, Agreement, Try},
    pc::{self, WrongMic},
    ports::{self, Ports, CABLE_IN},
    receive_audio, send_audio,
    store::{Store, Trusted},
};

/// The audio library puts this before the id that Windows uses.
pub(crate) const WASAPI: &str = "wasapi:";
const TICK: Duration = Duration::from_millis(500);
/// A device that has not answered for this long is not nearby anymore.
const FORGET_NEARBY: Duration = Duration::from_secs(5);
/// Searching longer than this is shown as a lost connection. The search goes on.
const GIVE_UP: Duration = Duration::from_secs(6);
/// Handling one event should never take longer.
const SLOW: Duration = Duration::from_secs(2);
/// Wrong codes before the pairing starts over.
const TRIES: u32 = 5;
/// Opening a device takes less than a second.
const PATIENCE: Duration = Duration::from_secs(5);
const RETRY_SOUND: Duration = Duration::from_secs(2);
/// How often a PC looks for new microphones and speakers.
const LOOK_AGAIN: Duration = Duration::from_secs(3);
/// Microphones and speakers accepted from the other device.
const MAX_PORTS: usize = 32;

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
    /// PC: what other apps call the microphone that carries the phone's sound.
    pub virtual_mic_name: String,
    /// SoundSetu keeps this PC's own speaker muted.
    pub speaker_silent: bool,
    /// Microphones and speakers of this device, and of the connected one.
    pub ports: Vec<AudioPort>,
    pub peer_ports: Vec<AudioPort>,
    /// How loud the phone plays, 0 to 100. `None` until the phone has said so.
    pub volume: Option<u8>,
    /// PC: this app should hear the phone, but it records from another microphone.
    pub wrong_mic: Option<WrongMic>,
    /// This device's address in the network.
    pub address: String,
    pub theme: String,
    pub look_for_updates: bool,
}

/// How loud the sound is right now.
#[derive(Default)]
struct Meters {
    sent: Option<Arc<Peak>>,
    heard: Option<Arc<Stats>>,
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
    /// Use this microphone or speaker, from `State::ports` or `State::peer_ports`.
    UsePort(String),
    /// Phone: everything Android can record from and play on, with its numbers.
    Ports(Vec<(AudioPort, i32)>),
    /// How loud the phone should play, 0 to 100.
    Volume(u8),
    /// Phone: what Android has now, for example after its volume buttons.
    VolumeIs(u8),
    Quality(Quality),
    CleanVoice(bool),
    Retry,
    /// Also cancels pairing and searching.
    Disconnect,
    Forget(String),
    Theme(String),
    LookForUpdates(bool),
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
    /// Phone: the volume Android should set. Every change is a new wish, also to the same value.
    pub volume_wish: watch::Receiver<Option<u8>>,
    meters: Arc<Mutex<Meters>>,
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
            tokio::spawn(accept(listener, hello(&config, &me), events_tx.clone()));
        }
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (state_tx, state) = watch::channel(State::default());
        let (wish_tx, volume_wish) = watch::channel(None);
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
            silent: None,
            keep_muted: None,
            mic_taken: false,
            pc_mic: None,
            problem: None,
            ports: Ports::default(),
            looked_at: Instant::now(),
            peer_ports: Vec::new(),
            volume: None,
            volume_wish: wish_tx,
            wrong_mic: None,
            meters: Arc::default(),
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
        let meters = actor.meters.clone();
        tokio::spawn(actor.run(finder, command_rx, events));
        Ok(Self {
            commands,
            state,
            volume_wish,
            meters,
        })
    }

    /// Loudest sample sent and heard since the last call, 0 to 1.
    pub fn levels(&self) -> (f32, f32) {
        let meters = self.meters.lock().expect("nothing panics while holding it");
        (
            meters.sent.as_ref().map_or(0.0, |p| p.take()),
            meters.heard.as_ref().map_or(0.0, |s| s.peak.take()),
        )
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

fn hello(config: &Config, me: &Identity) -> Control {
    Control::Hello {
        id: DeviceId(me.fingerprint().to_string()),
        name: config.name.clone(),
        protocol_version: PROTOCOL_VERSION,
        // the rest follows when both are paired
        caps: Capabilities {
            can_be_main: config.is_pc,
            ..Default::default()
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

impl Event {
    fn name(&self) -> &'static str {
        match self {
            Event::Command(_) => "a command",
            Event::Beacon(..) => "an answer to the search",
            Event::Connected(_) => "connecting",
            Event::Accepted(_) => "a visitor",
            Event::Message(_) => "a message",
            Event::Tick => "a tick",
        }
    }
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

/// Where received sound is played.
#[derive(Clone, PartialEq)]
struct Target {
    port: Option<String>,
    /// Phone: play like a phone call, see [`Ports::plays_like_a_call`].
    call: bool,
}

/// PC: its own microphone, played into the virtual one. So apps that use "CABLE Output" go on
/// hearing the user when the microphone is moved from the phone to the PC.
struct PcMic {
    port: String,
    sender: Sender,
    running: Running,
}

struct Playing {
    stream_id: u8,
    format: StreamFormat,
    target: Target,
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
    /// The speaker that was default when SoundSetu made it silent.
    silent: Option<String>,
    keep_muted: Option<pc::KeepMuted>,
    /// SoundSetu made "CABLE Output" the microphone of Windows, and keeps it filled.
    mic_taken: bool,
    pc_mic: Option<PcMic>,
    problem: Option<Problem>,
    ports: Ports,
    looked_at: Instant,
    peer_ports: Vec<AudioPort>,
    /// Of the phone, on both devices.
    volume: Option<u8>,
    volume_wish: watch::Sender<Option<u8>>,
    wrong_mic: Option<WrongMic>,
    meters: Arc<Mutex<Meters>>,
    /// This device's address, empty without a network.
    address: String,
}

async fn next_message(active: &mut Option<Active>) -> Option<Control> {
    match active {
        Some(a) => a.link.receive().await,
        None => pending().await,
    }
}

/// Run something slow that must not block the network. Windows may also never answer, and then
/// everything else has to go on.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    let task = tokio::task::spawn_blocking(f);
    let done = timeout(PATIENCE, task).await;
    Ok(done.context("the audio system does not answer")??)
}

impl Actor {
    async fn first_steps(&mut self) {
        if self.config.is_pc && self.config.test_port.is_none() {
            // left over from a crash
            self.sound_on().await;
            self.look_at_ports().await;
            self.give_mic_back().await;
        }
        self.look_at_ports().await;
        self.address = own_address();
        if let Some(id) = self.target.take() {
            if self.store.saved.trusts(&id) {
                self.open(id);
            }
        }
        self.publish();
    }

    // ---- microphones and speakers ----

    /// PC: what is there now? Phones are told by Android, see `Command::Ports`.
    async fn look_at_ports(&mut self) {
        self.looked_at = Instant::now();
        if !self.config.is_pc || self.config.test_port.is_some() {
            return;
        }
        let saved = &self.store.saved;
        let choice = saved.ports.clone();
        let before = saved.mic_before.as_ref();
        let mic = before.map(|(mic, _)| format!("{WASAPI}{mic}"));
        if let Ok(ports) = blocking(move || ports::on_pc(&choice, mic)).await {
            self.set_ports(ports).await;
        }
        self.look_for_wrong_mic().await;
    }

    /// Some apps, like Chrome, keep their own choice and ignore the microphone of Windows.
    async fn look_for_wrong_mic(&mut self) {
        let fills = self.link == LinkState::Connected && self.mic_taken && self.route.mic_on_phone;
        let found = match self.ports.cable_out.clone().filter(|_| fills) {
            Some(cable) => {
                let look = move || pc::wrong_mic(cable.trim_start_matches(WASAPI));
                blocking(look).await.and_then(|r| r).unwrap_or_default()
            }
            None => None,
        };
        if self.wrong_mic != found {
            if let Some(WrongMic { app, .. }) = &found {
                log::info!("{app} records from another microphone");
            }
            self.wrong_mic = found;
        }
    }

    async fn set_ports(&mut self, ports: Ports) {
        if self.ports != ports {
            self.ports = ports;
            self.tell_ports().await;
        }
    }

    async fn tell_ports(&mut self) {
        let caps = Capabilities {
            can_be_main: self.config.is_pc,
            can_capture_system: self.config.is_pc,
            virtual_mic_ready: self.ports.has_cable,
            ports: self.ports.list.clone(),
        };
        if let Some(active) = &mut self.active {
            if matches!(active.phase, Phase::Up) {
                let message = Control::CapabilitiesChanged(caps);
                let _ = active.link.send(&message).await;
            }
        }
    }

    async fn tell_volume(&mut self) {
        if let (Some(active), Some(volume)) = (&mut self.active, self.volume) {
            if matches!(active.phase, Phase::Up) {
                let _ = active.link.send(&Control::Volume(volume)).await;
            }
        }
    }

    /// Use one of this device's own ports.
    async fn use_port(&mut self, id: &str) {
        let Some(port) = self.ports.list.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        if self.config.is_pc && !port.is_input && self.config.test_port.is_none() {
            let id = port.id.trim_start_matches(WASAPI).to_string();
            if let Err(e) = blocking(move || pc::use_speaker(&id)).await.and_then(|r| r) {
                log::warn!("cannot change the speaker: {e:#}");
            }
        }
        if port.is_input || !self.config.is_pc {
            self.store.change(|s| ports::choose(&mut s.ports, &port));
        }
        if self.config.is_pc && self.config.test_port.is_none() {
            self.look_at_ports().await;
        } else {
            let choice = &self.store.saved.ports;
            let ports = self.ports.choose_again(choice);
            self.set_ports(ports).await;
        }
    }

    /// PC apps that use the microphone of Windows hear the phone from now on.
    async fn take_mic(&mut self) {
        let Some(cable) = self.ports.cable_out.clone() else {
            return;
        };
        self.mic_taken = true;
        let cable = cable.trim_start_matches(WASAPI).to_string();
        // for good: browsers remember microphones by name. Another name is the user's choice.
        if let Some((name, driver)) = self.ports.new_cable_name {
            let id = cable.clone();
            let renamed = blocking(move || pc::rename(&id, name, driver)).await;
            match renamed.and_then(|r| r) {
                Ok(()) => self.ports.cable_name = name.into(),
                Err(e) => log::warn!("cannot name the microphone: {e:#}"),
            }
        }
        let before = match blocking(pc::default_mics).await.and_then(|r| r) {
            Ok(before) => before,
            Err(e) => return log::warn!("cannot read the microphone of Windows: {e:#}"),
        };
        if before.0 == cable && before.1 == cable {
            return;
        }
        // first, so that it can be undone whatever happens
        self.store.change(|s| s.mic_before = Some(before));
        if let Err(e) = blocking(move || pc::use_mic(&cable)).await.and_then(|r| r) {
            log::warn!("cannot change the microphone: {e:#}");
        }
    }

    async fn give_mic_back(&mut self) {
        self.mic_taken = false;
        let before = self.store.saved.mic_before.clone();
        if let (Some(before), Some(cable)) = (before, self.ports.cable_out.clone()) {
            let cable = cable.trim_start_matches(WASAPI).to_string();
            let done = blocking(move || pc::give_mic_back(&cable, &before)).await;
            if let Err(e) = done.and_then(|r| r) {
                log::warn!("cannot give the microphone back: {e:#}");
            }
        }
        self.store.change(|s| s.mic_before = None);
    }

    /// Everything in Windows as it was before.
    async fn leave_pc_alone(&mut self) {
        self.sound_on().await;
        self.give_mic_back().await;
        self.fill_mic().await;
    }

    /// Play the PC's own microphone into the virtual one, when that is needed.
    async fn fill_mic(&mut self) {
        let wanted = self.ports.mic().filter(|_| {
            self.mic_taken && !self.route.mic_on_phone && self.config.test_port.is_none()
        });
        let fits = match (&self.pc_mic, &wanted) {
            (None, None) => true,
            (Some(m), Some(port)) => m.port == *port && !m.sender.failed() && !m.running.failed(),
            _ => false,
        };
        if fits {
            return;
        }
        if let Some(old) = self.pc_mic.take() {
            let _ = blocking(move || drop((old.sender, old.running))).await;
        }
        if let Some(port) = wanted {
            match blocking(move || PcMic::start(port)).await.and_then(|r| r) {
                Ok(mic) => self.pc_mic = Some(mic),
                // it is tried again with the next tick
                Err(e) => log::warn!("cannot use the PC's microphone: {e:#}"),
            }
        }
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
            let (start, kind) = (Instant::now(), event.name());
            match event {
                Event::Command(Command::Quit(done)) => {
                    self.goodbye(true).await;
                    self.leave_pc_alone().await;
                    self.publish();
                    let _ = done.send(());
                    return;
                }
                Event::Command(c) => self.command(c).await,
                Event::Beacon(b, from) => self.beacon(b, from, &finder).await,
                Event::Connected(result) => {
                    self.connecting = false;
                    match result {
                        Ok(link) => self.greet(link).await,
                        Err(e) => log::warn!("cannot connect: {e:#}"),
                    }
                }
                Event::Accepted(link) => self.greet(link).await,
                Event::Message(Some(m)) => self.message(m).await,
                Event::Message(None) => self.dropped().await,
                Event::Tick => self.tick(&finder).await,
            }
            if start.elapsed() > SLOW {
                log::warn!("{kind} took {:.1?}", start.elapsed());
            }
            self.publish();
        }
    }

    fn set(&mut self, link: LinkState) {
        if self.link != link {
            log::info!("{:?} -> {link:?}", self.link);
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
            virtual_mic_ready: self.virtual_mic(),
            virtual_mic_name: self.ports.cable_name.clone(),
            speaker_silent: saved.silenced.is_some(),
            ports: self.ports.list.clone(),
            peer_ports: self.peer_ports.clone(),
            volume: self.volume,
            wrong_mic: self.wrong_mic.clone(),
            address: self.address.clone(),
            theme: saved.theme.clone(),
            look_for_updates: saved.look_for_updates,
        };
        let active = self.active.as_ref();
        let playing = active.and_then(|a| a.playing.as_ref()?.open.as_ref());
        *self.meters.lock().expect("nothing panics while holding it") = Meters {
            sent: active.and_then(|a| Some(a.sending.as_ref()?.sender.peak.clone())),
            heard: playing.map(|(_, stats)| stats.clone()),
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
            if self.config.is_pc && self.other.as_ref().is_some_and(|o| o.id != id) {
                self.volume = None; // it was another phone's
            }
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
        let hello = hello(&self.config, &self.me);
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
            log::info!("a device was turned away");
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
        self.peer_ports.clear();
        if self.config.is_pc {
            self.volume = None;
        }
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
            Command::UsePort(id) => {
                if self.ports.list.iter().any(|p| p.id == id) {
                    self.use_port(&id).await;
                } else if let Some(active) = &mut self.active {
                    if matches!(active.phase, Phase::Up) {
                        let _ = active.link.send(&Control::UsePort(id)).await;
                    }
                }
                self.sound().await;
            }
            Command::Ports(found) => {
                let ports = ports::on_phone(found, &self.store.saved.ports);
                self.set_ports(ports).await;
                self.sound().await;
            }
            Command::Volume(volume) => {
                // a phone that never told its volume cannot change it either
                if !self.config.is_pc || self.volume.is_some() {
                    self.volume = Some(volume.min(100));
                    if !self.config.is_pc {
                        self.volume_wish.send_replace(self.volume);
                    }
                    self.tell_volume().await;
                }
            }
            Command::VolumeIs(volume) => {
                self.volume = Some(volume.min(100));
                self.tell_volume().await;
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
                self.leave_pc_alone().await;
            }
            Command::Forget(id) => {
                if self.other.as_ref().is_some_and(|o| o.id == id) {
                    self.goodbye(false).await;
                    self.leave();
                    self.leave_pc_alone().await;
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
            Command::LookForUpdates(on) => self.store.change(|s| s.look_for_updates = on),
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
                        target: Target {
                            port: None,
                            call: false,
                        },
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
            Control::CapabilitiesChanged(caps) if up => {
                self.peer_ports = caps.ports;
                self.peer_ports.truncate(MAX_PORTS);
            }
            Control::UsePort(id) if up => {
                self.use_port(&id).await;
                self.sound().await;
            }
            Control::Volume(volume) if up => {
                // no answer: the PC knows what it asked for, and Android tells if it is different
                self.volume = Some(volume.min(100));
                if !self.config.is_pc {
                    self.volume_wish.send_replace(self.volume);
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
        self.tell_ports().await;
        if !self.config.is_pc {
            self.tell_volume().await;
        }
        if self.config.is_pc {
            self.look_at_ports().await;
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
            let mic = Source::Device(Input::Mic(self.ports.mic()));
            (r.mic_on_phone && !r.muted).then(|| (if test { tone(400.0) } else { mic }, quality))
        }
    }

    /// Start, stop and repair streams until they match the route.
    async fn sound(&mut self) {
        let is_pc = self.config.is_pc;
        let test = self.config.test_port.is_some();
        if is_pc {
            let up = self.link == LinkState::Connected;
            if up && self.route.mic_on_phone && !self.mic_taken && !test {
                self.take_mic().await;
            }
            self.fill_mic().await;
        }
        let wanted = self.wanted();
        let target = Target {
            port: if is_pc {
                Some(CABLE_IN.into())
            } else {
                self.ports.speaker()
            },
            call: self.ports.plays_like_a_call(),
        };
        let has_virtual_mic = self.virtual_mic();
        let plays_into_cable = self.ports.plays_into_cable;
        let Some(active) = &mut self.active else {
            return;
        };
        if !matches!(active.phase, Phase::Up) {
            return;
        }
        // Windows does not follow a change of the default speaker while recording it
        let speaker = match &wanted {
            Some((Source::Device(Input::System(_)), _)) => blocking(|| device::default_port(false))
                .await
                .ok()
                .flatten(),
            _ => None,
        };
        let now_silent = speaker.clone();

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
            if plays_into_cable && !test {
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
            if p.open.as_ref().is_some_and(|(r, _)| r.failed()) || p.target != target {
                p.target = target;
                let old = p.open.take();
                let _ = blocking(move || drop(old)).await;
            }
            if p.open.is_none() && is_pc && !has_virtual_mic {
                problem = Some(Problem::VirtualMic);
            } else if p.open.is_none() && again {
                let target = p.target.clone();
                match play(&active.link, p.stream_id, p.format, target, !is_pc, test).await {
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
        // also when another speaker was chosen in the meantime
        if sends_pc_sound && !test {
            if self.silent != now_silent {
                self.sound_on().await;
                self.silent = now_silent;
            }
            // also later: another device may be in its place, or the keeper could not start
            self.sound_off().await;
        }
    }

    fn virtual_mic(&self) -> bool {
        self.ports.has_cable || self.config.test_port.is_some()
    }

    /// Make the PC's own speaker silent, and keep it so. It stays silent when the connection
    /// breaks: nobody should suddenly hear a private call.
    async fn sound_off(&mut self) {
        match blocking(pc::mute).await.and_then(|r| r) {
            Ok(Some(id)) => self.store.change(|s| s.silenced = Some(id)),
            Ok(None) => {} // silent already
            Err(e) => log::warn!("cannot mute the speaker: {e:#}"),
        }
        let Some(id) = self.silent.as_ref() else {
            return;
        };
        let id = id.trim_start_matches(WASAPI).to_string();
        match &self.keep_muted {
            Some(k) if k.id == id => {
                if k.was_on() {
                    log::info!("the speaker was turned on, and is muted again");
                    // also if the user had muted it before: now it should be on afterwards
                    self.store.change(|s| s.silenced = Some(id));
                }
            }
            _ => {
                self.stop_keeping_muted().await;
                let keep = blocking(move || pc::KeepMuted::start(id)).await;
                match keep.and_then(|r| r) {
                    Ok(keep) => self.keep_muted = Some(keep),
                    Err(e) => log::warn!("cannot keep the speaker muted: {e:#}"),
                }
            }
        }
    }

    async fn stop_keeping_muted(&mut self) {
        if let Some(keep) = self.keep_muted.take() {
            let _ = blocking(move || drop(keep)).await;
        }
    }

    async fn sound_on(&mut self) {
        self.silent = None;
        // first, or it would mute the speaker again
        self.stop_keeping_muted().await;
        if let Some(id) = self.store.saved.silenced.clone() {
            if let Err(e) = blocking(move || pc::unmute(&id)).await.and_then(|r| r) {
                log::warn!("cannot unmute the speaker: {e:#}");
            }
            self.store.change(|s| s.silenced = None);
        }
    }

    // ---- time ----

    async fn tick(&mut self, finder: &Finder) {
        self.seen.retain(|_, s| s.at.elapsed() < FORGET_NEARBY);
        self.address = own_address();
        if self.looked_at.elapsed() > LOOK_AGAIN {
            self.look_at_ports().await;
        }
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

impl PcMic {
    fn start(port: String) -> Result<Self> {
        // no network in between, so nothing has to be made smaller
        let quality = Quality::Lossless;
        let (mut sink, playout, _) = Playout::new(quality.format())?;
        let running = device::play(Some(CABLE_IN), false, playout)?;
        let source = Source::Device(Input::Mic(Some(port.clone())));
        let sender = Sender::start(source, quality, 1, move |packet| {
            if let Some(p) = AudioPacket::decode(packet) {
                sink.push(p, Instant::now());
            }
        })?;
        Ok(Self {
            port,
            sender,
            running,
        })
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
    target: Target,
    on_phone: bool,
    test: bool,
) -> Result<(Running, Arc<Stats>)> {
    let (mut playout, stats) = receive_audio(link, stream_id, format)?;
    // the apps of a PC are not equally loud. Lossless means that nothing is changed.
    if on_phone && format.codec != Codec::Pcm16 {
        playout.loudness = Some(Loudness::default());
    }
    let running = blocking(move || {
        if test {
            Ok(testing::play_silently(playout))
        } else {
            device::play(target.port.as_deref(), target.call, playout)
        }
    })
    .await?
    .map_err(|e| anyhow!("{e:#}"))?;
    Ok((running, stats))
}
