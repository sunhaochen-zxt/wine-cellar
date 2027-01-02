#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Validate a local package-linux.sh output, with no Wine or daemon required."""

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import tarfile
import tempfile
from pathlib import Path, PurePosixPath


def digest(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def checksums(path: Path) -> dict[str, str]:
    result = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        match = re.fullmatch(r"([0-9a-f]{64}) [ *](.+)", line)
        if not match or match[2] in result:
            raise ValueError(f"Invalid or duplicate checksum entry in {path}")
        result[match[2]] = match[1]
    return result


def safe_members(archive: tarfile.TarFile, root_name: str):
    """Never extract links, devices, a second root or escaping path names."""
    seen = set()
    for info in archive:
        path = PurePosixPath(info.name)
        if (
            path.is_absolute()
            or not path.parts
            or path.parts[0] != root_name
            or ".." in path.parts
            or path in seen
            or not (info.isdir() or info.isreg())
            or info.mode & 0o6000
        ):
            raise ValueError(f"Unexpected archive member: {info.name!r}")
        seen.add(path)
        yield info, path


def extract_bundle(archive_path: Path, root_name: str, out: Path) -> Path:
    # The archive is our own small generated package. Bound extracted bytes
    # to catch accidental malformed outputs without trusting a tar header.
    total = 0
    with tarfile.open(archive_path, "r:gz") as archive:
        for info, path in safe_members(archive, root_name):
            dest = out.joinpath(*path.parts)
            if info.isdir():
                dest.mkdir(parents=True, exist_ok=True)
                continue
            total += info.size
            if total > 512 * 1024 * 1024:
                raise ValueError("Unexpectedly large release bundle")
            dest.parent.mkdir(parents=True, exist_ok=True)
            with archive.extractfile(info) as source, dest.open("xb") as target:
                shutil.copyfileobj(source, target)
            if dest.stat().st_size != info.size:
                raise ValueError(f"Truncated archive member: {path}")
            dest.chmod(info.mode & 0o777)
    return out / root_name


def verify_payload(bundle: Path):
    manifest = checksums(bundle / "SHA256SUMS")
    actual = {
        "./" + path.relative_to(bundle).as_posix()
        for path in bundle.rglob("*")
        if path.is_file() and path != bundle / "SHA256SUMS"
    }
    if set(manifest) != actual:
        raise ValueError("Bundle checksum manifest is incomplete or contains extras")
    for name, expected in manifest.items():
        if digest(bundle / name) != expected:
            raise ValueError(f"Bundle checksum mismatch: {name}")
    for path in [
        "wine_cellar", "wine-cellar-core", "wine-cellar-cli", "lib/libapp.so",
        "lib/libflutter_linux_gtk.so", "data/icudtl.dat",
        "data/flutter_assets/assets/fonts/OFL.txt",
        "data/flutter_assets/assets/fonts/CellarHanUI-Regular.otf",
        "LICENSE", "README-LINUX.txt",
    ]:
        if not (bundle / path).is_file():
            raise ValueError(f"Missing package file: {path}")

    font_manifest = bundle / "data/flutter_assets/FontManifest.json"
    if font_manifest.is_file():
        families = json.loads(font_manifest.read_text())
        for family in families:
            for font in family.get("fonts", []):
                asset = font.get("asset", "")
                if not asset or not (bundle / "data/flutter_assets" / asset).is_file():
                    raise ValueError(f"Missing font asset: {asset}")
    icons = bundle / "data/flutter_assets/assets/icons"
    if icons.is_dir():
        for filename in ("SOLAR-ATTRIBUTION.txt", "CC-BY-4.0.txt"):
            if not (icons / filename).is_file():
                raise ValueError(f"Missing Solar attribution or license: {filename}")
        vectors = list((icons / "solar").glob("*.svg"))
        if not vectors:
            raise ValueError("Missing Solar icon vectors")
        for icon in vectors:
            if not icon.read_text().startswith("<svg "):
                raise ValueError(f"Invalid SVG asset: {icon}")


def ipc_once(core: Path, data: Path, requests: list[dict]) -> list[dict]:
    contents = "".join(
        json.dumps({"api_version": 1, "id": i + 1, **request}) + "\n"
        for i, request in enumerate(requests)
    )
    result = subprocess.run(
        [str(core), "--data-dir", str(data)],
        input=contents, text=True, capture_output=True, timeout=30, check=True,
    )
    responses = [json.loads(line) for line in result.stdout.splitlines()]
    if len(responses) != len(requests) or any(
        r.get("status") != "ok" or r.get("id") != i + 1
        for i, r in enumerate(responses)
    ):
        raise ValueError(f"Unexpected IPC replies: {responses}")
    return responses


def smoke(bundle: Path, test_root: Path):
    # Spaces in both paths catch accidental unquoted launcher arguments.
    data = test_root / "disposable library with spaces"
    data.mkdir(mode=0o700)
    core = bundle / "wine-cellar-core"
    created = ipc_once(core, data, [
        {"method": "hello"},
        {"method": "create_environment", "params": {"name": "Package check", "template": "custom"}},
        {"method": "list_environments"},
    ])
    reopened = ipc_once(core, data, [{"method": "list_environments"}])
    if (
        created[0]["result"]["platform"] != "linux"
        or reopened[0]["result"] != created[2]["result"]
        or len(reopened[0]["result"]) != 1
        or reopened[0]["result"][0]["name"] != "Package check"
    ):
        raise ValueError("Packaged core did not persist its disposable record")
    subprocess.run(
        [str(bundle / "wine-cellar-cli"), "--help"],
        capture_output=True, timeout=30, check=True,
    )
    wrapper = bundle / "diagnose-file-stdio.sh"
    if wrapper.is_file():
        import os
        prefix = test_root / "comparison prefix with spaces"
        prefix.mkdir(mode=0o700)
        check = subprocess.run(
            [str(wrapper), "/bin/sh", "-c",
             'test -f /proc/self/fd/1 && test -f /proc/self/fd/2 || exit 91; '
             'printf "%s" "$1"; printf "%s" "stderr fixture" >&2; exit 7',
             "fixture", "literal $()"],
            env={**os.environ, "WINEPREFIX": str(prefix)},
            text=True, capture_output=True, timeout=10,
        )
        dirs = list(prefix.glob(".cellar-stdio.*"))
        if (check.returncode != 7 or len(dirs) != 1
            or (dirs[0] / "stdout.log").read_text() != "literal $()"
            or (dirs[0] / "stderr.log").read_text() != "stderr fixture"
            or str(dirs[0]) not in check.stderr
            or dirs[0].stat().st_mode & 0o077):
            raise ValueError("Diagnostic file-stdio wrapper lost arguments, streams, permissions or exit code")
        print("FILE_STDIO_WRAPPER_LITERAL_ARGUMENTS_AND_EXIT_PASS")
    print("PACKAGED_PATH_WITH_SPACES_STDIO_RESTART_PASS")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package_directory", type=Path)
    args = parser.parse_args()
    root = args.package_directory.resolve()
    manifest = checksums(root / "SHA256SUMS")
    binaries = [
        re.fullmatch(r"wine-cellar-linux-x86_64-([0-9a-f]{12})\.tar\.gz", name)
        for name in manifest
    ]
    matches = [m for m in binaries if m]
    if len(matches) != 1:
        raise ValueError("Expected one Linux binary archive")
    name = matches[0][0]
    short = matches[0][1]
    src = f"wine-cellar-source-{short}.tar.gz"
    if set(manifest) != {name, src}:
        raise ValueError("Expected matching source archive and only two checksums")
    for file, expected in manifest.items():
        if digest(root / file) != expected:
            raise ValueError(f"Archive checksum mismatch: {file}")
    binary_root = name.removesuffix(".tar.gz")
    source_root = src.removesuffix(".tar.gz")
    with tarfile.open(root / src, "r:gz") as archive:
        members = {path.relative_to(source_root).as_posix() for _, path in safe_members(archive, source_root)}
        for required in ["LICENSE", "README.md", "README.zh-CN.md", "core/Cargo.lock",
                         "app/pubspec.lock", "app/assets/fonts/OFL.txt", "docs/AUDIT.md"]:
            if required not in members:
                raise ValueError(f"Companion source archive missing {required}")
    print("ARCHIVE_SHA256_AND_COMPANION_SOURCE_PASS")
    with tempfile.TemporaryDirectory(prefix="Wine Cellar package check ") as temp:
        test_root = Path(temp)
        bundle = extract_bundle(root / name, binary_root, test_root)
        verify_payload(bundle)
        print("COMPLETE_PAYLOAD_SHA256_AND_FONT_LICENSE_PASS")
        smoke(bundle, test_root)


if __name__ == "__main__":
    main()
