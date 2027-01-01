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
The bundled Cellar Han UI fallback covers the Chinese catalog at small size.
It is a separately licensed SIL OFL 1.1 subset of Noto Sans CJK SC, not a system
font installation. For additional glyphs in user-supplied names or paths, use the
desktop font packages (e.g. Noto Sans CJK). Rebuild the subset when the catalog
changes using scripts/subset-ui-font.py.

The app follows its system language by default; the language menu in
Settings saves an explicit override outside the Bottle/library.
