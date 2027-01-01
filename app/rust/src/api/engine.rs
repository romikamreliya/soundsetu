use std::{
    net::IpAddr,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use anyhow::Result;
use flutter_rust_bridge::frb;
use soundsetu_engine::node::{Command, Config, Node};
pub use soundsetu_engine::{
    node::{Health, LinkState, LostReason, Peer, Problem, State},
    Quality,
};
use tokio::runtime::Runtime;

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
    pub speaker_silent: bool,
    pub address: String,
    pub theme: String,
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
    flutter_rust_bridge::setup_default_user_utils();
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
    let runtime = soundsetu_engine::runtime()?;
    let node = runtime.block_on(Node::start(Config {
        dir: PathBuf::from(dir),
        name,
        is_pc,
        test_port: None,
    }))?;
    let _ = ENGINE.set(Engine { runtime, node });
    Ok(())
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
