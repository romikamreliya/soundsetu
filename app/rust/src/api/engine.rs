use std::{
    net::IpAddr,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use anyhow::Result;
use flutter_rust_bridge::frb;
use soundsetu_engine::{
    node::{Command, Config, Node},
    pc, update,
};
pub use soundsetu_engine::{
    node::{Health, LinkState, LostReason, Peer, Problem, State},
    pc::WrongMic,
    update::Update,
    AudioPort, Quality,
};
use tokio::{runtime::Runtime, sync::watch};

use crate::frb_generated::StreamSink;

#[frb(mirror(LinkState))]
pub enum _LinkState {
    Idle,
    Connecting,
    Pairing,
    Connected,
    Reconnecting,
    Lost,
}

#[frb(mirror(LostReason))]
pub enum _LostReason {
    Offline,
    NotFound,
    Closed,
}

#[frb(mirror(Health))]
pub enum _Health {
    Good,
    Fair,
    Poor,
}

#[frb(mirror(Problem))]
pub enum _Problem {
    Microphone,
    Speaker,
    VirtualMic,
    SpeakerIsVirtualMic,
}

#[frb(mirror(Quality))]
pub enum _Quality {
    Voice,
    Balanced,
    Music,
    Lossless,
}

#[frb(mirror(Peer))]
pub struct _Peer {
    pub id: String,
    pub name: String,
    pub is_pc: bool,
    pub paired: bool,
    pub nearby: bool,
}

#[frb(mirror(AudioPort))]
pub struct _AudioPort {
    pub id: String,
    pub name: String,
    pub is_input: bool,
    pub bluetooth: bool,
    pub chosen: bool,
}

#[frb(mirror(WrongMic))]
pub struct _WrongMic {
    pub app: String,
    pub settings: String,
}

#[frb(mirror(State))]
pub struct _State {
    pub link: LinkState,
    pub lost: LostReason,
    pub peers: Vec<Peer>,
    pub peer: Option<Peer>,
    pub code: Option<String>,
    pub wrong_code: bool,
    pub mic_on_phone: bool,
    pub speaker_on_phone: bool,
    pub muted: bool,
    pub quality: Option<Quality>,
    pub clean_voice: bool,
    pub health: Health,
    pub problem: Option<Problem>,
    pub virtual_mic_ready: bool,
    pub virtual_mic_name: String,
    pub speaker_silent: bool,
    pub ports: Vec<AudioPort>,
    pub peer_ports: Vec<AudioPort>,
    pub volume: Option<u8>,
    pub wrong_mic: Option<WrongMic>,
    pub address: String,
    pub theme: String,
    pub look_for_updates: bool,
}

#[frb(mirror(Update))]
pub struct _Update {
    pub version: String,
    pub file: String,
    pub sha256: String,
}

struct Engine {
    runtime: Runtime,
    node: Node,
}

/// One for the whole process. On Android it keeps running while the screen of the app is gone.
static ENGINE: OnceLock<Engine> = OnceLock::new();

#[frb(ignore)]
pub(crate) fn node() -> Option<&'static Node> {
    ENGINE.get().map(|e| &e.node)
}

/// Wait until Android should change the volume. `None`: nothing yet, ask again.
#[frb(ignore)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn next_volume() -> Option<u8> {
    static WISH: Mutex<Option<watch::Receiver<Option<u8>>>> = Mutex::new(None);
    let pause = || std::thread::sleep(std::time::Duration::from_millis(500));
    let Some(e) = ENGINE.get() else {
        pause();
        return None;
    };
    let mut wish = WISH.lock().ok()?;
    let wish = wish.get_or_insert_with(|| e.node.volume_wish.clone());
    if e.runtime.block_on(wish.changed()).is_err() {
        pause();
        return None;
    }
    let volume = *wish.borrow_and_update();
    volume
}

/// Say goodbye to the other device. For the end of the app.
#[frb(ignore)]
pub(crate) fn quit() {
    if let Some(e) = ENGINE.get() {
        let (tx, rx) = tokio::sync::oneshot::channel();
        e.node.send(Command::Quit(tx));
        let wait = async { tokio::time::timeout(std::time::Duration::from_secs(3), rx).await };
        let _ = e.runtime.block_on(wait);
    }
}

#[frb(init)]
pub fn init_app() {
    // the engine keeps its own log
    flutter_rust_bridge::setup_backtrace();
}

#[frb(sync)]
pub fn engine_version() -> String {
    soundsetu_engine::version()
}

/// Start the engine. `dir` keeps the settings. Does nothing if it runs already.
pub fn start(dir: String, name: String, is_pc: bool) -> Result<()> {
    static STARTING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = STARTING.lock();
    if ENGINE.get().is_some() {
        return Ok(());
    }
    let dir = PathBuf::from(dir);
    soundsetu_engine::journal::open(&dir);
    let runtime = soundsetu_engine::runtime()?;
    let node = runtime.block_on(Node::start(Config {
        dir,
        name,
        is_pc,
        test_port: None,
    }))?;
    let _ = ENGINE.set(Engine { runtime, node });
    crate::native::tell_ports();
    Ok(())
}

/// How loud the sound is, 0 to 1: what this device sends, and what it hears. Each call starts
/// again, so only one place may ask.
#[frb(sync)]
pub fn levels() -> (f32, f32) {
    node().map_or((0.0, 0.0), Node::levels)
}

/// Always false except on Windows.
#[frb(sync)]
pub fn starts_with_windows() -> bool {
    pc::starts_with_windows()
}

#[frb(sync)]
pub fn start_with_windows(enabled: bool) -> Result<()> {
    pc::start_with_windows(enabled)
}

/// The state now, and every change after it.
pub fn states(sink: StreamSink<State>) {
    let Some(engine) = ENGINE.get() else { return };
    let mut state = engine.node.state.clone();
    engine.runtime.spawn(async move {
        loop {
            let now = state.borrow_and_update().clone();
            if sink.add(now).is_err() || state.changed().await.is_err() {
                break;
            }
        }
    });
}

fn send(command: Command) {
    if let Some(node) = node() {
        node.send(command);
    }
}

#[frb(sync)]
pub fn open_device(id: String) {
    send(Command::Open(id));
}

/// Look for a phone at this address. False if it is not an address.
#[frb(sync)]
pub fn ask_address(address: String) -> bool {
    let ip = address.trim().parse::<IpAddr>();
    if let Ok(ip) = ip {
        send(Command::Ask(ip));
    }
    ip.is_ok()
}

#[frb(sync)]
pub fn enter_code(code: String) {
    send(Command::EnterCode(code));
}

#[frb(sync)]
pub fn set_route(mic_on_phone: bool, speaker_on_phone: bool) {
    send(Command::Route {
        mic_on_phone,
        speaker_on_phone,
    });
}

#[frb(sync)]
pub fn set_muted(muted: bool) {
    send(Command::Mute(muted));
}

/// Use this microphone or speaker, of this device or the connected one.
#[frb(sync)]
pub fn use_port(id: String) {
    send(Command::UsePort(id));
}

/// How loud the phone plays, 0 to 100.
#[frb(sync)]
pub fn set_volume(volume: u8) {
    send(Command::Volume(volume));
}

#[frb(sync)]
pub fn set_quality(quality: Quality) {
    send(Command::Quality(quality));
}

#[frb(sync)]
pub fn set_clean_voice(clean: bool) {
    send(Command::CleanVoice(clean));
}

#[frb(sync)]
pub fn retry() {
    send(Command::Retry);
}

#[frb(sync)]
pub fn disconnect() {
    send(Command::Disconnect);
}

#[frb(sync)]
pub fn forget(id: String) {
    send(Command::Forget(id));
}

#[frb(sync)]
pub fn set_theme(theme: String) {
    send(Command::Theme(theme));
}

#[frb(sync)]
pub fn look_for_updates(enabled: bool) {
    send(Command::LookForUpdates(enabled));
}

/// The version in this signed list, if it is newer than this app. An error if the list is not ours.
#[frb(sync)]
pub fn newer_version(list: Vec<u8>, signature: Vec<u8>) -> Result<Option<Update>> {
    update::newer(&list, &signature)
}

/// An error if the downloaded file is damaged or not ours.
pub fn check_download(file: String, sha256: String) -> Result<()> {
    update::check(file.as_ref(), &sha256)
}
