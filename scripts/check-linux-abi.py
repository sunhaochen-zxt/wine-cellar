#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Check the x86-64 bundle against a GNU/Linux ABI baseline.

Optional --sysroot tests dynamic linkage and stdio against an independently
prepared distribution root. It does NOT chroot, test a GUI, or launch Wine.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def version(text):
    return tuple(map(int, text.split(".")))


def required_versions(path):
    output = subprocess.check_output(
        ["readelf", "--wide", "--version-info", str(path)], text=True,
        env={**os.environ, "LC_ALL": "C"}
    )
    needs = output.split("Version needs section")
    if len(needs) == 1:
        return {}, {}
    requirements, weak = {}, {}
    for name, value, flags in re.findall(
        r"Name: (GLIBCXX|GLIBC|CXXABI)_([\d.]+)\s+Flags: (.*?)\s+Version:",
        needs[-1],
    ):
        destination = weak if flags == "WEAK" else requirements
        destination[name] = max(destination.get(name, (0,)), version(value))
    if "Name: GLIBC_PRIVATE" in needs[-1]:
        raise RuntimeError(f"{path}: requires unstable GLIBC_PRIVATE symbols")
    return requirements, weak


def inside(path, allowed):
    real = Path(path).resolve(strict=True)
    return any(real.is_relative_to(base) for base in allowed)


def loader_smoke(args, bundle, binaries):
    sysroot = args.sysroot.resolve(strict=True)
    if sysroot == Path("/"):
        raise RuntimeError("--sysroot must not refer to the host root")
    dirs = [
        sysroot / directory
        for directory in ("usr/lib/x86_64-linux-gnu", "lib/x86_64-linux-gnu",
                          "usr/lib64", "lib64", "usr/lib", "lib")
    ]
    dirs = [directory for directory in dirs if directory.is_dir()]
    loader = next(
        (directory / "ld-linux-x86-64.so.2" for directory in dirs
         if (directory / "ld-linux-x86-64.so.2").is_file()),
        None,
    )
    if loader is None or not inside(loader, [sysroot]):
        raise RuntimeError("No isolated x86-64 glibc ELF loader in --sysroot")
    if not all(inside(directory, [sysroot]) for directory in dirs):
        raise RuntimeError("A --sysroot library directory points outside --sysroot")
    # --inhibit-cache prevents the host cache from altering resolution; reject
    # any paths still resolved through the loader's default host directories.
    cmd = [str(loader), "--inhibit-cache", "--library-path",
           ":".join(str(directory) for directory in [bundle / "lib", *dirs])]
    with tempfile.TemporaryDirectory(prefix="cellar-abi-") as temp:
        env = {"HOME": temp, "PATH": "/usr/bin:/bin", "LC_ALL": "C",
               "LD_BIND_NOW": "1"}
        subprocess.run([str(loader), "--version"], check=True, env=env)
        for binary in binaries:
            # libapp.so is Dart AOT data, not a normally linked DSO.
            # The GUI is checked through its executable's full DT_NEEDED closure.
            if binary.name == "libapp.so":
                continue
            result = subprocess.run(cmd + ["--list", str(binary)],
                                    check=True, env=env, text=True,
                                    stdout=subprocess.PIPE)
            resolved = 0
            for line in result.stdout.splitlines():
                value = line.strip()
                if value.startswith("linux-vdso.so."):
                    continue
                path = value.split(" => ", 1)[-1].rsplit(" (0x", 1)[0]
                # A bare absolute DT_NEEDED path is also accepted if isolated.
                if not path.startswith("/") or not inside(path, [sysroot, bundle]):
                    raise RuntimeError(f"{binary.name}: dependency escaped sysroot: {line}")
                resolved += 1
            print(f"{binary.name}: {resolved} isolated loader dependencies")
        cores = [path for path in binaries if path.name == "wine-cellar-core"]
        for index, core in enumerate(cores):
            data = Path(temp) / str(index)
            data.mkdir()
            requests = [
                {"api_version": 1, "id": 1, "method": "hello"},
                {"api_version": 1, "id": 2, "method": "create_environment",
                 "params": {"name": "ABI smoke", "template": "application"}},
                {"api_version": 1, "id": 3, "method": "list_environments"},
            ]

            def exchange(messages):
                run = subprocess.run(cmd + [str(core), "--data-dir", str(data)],
                                     check=True, env=env, text=True,
                                     input="".join(json.dumps(m) + "\n" for m in messages),
                                     stdout=subprocess.PIPE, timeout=30)
                responses = [json.loads(line) for line in run.stdout.splitlines()]
                if (len(responses) != len(messages) or
                        any(response["id"] != message["id"] or response["status"] != "ok"
                            for response, message in zip(responses, messages))):
                    raise RuntimeError(f"{core}: IPC request failed: {responses}")
                return [response["result"] for response in responses]

            hello, created, listed = exchange(requests)
            if (hello["platform"] != "linux" or listed != [created] or
                    exchange(requests[2:]) != [listed]):
                raise RuntimeError(f"{core}: environment persistence mismatch")
            print(f"{core}: isolated glibc hello/create/list/restart PASS")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path, help="Flutter Linux release bundle")
    parser.add_argument("--standalone-core", type=Path)
    parser.add_argument("--glibc", default="2.39")
    parser.add_argument("--glibcxx", default="3.4.33")
    parser.add_argument("--cxxabi", default="1.3.15")
    parser.add_argument("--sysroot", type=Path)
    parser.add_argument("--core-only", action="store_true",
                        help="check only bundled/standalone core against minimal libc sysroot")
    parser.add_argument("--strict-weak", action="store_true",
                        help="also gate optional weak symbol versions")
    args = parser.parse_args()
    bundle = args.bundle.resolve(strict=True)
    binaries = [bundle / "wine-cellar-core"]
    if not args.core_only:
        binaries.append(bundle / "wine_cellar")
        binaries += sorted((bundle / "lib").glob("*.so*"))
        if not (bundle / "lib/libflutter_linux_gtk.so").is_file() or not (
            bundle / "lib/libapp.so"
        ).is_file():
            raise RuntimeError("Incomplete Flutter bundle")
    if args.standalone_core:
        binaries.append(args.standalone_core.resolve(strict=True))
    limits = {"GLIBC": version(args.glibc), "GLIBCXX": version(args.glibcxx),
              "CXXABI": version(args.cxxabi)}
    failures = []
    for path in binaries:
        with path.open("rb") as source:
            if source.read(4) != b"\x7fELF":
                raise RuntimeError(f"{path}: not ELF")
        required, weak = required_versions(path)
        def report(versions):
            return " ".join(f"{name}_{'.'.join(map(str, value))}"
                            for name, value in sorted(versions.items())) or "none"
        print(f"{path}: required={report(required)}; weak={report(weak)}")
        if args.strict_weak:
            for name, value in weak.items():
                required[name] = max(required.get(name, (0,)), value)
        failures.extend(f"{path}: {name}_{'.'.join(map(str, value))} exceeds "
                        f"{'.'.join(map(str, limits[name]))}"
                        for name, value in required.items() if value > limits[name])
    if failures:
        raise RuntimeError("\n".join(failures))
    print("ELF symbol-version baseline PASS (does not prove runtime compatibility)")
    if args.sysroot:
        loader_smoke(args, bundle, binaries)
    else:
        print("No --sysroot: actual older-userland execution not tested")


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, subprocess.SubprocessError, ValueError) as error:
        sys.exit(f"ABI check failed: {error}")
