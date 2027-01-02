#!/usr/bin/env python3
"""Stage only pinned publisher ARM64 ELF files and their native dependency closure.
No native ELF downloaded on device is executed; logical runtime paths point
to these APK-installed bytes via symlinks.
"""
import argparse, hashlib, pathlib, re, shutil, subprocess
p=argparse.ArgumentParser(description=__doc__)
p.add_argument("archive",type=pathlib.Path)
p.add_argument("wine_usr",type=pathlib.Path)
p.add_argument("dep_usr",type=pathlib.Path)
p.add_argument("ndk",type=pathlib.Path)
p.add_argument("libs",type=pathlib.Path)
p.add_argument("layout",type=pathlib.Path)
a=p.parse_args()
assert hashlib.file_digest(a.archive.open("rb"),"sha256").hexdigest()=="09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793"
llvm=a.ndk/"toolchains/llvm/prebuilt/linux-x86_64"
readelf=llvm/"bin/llvm-readelf"
syslibs=llvm/"sysroot/usr/lib/aarch64-linux-android/35"
wine=a.wine_usr/"opt/hangover-wine"
deps=a.dep_usr/"lib"
a.libs.mkdir(parents=True,exist_ok=True)
names={}
physical={}
pending=[]
def stage(src,logical,package=None):
    src=src.resolve(strict=True)
    with src.open("rb") as f: header=f.read(20)
    assert header[:6]==b"\x7fELF\x02\x01" and int.from_bytes(header[18:20],"little")==183,src
    assert logical not in names or names[logical]==physical.get(src),logical
    if src not in physical:
        package=package or "libcellar_hodep_"+hashlib.sha256(src.read_bytes()).hexdigest()[:16]+".so"
        assert package.startswith("lib") and package.endswith(".so")
        assert not (a.libs/package).exists(),package
        shutil.copyfile(src,a.libs/package); physical[src]=package;pending.append(src)
    names[logical]=physical[src]
for name,logical,target in [
    ("wine","bin/wine","libcellar_ho_wine.so"),
    ("wineserver","bin/wineserver","libcellar_ho_wineserver.so"),
    ("wine","lib/wine/aarch64-unix/wine","libcellar_ho_unixwine.so"),
]:
    stage(wine/logical,"usr/opt/hangover-wine/"+logical,target)
for f in sorted((wine/"lib/wine/aarch64-unix").glob("*.so")):
    stage(f,"usr/opt/hangover-wine/lib/wine/aarch64-unix/"+f.name,"libcellar_ho_"+f.name)
core_system={"libc.so","libm.so","libdl.so","libandroid.so","liblog.so","libnativewindow.so","libvulkan.so"}
unixnames={x.name for x in (wine/"lib/wine/aarch64-unix").glob("*.so")}
seen=set()
def dep(name):
    if name in seen or name in core_system or name in unixnames:return
    seen.add(name)
    assert re.fullmatch(r"[A-Za-z0-9_.+\-]+",name),name
    f=deps/name
    if not f.exists():
        candidates=[x for x in deps.rglob(name) if x.is_file()]
        if len(candidates)==1:f=candidates[0]
        elif (syslibs/name).exists():return
        else:raise RuntimeError("Missing dependency: "+name)
    stage(f,"usr/lib/"+name)
# Wine loads these dynamically; keep fonts, TLS and graphics-coordination libraries.
for name in ["libfontconfig.so","libfreetype.so","libgnutls.so","libglapi.so","libEGL.so","libGLESv2.so","libGL.so"]:
    if (deps/name).exists():dep(name)
while pending:
    f=pending.pop()
    for name in re.findall(r"NEEDED.*\[(.*?)\]",subprocess.check_output([readelf,"-d",f],text=True)):dep(name)
# Wine also opens versioned EGL/GL sonames with dlopen. Preserve all
# top-level aliases that resolve to an already selected native ELF.
for alias in sorted(deps.iterdir()):
    if alias.is_symlink() and alias.exists():
        target=alias.resolve()
        if target in physical:
            names.setdefault("usr/lib/"+alias.name,physical[target])
a.layout.parent.mkdir(parents=True,exist_ok=True)
a.layout.write_text("".join(f"{k}\t{v}\n" for k,v in sorted(names.items())))
print(f"NATIVE_LAYOUT=PASS {len(names)} paths, {len(physical)} APK ELFs, {sum((a.libs/v).stat().st_size for v in physical.values())} bytes")

# Preflight needs real Wine NLS tables even before downloading the full data.
nls=a.layout.parent/"preflight-nls"
nls.mkdir(exist_ok=True)
for src in sorted((wine/"share/wine/nls").glob("*.nls")):
    assert src.is_file() and not src.is_symlink()
    shutil.copyfile(src,nls/src.name)
assert (nls/"locale.nls").is_file() and (nls/"l_intl.nls").is_file() and (nls/"sortdefault.nls").is_file()
print("PREFLIGHT_NLS=PASS",len(list(nls.iterdir())),sum(x.stat().st_size for x in nls.iterdir()))
