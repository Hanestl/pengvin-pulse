#!/usr/bin/env python3
"""Build and check the prebuilt mod catalog locally. No network or publishing."""
import datetime as dt
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
REPO = "Hanestl/pengvin-pulse"
manifest = tomllib.loads(Path("mod.toml").read_text())
package = tomllib.loads(Path("Cargo.toml").read_text())["package"]
version = manifest["version"]
name = package["name"]
lib = manifest["library"]
if (version != package["version"] or not re.fullmatch(r"[0-9]+[.][0-9]+[.][0-9]+", version)
        or name != "pengvin-pulse" or lib != "libpengvin_pulse.so"):
    raise SystemExit("Check version, mod ID and library before releasing")

def run(*cmd):
    subprocess.run(cmd, check=True)

run("cargo", "test", "--locked", "--offline")
run("./scripts/package.sh")
dist = Path("dist")
asset = f"{name}-v{version}-linux-x86_64.tar.gz"
members = ["mod.toml", lib, "icon.svg", "README.md", "README.zh-CN.md", "LICENSE-pengvin-mod"]
stream = io.BytesIO()
with tarfile.open(fileobj=stream, mode="w", format=tarfile.USTAR_FORMAT) as tar:
    for filename in members:
        path = dist / name / filename
        if not path.is_file() or path.is_symlink():
            raise SystemExit(f"Expected a regular file: {path}")
        data = path.read_bytes()
        if filename == lib:
            if data[:6] != b"\x7fELF\x02\x01" or data[16:20] != b"\x03\x00\x3e\x00":
                raise SystemExit("Expected an x86-64 ELF shared object")
            if b"/home/" in data or b"/mnt/" in data:
                raise SystemExit("Local path found in library; remap build paths")
        entry = tarfile.TarInfo(filename)
        entry.size = len(data)
        tar.addfile(entry, io.BytesIO(data))
blob = gzip.compress(stream.getvalue(), mtime=0)
digest = hashlib.sha256(blob).hexdigest()
item = {
    "id": name, "name": manifest["name"], "version": version,
    "author": manifest["author"], "library": lib, "category": "Tools",
    "summary": manifest["description"], "hotkeys": "Ctrl+F8, Ctrl+F9",
    "updated": dt.datetime.now(dt.timezone.utc).date().isoformat(),
    "upstream": f"https://github.com/{REPO}", "icon": Path("icon.svg").read_text(),
    "prebuilt": {"repo": REPO, "tag": f"v{version}", "asset": asset,
                 "sha256": digest, "size": len(blob)},
}
catalog = Path("catalog.json")
if catalog.exists():
    prior = json.loads(catalog.read_text())["mods"][0]
    if prior["version"] == version:
        if prior["prebuilt"]["sha256"] != digest:
            raise SystemExit("Release bytes changed: bump both versions, never replace an existing asset")
        item["updated"] = prior["updated"]
(dist / asset).write_bytes(blob)
(dist / (asset + ".sha256")).write_text(f"{digest}  {asset}\n")
catalog.write_text(json.dumps({"schema_version": 1, "branch": "main", "mods": [item]}, indent=2) + "\n")
print(f"{asset}  {len(blob)} bytes  {digest}")
