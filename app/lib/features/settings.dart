import 'package:flutter/material.dart';

import '../session.dart';
import '../theme/tokens.dart';
import '../widgets/common.dart';

final themeMode = ValueNotifier(ThemeMode.system);

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({super.key, required this.session});
  final Session session;

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends State<SettingsScreen> {
  bool startWithPc = true;
  bool autoSwitch = false;
  bool cleanVoice = true;

  Session get s => widget.session;

  static const _quality = {
    Quality.voice: ('Voice', 'Clear speech, least data'),
    Quality.balanced: ('Balanced', 'Good for calls and videos'),
    Quality.music: ('Music', 'Richer sound, slightly later'),
    Quality.lossless: ('Lossless', 'Original sound, needs strong Wi-Fi'),
  };

  Widget _toggle(String title, String detail, bool value, ValueChanged<bool> onChanged) =>
      SwitchListTile(
        title: Text(title, style: context.text.titleMedium),
        subtitle: Text(detail, style: context.text.bodyMedium),
        value: value,
        onChanged: (v) => setState(() => onChanged(v)),
      );

  @override
  Widget build(BuildContext context) {
    final onPc = s.thisIs == DeviceKind.pc;
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: PageBody(
        children: [
          const SectionTitle('Sound quality'),
          Panel(
            children: [
              for (final MapEntry(key: q, value: (name, detail)) in _quality.entries)
                SetuRow(
                  title: name,
                  detail: detail,
                  selected: s.quality == q,
                  onTap: () => setState(() => s.update(() => s.quality = q)),
                ),
            ],
          ),
          const SectionTitle('Behavior'),
          Panel(
            children: [
              _toggle(
                'Reduce noise and echo',
                'Turn off when you play music into the mic',
                cleanVoice,
                (v) => cleanVoice = v,
              ),
              if (onPc)
                _toggle(
                  'Start with Windows',
                  'Opens quietly in the taskbar tray',
                  startWithPc,
                  (v) => startWithPc = v,
                ),
              _toggle(
                'Switch to the PC automatically',
                'If the phone disconnects, sound plays on the PC. People nearby may hear it.',
                autoSwitch,
                (v) => autoSwitch = v,
              ),
              if (onPc)
                SetuRow(
                  title: 'Mute shortcut',
                  detail: 'Works in every app',
                  trailing: Text('Ctrl + Shift + M', style: context.text.labelLarge),
                ),
            ],
          ),
          const SectionTitle('Appearance'),
          ValueListenableBuilder(
            valueListenable: themeMode,
            builder: (context, mode, _) => Panel(
              children: [
                for (final (m, name) in const [
                  (ThemeMode.system, 'Same as this device'),
                  (ThemeMode.light, 'Light'),
                  (ThemeMode.dark, 'Dark'),
                ])
                  SetuRow(title: name, selected: mode == m, onTap: () => themeMode.value = m),
              ],
            ),
          ),
          const SectionTitle('Your devices'),
          Panel(
            children: [
              SetuRow(
                icon: SetuIcons.device(onPc ? DeviceKind.phone : DeviceKind.pc),
                title: onPc ? s.phone.name : s.pc.name,
                detail: 'Connects without a code',
                trailing: TextButton(
                  onPressed: () {},
                  style: TextButton.styleFrom(foregroundColor: context.colors.danger),
                  child: const Text('Forget'),
                ),
              ),
            ],
          ),
          const SizedBox(height: Gap.l),
          Text(
            [
              'SoundSetu ${s.appVersion}',
              if (onPc) 'Virtual microphone: VB-CABLE by VB-Audio, donationware, www.vb-cable.com',
            ].join('\n'),
            style: context.text.bodyMedium,
          ),
        ],
      ),
    );
  }
}
