import 'package:flutter/material.dart';

import 'tokens.dart';

TextStyle _type(double size, double height, int weight, Color color) => TextStyle(
  fontFamily: 'Hanken Grotesk',
  fontSize: size,
  height: height / size,
  fontWeight: FontWeight.values[weight ~/ 100 - 1],
  fontVariations: [FontVariation('wght', weight.toDouble())],
  letterSpacing: size >= 24 ? -0.4 : 0,
  color: color,
);

ThemeData setuTheme(Brightness brightness) {
  final c = brightness == Brightness.light ? SetuColors.light : SetuColors.dark;
  final text = TextTheme(
    headlineMedium: _type(28, 34, 650, c.ink),
    titleLarge: _type(20, 26, 650, c.ink),
    titleMedium: _type(16, 22, 600, c.ink),
    bodyLarge: _type(16, 24, 400, c.ink),
    bodyMedium: _type(14, 20, 400, c.inkMuted),
    labelLarge: _type(15, 20, 600, c.ink),
    labelMedium: _type(13, 18, 600, c.inkMuted),
  );
  const shape = RoundedRectangleBorder(borderRadius: Radii.control);
  const buttonSize = Size(48, 48);
  return ThemeData(
    brightness: brightness,
    fontFamily: 'Hanken Grotesk',
    textTheme: text,
    extensions: [c],
    scaffoldBackgroundColor: c.background,
    colorScheme: ColorScheme.fromSeed(
      seedColor: SetuColors.light.primary,
      brightness: brightness,
      primary: c.primary,
      onPrimary: c.onPrimary,
      surface: c.surface,
      onSurface: c.ink,
      onSurfaceVariant: c.inkMuted,
      outline: c.inkMuted,
      outlineVariant: c.line,
      error: c.danger,
    ),
    appBarTheme: AppBarTheme(
      backgroundColor: c.background,
      surfaceTintColor: Colors.transparent,
      titleTextStyle: text.titleLarge,
      titleSpacing: Gap.m,
      centerTitle: false,
    ),
    dividerTheme: DividerThemeData(color: c.line, space: 1, thickness: 1),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        minimumSize: buttonSize,
        shape: shape,
        textStyle: text.labelLarge,
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        minimumSize: buttonSize,
        shape: shape,
        foregroundColor: c.ink,
        side: BorderSide(color: c.line),
        textStyle: text.labelLarge,
      ),
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(
        minimumSize: buttonSize,
        shape: shape,
        textStyle: text.labelLarge,
      ),
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: c.surface,
      surfaceTintColor: Colors.transparent,
      showDragHandle: true,
      constraints: const BoxConstraints(maxWidth: 560),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: c.surface,
      surfaceTintColor: Colors.transparent,
      shape: const RoundedRectangleBorder(borderRadius: Radii.panel),
      titleTextStyle: text.titleLarge,
      contentTextStyle: text.bodyLarge,
    ),
  );
}
