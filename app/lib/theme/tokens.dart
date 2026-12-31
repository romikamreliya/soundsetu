import 'package:flutter/material.dart';

/// Spacing in steps of 4. Use these instead of plain numbers.
abstract final class Gap {
  static const xs = 4.0;
  static const s = 8.0;
  static const m = 16.0;
  static const l = 24.0;
  static const xl = 32.0;
}

abstract final class Radii {
  static const control = BorderRadius.all(Radius.circular(12));
  static const panel = BorderRadius.all(Radius.circular(20));
}

/// From this width the screens use two columns.
const wideLayout = 840.0;

/// Colors by meaning. Read them with `context.colors`.
@immutable
class SetuColors extends ThemeExtension<SetuColors> {
  const SetuColors({
    required this.background,
    required this.surface,
    required this.ink,
    required this.inkMuted,
    required this.line,
    required this.primary,
    required this.onPrimary,
    required this.selected,
    required this.bridge,
    required this.danger,
    required this.good,
  });

  final Color background;
  final Color surface;
  final Color ink;
  final Color inkMuted;
  final Color line;
  final Color primary;
  final Color onPrimary;

  /// Background of the selected choice.
  final Color selected;

  /// Background of the bridge panel.
  final Color bridge;
  final Color danger;
  final Color good;

  // The bridge panel is dark in both themes, so these never change.
  // Marigold means "this device is carrying sound" and nothing else.
  static const marigold = Color(0xFFFFB627);
  static const onBridge = Color(0xFFFFFFFF);
  static const onBridgeMuted = Color(0xFFB9D2D0);
  static const onMarigold = Color(0xFF12302F);

  static const light = SetuColors(
    background: Color(0xFFF1F5F4),
    surface: Color(0xFFFFFFFF),
    ink: Color(0xFF12302F),
    inkMuted: Color(0xFF4E6967),
    line: Color(0xFFD3DFDD),
    primary: Color(0xFF0F4C4A),
    onPrimary: Color(0xFFFFFFFF),
    selected: Color(0xFFE0EDEB),
    bridge: Color(0xFF0F4C4A),
    danger: Color(0xFFB3261E),
    good: Color(0xFF1C6B45),
  );

  static const dark = SetuColors(
    background: Color(0xFF0B1716),
    surface: Color(0xFF132423),
    ink: Color(0xFFE8F0EF),
    inkMuted: Color(0xFF9CB4B1),
    line: Color(0xFF27403E),
    primary: Color(0xFF8ED1CA),
    onPrimary: Color(0xFF06211F),
    selected: Color(0xFF1C3A38),
    bridge: Color(0xFF103F3D),
    danger: Color(0xFFFFB4AB),
    good: Color(0xFF8BD6AC),
  );

  @override
  SetuColors copyWith() => this;

  @override
  SetuColors lerp(SetuColors? other, double t) {
    if (other == null) return this;
    Color mix(Color a, Color b) => Color.lerp(a, b, t)!;
    return SetuColors(
      background: mix(background, other.background),
      surface: mix(surface, other.surface),
      ink: mix(ink, other.ink),
      inkMuted: mix(inkMuted, other.inkMuted),
      line: mix(line, other.line),
      primary: mix(primary, other.primary),
      onPrimary: mix(onPrimary, other.onPrimary),
      selected: mix(selected, other.selected),
      bridge: mix(bridge, other.bridge),
      danger: mix(danger, other.danger),
      good: mix(good, other.good),
    );
  }
}

extension SetuContext on BuildContext {
  SetuColors get colors => Theme.of(this).extension<SetuColors>()!;
  TextTheme get text => Theme.of(this).textTheme;
}
