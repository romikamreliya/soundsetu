import 'package:flutter/material.dart';

import '../session.dart';
import '../theme/tokens.dart';
import '../updates.dart';
import '../widgets/common.dart';
import 'update.dart';

final themeMode = ValueNotifier(ThemeMode.system);

/// The settings, and an update if there is one.
class TopButtons extends StatelessWidget {
  const TopButtons({super.key, required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      UpdateButton(session: session),
      IconButton(
        tooltip: 'Settings',
        icon: const Icon(SetuIcons.settings),
        onPressed: () => Navigator.of(
          context,
        ).push(MaterialPageRoute<void>(builder: (_) => SettingsScreen(session: session))),
      ),
    ],
  );
}

class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key, required this.session});
  final Session session;

  Session get s => session;

  static const _quality = {
    Quality.voice: ('Voice', 'Clear speech, least data'),
    Quality.balanced: ('Balanced', 'Good for calls and videos'),
    Quality.music: ('Music', 'Richer sound, slightly later'),
    Quality.lossless: ('Lossless', 'Original sound, needs strong Wi-Fi'),
  };

  @override
  Widget build(BuildContext context) =>
      ListenableBuilder(listenable: session, builder: (context, _) => _page(context));

  Widget _update(BuildContext context) {
    final updates = s.updates;
    if (updates.update case final update?) {
      return SetuRow(
        title: 'Update to ${update.version}',
        detail: 'A new version is ready',
        trailing: Icon(SetuIcons.next, size: 18, color: context.colors.inkMuted),
        onTap: () => showUpdate(context, s),
      );
    }
    return SetuRow(
      title: 'Check now',
      detail: switch (updates.step) {
        UpdateStep.looking => 'Checking…',
        UpdateStep.newest => 'You have the newest version',
        UpdateStep.unknown =>
          'Could not reach GitHub. Is this device online, or does a firewall block SoundSetu?',
        _ => null,
      },
      onTap: updates.look,
    );
  }

  Widget _page(BuildContext context) {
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
                  onTap: () => s.setQuality(q),
                ),
            ],
          ),
          const SectionTitle('Microphone'),
          Panel(
            children: [
              SwitchListTile(
                title: Text('Reduce noise and echo', style: context.text.titleMedium),
                subtitle: Text(
                  'Best for talking. Turn it off when you play music into the mic.',
                  style: context.text.bodyMedium,
                ),
                value: s.cleanVoice,
                onChanged: s.setCleanVoice,
              ),
            ],
          ),
          const SectionTitle('In the background'),
          Panel(
            children: [
              if (onPc) ...[
                SwitchListTile(
                  title: Text('Start with Windows', style: context.text.titleMedium),
                  subtitle: Text(
                    'Waits next to the clock and connects to your phone by itself.',
                    style: context.text.bodyMedium,
                  ),
                  value: s.startsWithWindows,
                  onChanged: s.setStartsWithWindows,
                ),
                const SetuRow(
                  title: 'Mute from anywhere',
                  detail: 'Press Ctrl + Alt + M while the phone is the microphone',
                ),
              ] else
                SetuRow(
                  title: 'Keep sound running',
                  detail: s.runsFreely
                      ? 'This phone will not stop SoundSetu to save battery'
                      : 'This phone may stop SoundSetu to save battery. Tap to allow it to run.',
                  onTap: s.runsFreely ? null : s.askToRunFreely,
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
          if (s.trusted.isNotEmpty) ...[
            const SectionTitle('Your devices'),
            Panel(
              children: [
                for (final d in s.trusted)
                  SetuRow(
                    icon: SetuIcons.device(d.kind),
                    title: d.name,
                    detail: 'Connects without a code',
                    trailing: TextButton(
                      onPressed: () => s.forget(d),
                      style: TextButton.styleFrom(foregroundColor: context.colors.danger),
                      child: const Text('Forget'),
                    ),
                  ),
              ],
            ),
          ],
          const SectionTitle('Updates'),
          Panel(
            children: [
              SwitchListTile(
                title: Text('Look for updates', style: context.text.titleMedium),
                subtitle: Text(
                  'Asks GitHub once a day. You decide when to install.',
                  style: context.text.bodyMedium,
                ),
                value: s.looksForUpdates,
                onChanged: s.setLooksForUpdates,
              ),
              ListenableBuilder(listenable: s.updates, builder: (context, _) => _update(context)),
            ],
          ),
          const SizedBox(height: Gap.l),
          Panel(
            children: [
              SetuRow(
                title: 'Licenses',
                detail: 'Software by others inside SoundSetu',
                trailing: Icon(SetuIcons.next, size: 18, color: context.colors.inkMuted),
                onTap: () => showLicensePage(
                  context: context,
                  applicationName: 'SoundSetu',
                  applicationVersion: s.appVersion,
                ),
              ),
            ],
          ),
          const SizedBox(height: Gap.m),
          Text(
            [
              'SoundSetu ${s.appVersion}',
              'Free and open source, GNU GPL version 3: github.com/romikamreliya/soundsetu',
              if (onPc) 'Virtual microphone: VB-CABLE by VB-Audio, donationware, www.vb-cable.com',
            ].join('\n'),
            style: context.text.bodyMedium,
          ),
        ],
      ),
    );
  }
}
