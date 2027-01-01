// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// English source messages double as stable lookup keys. New locales only
/// need a catalog; missing entries fall back to English. Numbered placeholders
/// preserve literal data (names, paths, versions) without translating it.
class CellarStrings {
  const CellarStrings(this.messages);
  final Map<String, String> messages;

  static const fallback = CellarStrings({});
  static const delegate = _CellarStringsDelegate();
  static const catalogs = {'zh': 'zh_CN'};
  static const supportedLocales = [Locale('en'), Locale('zh', 'CN')];

  static CellarStrings of(BuildContext context) =>
      Localizations.of<CellarStrings>(context, CellarStrings) ?? fallback;

  String text(String message, [List<Object?> arguments = const []]) {
    final translated = messages[message] ?? message;
    if (arguments.isEmpty) return translated;
    return translated.replaceAllMapped(RegExp(r'\{(\d+)\}'), (match) {
      final index = int.parse(match.group(1)!);
      return index < arguments.length ? '${arguments[index] ?? ""}' : match[0]!;
    });
  }
}

class _CellarStringsDelegate extends LocalizationsDelegate<CellarStrings> {
  const _CellarStringsDelegate();
  @override
  bool isSupported(Locale locale) => CellarStrings.supportedLocales.any(
    (l) => l.languageCode == locale.languageCode,
  );

  @override
  Future<CellarStrings> load(Locale locale) {
    if (locale.languageCode == 'en') {
      return SynchronousFuture(CellarStrings.fallback);
    }
    return _load(locale);
  }

  Future<CellarStrings> _load(Locale locale) async {
    final data = jsonDecode(
      await rootBundle.loadString(
        'assets/l10n/${CellarStrings.catalogs[locale.languageCode]}.json',
      ),
    ) as Map<String, dynamic>;
    return CellarStrings(data.cast<String, String>());
  }

  @override
  bool shouldReload(covariant _CellarStringsDelegate old) => false;
}

extension CellarTranslate on BuildContext {
  String tr(String message, [List<Object?> arguments = const []]) =>
      CellarStrings.of(this).text(message, arguments);
}

enum UiLanguage {
  system(null),
  english(Locale('en')),
  simplifiedChinese(Locale('zh', 'CN'));

  const UiLanguage(this.locale);
  final Locale? locale;
  static UiLanguage parse(String? value) =>
      UiLanguage.values.where((v) => v.name == value).firstOrNull ??
      UiLanguage.system;
}

/// UI preferences live outside any Wine prefix or library. A missing or
/// unreadable preference follows the system locale.
class UiLanguageStore {
  const UiLanguageStore(this.file);
  final File? file;

  factory UiLanguageStore.standard() {
    final environment = Platform.environment;
    final xdg = environment['XDG_CONFIG_HOME'];
    final home = environment['HOME'];
    final root = xdg != null && xdg.startsWith('/')
        ? xdg
        : home != null && home.startsWith('/')
        ? '$home/.config'
        : null;
    return UiLanguageStore(
      root == null ? null : File('$root/wine-cellar/ui-language'),
    );
  }

  Future<UiLanguage> read() async {
    try {
      return UiLanguage.parse((await file?.readAsString())?.trim());
    } on FileSystemException {
      return UiLanguage.system;
    }
  }

  Future<void> write(UiLanguage language) async {
    final target = file;
    if (target == null) return;
    await target.parent.create(recursive: true);
    final temp = File(
      '${target.path}.$pid.${DateTime.now().microsecondsSinceEpoch}.tmp',
    );
    try {
      await temp.writeAsString(language.name, flush: true);
      await temp.rename(target.path);
    } finally {
      if (await temp.exists()) await temp.delete();
    }
  }
}
