# 0002: Audio core

Date: 2026-12-31. Code: `core/`. Measured on the PC and phone described in 0001.

## How sound travels

```text
mic or system sound -> resample to 48 kHz -> Opus or PCM -> QUIC datagram
    -> packet slots -> decode -> resample to the speaker's clock -> speaker
```

- `audio::sender` encodes on its own thread. The audio callback only copies samples into a
  lock-free ring.
- `audio::playout` runs inside the speaker callback. It never waits, locks or allocates.
- `net` drops audio that has waited longer than about 60 ms instead of sending it late.

## Decisions

**Delay follows the network.** For every packet we compare its timestamp with the speaker's clock
at the moment it arrived. Playback runs one callback plus 2 ms behind the second-latest of the
last 512 packets. Wi-Fi stops for 50 to 200 ms now and then, so extra delay is given back at only
1 ms per second: otherwise every break is heard again. It is limited to 150 ms, because hearing a
rare longer break is better than always being late. A speed change of at most 0.5% reaches that delay, and the same rule follows
clock drift. Packets use real arrival times: comparing with the callback's time instead lost a
frame whenever drift moved the arrivals past a callback.

**Opus runs in low-delay (CELT-only) mode for every quality.** It saves 4 ms. The SILK part of
`unsafe-libopus` 0.2.0 also hides a lost voice packet with noise at full volume.

**`unsafe-libopus` instead of a C build.** It is libopus translated to Rust, so Windows and Android
need no CMake. Encoding and decoding 10 ms takes 0.27 ms on average on the phone. It is libopus
1.3.1; revisit if we need the loss hiding of 1.5 or later.

**System sound sends silence when nothing plays.** Windows delivers no samples then. Only system
sound does this. Phones deliver mic sound in lumps, and filling those gaps pushed the delay to
200 ms.

**Android uses AAudio directly.** cpal needs an app context there, and does not offer the phone's
echo removal. Voice quality asks for it (Android 9 or later).

**Audio and network threads ask for real-time priority.** Without it a busy PC delayed packets.

**Lossless is not bit-exact.** The two devices' clocks differ, so playback always resamples a
little. The added error is about 75 dB below a test tone.

**The connection checks a certificate fingerprint.** The connecting side refuses any other device.
Who may use the listening side is decided by pairing, see 0003.

## Measurements

| What | Result |
|---|---|
| Simulated: good network, delay from mic to speaker | 24 ms Opus, 19 ms lossless, without device delays |
| Simulated: clocks 300 ppm apart for 3 minutes | No lost frame, delay moved less than 1 ms |
| Simulated: 15 ms jitter | At most 3 invented frames in 20 s |
| Two processes on the PC, 45 s | No lost or invented frame; packets wait 13-15 ms |
| Phone mic, sender and receiver both on the phone | Packets wait 33-39 ms |
| Wi-Fi, phone mic to PC, 332 s | No lost packet, 90 invented frames; before the slow give-back |
| Wi-Fi, mic and speaker together, 40 s | No lost packet; no invented speaker frame after the first 2 s; packets wait 130-155 ms |
| Two processes on the PC, 30 minutes, 180,000 packets | No lost, invented or damaged frame; packets wait 13-14 ms |

"Invented" means that the packet was lost or late and the gap was filled.

## Limits found

- This phone's mic hardware delivers 20 ms blocks and Android offers no fast capture path for it.
  That adds up to 20 ms. Check other phones with `cargo run --example blocks` in `core/audio`.
- The phone's Wi-Fi stops for 50 to 200 ms every few seconds to minutes, and once for about 0.6 s,
  also when nothing is played. `receive --to gaps` shows it. The app should hold a Wi-Fi lock
  (Phase 4); the shell is not allowed to.
- cpal needs the Android app context for the list of devices.

## Try it

```text
cd core
cargo run --release -p soundsetu-cli                  shows all options
soundsetu-cli receive --listen 127.0.0.1:47800        prints ADDRESS#KEY
soundsetu-cli send --connect ADDRESS#KEY --from system
bash cli/phone-mic.sh                                 phone as mic and speaker of the PC
```

`phone-mic.sh` needs the CLI built for Windows and for `aarch64-linux-android`.
