import 'dart:async';

import 'package:flutter/foundation.dart';

import 'platform.dart' as platform;
import 'src/rust/api/engine.dart' as engine;
import 'src/rust/api/engine.dart' show Health, LinkState, LostReason, Problem, Quality;

export 'src/rust/api/engine.dart' show Health, LinkState, LostReason, Problem, Quality;

enum DeviceKind { pc, phone }

enum AudioMode { call, micOnly, speakerOnly }

/// Which screen fits the state of the connection.
enum Stage { devices, pairing, home }

@immutable
class AudioPort {
  const AudioPort(this.name, {this.isMic = false, this.bluetooth = false});
  final String name;
  final bool isMic;
  final bool bluetooth;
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

/// What the screens show and change. This class holds sample data for tests and screenshots;
/// [LiveSession] is the real one.
class Session extends ChangeNotifier {
  Session.sample({this.thisIs = DeviceKind.pc, this.appVersion = ''})
    : pc = const Device('My PC', DeviceKind.pc, [
        AudioPort('Desk microphone', isMic: true),
        AudioPort('Realtek speakers'),
      ]),
      phone = const Device('Galaxy E15', DeviceKind.phone, [
        AudioPort('Built-in microphone', isMic: true),
        AudioPort('Bluetooth headset', isMic: true, bluetooth: true),
        AudioPort('Phone speaker'),
        AudioPort('Bluetooth headset', bluetooth: true),
      ]) {
    trusted = [other];
    _mic = _endpoint(onPhone: true, mic: true);
    _speaker = _endpoint(onPhone: true, mic: false);
  }

  Session._live(this.thisIs, this.appVersion, Device here, Device other)
    : pc = thisIs == DeviceKind.pc ? here : other,
      phone = thisIs == DeviceKind.pc ? other : here {
    _mic = _endpoint(onPhone: true, mic: true);
    _speaker = _endpoint(onPhone: true, mic: false);
  }

  /// The device this app is running on.
  final DeviceKind thisIs;
  final String appVersion;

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
  Quality quality = Quality.balanced;
  bool cleanVoice = true;
  bool muted = false;

  /// The PC shows this number while pairing.
  String? code;
  bool wrongCode = false;

  /// The PC's own speaker is muted while its sound plays on the phone.
  bool speakerSilent = false;

  /// This device's address in the network, or empty.
  String address = '192.168.1.20';

  /// Mute only covers the phone's microphone. It comes back muted if the mode returns to it.
  bool get micMuted => muted && _mic.onPhone;

  /// VB-CABLE is installed, so PC apps can use the phone's microphone.
  bool micDriverReady = true;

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
    return Endpoint(device, device.portsFor(mic: mic).first);
  }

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
  LiveSession._(super.thisIs, super.appVersion, super.here, super.other) : super._live();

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
      Device(about.name, thisIs, thisIs == DeviceKind.pc ? _pcPorts : _phonePorts),
      _device(null, thisIs == DeviceKind.pc ? DeviceKind.phone : DeviceKind.pc),
    );
    final first = Completer<void>();
    engine.states().listen((state) {
      session._show(state);
      if (!first.isCompleted) first.complete();
    });
    await first.future;
    return session;
  }

  static Device _device(engine.Peer? peer, DeviceKind kind) => Device(
    peer?.name ?? (kind == DeviceKind.pc ? 'PC' : 'Phone'),
    kind,
    kind == DeviceKind.pc ? _pcPorts : _phonePorts,
    id: peer?.id ?? '',
    nearby: peer?.nearby ?? false,
  );

  String theme = '';

  void _show(engine.State s) {
    final otherKind = other.kind;
    // the name stays while a screen that shows it slides away
    if (s.peer != null) {
      final device = _device(s.peer, otherKind);
      otherKind == DeviceKind.pc ? pc = device : phone = device;
    }
    _mic = _endpoint(onPhone: s.micOnPhone, mic: true);
    _speaker = _endpoint(onPhone: s.speakerOnPhone, mic: false);
    trusted = [
      for (final p in s.peers)
        if (p.paired) _device(p, otherKind),
    ];
    nearby = [
      for (final p in s.peers)
        if (!p.paired) _device(p, otherKind),
    ];
    link = s.link;
    lostReason = s.lost;
    health = s.health;
    problem = s.problem;
    quality = s.quality ?? quality;
    cleanVoice = s.cleanVoice;
    muted = s.muted;
    code = s.code;
    wrongCode = s.wrongCode;
    speakerSilent = s.speakerSilent;
    address = s.address;
    // the phone cannot know, and the PC says so itself
    micDriverReady = thisIs == DeviceKind.phone || s.virtualMicReady;
    theme = s.theme;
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
    _sendRoute();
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
