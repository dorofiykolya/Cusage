"""Stage the CLI sidecar, collect and inspect native bundles, and index a signed release."""
import argparse
import base64
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "crates/desktop"
TARGETS = {
    "x86_64-pc-windows-msvc": ("windows", "x86_64", "windows-x86_64", ".msi"),
    "x86_64-apple-darwin": ("macos", "x86_64", "darwin-x86_64", ".app.tar.gz"),
    "aarch64-apple-darwin": ("macos", "arm64", "darwin-aarch64", ".app.tar.gz"),
    "x86_64-unknown-linux-gnu": ("linux", "x86_64", "linux-x86_64", ".AppImage"),
    "aarch64-unknown-linux-gnu": ("linux", "arm64", "linux-aarch64", ".AppImage"),
}


def version(tag):
    declared = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    gui = json.loads((DESKTOP / "tauri.conf.json").read_text())["version"]
    if not re.fullmatch(r"v\d+\.\d+\.\d+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?", tag):
        raise ValueError("Supply a semantic version tag such as v0.1.0")
    if tag != f"v{declared}" or gui != declared:
        raise ValueError(f"Tag {tag}, Cargo {declared} and GUI {gui} must match")
    return declared


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def render(template, **values):
    result = (ROOT / "packaging" / template).read_text(encoding="utf-8")
    for key, value in values.items():
        result = result.replace("@" + key + "@", value)
    if re.search(r"@[A-Z_0-9]+@", result):
        raise ValueError(f"Unfilled package template: {template}")
    return result


def exe(name, target):
    return name + (".exe" if "windows" in target else "")


def binary_dir(target):
    return Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / target / "release"


def stage(target):
    source = binary_dir(target) / exe("cusage", target)
    folder = DESKTOP / "binaries"
    folder.mkdir(exist_ok=True)
    shutil.copy2(source, folder / exe("cusage-" + target, target))


def one(folder, glob):
    found = list(folder.glob(glob))
    if len(found) != 1:
        raise ValueError(f"Expected one {glob} in {folder}, found {found}")
    return found[0]


def run_cli(cli, expected):
    with tempfile.TemporaryDirectory() as data:
        result = subprocess.check_output([str(cli), "--version"], text=True,
                env=dict(os.environ, CUSAGE_DATA_DIR=data))
        if result.strip() != f"cusage {expected}":
            raise ValueError(f"Unexpected packaged CLI version {result!r}")


def verify_installer(target, bundle, release, v):
    platform = TARGETS[target][0]
    if platform == "macos":
        app = bundle / "macos/Cusage.app"
        subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)], check=True)
        run_cli(app / "Contents/MacOS/cusage", v)
        with tarfile.open(one(bundle/"macos", "*.app.tar.gz")) as archive:
            if not any(m.name.endswith("/Contents/MacOS/cusage") and m.mode & 0o111
                       for m in archive.getmembers()):
                raise ValueError("macOS update has no executable CLI")
    elif platform == "linux":
        deb = one(bundle/"deb", "*.deb")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["dpkg-deb", "-x", str(deb), str(root)], check=True)
            run_cli(root/"usr/bin/cusage", v)
            if not (root/"usr/bin/cusage-desktop").is_file():
                raise ValueError("Debian desktop binary missing")
            appimage = one(bundle/"appimage", "*.AppImage")
            extract_env = os.environ.copy()
            extract_env.pop("APPIMAGE_EXTRACT_AND_RUN", None)
            subprocess.run([str(appimage), "--appimage-extract"], cwd=root,
                           env=extract_env, check=True, stdout=subprocess.DEVNULL)
            run_cli(root/"squashfs-root/usr/bin/cusage", v)
            if not (root/"squashfs-root/usr/bin/cusage-desktop").is_file():
                raise ValueError("AppImage desktop binary missing")
    else:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["msiexec", "/a", str(one(bundle/"msi", "*.msi")), "/qn",
                            f"TARGETDIR={root}"], check=True)
            companion = one(root, "**/cusage.exe")
            if not (companion.parent/"cusage-desktop.exe").is_file():
                raise ValueError("MSI did not place the GUI and CLI together")
            run_cli(companion, v)
    run_cli(release/exe("cusage", target), v)


def chocolatey(out, stage_dir, v, repo):
    with tempfile.TemporaryDirectory() as tmp:
        pkg = Path(tmp)
        tools = pkg / "tools"
        tools.mkdir()
        for f in stage_dir.iterdir():
            if f.suffix.lower() in (".exe", ".dll"):
                shutil.copy2(f, tools/f.name)
        # Chocolatey generates console and GUI shims from the packaged executables.
        (tools / "cusage-desktop.exe.gui").touch()
        (tools / "cusage-chocolatey").touch()
        shutil.copy2(ROOT / "LICENSE", tools / "LICENSE.txt")
        hashes = [f"{digest(f)}  {f.name}" for f in sorted(tools.glob("*.exe"))]
        (tools / "VERIFICATION.txt").write_text(
            f"Built from https://github.com/{repo}/tree/v{v}\nSHA-256\n" + "\n".join(hashes) + "\n")
        spec = pkg / "cusage.nuspec"
        spec.write_text(render("chocolatey/cusage.nuspec.in", VERSION=v, REPO=repo), encoding="utf-8")
        subprocess.run(["choco", "pack", str(spec)], cwd=pkg, check=True)
        shutil.copy2(one(pkg, "*.nupkg"), out/f"cusage.{v}.nupkg")


def collect(target, tag, repo, out):
    v = version(tag)
    os_name, arch, _, update_suffix = TARGETS[target]
    release = binary_dir(target).resolve()
    bundle = release / "bundle"
    verify_installer(target, bundle, release, v)
    out.mkdir(parents=True, exist_ok=True)
    prefix = f"Cusage-{v}-{os_name}-{arch}"
    paths = {"windows": [("msi", ".msi")], "macos": [("dmg", ".dmg"), ("macos", ".app.tar.gz")],
             "linux": [("deb", ".deb"), ("appimage", ".AppImage")]}[os_name]
    for folder, suffix in paths:
        source = one(bundle/folder, "*" + suffix)
        shutil.copy2(source, out/(prefix + suffix))
        if suffix == update_suffix:
            shutil.copy2(Path(str(source) + ".sig"), out/(prefix + suffix + ".sig"))
    with tempfile.TemporaryDirectory() as tmp:
        pack = [sys.executable, str(ROOT/"scripts/package.py"), "--platform", os_name, "--arch", arch,
                "--bin-dir", str(release), "--out-dir", tmp]
        if os_name == "macos":
            pack.extend(["--app-bundle", str(bundle/"macos/Cusage.app")])
        subprocess.run(pack, check=True)
        suffix = ".tar.gz" if os_name == "linux" else ".zip"
        shutil.copy2(Path(tmp)/(f"Cusage-{os_name}-{arch}"+suffix),out/(prefix+"-portable"+suffix))
        if os_name == "windows":
            chocolatey(out, Path(tmp)/"Cusage-windows-x86_64", v, repo)


def minisign_text(encoded):
    # Tauri stores a base64 envelope containing the standard Minisign file format.
    raw = base64.b64decode(encoded.strip(), validate=True)
    if not raw.startswith(b"untrusted comment:"):
        raise ValueError("Invalid Tauri signing material")
    return raw


def index(tag, repo, out):
    v = version(tag)
    config = json.loads((DESKTOP/"tauri.conf.json").read_text())
    pubkey = config.get("plugins", {}).get("updater", {}).get("pubkey")
    if not pubkey:
        raise ValueError("No committed Tauri updater public key")
    manifest = {"version":v,"notes":f"Cusage {v}", "pub_date":datetime.datetime.now(
        datetime.timezone.utc).replace(microsecond=0).isoformat(), "platforms":{}}
    committed = (DESKTOP/"updater.pub").read_text().strip()
    if committed != pubkey.strip():
        raise ValueError("The committed updater key differs from the app configuration")
    with tempfile.TemporaryDirectory() as tmp:
        pub = Path(tmp)/"updater.pub"
        sig = Path(tmp)/"asset.minisig"
        pub.write_bytes(minisign_text(pubkey))
        for os_name, arch, platform, suffix in TARGETS.values():
            artifact = out/f"Cusage-{v}-{os_name}-{arch}{suffix}"
            signature = Path(str(artifact)+".sig").read_text().strip()
            raw = minisign_text(signature)
            sig.write_bytes(raw)
            subprocess.run(["minisign","-Vm",str(artifact),"-p",str(pub),"-x",str(sig)],check=True)
            lines = raw.decode("utf-8").splitlines()
            if len(lines) != 4 or not lines[2].startswith("trusted comment: ") or (
                f"version:{v}" not in lines[2].split("\t")
            ):
                raise ValueError(f"Signed version does not match {tag} for {artifact.name}")
            manifest["platforms"][platform] = {
                "url": f"https://github.com/{repo}/releases/download/{tag}/{artifact.name}",
                "signature": signature,
            }
    (out/"latest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    recipe = render("homebrew/cusage.rb.in", VERSION=v, REPO=repo,
        ARM_SHA256=digest(out/f"Cusage-{v}-macos-arm64.dmg"),
        INTEL_SHA256=digest(out/f"Cusage-{v}-macos-x86_64.dmg"))
    (out/"cusage.rb").write_text(recipe,encoding="utf-8")
    if not (out/f"cusage.{v}.nupkg").is_file():
        raise ValueError("Missing Chocolatey package")
    checksum = out/"SHA256SUMS"
    checksum.write_text("".join(f"{digest(f)}  {f.name}\n" for f in sorted(out.iterdir()) if f.is_file() and f != checksum))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    commands=parser.add_subparsers(dest="command",required=True)
    commands.add_parser("version").add_argument("tag")
    commands.add_parser("stage").add_argument("target",choices=TARGETS)
    for name in ("collect","index"):
        cmd=commands.add_parser(name)
        if name == "collect":
            cmd.add_argument("target",choices=TARGETS)
        cmd.add_argument("tag")
        cmd.add_argument("repo")
        cmd.add_argument("out",type=Path)
    args=parser.parse_args()
    if args.command == "version":
        print(version(args.tag))
    elif args.command == "stage":
        stage(args.target)
    elif args.command == "collect":
        collect(args.target,args.tag,args.repo,args.out.resolve())
    else:
        index(args.tag,args.repo,args.out.resolve())


if __name__ == "__main__":
    main()
