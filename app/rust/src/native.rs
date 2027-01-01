//! For the Windows tray icon and the Android service. Both also work while Flutter is not running.

use soundsetu_engine::node::{Command, LinkState};

use crate::api::engine::{node, quit};

/// 0 not connected, 1 connecting, 2 connected, 3 lost. Plus 8 when the mic is muted, plus 16 when
/// the phone's mic is in use.
fn status() -> i32 {
    let Some(node) = node() else { return 0 };
    let state = node.state.borrow();
    let link = match state.link {
        LinkState::Idle => 0,
        LinkState::Connecting | LinkState::Pairing | LinkState::Reconnecting => 1,
        LinkState::Connected => 2,
        LinkState::Lost => 3,
    };
    link + if state.muted { 8 } else { 0 } + if state.mic_on_phone { 16 } else { 0 }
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

/// Called from `SoundService.kt`. The first two arguments are the Java environment and class.
#[cfg(target_os = "android")]
mod android {
    use std::ffi::c_void;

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
