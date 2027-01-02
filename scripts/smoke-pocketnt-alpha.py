#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Actual provider entry-point test, using a verified upstream official ZIP/tar."""
import json
import pathlib
import subprocess
import sys
import tempfile

core, archive = map(lambda v: pathlib.Path(v).resolve(), sys.argv[1:3])
with tempfile.TemporaryDirectory(prefix="cellar-pocketnt-smoke-") as dest:
    root = pathlib.Path(dest)
    p = subprocess.Popen([str(core), "--data-dir", str(root)],
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    seq = 0
    def call(method, params=None, ok=True):
        global seq
        seq += 1
        q = {"api_version": 1, "id": seq, "method": method}
        if params is not None:
            q["params"] = params
        p.stdin.write(json.dumps(q) + "\n")
        p.stdin.flush()
        r = json.loads(p.stdout.readline())
        assert (r["status"] == "ok") == ok, r
        return r.get("result", r.get("error"))

    try:
        engines = call("list_engines")
        assert [e["engine"] for e in engines] == ["wine", "pocketnt"]
        assert all(e["available"] for e in engines)
        assert [e["environment_format"] for e in engines] == ["wine_prefix", "windows_rootfs"]
        overview = call("pocketnt_overview")
        assert not overview["installed"]
        a = call("pocketnt_create", {"name": "First"})
        b = call("pocketnt_create", {"name": "Second"})
        assert a["engine"] == b["engine"] == "pocketnt" and a["id"] != b["id"]
        assert call("pocketnt_launch", {"bottle_id": a["id"], "mode": "desktop"}, False)["code"] == "runner_missing"
        # Corrupt same-size archive must never publish a runtime.
        corrupt = root / "corrupt.tar.gz"
        data = bytearray(archive.read_bytes())
        data[-1] ^= 1
        corrupt.write_bytes(data)
        assert call("pocketnt_install", {"local_archive": str(corrupt)}, False)["code"] == "hash_mismatch"
        assert not call("pocketnt_overview")["installed"]
        info = call("pocketnt_install", {"local_archive": str(archive)})
        assert info["installed"]
        provider = root / "pocketnt/runners" / (info["version"] + "-" + info["architecture"])
        result = subprocess.run([str(provider / "pocketnt-desktop"), "--version"], capture_output=True, text=True, timeout=20)
        assert result.returncode == 0 and info["version"] in result.stdout, result
        assert call("pocketnt_launch", {"bottle_id": a["id"], "mode": "console", "executable": "cmd.exe", "arguments": ["/c", "ver"]}, False)["code"] == "not_initialized"
        assert call("list_environments") == []
        assert call("rename_environment", {"environment_id": a["id"], "name": "Wrong engine"}, False)["code"] == "environment_not_found"
        assert all(not pathlib.Path(x["rootfs"]).exists() for x in info["bottles"])
        assert call("pocketnt_logs", {"bottle_id": a["id"]}) == ""
        print("POCKETNT_HASH_GATE=PASS; OFFICIAL_RUNTIME_VERSION=PASS; INDEPENDENT_ROOTS=PASS; CROSS_ENGINE=REJECTED; NO_WINDOWS_DOWNLOAD=PASS")
    finally:
        p.stdin.close()
        p.wait(timeout=10)
