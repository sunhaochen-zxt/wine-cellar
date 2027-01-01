// SPDX-License-Identifier: GPL-3.0-only

/// Optional host integration; other platforms and mock clients need not expose
/// a desktop application menu or MIME association registration.
abstract interface class DesktopClient {
  Future<String> addDesktopEntry(String applicationId);
  Future<String> removeDesktopEntry(String applicationId);
  Future<String> registerDesktopManager();
  Future<String> unregisterDesktopManager();
}
