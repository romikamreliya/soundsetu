# SoundSetu: Phase-wise Master Plan

> **SoundSetu**: "Any mic. Any speaker. One network." Setu = bridge, etle avaj no bridge.
> Name ane logo final: 31-12-2026 | Logo: [preview](branding/preview.png)
> Requirement source: [rq.md](rq.md) | Plan date: 31-12-2026

**Goal:** Same network par na device connect kari ne nakki kari shakay ke kaya device nu mic (input) ane kaya device nu speaker (output) vaparvu.

**Architecture:** Badha platform mate ek Flutter app (UI), ane audio + network mate ek shared Rust core. Device ek bija sathe sidha LAN par vaat kare 6e; vachche koi cloud server nathi. PC ni bija apps (Zoom, Meet, Discord) ne remote mic dekhay te mate virtual audio device vaparay 6e.

**Atyarnu focus:** Windows + Android. `v1.0` aa 2 platform mate j release thase. Ubuntu, macOS ane iOS pachi umerase; core pahela thi j cross-platform rahese, etle farithi lakhvu nahi pade.

**Tech stack:** Flutter, Rust, flutter_rust_bridge, cpal, Opus, QUIC (quinn), GitHub Actions.

---

## 1. App kevi rite kaam karse

Ek device **Main device** hoy 6e, em ke jena apps no audio manage karvano 6e (mostly PC). User Main device mate 2 vastu select kare:

| Setting | Matlab |
|---|---|
| **Input** | Main device na apps kaya device nu mic vapre |
| **Output** | Main device no sound kaya device na speaker ma vage |

Tamara example:

| Example | Main | Input | Output | Audio flow |
|---|---|---|---|---|
| 1 | PC | Mobile | Mobile | Mobile mic → PC, ane PC sound → Mobile speaker |
| 2 | PC | Mobile | PC | Mobile mic → PC, PC sound PC ma j vage |

### One-tap modes

Navo user Input/Output samjya vagar pan vapri shake, te mate main screen par 3 mota button:

| Mode | Input | Output | Kyare vaparvu | Driver joye? |
|---|---|---|---|---|
| **Call** | Mobile | Mobile | Example 1: phone ne PC nu headset banavo | Ha |
| **Mic only** | Mobile | PC | Example 2: phone faqt mic | Ha |
| **Speaker only** | PC | Mobile | PC no sound phone ma sambhlo | **Na** |

"Custom" ma user pote mic ane speaker alag select kari shake.

### User flow (3 step)

1. Banne device ma app kholo. Same Wi-Fi/LAN na device potani mele dekhay.
2. Device par tap karo, pachi QR scan karo athva 6-digit code nakho. Aa faqt pehli vaar.
3. Mode par tap karo, audio tarat sharu. Bijivaar app chhelli mode ane device yaad rakhe.

Ek vaar connect thaya pachi app **background ma chalu rahe** 6e. Window bandh karo, bija app ma jao ke phone lock karo, to pan audio chale. Bandh karva mate Disconnect dabavvu.

### v1 ni functionality

| Feature | User ne fayado | Phase |
|---|---|---|
| One-tap modes | Technical samaj vagar vapray | 4 |
| Call chalu hoy tyare mic/speaker badlo | Zoom/Meet ma kai setting badalvu na pade | 4 |
| Device ni andar nu mic/speaker select | Phone nu built-in, wired ke Bluetooth mic pasand karo | 4 |
| Banne device thi control | Phone thi pan PC no route ane mute badlay | 4 |
| Mic test ane Speaker test | Call pahela 5 second ma check | 4 |
| Global mute shortcut (PC) | Koi pan app ma hoy to pan ek key thi mute | 4 |
| Phone disconnect thay to | 5 second reconnect try, pachi notification ma "PC mic/speaker vapro" button | 4 |
| "Connection lost" screen | Banne device ek network par na hoy, network bandh hoy ke bija device ni app bandh hoy: karan, shu karvu, "Try again" | UI 1, jodan 3-4 |
| Connection health | "Saru / Madhyam / Kharab" ane sudharva ni ek salah | 5 |
| Diagnostics export | Problem report karvu saral; ema audio kadi na hoy | 5 |

**Privacy niyam:**

- Mic chalu hoy tyare banne device par spasht dekhay.
- Mute hoy tyare phone audio mokale j nahi, faqt PC par mute nathi thatu.
- Phone disconnect thay tyare mic/speaker **potani mele** PC par na jaay, nahi to private call PC speaker ma vagi shake. "Auto switch" option settings ma, default off.
- Audio record ke cloud par upload nathi thato. Koi tracking nahi.

### Background ma shu thase

| Platform | Kevi rite chale | User ne shu dekhay | OS ni limit |
|---|---|---|---|
| Windows, macOS, Ubuntu | Window bandh karo to app tray/menu bar ma jaay | Tray icon: status, mute, route, disconnect | PC sleep thay to audio atke; jage tyare auto reconnect |
| Android | Foreground service (mic + media playback) | Kayam notification: status, Mute, Disconnect | Mic app khulli hoy tyare j sharu thai shake, pachi background ma chale |
| iOS | Background audio mode | iOS nu orange mic indicator | App ne swipe kari ne kadhi nakho to audio bandh; phone call vakhte pause |

### Main screen

```text
┌──────────────────────────────────────────┐
│  SoundSetu                    [settings] │
│                                          │
│  [laptop] My PC  ───────  [phone] Pixel  │
│                Connected                 │
│                                          │
│  [ Call ]  [ Mic only ]  [ Speaker only ]│
│                                          │
│  INPUT (Mic)                             │
│  ( ) My PC        (•) Pixel      ▂▅▇▃    │
│                                          │
│  OUTPUT (Speaker)                        │
│  (•) My PC        ( ) Pixel      ▂▃▅▂    │
│                                          │
│  Quality:  Voice | Balanced | Music      │
│  [ Mute mic ]              [ Disconnect ]│
└──────────────────────────────────────────┘
```

---

## 2. Platform limits (pehla vanchjo)

Aa OS na niyam 6e, code thi badli shakay nahi.

| Platform | Potanu mic bija ne aape | Bija no sound vagade | Main: remote mic potana apps ma vapre | Main: potano system sound bija ne mokle |
|---|---|---|---|---|
| Windows 10/11 | Ha | Ha | Ha, VB-CABLE driver thi | Ha |
| macOS | Ha | Ha | Ha, BlackHole driver thi | Ha, macOS 14.6+ |
| Ubuntu | Ha | Ha | Ha, driver vagar | Ha |
| Android | Ha | Ha | **Na**, OS virtual mic allow nathi kartu | **Thodu**, Android 10+, faqt je apps allow kare |
| iOS | Ha | Ha | **Na** | **Na** (v1 ma nahi) |

**Aano arth:**

- PC Main hoy tyare tamara banne example **pura** kaam kare, mobile Android hoy ke iPhone.
- Mobile Main hoy to PC nu mic WhatsApp call jeva apps ma vapri **nahi** shakay.
- Android system sound ma media ane game no audio aave, call no audio nahi. Darek vaar permission pan mange.

**v1.0 scope:** Main device = Windows PC. Mic/speaker device = Android phone. Baki na platform Phase 8 ane 9 ma.

---

## 3. Technology ane karan

| Kaam | Pasandgi | Karan |
|---|---|---|
| UI | Flutter | Ek codebase thi pancheya platform |
| Audio + network core | Rust | Real-time audio ma garbage collector na pause nathi |
| Flutter ↔ Rust | flutter_rust_bridge (cargokit backend) | Default backend. Native-assets backend mate haju beta codegen joye |
| Mic/speaker access | cpal; Windows na virtual mic mate sidhu WASAPI | cpal ma WASAPI, CoreAudio, AAudio, PipeWire/PulseAudio/ALSA support. VB-CABLE no delay ghatadva joye e low-latency mode cpal nathi aaptu |
| Codec | Opus, sathe PCM lossless option | Ochi latency ane sari quality |
| Transport | QUIC (quinn): stream = control, datagram = audio | Encryption built-in; audio packet khovay to atke nahi |
| Discovery | Potani UDP search | Plugin vagar, badhe sarkhu. iOS par broadcast mate Apple ni permission joye, etle Phase 9 ma fari jovu |
| Discovery fallback | Manual IP, pachi QR | Ghana router search block kare 6e |
| Windows virtual mic | VB-CABLE | App sathe bundle karvani chhut 6e (sharato niche) |
| macOS virtual mic | BlackHole | App GPL-3.0 6e, etle free |
| Linux virtual mic | PipeWire/PulseAudio null-sink + remap-source | Driver ni jarur nathi |
| Echo cancel | Mobile par OS nu AEC, PC par `sonora` (WebRTC AEC3 no Rust port) | Phase 0 ma test karyu, kaam kare 6e (0.3) |
| Icons | Phosphor Icons | Ek j premium family, badhi screen par same style |
| CI/Release | GitHub Actions | Mac na hoy to pan macOS/iOS build bani shake |

**WebRTC (`flutter_webrtc`) kem nahi?** Call mate saru 6e, pan system sound pakadva, virtual mic ma audio nakhva ane latency control karva mate ochhi chhut male 6e.

**Virtual Audio Driver (open source, MIT) kem nahi?** Haju beta 6e ane Windows ma test-signing mode on karvu pade, je normal user mate yogya nathi.

### Mahatvana design nirnay

1. **Virtual mic hamesha ek j rahe.** Zoom/Meet ma user ek vaar virtual mic select kare (Windows ma e "CABLE Output" name thi dekhay; VB-Audio ha pade to "SoundSetu (Virtual Cable)"). Pachi engine piche thi source badle (PC mic ↔ mobile mic). Etle call chalu hoy tyare pan switch thay, ane phone disconnect thay to call app nu mic khovatu nathi.
2. **Driver faqt jarur pade tyare.** "Speaker only" ma VB-CABLE/BlackHole joitu nathi. User pehli vaar mic vali mode dabave tyare j install puchhvu.
3. **Connect vakhte j phone ni audio service sharu karvi.** Android ane iOS phone locked hoy tyare navu mic sharu karva deta nathi. App khulli hoy tyare session taiyar rakhvathi pachi PC thi mode badli shakay. Mic permission pehli vaar mic vali mode vakhte j mangvi; permission na hoy to faqt speaker service chale. Spike F ma sabit karvu.
4. **Main device j route no malik.** Banne device thi request aave, pan Main j apply kare ane `revision` number vadhare. Etle ek sathe 2 jagya thi badlo to pan gotalo na thay.
5. **Capability pehla kaho.** Device connect thata j kahe ke e shu kari shake 6e; je na thai shake te option UI ma disabled ane karan sathe dekhay.

### License sharato

- **VB-CABLE:** package jem 6e tem j mukvu, user ne dekhay ke aa VB-Audio nu donationware 6e, ane www.vb-cable.com no ullekh karvo. Professional use mate license kharidvu pade. Install pachi PC restart joye.
- **BlackHole (faqt macOS, Phase 8):** GPL-3.0. Aapni app pan GPL-3.0 6e, etle free ma vapri shakay. Windows + Android v1.0 ne aa asar kartu nathi.

---

## 4. Quality targets

Aa target 6e, haju mapela nathi. Phase 5 ma sacha device par mapashe.

| Mode | Codec | Frame | Target latency (sara 5 GHz Wi-Fi par) |
|---|---|---|---|
| Voice | Opus mono 64 kbps + noise/echo cancel | 10 ms | ≤ 80 ms; PC na virtual mic sudhi ≤ 130 ms |
| Balanced (default) | Opus stereo 160 kbps | 10 ms | ≤ 80 ms |
| Music | Opus stereo 256 kbps | 10 ms | ≤ 120 ms |
| Lossless | PCM 48 kHz/16-bit stereo, 1.5 Mbps | 5 ms | ≤ 100 ms |

- Lossless ma 5 ms frame etle ke 960 byte thay ane ek QUIC packet ma sami jay. 10 ms frame (1920 byte) na samay.
- 2% packet loss par pan avaj tutvo na joye.
- 2 kalak satat chalave to latency vadhvi na joye (clock drift correction).

---

## 5. Project structure

```text
audio-input-output-networck/
├── rq.md, PLAN.md, README.md, LICENSE
├── branding/                   # logo files
├── docs/plans/                 # darek phase no task-level plan
├── docs/adr/                   # technical decisions ane spike results
├── app/                        # Flutter app
│   ├── lib/
│   │   ├── theme/              # colors, typography, spacing
│   │   ├── features/devices/   # device list, discovery
│   │   ├── features/pairing/   # QR ane code
│   │   ├── features/routing/   # input/output select
│   │   ├── features/settings/
│   │   └── services/           # Rust bridge, permissions
│   ├── android/                # foreground service, audio mode (Kotlin)
│   ├── ios/                    # AVAudioSession, background audio (Swift)
│   ├── windows/  macos/  linux/
│   └── test/  integration_test/
├── core/                       # Rust workspace
│   ├── protocol/               # messages, packet format
│   ├── audio/                  # capture, playback, codec, jitter buffer, DSP
│   ├── net/                    # QUIC, pairing, reconnect
│   ├── virtual_device/         # Windows / macOS / Linux adapters
│   ├── engine/                 # route state machine, badhu jode
│   └── cli/                    # UI vagar testing mate
├── installers/                 # Inno Setup, DMG, deb, AppImage
└── .github/workflows/          # ci.yml, release.yml
```

### Core contract (badha phase aa j vapre)

```rust
pub struct DeviceId(pub String);

pub enum Quality { Voice, Balanced, Music, Lossless }

/// Ek device nu ek mic ke speaker. `port: None` = e device nu default.
pub struct Endpoint {
    pub device: DeviceId,
    pub port: Option<String>,
}

/// Main device no route. `input`/`output` main pote pan hoi shake.
pub struct Route {
    pub revision: u64,     // faqt Main vadhare
    pub main: DeviceId,
    pub input: Endpoint,
    pub output: Endpoint,
    pub quality: Quality,
}

pub struct AudioPort { pub id: String, pub name: String, pub is_input: bool }

pub struct Capabilities {
    pub can_be_main: bool,
    pub virtual_mic_ready: bool,       // driver install thayelu 6e?
    pub can_capture_system: bool,
    pub ports: Vec<AudioPort>,
}

pub enum Codec { Opus, Pcm16 }

/// QUIC reliable stream par jata messages.
pub enum Control {
    Hello { id: DeviceId, name: String, protocol_version: u16, caps: Capabilities },
    CapabilitiesChanged(Capabilities),  // headset lagavyu, driver install thayu
    RequestRoute(Route),                // koi pan device mokle
    RouteApplied(Route),                // faqt Main mokle
    StreamStart { stream_id: u8, codec: Codec, channels: u8, frame_ms: u8 },
    StreamStop { stream_id: u8 },
    Mute { input: bool, output: bool },
    Stats { rtt_ms: f32, loss_pct: f32, buffer_ms: f32 },
    Error { code: String, message: String },
    Bye,
}

/// QUIC datagram par jato audio packet. Sample rate hamesha 48 kHz.
pub struct AudioPacket {
    pub stream_id: u8,     // darek StreamStart ne navo id, junu packet bhulthi na vage
    pub sequence: u32,
    pub timestamp: u32,    // sample count, wrap-around allowed
    pub payload: Vec<u8>,
}
```

---

## 6. Phases

**Atyare (Windows + Android):** 0 Setup → 1 Design → 2 Rust core → 3 Pairing → 4 MVP → 5 Quality → 6 Polish + QA → 7 Release `v1.0`

**Pachi:** 8 Ubuntu + macOS → 9 iOS

Phase 1 (design) ane Phase 2 (Rust core) ek sathe chali shake, kem ke banne alag files 6e.

Aakhar sudhi rah joya vagar darek tabakke vaparva layak version male:

| Version | Shu male | Phase |
|---|---|---|
| `v0.1-alpha` | Windows + Android, Speaker only (driver vagar) | 4A |
| `v0.2-alpha` | Call ane Mic only, banne example | 4B |
| `v0.3-beta` | Echo cancel, noise suppression, stable latency | 5 |
| **`v1.0`** | **Windows + Android, polish ane full QA sathe** | 6, 7 |
| `v1.1` | Ubuntu ane macOS | 8 |
| `v1.2` | iPhone | 9 |

### Phase 0: Setup ane risk testing

**Hetu:** UI banavta pahela saabit karvu ke agharu technical kaam shakya 6e.

**Tamara PC ni halat (31-12-2026 e check karyu):**

| Tool | Halat | Karvanu |
|---|---|---|
| Flutter 3.44.8, Java 21, adb, Git, Node | OK | Kai nahi |
| Rust 1.101 | OK, update thayu | Kai nahi |
| Visual Studio 2022 C++ + CMake | OK, install thayu | Kai nahi |
| Android licenses | OK | Kai nahi |
| GitHub CLI | Install thayu, login baki | `gh auth login` |
| VB-CABLE | OK, restart pachi chale 6e | Kai nahi |
| Android phone | Joye | USB debugging on karvu; Android 10+ hoy to saru |

**Tasks**

- [x] Uparna tools set karva, `flutter doctor` clean karvu
- [x] `.gitignore`, project structure, Flutter app + Rust core jodayela (Windows par test pass, Android APK bane 6e)
- [x] `LICENSE`: GPL-3.0 (Section 10, prashna 3)
- [x] `ci.yml` lakhi (GitHub par push pachi pehli vaar chalse): Rust tests, Flutter tests, ane Windows + Android no khali build
- [x] **Spike A, virtual mic (pass, navo target):** VB-CABLE pote lagbhag 70 ms le 6e (Windows low-latency mode sathe; normal ma 100+). Etle mic mate target 130 ms karyo
- [x] **Spike B, system sound (pass):** mute ane volume 0 ma pan capture barabar, banne API thi. Aa ek PC par check thayu 6e, etle bija hardware par pan jovu. Mul prashna: Windows no sound pakadvo ane te j vakhte PC speaker shant rakhva. Mute karvathi capture pan band thay ke nahi te darek driver par alag 6e. Kram: (1) endpoint mute, (2) process loopback API (Windows 10 support alag thi check karvu), (3) default output virtual device par. Rasto 3 ma driver joye, etle e j bache to "Speaker only driver vagar" nu vachan badalvu pade
- [x] **Spike C, Android latency (pass):** phone mic 11 ms; PC speaker thi phone mic ane pachu 94 ms. cpal/AAudio sathe Phase 2 ma farithi mapvu
- [x] **Spike D, echo (nakli avaj par pass):** `sonora` 0.3 Windows par build thay 6e, 43 dB+ echo ghatade 6e. Banne sathe bole tyare maro avaj 5 dB dhimo thay 6e, Phase 5 ma sacha room ma sudharvu. Mul test: `sonora` Windows par build thay ane echo ghatade te check karvu
- [x] **Spike E, network (nakli kharab Wi-Fi par pass):** default QUIC setting ma delay 3 second sudhi jaay 6e, etle fixed send window + nano send buffer j vaparvu; tema 99% packet 18 ms ma. 30 minute sacha Wi-Fi no test Phase 2 ma. Mul test: quinn datagram thi 30 minute audio, loss ane jitter ni nondh
- [x] **Spike F, locked phone (pass, Samsung Android 17):** lock hoy tyare mic 0.3 second ma sharu thayu. Xiaomi/OPPO/vivo par Phase 6 ma jovu. Mul test: phone lock hoy tyare PC thi mode badli ne mic sharu thay ke nahi (Android)
- [x] Results: [docs/adr/0001-phase-0-spikes.md](docs/adr/0001-phase-0-spikes.md)

**Done kyare:** Spike A, B, C ane F pass. Koi fail thay to aagal vadhta pahela plan badalvo.

---

### Phase 1: Design ane UX

**Hetu:** Premium, classic ane saral UI, code pahela nakki.

- [x] App name: SoundSetu
- [x] Logo: [logo-icon.svg](branding/logo-icon.svg), [logo-mono.svg](branding/logo-mono.svg)
- [x] Logo mathi Android adaptive icon, Windows `.ico` (16-256 px), ane 16 px tray mate [logo-tray.svg](branding/logo-tray.svg)
- [x] Design tokens: [tokens.dart](app/lib/theme/tokens.dart), light + dark. Marigold no arth ek j: "aa device avaj laave 6e"
- [x] Screens: Welcome, Devices, Pairing, Main, Settings, mic/speaker chooser, driver setup, Muted/Reconnecting/Disconnected
- [x] "Connection lost" screen: 3 karan (alag network, network nathi, app bandh), "Try again", "Choose another device", "Use PC mic and speaker"
- [x] Mobile layout (1 column) ane desktop layout (2 column). Tray menu Phase 4A ma banse
- [x] Icon mapping: `SetuIcons` in [common.dart](app/lib/widgets/common.dart). Phosphor na font app ma j 6e, kem ke `phosphor_flutter` package Flutter 3.44 sathe compile nathi thatu
- [x] UI text: faqt simple English
- [x] Alag component gallery ni jagya e badhi screens na photo: [docs/design/screens](docs/design/screens) (`app/tool/screenshots_test.dart` thi fari bane 6e)
- [x] Tests: contrast WCAG AA, ane darek screen phone, nana phone + mota text, ane desktop par tute nahi
- [x] Design par tamaru approval (31-12-2026)

**Done kyare:** Tame design approve karo, ane text contrast WCAG AA pass thay.

---

### Phase 2: Rust audio core

**Hetu:** UI vagar, command line thi ek device no audio bija par vage.

- [x] `protocol`: `Control` (JSON) ane `AudioPacket` (binary) encode/decode, version check, kharab packet na tests
- [x] `audio`: device list, capture (mic ane system sound), playback, lock-free ring buffer
- [x] Opus encode/decode, charey quality mode
- [x] Jitter buffer: kram bahar na packet, khovayela packet, network pramane potani mele badlati size
- [x] Clock drift correction (adaptive resampling)
- [x] `net`: QUIC connection, datagram audio, certificate fingerprint check
- [x] `cli`: `soundsetu-cli send`, `receive`, `devices`; [phone-mic.sh](core/cli/phone-mic.sh) thi phone nu mic PC par sambhalay
- [x] Automated test: sine wave mokalvo, 2% loss nakhvo, malela audio ni quality tapasvi
- [x] 30 minute no test: 1,80,000 packet, 0 khovaya, 0 tutya
- [x] Sacha Wi-Fi par phone nu mic PC sudhi (ChatGPT voice sathe pan chalyu)
- [x] Sacha Wi-Fi par PC no avaj phone na speaker sudhi, mic sathe ek saathe (Android par AAudio sidhu)
- [x] Buffer Wi-Fi na nana atkav (50-200 ms) yaad rakhe, jethi dar vakhte avaj na tute
- Results: [docs/adr/0002-audio-core.md](docs/adr/0002-audio-core.md)

**Done kyare:** 2 PC vachche, athva ek PC par 2 process vachche, 30 minute audio tutya vagar chale ane badha tests pass.

---

### Phase 3: Discovery, pairing ane security

**Hetu:** Device potani mele dekhay ane faqt manya device j connect thay.

- [x] Device potani mele shodhvu: Bonsoir ni jagya e UDP search (karan: [0003](docs/adr/0003-connection.md))
- [ ] QR pairing: IP, port, certificate fingerprint ane one-time token
- [x] 6-digit code pairing SPAKE2 thi, jethi network par code guess na thai shake; 5 khota prayatna pachi block
- [x] Trusted devices store karva, "Forget" option
- [ ] Private key OS na secure storage ma (atyare app na potana folder ma)
- [ ] PC app ma "Phone app download karo" QR, je GitHub Release khole
- [x] Manual IP entry
- [x] Auto reconnect (Wi-Fi jaay ne pacho aave)
- [x] Permissions: Android notification ane mic. Windows Firewall rule ni jarur nathi, kem ke PC phone ne jode 6e
- [x] Network sachu tapasi ne "Connection lost" screen batavvi: network nathi, device nathi malyu, bija device e disconnect karyu

**Done kyare:** Navu device 30 second ma pair thay, pair thayelu device 3 second ma pachu jode, ane ajanyu device connect na thai shake.

---

### Phase 4: MVP, Windows + Android

**Hetu:** `rq.md` na banne example sacha apps ma chale. **Aa pehlo vaparva layak version 6e.**

#### 4A: Speaker only (driver vagar, `v0.1-alpha`)

- [x] `engine`: route PC nakki kare, phone mangi shake
- [x] `engine` UI thi alag chale, jethi window ke screen bandh thay to pan audio na atke
- [x] Phase 1 ni UI ne Rust core sathe jodvi
- [x] Windows: system sound capture, ane phone par sound jaay tyare PC speaker shant
- [x] Windows: window bandh karo to tray ma chalu rahe; tray menu ma mute, disconnect, quit
- [x] Windows: "PC sharu thay tyare app sharu karo" option (Settings ma, default off)
- [ ] Windows: sleep pachi auto reconnect asli PC par check
- [x] Android: connect vakhte foreground service (`mediaPlayback`; mic permission malya pachi `microphone` pan), wake lock ane Wi-Fi lock
- [x] Android: notification ma Mute ane Disconnect button
- [x] Android: battery optimization band karvani option (Settings > "Keep sound running")
- [x] Background ma Wi-Fi jaay ne pacho aave to audio potani mele sharu thay
- [x] Live level: logo na bar fakt sacho avaj aave ke jay tyare j hale ([rq.md](rq.md) ni vaat); connection status
- [x] Speaker volume no slider, 0.1.3 thi: PC ane phone banne par, phone na volume button sathe jodayelo. Dhimo avaj (jem ke ChatGPT) aape-aap vadhe. Pixel 5a par 01-01-2027 test
- Speaker test nathi banavyo: hala bar e j kaam kare 6e
- [x] GitHub par `v0.1.0-alpha` (APK + Windows installer), 1 January 2027 e public thayu

#### 4B: Call ane Mic only (`v0.2-alpha`)

- [x] Windows: VB-CABLE mate samjan ane download page, pehli vaar mic mode dabave tyare (credit, donation link ane restart message sathe)
- [ ] Windows: VB-CABLE install default speaker/mic badli nakhe 6e (Phase 0 ma jovayu). Install pahela save karva, pachi ane restart pachi pachu lavva
- [x] Virtual mic no source badalvo: PC mic ↔ mobile mic, call chalu hoy tyare
- [x] Windows: default mic set karvu, ane disconnect, quit ke crash pachi na start par **junu setting pachu lavvu**
- [x] One-tap modes, chhelli mode yaad rakhvi
- [x] Ek device ma 2-3 mic/speaker hoy to pasandgi, banne device thi; headset kadho to "Automatic", pachu lagavo to e j ([0004](docs/adr/0004-microphones-and-speakers.md))
- [ ] Bluetooth headset na mic no asli test (code 6e, headset joye)
- [x] Phone thi route ane mute control
- [x] Mute vakhte phone par j audio mokalvanu bandh
- [x] Mic test: bolo etle bar hale; alag recording nathi
- [x] Global mute shortcut: Ctrl + Alt + M
- [x] Disconnect flow: pote reconnect, pachi notification ane "Connection lost" screen; "Disconnect" PC na mic/speaker pachha aape
- [ ] GitHub par `v0.2.0-alpha`

**Done kyare:**

- [ ] Example 1: Zoom/Meet ma mobile nu mic chale ane call no avaj mobile ma aave
- [ ] Example 2: mobile nu mic chale ane avaj PC speaker ma aave
- [ ] Speaker only VB-CABLE install vagar chale
- [ ] Chalu Zoom call ma mode badlo to Zoom nu setting badalvu na pade, ane 1 second ma navo avaj aave
- [x] Phone locked hoy tyare PC thi mode badli shakay
- [ ] App force-close karya pachi PC nu junu audio setting pachu aave
- [ ] Background test: phone lock + PC window bandh, 2 kalak audio atkya vagar chale

---

### Phase 5: Best audio quality

- [ ] Latency mapvani rit: click sound + recording, darek mode mate
- [ ] Echo cancel: khas kari ne Example 2 mate, jya mobile mic PC speaker no avaj pakde 6e
- [ ] Noise suppression ane auto gain (Voice mode, on/off option)
- [ ] Network pramane bitrate ane buffer potani mele badlay
- [ ] USB tethering thi vadhu stable connection no test ane guide
- [ ] Bluetooth headset latency warning
- [ ] Connection health: "Saru / Madhyam / Kharab" ane ek salah (jem ke "5 GHz Wi-Fi vapro")
- [ ] Diagnostics export: version, device, network stats, errors; audio, IP ane device name vagar
- [ ] 2 kalak soak test: CPU, memory, latency drift

**Done kyare:** Section 4 na targets pura thay, athva sacha aankda sathe target sudharva ma aave.

---

### Phase 6: Premium polish ane full QA (Windows + Android)

- [ ] Animation: device connect, level meter, route change (reduce-motion support sathe)
- [ ] Keyboard navigation, screen reader labels, moto font
- [ ] 2 thi vadhu device mathi pasandgi (ek samaye 1 input, 1 output)
- [ ] Security review: pairing, packet parsing, permissions
- [ ] Packet parser nu fuzz testing
- [ ] Niche na test matrix pramane puro test

| Main | Mobile | Example 1 | Example 2 | Reconnect | Background, 2 kalak |
|---|---|---|---|---|---|
| Windows 11 | Android (Pixel/Samsung) | [ ] | [ ] | [ ] | [ ] |
| Windows 11 | Android (Xiaomi/OPPO/vivo) | [ ] | [ ] | [ ] | [ ] |
| Windows 10 | Android | [ ] | [ ] | [ ] | [ ] |

**Done kyare:** Koi critical bug baki nathi ane matrix pass 6e.

---

### Phase 7: GitHub Release v1.0 (Windows + Android)

`v1.0.0` tag push karo etle `release.yml` badhi file banavi ne GitHub Release ma muke.

| Platform | File | User ne shu dekhay |
|---|---|---|
| Android | `.apk` | "Unknown apps" allow karvu pade; niche ni verification note juo |
| Windows | `Setup.exe` | Code signing vagar SmartScreen warning aave |

- [x] `release.yml`: `v0.1.0-alpha` jevo tag push karo etle installer, APK ane SHA-256 sathe **draft** release bane; GitHub par "Publish" dabavo tyare j public thay. Shu navu 6e te [CHANGELOG.md](CHANGELOG.md) ma
- [x] Windows installer ([soundsetu.iss](installers/windows/soundsetu.iss)): admin vagar, chalu app upar update 3 second ma, kadhta kai pachhal na rahe (01-01-2027 PC par test)
- [x] GitHub secrets `ANDROID_KEY` ane `ANDROID_KEY_PASSWORD` mukya; pehli release `v0.1.0-alpha`
- [x] [README.md](README.md): screenshots, 3-step guide, madad, build.
- [x] Web page banavyu: [site/index.html](site/index.html), GitHub Pages par `pages.yml` muke. Download button navi release jate shodhe (`.exe` ane `.apk`)
- [x] Web page online: https://romikamreliya.github.io/soundsetu/
- [x] `main` nu rakshan: badha mate pull request ane owner ni manjuri
- [x] Android mate potani signing key, repo ni bahar. Key khovay to update na aapi shakay, etle **backup jaruri**
- [ ] Troubleshooting: firewall, router isolation, driver, permissions
- [ ] Version: ek j jagya e (`1.2.3`), app, installer, APK ane release tag badha e j vapre; Settings ma dekhay
- [x] Update, VS Code jevu ([rq.md](rq.md) ni vaat), 0.1.1 thi ([docs/adr/0005-updates.md](docs/adr/0005-updates.md)). 01-01-2027 PC ane Pixel 5a par 0.1.0 thi 0.1.1 test; PC par asli GitHub mathi aakho rasto 0.1.2 vakhte pehli vaar chalshe:
  - App divas ma ek vaar GitHub Releases ma navu version juve (koi user data nathi mokalto; Settings ma band kari shakay)
  - Navu hoy to nano "Update" button. Call chalu hoy tyare kyarey pote restart na thay
  - Click: download, pachi SHA-256 ane amari signing key check. Khotu hoy to install na thay
  - Windows: installer chupchap chale ane app fari khule. Android: system nu "Update" dabavvu pade, Google no niyam 6e
- [ ] Protocol badlay to banne device ne "update karo" spasht kahe
- [x] Uninstall test: audio setting ane app files saaf thay
- [x] Virtual mic nu naam "SoundSetu (Virtual Cable)", 0.1.1 thi: VB-Audio ne vandho nathi (user e call par puchhyu, 01-01-2027). Email ma pan ha lakhavi levi saru
- [x] Phone nu speaker ek tap ma, 0.1.2 thi: Loudspeaker, Earpiece (call valu) ke headset. Earpiece vakhte kaan pase screen bandh. Pixel 5a par 01-01-2027 test
- [x] Uninstall vakhte virtual mic nu naam "SoundSetu" mathi pachhu "CABLE Output" thay

**Distribution kharch ane limits:**

- **Android:** Google nu developer verification 30-09-2026 thi amuk desh ma sharu thayu 6e ane 2027 ma badhe lagu thavanu 6e. Full account $25; free limited account 50 device sudhi. Verify na karo to user e "advanced flow" thi install karvu pade.
- **Windows:** open source project SignPath Foundation ma free signing mate apply kari shake. Signing vagar pehli vaar install karta Windows SmartScreen chetavni batave.
- **Repo:** ek j public repo ma code ane releases. Tema faqt owner (ane jene owner access aape te) lakhi shake; bija loko fork kari ne pull request moklave. `main` par branch protection rakhvu.
- **Library na license:** Settings > Licenses ma dekhay 6e. `Cargo.toml` badlay to `python tool/licenses.py` chalavvu. Badhi library na license GPL-3.0 sathe chale 6e, 01-01-2027 na roj tapasyu.

**Done kyare:** Navo user README joi ne 5 minute ma install + connect kari shake.

---

### Phase 8: Ubuntu ane macOS (v1.0 pachi)

- [ ] Ubuntu: PipeWire/PulseAudio virtual source ane monitor capture, app bandh thay tyare safai
- [ ] Ubuntu: `.deb` ane AppImage, Wayland tray check
- [ ] macOS: BlackHole install flow
- [ ] macOS: Core Audio tap thi system sound, "mute when tapped" option sathe
- [ ] macOS: permission na aape to error nathi aavto, faqt silence aave 6e; etle silence detect kari ne guide batavvi
- [ ] macOS: menu bar icon, DMG
- [ ] `ci.yml` ane `release.yml` ma banne platform umerva
- [ ] macOS signing: Apple Developer account ($99/varsh) hoy to notarization; nahi to user e Settings mathi allow karvu pade
- [ ] Banne: window bandh karya pachi background ma chalu rahe. Ubuntu GNOME ma tray na dekhay to app farithi kholva thi chalu connection j dekhay

**Done kyare:** Example 1 ane 2 asli Ubuntu ane asli Mac par Android phone sathe pass, window bandh hoy to pan. `v1.1` release.

---

### Phase 9: iOS (v1.0 pachi)

- [ ] AVAudioSession: mic + speaker, route change, call aave tyare pause/resume
- [ ] Background audio mode, phone lock hoy to pan mic ane speaker chalu
- [ ] Phone call ke Siri pachi audio resume; resume na thay to notification thi user ne janavvu
- [ ] Local Network permission ane Bonjour service declaration
- [ ] iPhone nu voice processing (echo cancel)
- [ ] Spike F iPhone par: phone locked hoy tyare mode badalvo
- [ ] Unsigned `.ipa` build ane install guide

**Install limit:** `.ipa` GitHub par thi sidhi install nathi thati, AltStore/SideStore joye ane free Apple ID thi 7 divas ma expire thay. Esy download mate Apple Developer account ($99/varsh) ane TestFlight/App Store joye. TestFlight build 90 divas chale.

**Done kyare:** Asli iPhone sathe Example 1 ane 2 pass, screen lock hoy to pan. `v1.2` release.

---

## 7. Skills, Agents, Tools ane MCP

Aa session ma available 6e te j lakhya 6e.

### Phase pramane

| Phase | Skills | Agents | MCP / Tools |
|---|---|---|---|
| 0 Setup + spikes | `writing-plans`, `gstack-plan-eng-review`, `update-config` | `Plan`, `web-fetch` | Context7, WebSearch, PowerShell |
| 1 Design | `design:design-system`, `design:ux-copy`, `design:design-critique`, `brandkit`, `figma-use`, `figma-generate-design` | - | Figma MCP |
| 2 Rust core | `writing-plans`, `gstack-investigate`, `code-review` | `general-purpose` (alag crate parallel) | Context7 (cpal, quinn, Opus), Bash |
| 3 Pairing + security | `security-review`, `gstack-cso`, `code-review` | `web-fetch` | Context7 (Bonsoir, quinn) |
| 4 MVP | `figma-design-to-code`, `run`, `code-review` | `Explore` | Figma MCP, adb, VS Code diagnostics |
| 5 Quality | `gstack-investigate`, `simplify` | `general-purpose` | Bash, Monitor, adb |
| 6 Polish + QA | `design:accessibility-review`, `gstack-design-review`, `security-review`, `code-review` | `Explore` | adb, Figma MCP |
| 7 Release | `gstack-document-generate`, `gstack-document-release`, `/ship` (tame pote type karo) | - | `gh` CLI, GitHub Actions, Monitor |
| 8 Ubuntu + macOS | `run`, `code-review` | `web-fetch` | WSL, Context7, GitHub Actions |
| 9 iOS | `gstack-ios-qa`, `gstack-ios-design-review` (asli iPhone joye) | `web-fetch` | Context7, GitHub Actions |

### Kaya MCP kem

| MCP | Upyog | Jaruri? |
|---|---|---|
| Context7 | Library na latest docs | Ha |
| Figma | Screens design ane design-to-code | Bhalaman; vagar pan Flutter ma sidhu design thai shake |
| VS Code (claude-vscode) | Code errors jova | Ha, connected 6e |

GitHub mate alag MCP ni jarur nathi, `gh` CLI puratu 6e.

**Agent niyam:** Agent faqt tyare vaparva jyare kaam sachu alag hoy, jem ke `protocol` ane `virtual_device` crate. Ek j file par 2 agent nahi.

**Na vaparva:** game, SEO, Firecrawl, Remotion, CAD, video ane web-only UI skills. Aa project sathe sambandh nathi.

---

## 8. Darek phase ni kaam karvani rit

1. `writing-plans` thi `docs/plans/phase-N.md`: exact files, tests, steps
2. Navi git branch
3. Test pahela, pachi code, nana commits
4. `code-review`, ane Phase 3 ne 6 ma `security-review` pan
5. Asli device par test
6. "Done kyare" pass thay pachi j merge ane aagal no phase

---

## 9. Mota risk

| Risk | Asar | Upay |
|---|---|---|
| Windows par PC speaker mute karta capture pan band thay | Example 1 ma avaj banne jagya e vage | Spike B, 3 rasta taiyar |
| Virtual mic driver install agharu lage | User app chhodi de | Guide sathe install; mic na joye to driver vagar speaker mode chale |
| Router device ne ek bija thi alag rakhe | Device dekhay nahi | QR, manual IP, hotspot/USB guide |
| Phone locked hoy tyare OS mic sharu na karva de | PC thi mode badalvathi mic na chale | Spike F; fail thay to phone par "Tap to start mic" notification |
| Example 2 ma echo | Call quality kharab | AEC, headphone suggestion |
| Kharab Wi-Fi | Avaj tute | Adaptive buffer, PLC, 5 GHz suggestion |
| Android battery saver background ma app bandh kare (Xiaomi, OPPO, vivo ma vadhu) | Audio atke | Foreground service, brand pramane battery setting guide |
| Bija platform pachi umerta core badalvu pade | Kaam vadhe | Windows/Android no code `virtual_device` ane platform folder ma j rakhvo |

---

## 10. Tamare nakki karvanu

| # | Prashna | Default (jawab na aapo to) | Kyare joye |
|---|---|---|---|
| 1 | GitHub repo? | **Nakki:** `romikamreliya/soundsetu` | - |
| 2 | App nu final name? | **Nakki: SoundSetu.** Play Store ane trademark check baki | Pehli public alpha pahela (4A) |
| 3 | Project public open source rakhvo? | **Nakki: ha, GPL-3.0.** Mac no BlackHole pan free vapray | Pehli public alpha pahela (4A) |
| 4 | Google verified developer account ($25) levu 6e? | Test sudhi free limited account (50 device). Public release mate $25 valu levani bhalaman | Phase 7 |
| 5 | Asli Mac 6e test mate? | Nathi em maniye, beta label | Phase 8 |
| 6 | iPhone ane Apple Developer account ($99/varsh)? | Na, `.ipa` + sideload guide | Phase 9 |

---

## 11. Requirement check

| `rq.md` ni vaat | Plan ma kya |
|---|---|
| Same network par device connect | Phase 3 |
| Input/output device manage | Phase 4 |
| Example 1 ane 2 | Phase 4 (Windows + Android) |
| Premium, classic, esy UI | Phase 1 ane 6 |
| Premium icons | Phase 1 (Phosphor) |
| Best audio quality | Phase 5 |
| GitHub release, esy download | Phase 7; iOS par limit 6e (Phase 9) |
| Simple flow | Section 1, 3 step |
| Connect pachi background ma chale (chat ma umeryu) | Section 1, Phase 4 |
| Best technology | Section 3 |
| Android, Windows | Phase 0 thi 7 |
| Ubuntu, macOS, iOS | Phase 8 ane 9 |

---

## 12. Pachi na features

Aa saru 6e pan v1 ne modu ane agharu banave, etle jaani joi ne bahar rakhyu 6e.

| Kyare | Feature | Haju kem nahi |
|---|---|---|
| v1.0 pachi pehlu | Android no media sound PC speaker par | Darek vaar permission, badhi apps allow nathi karti |
| Pachi | Ek sathe ghana phone par sound | Badha speaker barabar sync karva alag kaam 6e |
| Pachi | Faqt ek app no sound mokalvo (jem ke faqt Spotify) | Darek OS ma alag API |
| Pachi | 2 mic ek sathe (interview) | Mixing ane echo no navo case |
| Nahi | Internet par thi connect | Requirement same network ni 6e; server ane kharch joye |

---

## 13. Sources

- [cpal](https://github.com/rustaudio/cpal) | [flutter_rust_bridge](https://github.com/fzyzcjy/flutter_rust_bridge) | [quinn](https://docs.rs/crate/quinn/latest) | [QUIC Datagrams, RFC 9221](https://www.rfc-editor.org/info/rfc9221) | [Bonsoir](https://pub.dev/packages/bonsoir) | [sonora](https://docs.rs/crate/sonora/0.1.0)
- [VB-CABLE licensing](https://vb-audio.com/Services/licensing.htm) | [BlackHole](https://github.com/ExistentialAudio/BlackHole) | [Virtual Audio Driver](https://github.com/VirtualDrivers/Virtual-Audio-Driver)
- [WASAPI loopback](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording) | [Muted device capture report](https://gitlab.freedesktop.org/gstreamer/gstreamer/-/issues/1306) | [CATapMuteBehavior](https://developer.apple.com/documentation/coreaudio/catapmutebehavior)
- [Android playback capture](https://developer.android.com/media/platform/av-capture) | [Android developer verification](https://developer.android.com/developer-verification/guides) | [Account fees ane limits](https://support.google.com/android-developer-console/answer/16561738?hl=en)
- [Apple multicast entitlement](https://developer.apple.com/news/?id=0oi77447) | [TestFlight](https://testflight.apple.com/) | [AltStore](https://en.wikipedia.org/wiki/AltStore)

**Haju verify karvanu:** iOS par bija apps no sound pakadvani puri limit (Apple no spasht jawab na malyo, etle v1 bahar), ane Apple ni hal ni $99 fee.
