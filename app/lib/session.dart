import 'dart:async';
import 'dart:io' show Platform;
import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'platform.dart' as platform;
import 'src/rust/api/engine.dart' as engine;
import 'src/rust/api/engine.dart' show Health, LinkState, LostReason, Problem, Quality;
import 'updates.dart';

export 'src/rust/api/engine.dart' show Health, LinkState, LostReason, Problem, Quality;

enum DeviceKind { pc, phone }

enum AudioMode { call, micOnly, speakerOnly }

/// Which screen fits the state of the connection.
enum Stage { devices, pairing, home }

@immutable
class AudioPort {
  const AudioPort(
    this.name, {
    this.id = '',
    this.isMic = false,
    this.bluetooth = false,
    this.chosen = false,
  });
  final String name;
  final String id;
  final bool isMic;
  final bool bluetooth;

  /// The one its device uses.
  final bool chosen;

  /// The phone decides. See `core/engine/src/ports.rs`.
  bool get automatic => id.startsWith('auto-');

  // the names come from `AudioPorts.kt`
  bool get loudspeaker => id == 'out:phone';
  bool get earpiece => id == 'out:ear';
}

@immutable
class Device {
  const Device(this.name, this.kind, this.ports, {this.id = '', this.nearby = true});
  final String name;
  final DeviceKind kind;
  final List<AudioPort> ports;
  final String id;

  /// It answers on this network right now.
  final bool nearby;

  Iterable<AudioPort> portsFor({required bool mic}) => ports.where((p) => p.isMic == mic);
}

@immutable
class Endpoint {
  const Endpoint(this.device, this.port);
  final Device device;
  final AudioPort port;

  bool get onPhone => device.kind == DeviceKind.phone;
}

/// An app that should hear the phone, but uses another microphone.
/// [settings] is the address of its microphone settings, or empty.
typedef WrongMic = ({String app, String settings});

/// What the screens show and change. This class holds sample data for tests and screenshots;
/// [LiveSession] is the real one.
class Session extends ChangeNotifier {
  Session.sample({this.thisIs = DeviceKind.pc, this.appVersion = ''})
    : pc = const Device('My PC', DeviceKind.pc, [
        AudioPort('Desk microphone', isMic: true),
        AudioPort('Realtek speakers'),
      ]),
      phone = const Device('Galaxy E15', DeviceKind.phone, [
        AudioPort('Automatic', id: 'auto-mic', isMic: true),
        AudioPort('Phone microphone', isMic: true),
        AudioPort('Bluetooth headset', isMic: true, bluetooth: true),
        AudioPort('Automatic', id: 'auto-speaker'),
        AudioPort('Loudspeaker', id: 'out:phone'),
        AudioPort('Earpiece', id: 'out:ear'),
      ]) {
    updates = Updates(dir: '');
    trusted = [other];
    _mic = _endpoint(onPhone: true, mic: true);
    _speaker = _endpoint(onPhone: true, mic: false);
  }

  Session._live(this.thisIs, this.appVersion, this.updates, Device here, Device other)
    : pc = thisIs == DeviceKind.pc ? here : other,
      phone = thisIs == DeviceKind.pc ? other : here {
    _mic = _endpoint(onPhone: true, mic: true);
    _speaker = _endpoint(onPhone: true, mic: false);
  }

  /// The device this app is running on.
  final DeviceKind thisIs;
  final String appVersion;
  late final Updates updates;

  Device pc;
  Device phone;
  Device get here => thisIs == DeviceKind.pc ? pc : phone;
  Device get other => thisIs == DeviceKind.pc ? phone : pc;

  /// Devices that connect without a code.
  List<Device> trusted = const [];

  /// Devices on this network that were never paired.
  List<Device> nearby = const [];

  late Endpoint _mic;
  late Endpoint _speaker;
  Endpoint get mic => _mic;
  Endpoint get speaker => _speaker;

  LinkState link = LinkState.connected;

  /// Only meaningful while [link] is lost.
  LostReason lostReason = LostReason.notFound;
  Health health = Health.good;
  Problem? problem;
  WrongMic? wrongMic;
  Quality quality = Quality.balanced;
  bool cleanVoice = true;
  bool muted = false;

  /// The PC shows this number while pairing.
  String? code;
  bool wrongCode = false;

  /// The PC's own speaker is muted while its sound plays on the phone.
  bool speakerSilent = false;

  /// How loud the phone plays, 0 to 100. Null if it did not say, like versions before 0.1.3.
  int? volume = 80;

  /// This device's address in the network, or empty.
  String address = '192.168.1.20';

  /// Mute only covers the phone's microphone. It comes back muted if the mode returns to it.
  bool get micMuted => muted && _mic.onPhone;

  /// VB-CABLE is installed, so PC apps can use the phone's microphone.
  bool micDriverReady = true;

  /// What other PC apps call that microphone.
  String micName = 'SoundSetu';

  Stage get stage => switch (link) {
    LinkState.idle => Stage.devices,
    LinkState.pairing => Stage.pairing,
    _ => Stage.home,
  };

  /// Null when both sides stay on the PC.
  AudioMode? get mode => switch ((_mic.onPhone, _speaker.onPhone)) {
    (true, true) => AudioMode.call,
    (true, false) => AudioMode.micOnly,
    (false, true) => AudioMode.speakerOnly,
    (false, false) => null,
  };

  Endpoint _endpoint({required bool onPhone, required bool mic}) {
    final device = onPhone ? phone : pc;
    final ports = device.portsFor(mic: mic);
    final none = AudioPort(mic ? 'No microphone found' : 'No speaker found', isMic: mic);
    return Endpoint(device, ports.where((p) => p.chosen).firstOrNull ?? ports.firstOrNull ?? none);
  }

  /// How loud the sound between the devices is since the last call, 0 to 1. For the moving bars.
  double level() => sound;
  double sound = .5;

  /// PC: the app starts with Windows, in the background.
  bool startsWithWindows = false;
  void setStartsWithWindows(bool on) => update(() => startsWithWindows = on);

  /// Look for a newer version of the app once a day.
  bool looksForUpdates = true;
  void setLooksForUpdates(bool on) => update(() => looksForUpdates = on);

  /// Phone: Android does not stop the app to save battery.
  bool runsFreely = false;
  void askToRunFreely() {}

  void _moveTo({required bool micOnPhone, required bool speakerOnPhone}) {
    // keep the chosen port
    if (_mic.onPhone != micOnPhone) _mic = _endpoint(onPhone: micOnPhone, mic: true);
    if (_speaker.onPhone != speakerOnPhone) {
      _speaker = _endpoint(onPhone: speakerOnPhone, mic: false);
    }
  }

  void setMode(AudioMode mode) => update(
    () => _moveTo(
      micOnPhone: mode != AudioMode.speakerOnly,
      speakerOnPhone: mode != AudioMode.micOnly,
    ),
  );

  void setPort(Endpoint endpoint) =>
      update(() => endpoint.port.isMic ? _mic = endpoint : _speaker = endpoint);

  /// The phone's own speakers and the headsets at it, for a quick change.
  List<AudioPort> get phoneSpeakers {
    final all = phone.portsFor(mic: false).where((p) => !p.automatic && p.id.isNotEmpty);
    // phones list them in any order
    return [
      ...all.where((p) => p.loudspeaker),
      ...all.where((p) => p.earpiece),
      ...all.where((p) => !p.loudspeaker && !p.earpiece),
    ];
  }

  /// The one of [phoneSpeakers] that plays. "Automatic" takes a headset if there is one.
  AudioPort? get phoneSpeaker {
    final all = phoneSpeakers;
    if (!_speaker.port.automatic) return all.where((p) => p.id == _speaker.port.id).firstOrNull;
    return all.where((p) => !p.loudspeaker && !p.earpiece).firstOrNull ??
        all.where((p) => p.loudspeaker).firstOrNull;
  }

  void usePhoneSpeaker(AudioPort port) {
    final ports = phone.portsFor(mic: false);
    final headset = phoneSpeakers.any((p) => !p.loudspeaker && !p.earpiece);
    final automatic = ports.where((p) => p.automatic).firstOrNull;
    // so that a headset still takes over when it is plugged in later
    final next = port.loudspeaker && !headset ? automatic ?? port : port;
    setPort(Endpoint(phone, next));
  }

  void setVolume(int percent) => update(() => volume = percent);
  void setMuted(bool on) => update(() => muted = on);
  void setQuality(Quality q) => update(() => quality = q);
  void setCleanVoice(bool on) => update(() => cleanVoice = on);

  void open(Device device) => update(() => link = LinkState.connecting);
  void enterCode(String code) => update(() => link = LinkState.connected);

  /// Look for a phone at this address. False if it is not an address.
  bool askAddress(String address) => address.isNotEmpty;

  void retry() => update(() => link = LinkState.reconnecting);
  void disconnect() => update(() => link = LinkState.idle);
  void forget(Device device) => update(() => trusted = [...trusted]..remove(device));

  /// Help with [problem], or get the driver.
  void installDriver() => update(() => micDriverReady = true);
  void openSoundSettings() {}
  void allowMicrophone() {}

  void update(VoidCallback change) {
    change();
    notifyListeners();
  }
}

/// The real devices, driven by the Rust engine.
class LiveSession extends Session {
  LiveSession._(super.thisIs, super.appVersion, super.updates, super.here, super.other)
    : super._live();

  // until the other device has sent its list
  static const _phonePorts = [
    AudioPort('Phone microphone', isMic: true),
    AudioPort('Phone speaker or headset'),
  ];
  static const _pcPorts = [
    AudioPort('Microphone chosen in Windows', isMic: true),
    AudioPort('Speaker chosen in Windows'),
  ];

  /// Start the engine and wait for its first state.
  static Future<LiveSession> start(DeviceKind thisIs) async {
    final about = await platform.aboutThisDevice();
    await engine.start(dir: about.dir, name: about.name, isPc: thisIs == DeviceKind.pc);
    final session = LiveSession._(
      thisIs,
      engine.engineVersion(),
      Updates(dir: '${about.dir}${Platform.pathSeparator}update'),
      Device(about.name, thisIs, const []),
      _device(null, const [], thisIs == DeviceKind.pc ? DeviceKind.phone : DeviceKind.pc),
    );
    session.startsWithWindows = engine.startsWithWindows();
    // the user may have come back from the settings of the phone
    AppLifecycleListener(onResume: session._lookAtBattery);
    unawaited(session._lookAtBattery());
    final first = Completer<void>();
    engine.states().listen((state) {
      session._show(state);
      if (!first.isCompleted) first.complete();
    });
    await first.future;
    unawaited(session._lookForUpdates());
    return session;
  }

  static Device _device(engine.Peer? peer, List<engine.AudioPort> ports, DeviceKind kind) => Device(
    peer?.name ?? (kind == DeviceKind.pc ? 'PC' : 'Phone'),
    kind,
    ports.isEmpty ? (kind == DeviceKind.pc ? _pcPorts : _phonePorts) : _ports(ports),
    id: peer?.id ?? '',
    nearby: peer?.nearby ?? false,
  );

  static List<AudioPort> _ports(List<engine.AudioPort> ports) => [
    for (final p in ports)
      AudioPort(p.name, id: p.id, isMic: p.isInput, bluetooth: p.bluetooth, chosen: p.chosen),
  ];

  Future<void> _lookAtBattery() async {
    final free = await platform.runsFreely();
    if (free != runsFreely) update(() => runsFreely = free);
  }

  Future<void> _lookForUpdates() async {
    await updates.clean();
    // the sound comes first
    await Future<void>.delayed(const Duration(seconds: 5));
    while (true) {
      if (looksForUpdates) await updates.look();
      // perhaps the network was not there yet
      final again = updates.step == UpdateStep.unknown ? 1 : 24;
      await Future<void>.delayed(Duration(hours: again));
    }
  }

  String theme = '';

  void _show(engine.State s) {
    final otherKind = other.kind;
    final own = Device(here.name, thisIs, _ports(s.ports));
    thisIs == DeviceKind.pc ? pc = own : phone = own;
    // the name stays while a screen that shows it slides away
    if (s.peer != null) {
      final device = _device(s.peer, s.peerPorts, otherKind);
      otherKind == DeviceKind.pc ? pc = device : phone = device;
    }
    _mic = _endpoint(onPhone: s.micOnPhone, mic: true);
    _speaker = _endpoint(onPhone: s.speakerOnPhone, mic: false);
    trusted = [
      for (final p in s.peers)
        if (p.paired) _device(p, const [], otherKind),
    ];
    nearby = [
      for (final p in s.peers)
        if (!p.paired) _device(p, const [], otherKind),
    ];
    link = s.link;
    lostReason = s.lost;
    health = s.health;
    problem = s.problem;
    wrongMic = switch (s.wrongMic) {
      final w? => (app: w.app, settings: w.settings),
      null => null,
    };
    quality = s.quality ?? quality;
    cleanVoice = s.cleanVoice;
    muted = s.muted;
    code = s.code;
    wrongCode = s.wrongCode;
    speakerSilent = s.speakerSilent;
    volume = s.volume;
    address = s.address;
    // the phone cannot know, and the PC says so itself
    micDriverReady = thisIs == DeviceKind.phone || s.virtualMicReady;
    micName = s.virtualMicName;
    theme = s.theme;
    looksForUpdates = s.lookForUpdates;
    if (thisIs == DeviceKind.phone && link != LinkState.idle) platform.keepRunning();
    notifyListeners();
  }

  void _sendRoute() => engine.setRoute(micOnPhone: _mic.onPhone, speakerOnPhone: _speaker.onPhone);

  @override
  void setMode(AudioMode mode) {
    super.setMode(mode);
    _sendRoute();
  }

  @override
  void setPort(Endpoint endpoint) {
    super.setPort(endpoint);
    if (endpoint.port.id.isNotEmpty) engine.usePort(id: endpoint.port.id);
    _sendRoute();
  }

  @override
  double level() {
    final (sent, heard) = engine.levels();
    return math.max(sent, heard);
  }

  @override
  void setStartsWithWindows(bool on) {
    engine.startWithWindows(enabled: on);
    update(() => startsWithWindows = engine.startsWithWindows());
  }

  @override
  void setLooksForUpdates(bool on) => engine.lookForUpdates(enabled: on);
  @override
  void askToRunFreely() => platform.askToRunFreely();

  @override
  void setVolume(int percent) {
    super.setVolume(percent);
    engine.setVolume(volume: percent);
  }

  @override
  void setMuted(bool on) => engine.setMuted(muted: on);
  @override
  void setQuality(Quality q) => engine.setQuality(quality: q);
  @override
  void setCleanVoice(bool on) => engine.setCleanVoice(clean: on);
  @override
  void open(Device device) => engine.openDevice(id: device.id);
  @override
  void enterCode(String code) => engine.enterCode(code: code);
  @override
  bool askAddress(String address) => engine.askAddress(address: address);
  @override
  void retry() => engine.retry();
  @override
  void disconnect() => engine.disconnect();
  @override
  void forget(Device device) => engine.forget(id: device.id);
  @override
  void installDriver() => platform.openOnPc('https://vb-audio.com/Cable/');
  @override
  void openSoundSettings() => platform.openOnPc('ms-settings:sound');
  @override
  void allowMicrophone() => platform.askPermissions(orOpenSettings: true);
}
