# Component catalog checks and resumable downloads

**Components → Check catalog updates** explicitly compares installed
versions against the registered pinned catalog (bundled and locally
imported manifests). This is **not** a live upstream release query. Only
unambiguous dotted numeric versions within the same component ID, kind,
provider, OS, architecture and ABI are ordered; custom/prerelease/build
labels and explicitly marked development/prerelease manifests are left to
manual selection, including Wine 11.23. It identifies the newest
registered version above the highest installed comparable version and
shows missing dependency/conflict or host-readiness blockers. Register
new trusted pinned manifests explicitly; catalog checks never download,
install, select, replace or remove components. The separate optional **Official upstream metadata** button makes a
metadata-only latest-release lookup; it is not part of the catalog comparison.

Selecting a candidate opens the normal installation confirmation with
its source, license and exact SHA-256; the install request repeats that
digest and fails if it no longer matches the registered key. A newer
version is staged alongside existing immutable versions; selections,
snapshots, dependencies and installed runner/graphics versions are
unchanged. No dependency is installed automatically.

## Pause, resume and cache

A pinned HTTPS artifact with a declared size can be paused while its
download is in progress. Pause ends the current task with terminal
status **paused**, distinct from cancelled. The Components task
offers **Resume download**; after reopening the manager, **Download
cache** displays retained bytes and offers explicit Resume or Discard.
Resume performs the same pinned installation, not a version switch.
Cancel during transfer discards that partial; if pause is already
finalizing, wait for the paused result and discard it explicitly.
Extraction, verification and publication are not pausable. Unpinned-size
downloads use full transfer and cannot be paused. Existing local archive
verification is unchanged.

Cache records are private under components/download-cache, identified
by the SHA-256 of the complete validated manifest (including source URL,
exact key, size, digest, format and metadata). Cross-process entry
locks exclude conflicting requests and deletion of an active cache.
The cache reserves at most 1 GiB of pinned sizes across at most sixteen
records; a transient response body may temporarily require additional
space (up to the artifact's pinned size). There is no automatic eviction
of range-checked partials; explicitly discard unused entries.

- A partial response is reusable only with the exact pinned total size
  and a strong HTTP ETag (weak/absent validators do not establish an
  identical representation). A resume sends Range and If-Range.
  It appends only when HTTP 206, matching strong ETag, exact
  Content-Range start/end/total and matching Content-Length confirm
  the requested remaining bytes. Encoded bodies are not concatenated.
- If a server ignores Range and replies HTTP 200, replace with the new
  full representation, never concatenate; a rejected/malformed range
  gets one fresh full-transfer attempt when applicable. A partial 200
  is committed only if exact pinned Content-Length and strong ETag
  are present. An interrupted response with trustworthy headers may
  retain its received prefix; otherwise retain only previously
  committed data or restart from zero.
- Cache updates fsync the private file and metadata. Pause/interruption
  commits range-checked received bytes across normal restarts. A sudden
  manager crash retains previously committed bytes, not the current
  uncommitted response body; orphan private response staging is
  cleaned on the next explicit resume, and bytes beyond the durable
  committed length are truncated. Linux requests a parent-death signal
  for curl so an abruptly ended manager cannot keep writing cache files.
- Before staging, read the entire completed cache and verify exact
  pinned size and SHA-256; hash/size mismatch discards corrupt bytes.
  The existing archive validation and safe extraction then run normally.
  Neither a partial response nor an unverified full file is published
  to the immutable installed store. All network redirects remain subject
  to the public HTTPS URL validator, TLS certificate checks, and limits.

IPC operations (JSON-line examples):

    {"api_version":1,"id":1,"method":"check_catalog_updates"}
    {"api_version":1,"id":2,"method":"list_download_cache"}
    {"api_version":1,"id":3,"method":"pause_install","params":{"task_id":"install-..."}}
    {"api_version":1,"id":4,"method":"discard_download","params":{"cache_id":"<cache ID returned by list>"}}
    {"api_version":1,"id":5,"method":"install_pinned_component","params":{"key":{"id":"dxvk","version":"3.1","os":"linux","arch":"x86_64","abi":"windows-pe"},"expected_sha256":"<exact reviewed digest>","local_archive":null}}

Local tests use real curl against a controlled loopback HTTP server via
a compile-time test-only provider adapter; non-test binaries contain no
HTTP override or additional listener. They cover actual HTTP Range and
If-Range after pause/restart, cancellation, rejected digest confirmation,
network interruption, range-ignored full response, corrupted partial
checksum rejection and retry, and active-cache cleanup exclusion.
The explicit catalog comparison and UI confirmation/discard paths have
separate tests. No hosted workflow or real component download is required.

## Optional official upstream metadata

Open **Check catalog updates → Official upstream metadata**, choose one
provider, and explicitly click **Check official release**. Opening either
dialog does not contact GitHub. The fixed HTTP API endpoints are GitHub
releases/latest for doitsujin/dxvk, HansKristian-Work/vkd3d-proton,
jp7677/dxvk-nvapi, Kron4ek/Wine-Builds and bottlesdevs/wine.

The response shows the release tag returned by GitHub's latest endpoint,
its UTC publication date and the fixed repository releases page. A provider
can publish a development or release-candidate tag as its latest release;
the query does not imply that it is stable. These are independent release
tags, not comparable runner versions or verified installable artifacts. There is no asset download, registration, manifest
generation, install, provider substitution, arbitrary URL or redirect
following. No credentials are supplied; only one repository is queried
per explicit click, with an eight-second total timeout, three-second
connection timeout, 256 KiB body and 64 KiB header limit. Network/offline
errors, HTTP 403 denial, rate limits (429 or 403 with exhausted limit),
invalid metadata and other HTTP failures remain explicit per-provider
results. Retry-after is shown only when provided as seconds.

An initial independent request received HTTP 403. Later, the actual
release core's typed IPC queried all five fixed endpoints successfully on
2027-01-01: DXVK v3.2.1, VKD3D-Proton v3.2, DXVK-NVAPI v0.9.3,
Kron4ek 12.0-rc2 and Bottles soda-11.0-10. The response did not register
or install anything. Injected transport fixtures separately validate the
five endpoints, tag/date parsing, fixed source links, ignored asset
fields, redirects, rate-limit/forbidden distinction, unavailable network
and response bounds.

IPC:

    {"api_version":1,"id":6,"method":"check_upstream_release","params":{"provider":"dxvk"}}

No other URL or repository field is accepted. Download-cache directories
must have private owner-only permission bits; cache lock, state and
response files are owner-only regular files, never symlinks or hardlinks.


A separate opt-in production HTTPS test used the official DXVK 3.2.1
archive on 2027-01-01. Pausing the actual transfer retained 1,290,240
committed bytes. Closing and reopening the core retained the same cache
length, and requesting the same pinned installation completed with its
exact published SHA-256, removing the temporary cache. The controlled
HTTP fixtures are what prove an exact Range request and 206 response;
this production observation establishes persisted pause/restart and
successful integrity-checked installation, not a measured number of
network bytes saved if the server chose full fallback.

To repeat with explicit network use and a fresh disposable data root,
run scripts/smoke-component-pause.py with the release core, empty absolute
data directory, and the official pinned manifest JSON. The download can
complete before a pause attempt on a very fast link; the test reports
that outcome instead of claiming a pause.
