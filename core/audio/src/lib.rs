//! Sound in and out of this device, and everything between a packet and the speaker.

pub mod codec;
pub mod device;
pub mod loudness;
pub mod playout;
pub mod resample;
pub mod sender;
pub mod testing;

/// Ask the OS to run this thread on time even when the device is busy. If it refuses, sound still
/// works but may have gaps under load.
pub fn urgent_thread() {
    let frame = soundsetu_protocol::SAMPLE_RATE / 100;
    let _ = audio_thread_priority::promote_current_thread_to_real_time(
        frame,
        soundsetu_protocol::SAMPLE_RATE,
    );
}
