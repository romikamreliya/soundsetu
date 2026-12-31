import 'package:flutter/foundation.dart';

enum DeviceKind { pc, phone }

enum LinkState { connected, reconnecting, lost }

/// Why the other device cannot be reached.
enum LostReason {
  /// This device has no network at all.
  offline,

  /// There is a network, but the other device does not answer on it.
  notFound,

  /// The other device said goodbye.
  closed,
}

enum LinkHealth { good, fair, poor }

enum AudioMode { call, micOnly, speakerOnly }

enum Quality { voice, balanced, music, lossless }

@immutable
class AudioPort {
  const AudioPort(this.name, {this.isMic = false, this.bluetooth = false});
  final String name;
  final bool isMic;
  final bool bluetooth;
}

@immutable
class Device {
  const Device(this.name, this.kind, this.ports);
  final String name;
  final DeviceKind kind;
  final List<AudioPort> ports;

  Iterable<AudioPort> portsFor({required bool mic}) => ports.where((p) => p.isMic == mic);
}

@immutable
class Endpoint {
  const Endpoint(this.device, this.port);
  final Device device;
  final AudioPort port;

  bool get onPhone => device.kind == DeviceKind.phone;
}

/// What the screens show and change. Phase 4 replaces the sample data with the Rust engine.
class Session extends ChangeNotifier {
  Session.sample({this.thisIs = DeviceKind.pc, this.appVersion = ''}) {
    _mic = Endpoint(phone, phone.portsFor(mic: true).first);
    _speaker = Endpoint(phone, phone.portsFor(mic: false).first);
  }

  /// The device this app is running on.
  final DeviceKind thisIs;
  final String appVersion;

  final pc = const Device('My PC', DeviceKind.pc, [
    AudioPort('Desk microphone', isMic: true),
    AudioPort('Realtek speakers'),
  ]);
  final phone = const Device('Galaxy E15', DeviceKind.phone, [
    AudioPort('Built-in microphone', isMic: true),
    AudioPort('Bluetooth headset', isMic: true, bluetooth: true),
    AudioPort('Phone speaker'),
    AudioPort('Bluetooth headset', bluetooth: true),
  ]);

  late Endpoint _mic;
  late Endpoint _speaker;
  Endpoint get mic => _mic;
  Endpoint get speaker => _speaker;

  Device get here => thisIs == DeviceKind.pc ? pc : phone;
  Device get other => thisIs == DeviceKind.pc ? phone : pc;

  LinkState link = LinkState.connected;

  /// Only meaningful while [link] is lost.
  LostReason lostReason = LostReason.notFound;
  LinkHealth health = LinkHealth.good;
  Quality quality = Quality.balanced;
  bool muted = false;

  /// Mute only covers the phone's microphone. It comes back muted if the mode returns to it.
  bool get micMuted => muted && _mic.onPhone;

  /// VB-CABLE is installed, so PC apps can use the phone's microphone.
  bool micDriverReady = true;

  /// Null when both sides stay on the PC.
  AudioMode? get mode => switch ((_mic.onPhone, _speaker.onPhone)) {
    (true, true) => AudioMode.call,
    (true, false) => AudioMode.micOnly,
    (false, true) => AudioMode.speakerOnly,
    (false, false) => null,
  };

  void setMode(AudioMode mode) {
    Endpoint move(Endpoint now, bool toPhone, {required bool mic}) => now.onPhone == toPhone
        ? now // keep the chosen port
        : Endpoint(toPhone ? phone : pc, (toPhone ? phone : pc).portsFor(mic: mic).first);
    _mic = move(_mic, mode != AudioMode.speakerOnly, mic: true);
    _speaker = move(_speaker, mode != AudioMode.micOnly, mic: false);
    notifyListeners();
  }

  void setPort(Endpoint endpoint) {
    endpoint.port.isMic ? _mic = endpoint : _speaker = endpoint;
    notifyListeners();
  }

  void usePcAudio() {
    _mic = Endpoint(pc, pc.portsFor(mic: true).first);
    _speaker = Endpoint(pc, pc.portsFor(mic: false).first);
    notifyListeners();
  }

  void retry() => update(() => link = LinkState.reconnecting);

  void update(VoidCallback change) {
    change();
    notifyListeners();
  }
}
