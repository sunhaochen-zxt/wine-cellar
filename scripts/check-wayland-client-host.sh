#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Tests real libwayland client/server IPC and pixel values, not Android EGL.
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: $0 PIPERELLA_CHECKOUT OUTPUT" >&2;exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/core/tests/android_wayland_probe"
p=$(realpath "$1"); mkdir -p "$2"; o=$(realpath "$2")
[[ $(git -C "$p" rev-parse HEAD) == df06380a7c3ec890baf8f8385de8237ce84541ed ]]
inc="$p/android/src/main/cpp/prebuilts/arm64-v8a/include"
server="$p/android/src/main/cpp/protocols"
client="$p/examples/test-app/app/src/main/cpp/protocols-client"
cc -D_GNU_SOURCE -Wall -Wextra -Werror -I"$inc" -I"$server" "$src/host_server.c" "$server/xdg-shell-protocol.c" -Wl,-l:libwayland-server.so.0 -o "$o/server"
cc -D_GNU_SOURCE -DCELLAR_WAYLAND_HOST_FIXTURE -Wall -Wextra -Werror -I"$inc" -I"$client" "$src/client.c" "$client/xdg-shell-protocol.c" -Wl,-l:libwayland-client.so.0 -o "$o/client"
python3 - "$o" <<'PY'
import os,select,socket,subprocess,sys,time
o=sys.argv[1]
def until(p,needle,timeout=6):
    end=time.monotonic()+timeout
    data=b""
    while needle not in data and time.monotonic()<end:
        r,_,_=select.select([p.stdout],[],[],max(0,end-time.monotonic()))
        if r:
            chunk=os.read(p.stdout.fileno(),4096)
            if not chunk:break
            data+=chunk
    print(data.decode(errors="replace"),end="")
    assert needle in data,needle
left,right=socket.socketpair()
with left, right:
    server=subprocess.Popen([o+"/server",str(left.fileno())],pass_fds=(left.fileno(),),stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
    left.close()
    client=None
    try:
        until(server,b"HOST_SOCKET=READY")
        client=subprocess.Popen([o+"/client",str(right.fileno())],pass_fds=(right.fileno(),),stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
        right.close()
        until(client,b"WAYLAND_FRAME=PASS #1")
        until(server,b"HOST_PIXELS=PASS #1")
        for n in (2,3):
            client.stdin.write(b"R");client.stdin.flush()
            until(client,("WAYLAND_FRAME=PASS #%d"%n).encode())
            until(server,("HOST_PIXELS=PASS #%d"%n).encode())
        client.stdin.close()
        until(client,b"CLIENT_CLOSED=PASS")
        assert client.wait(timeout=5)==0
    finally:
        if client and client.poll() is None:client.kill();client.wait()
        server.terminate();server.wait(timeout=5)
print("HOST_WAYLAND_IPC=PASS")
PY
