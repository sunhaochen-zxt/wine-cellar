# Wine Cellar localization catalogs

English is the fallback language. The JSON file maps an English UI message
to its translation. The strings are loaded by CellarStrings, independent of
the Wine backend. Use context.tr('Message') for fixed UI labels and
context.tr('Message {0}', [value]) for formatted text. Never pass arbitrary
user names, paths, provider data, or raw Wine logs to translation.

Numbered placeholders must be retained; they may be reordered to match
the target language. The localization test verifies every translated
message preserves its placeholders. Add a locale catalog and register
its locale, language choice and asset mapping in cellar_localizations.dart.
A Linux desktop should provide the usual font packages for its languages
(for Simplified Chinese, e.g. Noto Sans CJK). The manager does not bundle or
install system fonts.

The app follows its system language by default; the language menu in
Settings saves an explicit override outside the Bottle/library.
