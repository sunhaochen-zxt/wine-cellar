#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Run the real IShellLinkW fixture in a disposable initialized Wine prefix.

Requires the supplied executable already copied into that prefix's drive_c.
No discovered shortcut is ever launched or added to the application's catalog.
"""
import argparse
import json
from pathlib import Path
import subprocess
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("core", type=Path)
    parser.add_argument("data_dir", type=Path)
    parser.add_argument("environment_id")
    parser.add_argument("runtime_id")
    parser.add_argument("fixture_exe", type=Path)
    args = parser.parse_args()
    root = args.data_dir.resolve(strict=True)
    drive = (root / "environments" / args.environment_id / "prefix" / "drive_c").resolve(strict=True)
    fixture = args.fixture_exe.resolve(strict=True)
    if not fixture.is_relative_to(drive):
        raise SystemExit("Fixture must be inside the disposable managed drive_c")
    with subprocess.Popen(
        [str(args.core.resolve(strict=True)), "--data-dir", str(root)],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    ) as process:
        request_id = 0

        def call(method, params=None):
            nonlocal request_id
            request_id += 1
            request = {"api_version": 1, "id": request_id, "method": method}
            if params is not None:
                request["params"] = params
            process.stdin.write(json.dumps(request) + "\n")
            process.stdin.flush()
            reply = json.loads(process.stdout.readline())
            if reply.get("id") != request_id:
                raise RuntimeError(f"Unexpected IPC reply: {reply}")
            return reply

        def ok(method, params=None):
            result = call(method, params)
            if result["status"] != "ok":
                raise RuntimeError(result)
            return result["result"]

        original_apps = ok("list_applications")
        session = ok("start_session", {
            "environment_id": args.environment_id, "runtime_id": args.runtime_id,
            "executable": str(fixture), "arguments": [], "wine_debug": "-all",
        })
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            state = next(s for s in ok("list_sessions") if s["id"] == session["id"])
            if state["state"] in ("exited", "failed", "interrupted"):
                if state["state"] != "exited" or state["exit_code"] != 0:
                    raise RuntimeError(f"Link fixture failed: {state}")
                break
            time.sleep(.1)
        else:
            raise RuntimeError("Link fixture did not exit")
        # The supervisor can retain the lease briefly after exit.
        while time.monotonic() < deadline:
            result = call("discover_programs", {"environment_id": args.environment_id})
            if result["status"] == "ok":
                report = result["result"]
                break
            if result["error"]["code"] != "environment_busy":
                raise RuntimeError(result)
            time.sleep(.2)
        else:
            raise RuntimeError("Prefix still busy")
        app = next(c for c in report["candidates"] if c["name"] == "Cellar Discovery Fixture")
        assert Path(app["executable"]) == fixture, app
        assert app["arguments"] == ["--fixture", "two words", "", "literal;$(not executed)"], app
        assert Path(app["working_directory"]) == fixture.parent, app
        assert Path(app["icon_path"]) == fixture and app["icon_index"] == 0, app
        assert ok("list_applications") == original_apps
        print(json.dumps(app, ensure_ascii=False))
        print("REAL_WINE_PROGRAM_DISCOVERY_PASS")
        process.stdin.close()
        if process.wait(timeout=15):
            raise RuntimeError("Core exited unsuccessfully")


if __name__ == "__main__":
    main()
