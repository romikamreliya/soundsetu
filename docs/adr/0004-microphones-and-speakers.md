# 0004: Several microphones and speakers on one device

**Status:** accepted, 1 January 2027

## Decision

**Every device looks after its own list and its own choice (`ports.rs`).** It sends the list, with
the chosen one marked, to the other device. To change it, the other device asks. So both show the
same, and a list never has to be merged.

**A PC uses the speaker that is chosen in Windows.** Choosing a speaker in SoundSetu changes Windows,
because that is what every app on the PC listens to. VB-CABLE is never offered: as a speaker nobody
would hear it, and as a microphone it would hear itself.

**A phone starts with "Automatic".** Android then takes a headset if there is one. When a chosen
headset is unplugged, the phone goes back to Automatic, and takes the headset again when it returns.
Android gives ports a new number every time, so they are remembered by kind and name.

**Loudspeaker and earpiece are on the main screen** (since 0.1.2), not only in the list: users did not find
them there. "Loudspeaker" means "Automatic" while no headset is there, so that one still takes over when it is plugged
in. With the earpiece, the phone uses Android's proximity lock, as a phone call does.

**"CABLE Output" becomes the microphone of Windows while the phone is the microphone.** Most apps then
need no setting. What was there before is written down first and comes back after disconnecting,
quitting, or the next start after a crash, unless the user chose something else in the meantime.

**When the microphone moves back to the PC during a call,** SoundSetu plays the PC's microphone into
VB-CABLE. Apps that use "CABLE Output" go on without a change. This starts only if the phone was the
microphone before, so a PC microphone is never opened without a reason.

**The microphone of a Bluetooth headset** needs Android's phone call mode. The sound for the headset
then goes the same way, or Android would move it to the phone's speaker.

## Checked with a Pixel 5a

| What | Result |
|---|---|
| Lists on both devices | Two microphones, earpiece and speaker of the phone; all of the PC without VB-CABLE |
| Choosing the back microphone and the earpiece on the PC | Android reports both in use |
| Microphone of Windows | "CABLE Output" while connected, the old one after Disconnect on the PC |
| PC microphone into VB-CABLE | A tone arrives at the same level |
| Restart of both apps | The choice is remembered |

Not checked: a Bluetooth headset, and a PC with its own microphone.

## Also decided

- Windows may take long to answer, or never. Every call has 5 seconds, then the rest goes on.
- `soundsetu.log`, next to the settings, says what went wrong. It has no sound, codes or keys. Once,
  the PC app stopped looking for the phone until it was restarted, and the reason is not known yet.

## Apps that ignore the microphone of Windows

A browser remembers microphones in an order of its own. If another microphone was ever chosen
there, Chrome keeps using it, and the page hears nothing from the phone (found with ChatGPT,
2027-01-01; a fresh Chrome profile does follow Windows). We do not touch the settings of other
apps. While the phone is the microphone, the PC looks every 3 seconds which apps record from
another one (`pc::wrong_mic`, audio sessions of Windows) and names the app on the home screen.
Chrome refuses to open `chrome://settings/...` from outside, so the app shows the steps and copies
the address. Checked with Chrome 159; the address for Edge is not checked.

## The virtual microphone is called "SoundSetu"

Since 0.1.1. VB-Audio told the user on the phone on 2027-01-01 that they do not mind. Uninstalling SoundSetu
gives the microphone its own name back (`soundsetu.exe --leave`).

Users looked for the app's name in the microphone lists of other apps. The first time the phone
becomes the microphone, SoundSetu renames "CABLE Output" like the sound settings of Windows do
(`pc::rename`, no administrator needed). Apps then show "SoundSetu (Virtual Cable)". The
user chose this name on 2027-01-01. A name the user gave is left alone.

- It stays for good. Chrome remembers microphones by name, so changing it back and forth would make
  Chrome forget the choice each time. After the one change the user has to choose it once more.
- The value must be `VT_LPWSTR`. With `VT_BSTR`, what `PROPVARIANT::from` makes, Windows accepts it and
  the device disappears from every list until the name is written again.
- VB-Audio's terms (read 2027-01-01: licensing page, manual, shop terms) say nothing about the name of
  the device. They do forbid to "modify, adapt or arrange" the software "in any manner". We change a
  setting of Windows and no file of VB-CABLE. VB-Audio agreed, so far only on the phone. They also ask that users can tell VB-CABLE is from VB-Audio. So the app, the README
  and the web page name VB-CABLE, its origin and that it is donationware.
- Only "SoundSetu", without brackets, is not possible (tried 2027-01-01). Windows builds the full name
  as "name (interface name)" and refuses to have it written directly. An empty interface name gives
  "SoundSetu ()", and without the value the full name is empty and Chrome does not show the device. Only the
  text in the brackets can be another one.
