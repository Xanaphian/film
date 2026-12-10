// Masaüstüyle aynı karanlık tema (src/theme.rs renkleri).

import 'package:flutter/material.dart';

class R {
  static const bg = Color(0xFF0A0A0C);
  static const yuzey = Color(0xFF141417);
  static const yuzey2 = Color(0xFF1D1D22);
  static const yuzey3 = Color(0xFF28282E);
  static const kenar = Color(0xFF26262C);
  static const metin = Color(0xFFF2F2F4);
  static const soluk = Color(0xFFA0A0A8);
  static const silik = Color(0xFF696972);
  static const hazirBg = Color(0xFF3A301E);
  static const hazirFg = Color(0xFFECD6AA);
  static const yildiz = Color(0xFFF5C542);
  static const tehlike = Color(0xFFF06E64);

  static const profil = [
    Color(0xFFE5484D),
    Color(0xFFF58C32),
    Color(0xFFE8C43C),
    Color(0xFF46B46E),
    Color(0xFF38A0D2),
    Color(0xFF626EE6),
    Color(0xFFAA5ADC),
    Color(0xFFE15FA5),
  ];
  static Color profilRengi(int i) => profil[i % profil.length];
}

ThemeData tema() {
  final scheme = const ColorScheme.dark(
    primary: R.metin,
    onPrimary: R.bg,
    secondary: R.hazirFg,
    surface: R.yuzey,
    onSurface: R.metin,
    error: R.tehlike,
  );
  final base = ThemeData(useMaterial3: true, colorScheme: scheme, brightness: Brightness.dark);
  return base.copyWith(
    scaffoldBackgroundColor: R.bg,
    canvasColor: R.bg,
    appBarTheme: const AppBarTheme(
      backgroundColor: R.bg,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      foregroundColor: R.metin,
      titleTextStyle: TextStyle(fontSize: 20, fontWeight: FontWeight.w700, color: R.metin),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: R.yuzey,
      indicatorColor: R.yuzey3,
      surfaceTintColor: Colors.transparent,
      labelTextStyle: WidgetStateProperty.all(const TextStyle(fontSize: 12, color: R.soluk)),
    ),
    navigationRailTheme: const NavigationRailThemeData(
      backgroundColor: R.yuzey,
      indicatorColor: R.yuzey3,
      selectedIconTheme: IconThemeData(color: R.metin),
      unselectedIconTheme: IconThemeData(color: R.soluk),
      selectedLabelTextStyle: TextStyle(color: R.metin, fontWeight: FontWeight.w600),
      unselectedLabelTextStyle: TextStyle(color: R.soluk),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: R.yuzey2,
      hintStyle: const TextStyle(color: R.silik),
      labelStyle: const TextStyle(color: R.soluk),
      contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
      border: OutlineInputBorder(borderRadius: BorderRadius.circular(12), borderSide: const BorderSide(color: R.kenar)),
      enabledBorder:
          OutlineInputBorder(borderRadius: BorderRadius.circular(12), borderSide: const BorderSide(color: R.kenar)),
      focusedBorder:
          OutlineInputBorder(borderRadius: BorderRadius.circular(12), borderSide: const BorderSide(color: R.soluk)),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        backgroundColor: R.metin,
        foregroundColor: R.bg,
        padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 14),
        shape: const StadiumBorder(),
        textStyle: const TextStyle(fontWeight: FontWeight.w700, fontSize: 15),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        foregroundColor: R.metin,
        backgroundColor: R.yuzey2,
        side: BorderSide.none,
        padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 14),
        shape: const StadiumBorder(),
        textStyle: const TextStyle(fontWeight: FontWeight.w600, fontSize: 15),
      ),
    ),
    chipTheme: ChipThemeData(
      backgroundColor: R.yuzey2,
      selectedColor: R.metin,
      labelStyle: const TextStyle(color: R.metin),
      secondaryLabelStyle: const TextStyle(color: R.bg),
      side: BorderSide.none,
      shape: const StadiumBorder(),
      showCheckmark: false,
    ),
    bottomSheetTheme: const BottomSheetThemeData(backgroundColor: R.yuzey, surfaceTintColor: Colors.transparent),
    dialogTheme: const DialogThemeData(backgroundColor: R.yuzey, surfaceTintColor: Colors.transparent),
    snackBarTheme: const SnackBarThemeData(
      backgroundColor: R.yuzey3,
      contentTextStyle: TextStyle(color: R.metin),
      behavior: SnackBarBehavior.floating,
    ),
    progressIndicatorTheme: const ProgressIndicatorThemeData(color: R.metin),
    dividerColor: R.kenar,
  );
}
