# Linux audit — 2027-01-01

Scope: local Rust core and Flutter manager, focusing on data integrity,
prefix/runner consistency, process ownership, concurrency, download and
archive validation, component references, and state transitions. This is
a targeted development audit with reproducible regression fixtures, not
an external security certification. No real user prefix or GitHub Actions
runner was used.

## Findings fixed

| Area | Reproduced behavior before the fix | Corrected behavior and regression |
| --- | --- | --- |
| Backup metadata | Exporting a Bottle with host hooks or wrappers could falsely report that the environment changed. | Compare unsanitized live metadata; clear host command settings only from the archived copy. `export_with_host_commands_sanitizes_archive_without_modifying_live_settings`. |
| Library identity | A symlink/hardlink catalog could open another library's records; a later save could replace the link and persist the wrong IDs in the current library. | Require independent, owned regular catalog and lock files. `catalog_symlink_never_reads_or_replaces_another_library`. |
| Cross-library storage | A configuration export could be stored inside another library's managed prefix; external prefix import could bypass the other library's lease. | Recognize managed internal trees using their enclosing library markers; use the owning library's export/duplicate and standard portable import instead. `exports_and_external_prefix_import_cannot_bypass_an_alternate_library`. |
| Snapshot completion | The task could publish terminal success before the outer usage/prefix locks were released. | Publish success after releasing worker guards. `publication_stays_nonterminal_until_outer_usage_guard_is_released`. |
| System Wine discovery | An incomplete Wine executable on PATH could be listed and obscure a complete installation farther along PATH. | Discover executable Wine/server pairs in the same directory. `discovery_does_not_offer_unpaired_system_wine_or_hide_complete_pair`. |
| Saved shortcuts | A System Wine shortcut saved before a fresh Bottle's first managed launch became unusable once that Bottle was explicitly bound. | All saved shortcuts in a bound Bottle follow its managed binding; direct StartSession remains strict. `saved_system_shortcut_follows_later_explicit_managed_binding`. |
| Archive integrity | Individually SHA-pinned gzip/xz with missing trailers, hidden appended tar content, and a root directory member carrying data could be accepted. | Consume and validate the complete compression stream, reject nonzero trailing tar data and nonempty directory members; ordinary padding, valid compressed formats and long names still work. `reject_corrupt_compression_trailers_and_hidden_tar_tail`. |
| Graphics compatibility | A custom DXVK manifest with an unsupported ABI could be offered as host-compatible and installed even though the activation provider rejected it. | Catalog, update eligibility and install use the same provider-target compatibility. `unsupported_graphics_targets_are_not_advertised_or_staged`. |
| Flutter session state | A delayed earlier session poll could clear the log selection for a just-launched program. | A forced refresh invalidates prior polls; the latest session and log selection are retained. `app/test/refresh_race_test.dart` reproduced the missing log before the fix. |

A separate UI reliability adjustment bundles a small OFL-licensed
Cellar Han UI CJK font subset, so built-in Chinese labels do not depend on
system CJK font availability. Raw user-supplied names or paths outside the
subset may still need installed system fonts.

No automatic snapshot, dependency installation, runner switching, or
background component update was introduced by these fixes.

## Integrated validation

- **92** ordinary Rust tests passed. One opt-in archived upstream DXVK-NVAPI
  0.9.3 test was run separately and passed, verifying actual archive
  staging, DLL activation and restore (93 total).
- **46** Flutter tests passed, including actual Rust subprocess IPC,
  the deterministic stale-poll reproduction, Bottle detail navigation,
  narrow layout, locale switching, persistence, placeholder preservation
  and keeping environment-variable names literal even in Chinese.
- Rust fmt, all-target Clippy with warnings denied, Dart analyzer and
  native Linux release build passed.
- Native Debian 13 QEMU/Xvfb rendered the 1280x900 Chinese Bottle list, details and launch settings using the bundled CJK fallback; the current CLI shared the same private library.
- The bundled core passed isolated Ubuntu 24.04 and Debian 12
  hello/create/list/restart. Ubuntu GUI/engine loader closure remained
  complete; these are linkage and IPC checks rather than physical desktop
  or GPU validation.
- Existing local tests cover verified copy/restore, scenarios with live
  prefix locks, interrupted sessions, controlled process ownership, refused
  incompatible runtime, archive formats, download pause/Range/resume
  behavior, reference-aware removal and opt-in external commands.
  Earlier real-Wine and real-HTTPS evidence is documented in
  [DEVELOPMENT.md](DEVELOPMENT.md); it is not a fresh real-device test of
  every audit fix.

## Remaining evidence gaps

The current Linux release candidate still needs distribution/user testing
on physical GPUs, broader Windows programs, Gamescope compositors, and
filesystems with native reflink support. Power-loss and hardware I/O
failure behavior has not been exhaustively tested. The process and
component reviews found no additional reproduced issues in their tested
scope; that is not a guarantee that no defects exist. Android/macOS are
not supported release targets yet.

## Post-audit native regression

The audited release binary was subsequently exercised in a disposable
offline Debian 13 VM with actual managed Wine and software Vulkan.
Concurrent graphics overrides/DLL restoration, full portable
export/import with host-command sanitization, restored Windows cmd.exe
execution, and independent incremental snapshot restore after deleting its
base all passed. The exact archive size, logical byte reuse, hashes,
cleanup and repeatable smoke/package entry points are recorded in
[DEVELOPMENT.md](DEVELOPMENT.md#post-audit-pre-release-wine-and-package-regression).
Physical GPU and release-distribution evidence gaps remain unchanged.
