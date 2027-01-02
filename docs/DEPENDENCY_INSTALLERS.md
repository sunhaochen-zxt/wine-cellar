# Dependency and installer preview (Linux Wine)

Open a stopped Wine Bottle, then **Tools → Dependencies and installers**.
Choose the saved runner and load the official catalog, select a recipe, or
paste a YAML manifest. The catalog and recipe are fetched only when requested.

Sources: [Bottles dependencies](https://github.com/bottlesdevs/dependencies)
and [Bottles installers](https://github.com/bottlesdevs/programs). Wine Cellar
interprets a small subset of their format; no upstream scripts or recipes are
bundled, and there is no promise of full Bottles compatibility.

The preview supports individually selected EXE/MSI installation steps and
explicit DLL load-order overrides. Review the provider, license, arguments
and architecture before running a step. Download the installer from the
displayed source, select the local file and enter a trusted SHA-256 digest.
The core verifies bytes (including any supplied manifest checksum and size)
and stages a private, read-only copy before launching Wine. Legacy MD5 alone
is not sufficient. Only one exclusive installation step may run in a Bottle
at a time; ordinary session diagnostics show the result. Installer code can
access host resources through Wine, so use only trusted installers.

No automatic recipe chain, external dependency resolution, arbitrary scripts,
registry edits beyond the typed DLL override, automatic snapshots, or claims
that a whole recipe has been installed are provided. Unsupported steps are
listed with reasons. Use the regular Wine tools for manual installation where
necessary. PocketNT and Android do not expose this Linux-only functionality.

## Verification

The sampled upstream indexes contained 128 dependencies and 40 programs.
The VC++ 2022 recipe had 2 supported EXE steps and 11 supported override
steps; Steam had unsupported actions. Two sample Microsoft redistributable
downloads matched their manifest MD5, size and the SHA-256 in their pinned
vendor URLs; the proprietary files are not redistributed.

- VC_redist.x86.exe: `0c09f2611660441084ce0df425c51c11e147e6447963c3690f97e0b25c55ed64`
- VC_redist.x64.exe: `cc0ff0eb1dc3f5188ae6300faef32bf5beeba4bdd6e8e445a9184072096b713b`

These digests identify only the sampled versions, not future updates.
Typed steps and failure handling were tested using fixtures, not by
executing Microsoft redistributables. On a real Linux PC, verify that
installation completes, the target Bottle's programs run, and all necessary
recipe steps complete before considering a dependency usable.
