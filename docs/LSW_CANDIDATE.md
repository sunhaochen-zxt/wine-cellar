# LSW — future independent engine

Status: design candidate only; **not implemented or advertised** by the core.
Upstream: [acceleration3/linux-subsystem-windows](https://github.com/acceleration3/linux-subsystem-windows),
Apache-2.0. Evaluation baseline: upstream 0.3.5. LSW runs Windows
in a KVM/QEMU guest and mirrors individual windows to the Linux Wayland
desktop; its GPU stack forwards graphics work to the host. This is neither
a Wine prefix nor a PocketNT root filesystem.

## Integration boundary

- Keep LSW an external provider; its Windows guest, patched QEMU, guest
  drivers and display integration remain under LSW's control.
- A future LSW Bottle identifies an independently provisioned guest. Before
  exposing multiple Bottles, establish whether upstream can manage multiple
  distinct guest IDs and storage locations. Do not pretend multiple labels
  are independent guests if the provider supports only one.
- Keep Wine and PocketNT data unchanged. Engine identity is immutable;
  same-engine version upgrades are separate from guest Windows upgrades.
- Reuse the engine-neutral presentation of applications, session state,
  launches, logs and capabilities. LSW-specific controls are CPU, RAM,
  guest disk, shared directories, networking and guest start/stop.
  Do not expose Wine DLL, prefix, DXVK or synchronization switches here.
- Use a pinned, officially distributed provider or explicit user import.
  The installed provider must establish version and capability support.
  The user supplies/authorizes Windows installation and licensing; do not
  bundle its files or initiate installation merely by discovering the provider.

## Verified interface surface (documentation only)

The pinned [v0.3.5 control documentation](https://github.com/acceleration3/linux-subsystem-windows/blob/v0.3.5/.claude/skills/lsw-control/SKILL.md)
describes app discovery returning app identifiers and executable paths, a
launch call returning spawn status and process ID, and top-level window
enumeration. It also documents a close-window operation, which is a request
rather than a guarantee of process exit. The documented launch runs with an
elevated user token by default; this is not acceptable as a hidden behavior
for a normal application launcher. A future adapter must distinguish guest
user privilege, explicit elevation, and service-session execution, and verify
that upstream permits a normal non-elevated launch before enabling it.
There is no demonstrated exit-status contract or multiple-guest contract
in this document. Do not expose arbitrary guest RPC or assume window
closure is process termination. The interface is development-oriented,
so stable version negotiation and lifecycle semantics remain to be verified.

## Acceptance gates

1. Verify the upstream local host control interface (documented development
   MCP endpoint or a supported typed API), including discovery, launch,
   window enumeration and log collection. No remote access or arbitrary
   shell forwarding in the adapter.
2. Check x86-64, usable KVM, Wayland, Vulkan, the libvirt user session and
   provider versions, and estimate actual disk use before provisioning.
3. Prove independent guest lifecycle and ownership; reconcile after a
   manager restart, without stopping unrelated virtual machines.
4. On a real Linux desktop, install Windows with user authorization, launch
   a console program and a GUI program, verify independent windows, GPU
   presentation, file sharing, exit status and stop/reconnect behavior.
5. Advertise the engine only after a real provider is registered. A missing
   prerequisite must remain visible in capability diagnostics. No support
   claim for Android or macOS at this stage.

The UI selector takes a list of registered engine views, rather than a
boolean Wine/PocketNT toggle. This is an extension seam, not LSW support.
