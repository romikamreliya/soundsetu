# 0001: Phase 0 spike results

Date: 2026-12-31. Measured on one Windows 11 PC (build 26300, Realtek speakers) and one phone
(Samsung SM-E156B, Android 17).
Code: `spikes/`. The spikes are throwaway and are not part of the app.

| Spike | Result | Status |
|---|---|---|
| A: virtual mic | Works; about 70 ms at best inside VB-CABLE | Pass with a new target |
| B: capture while the speaker is silent | Works | Pass on this PC |
| C: Android latency | Mic 11 ms; 94 ms including the PC speaker | Pass |
| D: echo cancellation | 43 dB or more removed | Pass on synthetic audio |
| E: QUIC audio | Works with tuned settings only | Pass on simulated Wi-Fi |
| F: start the mic while the phone is locked | Works | Pass on this phone |

## A: VB-CABLE

`win-audio-spike cable-test [frames] [play|rec]`

- Tone sent at -26.0 dB arrived at -26.1 to -30.9 dB depending on the run. Some runs reported
  buffer underruns, so the lower readings probably include dropouts.
- Median latency 102-131 ms through cpal, before and after the restart that the installer asks
  for. cpal buffer sizes made no clear difference.
- The delay belongs to VB-CABLE, not to our code. The same WASAPI code (`direct-test`) measured:

| Path | Median |
|---|---|
| AudioRelay virtual speaker, loopback | 20 ms |
| VB-CABLE, normal 10 ms period | 90-110 ms |
| VB-CABLE, 5 ms period (`IAudioClient3`) | 69-86 ms |
| VB-CABLE, 2-3 ms period | 69-79 ms |

- cpal does not offer the short period, so writing to the virtual mic needs WASAPI directly.
- The driver's own "max latency" setting (7168 samples) was left alone. VB-Audio recommends
  keeping it, and lowering it can break audio in other apps.

Decision: write to VB-CABLE with `IAudioClient3` at a 3 ms period. Plan for about 70 ms in the
cable, so the phone-mic-to-PC-app target is 130 ms, not 80 ms. "Speaker only" does not use the
cable and keeps its 80 ms target. If 130 ms is not good enough, the alternative is our own
signed driver.

- Installing VB-CABLE changed the default speaker and mic to the cable, so the PC went silent.
  The app must save the defaults before the install and restore them after it, including after
  the restart.

## B: system sound with a silent speaker

`win-audio-spike tone 18` in one process and `win-audio-spike mute-test` in another.

A -26.0 dB tone was captured at -26.0 dB with the speaker at normal volume, muted, at volume 0
and at half volume. Endpoint loopback and process loopback gave the same result.

Decision: mute the endpoint and use process loopback that excludes SoundSetu, so the app never
captures its own playback. Keep endpoint loopback as the fallback. Other people report that
mute also silences capture with some drivers, so test more PCs.

## C: phone mic latency

`spikes/android-mic` streams the mic over USB (`adb forward`); `win-audio-spike phone-test`
beeps on the PC speaker and listens.

- Android's own timestamps put the newest sample at 10.7-11.0 ms old when the app reads it,
  p95 at most 14.5 ms, in 5 runs. This does not include the network or the PC side.
- Beep from app to phone mic and back over USB: 94 ms (27 beeps averaged, 91-94 ms in each
  half of the run). This includes the PC speaker's playback delay, which was not separated out,
  so the phone's part is smaller. One 15 second run.
- The spike uses `AudioRecord`, not AAudio through cpal. Repeat with cpal in Phase 2.

## D: echo cancellation with sonora 0.3.0

- 43.4 to 71.2 dB removed for echo delays of 20, 80, 150 and 250 ms.
- About 0.09 ms of CPU time per 10 ms frame.
- While both sides talk, the near voice drops by about 5 dB. Check this by ear in Phase 5.
- The input was generated noise in a simulated room, not real speech.

## E: audio over QUIC datagrams

`net-spike 40`: 40 seconds per case, on one PC. "Bad Wi-Fi" is a local proxy that adds 2% loss
and 0-15 ms jitter.

| Case | Lost | p50 | p99 | Max |
|---|---|---|---|---|
| Direct, PCM, tuned | 0.00% | 0.2 ms | 0.5 ms | 8.7 ms |
| Bad Wi-Fi, Opus, tuned | 2.20% | 9.7 ms | 17.8 ms | 68.6 ms |
| Bad Wi-Fi, PCM, quinn defaults | 8.80% | 1533 ms | 2961 ms | 3032 ms |
| Bad Wi-Fi, PCM, tuned | 2.17% | 9.7 ms | 17.7 ms | 88.6 ms |

Decision: never use quinn's default congestion control for audio. After a loss it shrinks the
send window and audio waits in a queue. Use a fixed 256 KiB window and a send buffer of about
40 ms, so old audio is dropped. The app must lower the bitrate itself on a bad network.

The first datagram limit was 1162 bytes, so a 5 ms PCM frame (960 bytes) fits.

## F: opening the mic while the phone is locked

`spikes/android-mic/run.sh`. The foreground service starts while the app is visible, the phone
is locked, and only then the PC asks for the mic.

- With the `microphone` service type from the start: audio after 0.33 s.
- With only `mediaPlayback` at the start and `microphone` added while locked: allowed, audio
  after 0.31 s.
- The audio was real room sound (-47 to -53 dB, about 1% zero samples), not silence.

Decision: start the service when the devices connect, as planned. The mic permission can be
asked for later. Not tested: long lock times, battery saver, and other phone brands.

## Build problem found: APK without the arm64 engine

Cargokit's `run_build_tool.cmd` did not return the linker's exit code. The arm64 link failed,
rustc saw success, and the APK was built without `lib/arm64-v8a/librust_lib_soundsetu.so`.
Fixed by returning the exit code in `app/rust_builder/cargokit/run_build_tool.cmd`. CI now
checks the APK for all three libraries. Repeat the fix if `rust_builder` is regenerated.
