#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Opt-in production HTTPS pause/restart/resume validation on disposable data."""
import json
import pathlib
import subprocess
import sys
import time

if len(sys.argv) != 4:
    sys.exit("Usage: smoke-component-pause.py CORE DATA_DIR PINNED_MANIFEST_JSON")
core = str(pathlib.Path(sys.argv[1]).resolve(strict=True))
data = pathlib.Path(sys.argv[2]).resolve()
manifest = json.loads(pathlib.Path(sys.argv[3]).read_text())
if data.exists() and any(data.iterdir()):
    sys.exit("Use a new/empty disposable data directory")


class Client:
    def __init__(self):
        self.proc = subprocess.Popen(
            [core, "--data-dir", str(data)],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
        )
        self.counter = 0

    def call(self, method, params=None):
        self.counter += 1
        self.proc.stdin.write(json.dumps({
            "api_version": 1, "id": self.counter, "method": method,
            "params": params,
        }) + "\n")
        self.proc.stdin.flush()
        value = json.loads(self.proc.stdout.readline())
        assert value["id"] == self.counter, value
        assert value["status"] == "ok", value
        return value["result"]

    def task(self, task):
        return next(t for t in self.call("list_install_tasks") if t["id"] == task)

    def install(self):
        return self.call("install_pinned_component", {
            "key": manifest["key"], "expected_sha256": manifest["artifact"]["sha256"],
            "local_archive": None,
        })["id"]

    def close(self):
        self.proc.stdin.close()
        assert self.proc.wait(timeout=30) == 0


c = Client()
try:
    c.call("register_component", manifest)
    task = c.install()
    deadline = time.monotonic() + 300
    observed = False
    while time.monotonic() < deadline:
        t = c.task(task)
        if t["phase"] == "downloading" and t["bytes_processed"] >= 512 * 1024:
            c.call("pause_install", {"task_id": task})
            observed = True
            break
        if t["status"] in ("failed", "cancelled", "succeeded"):
            if t["status"] == "succeeded":
                print("Download finished before pause could be observed:", t)
                sys.exit(2)
            raise RuntimeError(t)
        time.sleep(0.015)
    assert observed, "Download pause window was not observed"
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        t = c.task(task)
        if t["status"] == "paused":
            break
        assert t["status"] not in ("failed", "cancelled", "succeeded"), t
        time.sleep(0.05)
    else:
        raise RuntimeError("Pause did not finish")
    cache = c.call("list_download_cache")
    matching = [entry for entry in cache if (entry.get("manifest") or {}).get("key") == manifest["key"]]
    assert len(matching) == 1, cache
    retained = matching[0]["committed_bytes"]
    print("PRODUCTION_HTTPS_PAUSED_BYTES", retained, flush=True)
finally:
    c.close()

c = Client()
try:
    cache = c.call("list_download_cache")
    assert any(entry["committed_bytes"] == retained for entry in cache), cache
    task = c.install()
    deadline = time.monotonic() + 330
    while time.monotonic() < deadline:
        t = c.task(task)
        if t["status"] == "succeeded":
            assert t["installed"]["manifest"]["artifact"]["sha256"] == manifest["artifact"]["sha256"]
            print("PRODUCTION_HTTPS_RESTART_INSTALL_PASS", flush=True)
            break
        assert t["status"] not in ("failed", "cancelled", "paused"), t
        time.sleep(0.1)
    else:
        raise RuntimeError("Install did not finish")
    assert not any((e.get("manifest") or {}).get("key") == manifest["key"] for e in c.call("list_download_cache"))
finally:
    c.close()
