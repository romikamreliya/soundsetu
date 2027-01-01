//! Two whole devices on one PC: finding, pairing, sound, and what happens when one goes away.

use std::{
    net::UdpSocket,
    path::PathBuf,
    time::{Duration, Instant},
};

use soundsetu_engine::node::{Command, Config, LinkState, LostReason, Node, State};
use soundsetu_engine::AudioPort;
use tokio::{runtime::Runtime, sync::oneshot};

struct Device {
    node: Node,
    runtime: Runtime,
}

/// Settings of one test, removed at the end.
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(name: &str) -> Dir {
    Dir(std::env::temp_dir().join(format!("soundsetu-{name}-{}", std::process::id())))
}

fn free_port() -> u16 {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.local_addr().unwrap().port()
}

impl Device {
    /// Every device has its own runtime, so dropping it is like pulling the plug.
    fn new(dir: &Dir, name: &str, is_pc: bool, port: u16) -> Self {
        let runtime = soundsetu_engine::runtime().unwrap();
        let config = Config {
            dir: dir.0.join(name),
            name: name.into(),
            is_pc,
            test_port: Some(port),
        };
        let node = runtime.block_on(Node::start(config)).unwrap();
        Self { node, runtime }
    }

    fn state(&self) -> State {
        self.node.state.borrow().clone()
    }

    fn wait(&self, what: &str, seconds: u64, ok: impl Fn(&State) -> bool) -> State {
        let end = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < end {
            let s = self.state();
            if ok(&s) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("waited for: {what}\n{:#?}", self.state());
    }

    fn connected(&self) -> State {
        self.wait("connected", 8, |s| s.link == LinkState::Connected)
    }

    fn quit(self) {
        let (tx, rx) = oneshot::channel();
        self.node.send(Command::Quit(tx));
        self.runtime.block_on(rx).unwrap();
    }

    fn pull_the_plug(self) {
        self.runtime.shutdown_background();
    }
}

fn pair(dir: &Dir, port: u16) -> (Device, Device) {
    let phone = Device::new(dir, "Phone", false, port);
    let pc = Device::new(dir, "PC", true, port);
    let peer = pc
        .wait("the phone", 3, |s| !s.peers.is_empty())
        .peers
        .remove(0);
    assert_eq!((peer.name.as_str(), peer.paired), ("Phone", false));
    pc.node.send(Command::Open(peer.id));
    let code = pc.wait("a code", 8, |s| s.code.is_some()).code.unwrap();
    phone.wait("pairing", 3, |s| s.link == LinkState::Pairing);
    assert_eq!(phone.state().code, None);

    // one wrong try first
    let wrong = if code == "000000" { "000001" } else { "000000" };
    phone.node.send(Command::EnterCode(wrong.into()));
    phone.wait("wrong code", 3, |s| s.wrong_code);
    assert_eq!(phone.state().link, LinkState::Pairing);
    phone.node.send(Command::EnterCode(code));
    pc.connected();
    phone.connected();
    (pc, phone)
}

#[test]
fn pairs_once_and_comes_back_by_itself() {
    let (dir, port) = (dir("again"), free_port());
    let (pc, phone) = pair(&dir, port);
    assert_eq!(pc.state().peer.unwrap().name, "Phone");
    assert_eq!(phone.state().peer.unwrap().name, "PC");

    // the phone asks, the PC decides, both know
    phone.node.send(Command::Route {
        mic_on_phone: true,
        speaker_on_phone: false,
    });
    phone.node.send(Command::Mute(true));
    for d in [&pc, &phone] {
        d.wait("mic only, muted", 3, |s| {
            s.mic_on_phone && !s.speaker_on_phone && s.muted
        });
    }

    // no goodbye: the phone has to notice, and says so
    pc.pull_the_plug();
    phone.wait("reconnecting", 8, |s| s.link == LinkState::Reconnecting);
    let lost = phone.wait("lost", 10, |s| s.link == LinkState::Lost);
    assert_eq!(lost.lost, LostReason::NotFound);

    // started again, nobody touches anything
    let pc = Device::new(&dir, "PC", true, port);
    let state = pc.connected();
    phone.connected();
    assert!(!state.speaker_on_phone, "the last choice is remembered");
    assert!(!state.muted);

    // a goodbye is different, and is not undone by itself
    phone.node.send(Command::Disconnect);
    let closed = pc.wait("closed", 3, |s| s.link == LinkState::Lost);
    assert_eq!(closed.lost, LostReason::Closed);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(phone.state().link, LinkState::Idle);
    let pc_id = phone.state().peers.remove(0).id;
    phone.node.send(Command::Open(pc_id));
    pc.connected();
    phone.node.send(Command::Disconnect);
    pc.wait("closed", 3, |s| s.link == LinkState::Lost);
    pc.node.send(Command::Retry);
    pc.connected();
    phone.connected();
    pc.quit();
    let closed = phone.wait("closed", 3, |s| s.link == LinkState::Lost);
    assert_eq!(closed.lost, LostReason::Closed);
}

#[test]
fn the_phone_can_start_and_a_forgotten_device_must_pair_again() {
    let (dir, port) = (dir("forget"), free_port());
    let (pc, phone) = pair(&dir, port);
    let pc_id = phone.state().peer.unwrap().id;
    phone.node.send(Command::Forget(pc_id.clone()));
    pc.wait("closed", 3, |s| s.link == LinkState::Lost);
    pc.node.send(Command::Disconnect);
    pc.wait("idle", 3, |s| s.link == LinkState::Idle);

    phone.wait("the PC", 3, |s| s.peers.iter().any(|p| !p.paired));
    phone.node.send(Command::Open(pc_id));
    let code = pc.wait("a code", 8, |s| s.code.is_some()).code.unwrap();
    phone.wait("pairing", 3, |s| s.link == LinkState::Pairing);
    phone.node.send(Command::EnterCode(code));
    pc.connected();
    phone.connected();
}

#[test]
fn sound_flows_both_ways_and_five_wrong_codes_end_the_pairing() {
    let (first, port) = (dir("sound"), free_port());
    let (pc, phone) = pair(&first, port);
    std::thread::sleep(Duration::from_secs(5));
    for d in [&pc, &phone] {
        let s = d.state();
        assert_eq!((s.link, s.problem), (LinkState::Connected, None), "{s:?}");
        assert_eq!(s.health, soundsetu_engine::node::Health::Good);
    }
    pc.quit();
    phone.quit();

    let (second, port) = (dir("codes"), free_port());
    let phone = Device::new(&second, "Phone", false, port);
    let pc = Device::new(&second, "PC", true, port);
    let id = pc
        .wait("the phone", 3, |s| !s.peers.is_empty())
        .peers
        .remove(0)
        .id;
    pc.node.send(Command::Open(id));
    let code = pc.wait("a code", 8, |s| s.code.is_some()).code.unwrap();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    phone.wait("pairing", 3, |s| s.link == LinkState::Pairing);
    for n in 1..=5 {
        phone.node.send(Command::EnterCode(wrong.into()));
        std::thread::sleep(Duration::from_millis(300));
        let still = pc.state().link == LinkState::Pairing;
        assert_eq!(still, n < 5, "after {n} wrong codes");
    }
    phone.wait("idle", 3, |s| s.link == LinkState::Idle);
    assert!(phone.state().peers.iter().all(|p| !p.paired));
}

#[test]
fn another_phone_can_take_over_while_the_pc_searches() {
    let (dir, port) = (dir("another"), free_port());
    let (pc, phone) = pair(&dir, port);
    phone.pull_the_plug();
    pc.wait("lost", 15, |s| s.link == LinkState::Lost);

    let second = Device::new(&dir, "Second", false, port);
    let pc_id = second
        .wait("the PC", 3, |s| !s.peers.is_empty())
        .peers
        .remove(0)
        .id;
    second.node.send(Command::Open(pc_id));
    let code = pc.wait("a code", 8, |s| s.code.is_some()).code.unwrap();
    second.wait("pairing", 3, |s| s.link == LinkState::Pairing);
    second.node.send(Command::EnterCode(code));
    assert_eq!(pc.connected().peer.unwrap().name, "Second");
    assert_eq!(pc.state().peers.iter().filter(|p| p.paired).count(), 2);
}

#[test]
fn a_first_pairing_still_works_after_the_pc_was_away() {
    let (dir, port) = (dir("first"), free_port());
    let phone = Device::new(&dir, "Phone", false, port);
    let pc = Device::new(&dir, "PC", true, port);
    let pc_id = phone
        .wait("the PC", 3, |s| !s.peers.is_empty())
        .peers
        .remove(0)
        .id;
    pc.pull_the_plug();
    phone.node.send(Command::Open(pc_id));
    phone.wait("lost", 10, |s| s.link == LinkState::Lost);

    let pc = Device::new(&dir, "PC", true, port);
    let code = pc.wait("a code", 8, |s| s.code.is_some()).code.unwrap();
    phone.wait("pairing", 3, |s| s.link == LinkState::Pairing);
    phone.node.send(Command::EnterCode(code));
    pc.connected();
    phone.connected();
}

#[test]
fn the_pc_chooses_between_the_microphones_of_the_phone() {
    let (dir, port) = (dir("ports"), free_port());
    let (pc, phone) = pair(&dir, port);
    let mic = |id: &str, n| {
        let port = AudioPort {
            id: id.into(),
            name: id.into(),
            is_input: true,
            bluetooth: id == "headset",
            chosen: false,
        };
        (port, n)
    };
    let chosen = |ports: &[AudioPort]| ports.iter().find(|p| p.chosen).map(|p| p.id.clone());
    let all = vec![mic("bottom", 20), mic("headset", 31)];
    phone.node.send(Command::Ports(all.clone()));
    let seen = pc.wait("the list", 3, |s| s.peer_ports.len() == 3);
    assert_eq!(chosen(&seen.peer_ports).as_deref(), Some("auto-mic"));

    pc.node.send(Command::UsePort("headset".into()));
    for (d, own) in [(&pc, false), (&phone, true)] {
        d.wait("the headset", 3, |s| {
            let ports = if own { &s.ports } else { &s.peer_ports };
            chosen(ports).as_deref() == Some("headset")
        });
    }

    // unplugged, and back with another number
    phone.node.send(Command::Ports(all[..1].to_vec()));
    pc.wait("automatic", 3, |s| {
        chosen(&s.peer_ports).as_deref() == Some("auto-mic")
    });
    phone
        .node
        .send(Command::Ports(vec![mic("bottom", 20), mic("headset", 52)]));
    pc.wait("the headset again", 3, |s| {
        chosen(&s.peer_ports).as_deref() == Some("headset")
    });

    // the PC offers no volume before the phone has one
    pc.node.send(Command::Volume(10));
    phone.node.send(Command::VolumeIs(40));
    pc.wait("the volume of the phone", 3, |s| s.volume == Some(40));
    assert_eq!(*phone.node.volume_wish.borrow(), None);
    pc.node.send(Command::Volume(100));
    phone.wait("full volume", 3, |s| s.volume == Some(100));
    assert_eq!(*phone.node.volume_wish.borrow(), Some(100));
    phone.node.send(Command::Volume(70));
    pc.wait("less volume", 3, |s| s.volume == Some(70));
    assert_eq!(*phone.node.volume_wish.borrow(), Some(70));

    // both sides can show how loud it is
    for d in [&pc, &phone] {
        d.node.levels();
        std::thread::sleep(Duration::from_millis(500));
        let (sent, heard) = d.node.levels();
        assert!(sent > 0.05 && heard > 0.05, "{sent} {heard}");
    }
    phone.node.send(Command::Disconnect);
    pc.wait("closed", 3, |s| s.link == LinkState::Lost);
    std::thread::sleep(Duration::from_millis(700));
    pc.node.levels();
    assert_eq!(pc.node.levels(), (0.0, 0.0));
}
