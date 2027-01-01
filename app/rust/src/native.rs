//! For the Windows tray icon and the Android service. Both also work while Flutter is not running.

use std::sync::Mutex;

use soundsetu_engine::{
    node::{Command, LinkState},
    AudioPort,
};

use crate::api::engine::{node, quit};

/// What Android can record from and play on. It is known before the engine runs.
static PORTS: Mutex<Vec<(AudioPort, i32)>> = Mutex::new(Vec::new());

pub(crate) fn tell_ports() {
    let ports = PORTS.lock().map(|p| p.clone()).unwrap_or_default();
    if let (Some(node), false) = (node(), ports.is_empty()) {
        node.send(Command::Ports(ports));
    }
}

/// One port per line: number, `in` or `out`, `bluetooth` or nothing, id, name. Tabs in between.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn read_ports(text: &str) -> Vec<(AudioPort, i32)> {
    let read = |line: &str| {
        let mut parts = line.splitn(5, '\t');
        let number = parts.next()?.parse().ok()?;
        let port = AudioPort {
            is_input: parts.next()? == "in",
            bluetooth: parts.next()? == "bluetooth",
            id: parts.next()?.into(),
            name: parts.next()?.into(),
            chosen: false,
        };
        Some((port, number))
    };
    text.lines().filter_map(read).collect()
}

/// 0 not connected, 1 connecting, 2 connected, 3 lost. Plus 8 when the mic is muted, plus 16 when
/// the phone's mic is in use, plus 32 when that is the mic of a Bluetooth headset, plus 64 when the
/// phone plays on its earpiece.
fn status() -> i32 {
    let Some(node) = node() else { return 0 };
    let state = node.state.borrow();
    let link = match state.link {
        LinkState::Idle => 0,
        LinkState::Connecting | LinkState::Pairing | LinkState::Reconnecting => 1,
        LinkState::Connected => 2,
        LinkState::Lost => 3,
    };
    let chosen = state.ports.iter().find(|p| p.is_input && p.chosen);
    let bluetooth = state.mic_on_phone && chosen.is_some_and(|p| p.bluetooth);
    let speaker = state.ports.iter().find(|p| !p.is_input && p.chosen);
    let ear = state.speaker_on_phone && speaker.is_some_and(|p| p.id == "out:ear");
    link + if state.muted { 8 } else { 0 }
        + if state.mic_on_phone { 16 } else { 0 }
        + if bluetooth { 32 } else { 0 }
        + if ear { 64 } else { 0 }
}

/// 1 mute or unmute, 2 disconnect.
fn command(what: i32) {
    let Some(node) = node() else { return };
    let muted = node.state.borrow().muted;
    match what {
        1 => node.send(Command::Mute(!muted)),
        2 => node.send(Command::Disconnect),
        _ => {}
    }
}

#[no_mangle]
pub extern "C" fn soundsetu_status() -> i32 {
    status()
}

#[no_mangle]
pub extern "C" fn soundsetu_command(what: i32) {
    command(what);
}

#[no_mangle]
pub extern "C" fn soundsetu_quit() {
    quit();
}

/// For the uninstaller: nothing of SoundSetu stays in Windows.
#[no_mangle]
pub extern "C" fn soundsetu_leave() {
    let _ = soundsetu_engine::ports::give_cable_its_name();
}

/// Called from `SoundService.kt` and `AudioPorts.kt`. The first two arguments are the Java
/// environment and class.
#[cfg(target_os = "android")]
mod android {
    use std::ffi::c_void;

    use jni::{objects::JString, EnvUnowned};

    #[no_mangle]
    extern "system" fn Java_io_github_romikamreliya_soundsetu_AudioPorts_tell<'l>(
        mut env: EnvUnowned<'l>,
        _: *mut c_void,
        text: JString<'l>,
    ) {
        let text = env
            .with_env(|env| text.try_to_string(env))
            .resolve::<jni::errors::LogErrorAndDefault>();
        if let Ok(mut ports) = super::PORTS.lock() {
            *ports = super::read_ports(&text);
        }
        super::tell_ports();
    }

    #[no_mangle]
    extern "system" fn Java_io_github_romikamreliya_soundsetu_AudioPorts_tellVolume(
        _: *mut c_void,
        _: *mut c_void,
        volume: i32,
    ) {
        if let Some(node) = super::node() {
            node.send(super::Command::VolumeIs(volume.clamp(0, 100) as u8));
        }
    }

    /// Waits for it. -1: nothing yet, ask again.
    #[no_mangle]
    extern "system" fn Java_io_github_romikamreliya_soundsetu_AudioPorts_nextVolume(
        _: *mut c_void,
        _: *mut c_void,
    ) -> i32 {
        crate::api::engine::next_volume().map_or(-1, i32::from)
    }

    #[no_mangle]
    extern "system" fn Java_io_github_romikamreliya_soundsetu_SoundService_status(
        _: *mut c_void,
        _: *mut c_void,
    ) -> i32 {
        super::status()
    }

    #[no_mangle]
    extern "system" fn Java_io_github_romikamreliya_soundsetu_SoundService_command(
        _: *mut c_void,
        _: *mut c_void,
        what: i32,
    ) {
        super::command(what);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ports_are_read_line_by_line() {
        let ports = super::read_ports(
            "20\tin\t\tmic:bottom\tPhone microphone\n41\tout\tbluetooth\tbt:Buds\tBuds\nnonsense",
        );
        assert_eq!(ports.len(), 2);
        assert!(ports[0].0.is_input && !ports[0].0.bluetooth);
        assert_eq!((ports[1].0.id.as_str(), ports[1].1), ("bt:Buds", 41));
    }
}
