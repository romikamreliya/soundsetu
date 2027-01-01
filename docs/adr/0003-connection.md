# 0003: Finding, pairing and staying connected

Date: 2026-12-31. Code: `core/engine/src/`, `app/rust/`, `app/lib/session.dart`.

## Decisions

**The phone listens, the PC connects.** Windows blocks incoming connections until somebody allows
them; Android does not. This way nobody has to touch the firewall.

**Own search instead of mDNS (`finder.rs`).** The PC asks the whole network twice a second by UDP
broadcast, and asks known phones directly, because a sleeping phone may not hear a broadcast. The
phone answers with its name, key and port. It is about 100 lines, needs no plugin and works the
same on every platform. The answer is not trusted: the connection checks the key. When a router
blocks the search, the address can be typed on the PC.

**Pairing with a 6-digit code (`pairing.rs`).** The PC shows it, the phone types it. SPAKE2 makes a
strong key of it, bound to both certificates, so somebody in between is noticed and listening gives
nothing away. Five wrong codes end the attempt. After that both devices know each other's
certificate and connect without a code.

**One task owns the connection (`node.rs`).** The app only sends commands and shows states. On
Android it keeps running when the screen of the app is gone, so the service and its notification
talk to Rust directly.

**Lost connections.** QUIC notices a dead connection within 5 s; the app then says "Reconnecting"
and after 6 more seconds "Connection lost", and goes on trying. A goodbye from the other device is
different: it is shown at once and not undone by itself.

**The PC speaker is muted while its sound plays on the phone,** and stays muted when the connection
breaks, so a private call is never suddenly heard in the room. Disconnecting or quitting gives the
sound back. After a crash the next start does.

## Checked on the PC and the phone

| What | Result |
|---|---|
| First connection, tapping the PC on the phone | Found within 1 s, no firewall question |
| Phone Wi-Fi off and on again, phone locked | Shown as lost; sound was back 6 s after Wi-Fi was on |
| Phone locked, app removed from the recent apps | Sound goes on |
| PC window closed | Sound goes on, icon in the notification area |

Devices: Samsung Galaxy F15 (Android debug build) and Google Pixel 5a, Android 14 (release build).

The Pixel found two mistakes, each has a test now: the PC ignored a new phone while it was searching
for the old one, and the phone refused a PC it had tapped but not paired yet once it showed
"Connection lost".

On this Wi-Fi about one in four pings to the Pixel takes longer than 40 ms, up to 280 ms, and more
without the app running. The router answers the PC in 1 ms. So the wireless part is the limit there,
and the app rightly changes between "good" and "fair signal".

## Later

- iPhones need Apple's permission for broadcasts. Look at Bonjour again in Phase 9.
- QR code instead of typing the number, and the private key in the system's secure storage.
- Choosing between the microphones and speakers of one device.
- "Speaker only": the PC's own microphone is not sent to "CABLE Output" yet.
