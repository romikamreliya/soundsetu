<p align="center"><img src="branding/logo-icon.svg" width="96" height="96" alt=""></p>
<h1 align="center">SoundSetu</h1>
<p align="center">Use your phone as the microphone and speaker of your PC, over your own Wi-Fi.</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/design/screens/home-call-desktop-dark.png">
    <img src="docs/design/screens/home-call-desktop-light.png" width="720" alt="SoundSetu on the PC, connected to a phone that is both the microphone and the speaker">
  </picture>
</p>

Your PC has no microphone, or a bad one? Talk into the phone in ChatGPT, Zoom or Meet on the PC,
and hear the PC on the phone.

**Download** for Windows and Android: [web page](https://romikamreliya.github.io/soundsetu/) or
[Releases](https://github.com/romikamreliya/soundsetu/releases)

> **Status:** early version for testing. Windows and Android warn about apps from outside the stores.
> On Windows, click "More info" and "Run anyway".

## What it does

| Mode | Microphone | Speaker |
|---|---|---|
| **Calls** | Phone | Phone |
| **Mic only** | Phone | PC |
| **Speaker only** | PC | Phone |

- **Connect once.** Type a 6-digit code the first time. After that, the devices know each other.
- **Runs in the background.** Lock the phone or close the window, and the sound goes on.
- **Loudspeaker or earpiece.** Hear the PC loud, or quietly at your ear like in a phone call.
- **One volume for everything.** Set it on the phone or on the PC. Quiet apps are made as loud as the others.
- **Choose the exact device.** Pick any microphone or speaker of the PC or the phone.
- **Mute from any app** on the PC with `Ctrl` + `Alt` + `M`.
- **Four sound qualities,** from clear speech to lossless, with optional noise and echo reduction.
- **Private.** Sound goes encrypted from device to device. There is no account and no server.
- **Updates inside the app,** when you want them. Once a day it asks GitHub for a new version. You can turn
  that off.

## What you need

- A PC with Windows 10 or 11
- A phone with Android 8 or newer
- Both on the same network
- [VB-CABLE](https://www.vb-cable.com) on the PC, if the phone should be the microphone. "Speaker only"
  works without it.

VB-CABLE is a virtual microphone by VB-Audio and is not part of SoundSetu, which only gives it the name
"SoundSetu (Virtual Cable)" in Windows. It is donationware, all
participations are welcome. Using it at work needs a
[license from VB-Audio](https://vb-audio.com/Services/licensing.htm).

## How to start

1. Install SoundSetu on the PC and on the phone, and open both.
2. Choose your phone on the PC. Type the code from the PC into the phone.
3. Choose **Calls**, **Mic only** or **Speaker only**.

For the phone as a microphone, install VB-CABLE first and restart the PC.

## If something does not work

**A website does not hear the phone.** Chrome remembers its own microphone. Open
`chrome://settings/content/microphone`, choose "SoundSetu (Virtual Cable)" in the list at the top and reload the website. If the name is missing, open
`chrome://restart` once.

**Another app does not hear the phone.** Choose "SoundSetu (Virtual Cable)" as the microphone
in the settings of that app.

**The PC does not find the phone.** Open SoundSetu on both and check that they use the same Wi-Fi. Guest
networks often keep devices apart. You can also type the phone's address on the PC, under "Can't see your
phone?".

**The sound stops when the phone is locked.** Open the settings of SoundSetu on the phone and turn on
"Keep sound running".

Still stuck? [Open an issue](https://github.com/romikamreliya/soundsetu/issues) and name your phone and
your version of Windows.

## Build it yourself

You need [Flutter](https://docs.flutter.dev/get-started/install) 3.44.8 and
[Rust](https://rustup.rs) (stable). Windows also needs Visual Studio with "Desktop development with C++",
Android needs the Android SDK and Java 17 or newer.

```sh
git clone https://github.com/romikamreliya/soundsetu.git
cd soundsetu/app
flutter build windows --release
flutter build apk --release
```

Run the tests:

```sh
cd core && cargo test
cd app && flutter test
```

After a change in `app/rust/src/api`, run `flutter_rust_bridge_codegen generate` (2.13.0) in `app`.

| Folder | Content |
|---|---|
| [`app`](app) | The app for Windows and Android (Flutter) |
| [`core`](core) | Sound, network and pairing (Rust) |
| [`site`](site) | The web page |
| [`docs/adr`](docs/adr) | Why things are built the way they are |

Sound is recorded and played with cpal (WASAPI on Windows, AAudio on Android), encoded with Opus and
sent over QUIC.

## Help with the project

Bug reports and ideas are welcome as [issues](https://github.com/romikamreliya/soundsetu/issues). To
change something, fork the project and open a pull request. For bigger changes, please open an issue
first. The maintainer reviews and merges every change.

Mac, Ubuntu and iPhone are planned after Windows and Android.

## License

SoundSetu is free software under the [GNU General Public License, version 3](LICENSE). The font Hanken
Grotesk ([OFL](app/assets/fonts/OFL.txt)) and the Phosphor icons
([MIT](app/assets/fonts/Phosphor-LICENSE.txt)) have their own licenses.
