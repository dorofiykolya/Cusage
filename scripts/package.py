"""Package a self-contained GUI/CLI pair from a Cargo release directory."""
import argparse
import json
import platform
import plistlib
import shutil
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
systems = {"darwin": "macos", "linux": "linux", "win32": "windows"}
machine = platform.machine().lower()
arch = {"aarch64": "arm64", "amd64": "x86_64"}.get(machine, machine)
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--platform", default=systems[sys.platform], choices=systems.values())
parser.add_argument("--arch", default=arch, choices=["arm64", "x86_64"])
parser.add_argument("--bin-dir", type=Path, default=root / "target" / "release")
parser.add_argument("--out-dir", type=Path, default=root / "dist")
parser.add_argument("--app-bundle", type=Path, help="Use the signed release .app produced by Tauri")
args = parser.parse_args()
version = json.loads((root / "crates/desktop/tauri.conf.json").read_text())["version"]
name = f"Cusage-{args.platform}-{args.arch}"
output = args.out_dir
stage = output / name
stage.mkdir(parents=True, exist_ok=True)
dest = stage
ext = ".exe" if args.platform == "windows" else ""
if args.app_bundle:
    if args.platform != "macos":
        parser.error("--app-bundle is for macOS")
    shutil.copytree(args.app_bundle, stage / "Cusage.app", symlinks=True)
elif args.platform == "macos":
    app = stage / "Cusage.app"
    contents = app / "Contents"
    dest = contents / "MacOS"
    dest.mkdir(parents=True, exist_ok=True)
    resources = contents / "Resources"
    resources.mkdir(exist_ok=True)
    (resources / "licenses").mkdir(exist_ok=True)
    shutil.copy2(root / "third_party/claude-multi-desktop/LICENSE", resources / "licenses/claude-multi-desktop.txt")
    shutil.copy2(root / "crates/desktop/icons/icon.icns", resources / "icon.icns")
    usage = plistlib.loads((root / "crates/desktop/Info.plist").read_bytes())
    with (contents / "Info.plist").open("wb") as fp:
        plistlib.dump(dict(CFBundleName="Cusage", CFBundleDisplayName="Cusage",
            CFBundleExecutable="cusage-desktop", CFBundlePackageType="APPL",
            CFBundleIdentifier="app.cusage.desktop", CFBundleShortVersionString=version,
            CFBundleVersion="1", CFBundleIconFile="icon.icns",
            NSHighResolutionCapable=True, NSPrincipalClass="NSApplication", **usage), fp)
for exe in (() if args.app_bundle else ("cusage", "cusage-desktop")):
    target = dest / (exe + ext)
    shutil.copy2(args.bin_dir / target.name, target)
    target.chmod(0o755)
if args.platform != "macos":
    (dest / "cusage-portable").touch()
if args.platform == "windows":
    # GNU Windows builds use the WebView2 SDK loader from the Cargo release directory.
    loader = args.bin_dir / "WebView2Loader.dll"
    if loader.is_file():
        shutil.copy2(loader, dest / loader.name)
if args.platform == "macos" and not args.app_bundle:
    subprocess.run(["codesign","--force","--sign","-",str(dest/"cusage")], check=True)
    subprocess.run(["codesign","--force","--sign","-","--entitlements",
                    str(root / "crates/desktop/Entitlements.plist"),str(app)], check=True)
    subprocess.run(["codesign","--verify","--deep","--strict",str(app)], check=True)
shutil.copy2(root / "README.md", stage / "README.md")
if (root / "LICENSE").exists():
    shutil.copy2(root / "LICENSE", stage / "LICENSE")
(stage / "licenses").mkdir(exist_ok=True)
shutil.copy2(root / "third_party/claude-multi-desktop/LICENSE", stage / "licenses/claude-multi-desktop.txt")
if args.platform == "linux":
    archive = output / (name + ".tar.gz")
    with tarfile.open(archive, "w:gz") as fp:
        fp.add(stage, arcname=name)
elif args.platform == "macos":
    archive = output / (name + ".zip")
    subprocess.run(["ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", str(stage), str(archive)], check=True)
else:
    archive = output / (name + ".zip")
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as fp:
        for path in sorted(stage.rglob("*")):
            if path.is_file():
                fp.write(path, Path(name) / path.relative_to(stage))
print(archive)
