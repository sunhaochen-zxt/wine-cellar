#!/usr/bin/env python3
"""Build a side-by-side development diagnostic from the verified Alpha 1 APK.

Only the rebuilt Rust library, manifest identity, resource package name and
version label change. The original Flutter/Java/Box64 bytes are retained.
The caller must zipalign and sign the output with its own development key.
"""
import argparse
import hashlib
import struct
import zipfile
from pathlib import Path

BASE_SHA256 = "775878e351b63647c3e1760116a424039700d3fd5826634212985759aaacfa1d"
OLD = "org.winecellar.app"
NEW = "org.winecellar.ap2"
NATIVE = "lib/arm64-v8a/libwine_cellar_core.so"

def manifest(data, version):
    assert struct.unpack_from("<HH", data) == (3, 8)
    typ, hdr, size, count, styles, flags, start, style_start = struct.unpack_from("<HHI5I", data, 8)
    assert typ == 1 and hdr == 28 and not flags & 0x100
    mapping = {
        OLD: NEW,
        OLD + ".DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION": NEW + ".DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION",
        OLD + ".androidx-startup": NEW + ".androidx-startup",
        "0.1.0-alpha.1": f"0.1.0-alpha.{version}",
        "Wine Cellar": "Cellar Test",
    }
    found = set()
    out = bytearray(data)
    for i in range(count):
        offset = 8 + start + struct.unpack_from("<I", data, 8 + hdr + 4*i)[0]
        n = struct.unpack_from("<H", data, offset)[0]
        assert n < 0x8000
        raw = data[offset+2:offset+2+2*n]
        old = raw.decode("utf-16le")
        if old not in mapping:
            continue
        new = mapping[old].encode("utf-16le")
        assert len(new) == len(raw)
        out[offset+2:offset+2+2*n] = new
        found.add(old)
    assert found == set(mapping), found
    # Adjust versionCode via the manifest resource map, not a byte search.
    p = 8
    resource_ids = []
    code_fields = 0
    while p < len(data):
        tag, header, length = struct.unpack_from("<HHI", data, p)
        assert length >= header >= 8 and p + length <= len(data)
        if tag == 0x0180:
            resource_ids = list(struct.unpack_from(f"<{(length-header)//4}I", data, p+header))
        elif tag == 0x0102:
            ext = p + header
            first, stride, nattrs = struct.unpack_from("<HHH", data, ext+8)
            assert stride >= 20
            for i in range(nattrs):
                attr = ext + first + stride*i
                index = struct.unpack_from("<I", data, attr+4)[0]
                if index < len(resource_ids) and resource_ids[index] == 0x0101021b:
                    assert data[attr+15] == 0x10
                    assert struct.unpack_from("<I", data, attr+16)[0] == 1
                    struct.pack_into("<I", out, attr+16, version-1)
                    code_fields += 1
        p += length
    assert code_fields == 1
    return bytes(out)

def resources(data):
    assert struct.unpack_from("<HH", data) == (2, 12)
    p = 12
    found = 0
    out = bytearray(data)
    while p < len(data):
        typ, h, size = struct.unpack_from("<HHI", data, p)
        assert size >= h >= 8 and p + size <= len(data)
        if typ == 0x200:
            assert h >= 268
            old = data[p+12:p+268].decode("utf-16le").split("\0")[0]
            assert old == OLD
            encoded = NEW.encode("utf-16le")
            out[p+12:p+268] = encoded + bytes(256-len(encoded))
            found += 1
        p += size
    assert found == 1 and p == len(data)
    return bytes(out)

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("base", type=Path)
    p.add_argument("native", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--version", type=int, choices=range(2, 10), default=2)
    a = p.parse_args()
    assert hashlib.sha256(a.base.read_bytes()).hexdigest() == BASE_SHA256
    lib = a.native.read_bytes()
    assert lib[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<H", lib, 18)[0] == 183
    with zipfile.ZipFile(a.base) as src, zipfile.ZipFile(a.output, "w") as dst:
        assert src.testzip() is None
        assert len(src.namelist()) == len(set(src.namelist()))
        for i in src.infolist():
            if i.filename == NATIVE:
                data = lib
            elif i.filename == "AndroidManifest.xml":
                data = manifest(src.read(i), a.version)
            elif i.filename == "resources.arsc":
                data = resources(src.read(i))
            elif i.filename.startswith("META-INF/") and i.filename.endswith((".RSA", ".DSA", ".EC", ".SF", "MANIFEST.MF")):
                continue
            else:
                data = src.read(i)
            dst.writestr(i, data)
    with zipfile.ZipFile(a.output) as out:
        assert out.testzip() is None
    print("Native-only side-by-side diagnostic prepared; zipalign and sign separately.")

if __name__ == "__main__":
    main()
