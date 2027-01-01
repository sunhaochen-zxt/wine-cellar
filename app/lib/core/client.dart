// SPDX-License-Identifier: GPL-3.0-only
import 'models.dart';

/// UI depends on this typed interface, not process/FFI protocol details.
abstract interface class CellarClient {
  Future<HostInfo> hello();
  Future<List<CellarEnvironment>> listEnvironments();
  Future<CellarEnvironment> createEnvironment(
    String name,
    EnvironmentTemplate template,
  );
  Future<List<RuntimeInfo>> listRuntimes();
  Future<CellarSession> startSession(LaunchRequest request);
  Future<List<CellarSession>> listSessions();
  Future<SessionLogs> sessionLogs(String id, {int after = 0});
  Future<CellarSession> stopSession(String id, StopMode mode);
  Future<void> close();
}
