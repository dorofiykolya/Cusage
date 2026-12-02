"""Recover native macOS packaging from the same release commit's verified Actions builds."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "release-source"
OUT = ROOT / "dist/recovered"
ARM = "aarch64-apple-darwin"
TARGET = SOURCE / "target" / ARM / "release"
REPO = "dorofiykolya/Cusage"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", f"repos/{REPO}/{path}"]))


def check_run(run_id, path, branch, sha):
    require(re.fullmatch(r"[1-9][0-9]{0,19}", run_id), "Invalid Actions run ID")
    item = api(f"actions/runs/{run_id}")
    require(item["repository"]["full_name"] == item["head_repository"]["full_name"] == REPO
            and item["event"] == "push" and item["path"] == f".github/workflows/{path}.yml"
            and item["head_branch"] == branch and item["head_sha"] == sha
            and item["status"] == "completed", f"Run {run_id} does not match the trusted tagged commit")
    jobs = api(f"actions/runs/{run_id}/jobs?filter=latest&per_page=100")["jobs"]
    artifacts = api(f"actions/runs/{run_id}/artifacts?per_page=100")["artifacts"]
    assets = {}
    for artifact in artifacts:
        origin = artifact["workflow_run"]
        require(origin["id"] == int(run_id) and origin["head_sha"] == sha
                and origin["head_repository_id"] == origin["repository_id"] == item["repository"]["id"]
                and not artifact["expired"] and artifact["name"] not in assets,
                "Unusable or ambiguous artifact provenance")
        assets[artifact["name"]] = artifact
    return item["conclusion"], jobs, assets


def download(artifact, archive, expected, target):
    # Verify the immutable Actions archive itself, then extract only the exact
    # expected flat files. No files from local builds enter the signing job.
    with archive.open("wb") as dest:
        run("gh", "api", f"repos/{REPO}/actions/artifacts/{artifact['id']}/zip", stdout=dest)
    with archive.open("rb") as src:
        require(artifact["digest"] == "sha256:" + hashlib.file_digest(src, "sha256").hexdigest(),
                f"Artifact digest mismatch for {artifact['name']}")
    with zipfile.ZipFile(archive) as zip_file:
        require(sorted(zip_file.namelist()) == sorted(expected), f"Unexpected files in {artifact['name']}")
        for name in expected:
            with zip_file.open(name) as src, (target / name).open("xb") as dest:
                shutil.copyfileobj(src, dest)


def verify_app(app, version):
    with (app / "Contents/Info.plist").open("rb") as src:
        info = plistlib.load(src)
    require(info.get("CFBundleIdentifier") == "app.cusage.desktop"
            and info.get("CFBundleExecutable") == "cusage-desktop"
            and info.get("CFBundleShortVersionString") == version, "Incorrect Apple bundle identity/version")
    for binary in ["cusage", "cusage-desktop"]:
        path = app / "Contents/MacOS" / binary
        require(path.is_file() and not path.is_symlink() and os.access(path, os.X_OK),
                f"Missing executable {binary}")
        require(subprocess.check_output(["lipo", "-archs", path], text=True).split() == ["arm64"],
                f"Incorrect architecture in {binary}")
    run("codesign", "--verify", "--deep", "--strict", app)


def prepare(tag, source_id, release_id):
    require(os.environ.get("GITHUB_REPOSITORY") == REPO
            and os.environ.get("GITHUB_REF") == "refs/heads/main", "Dispatch from the upstream main branch")
    sha = subprocess.check_output(["git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}"],
                                  cwd=ROOT, text=True).strip()
    run("git", "merge-base", "--is-ancestor", sha, "HEAD", cwd=ROOT)
    state, jobs, ci_assets = check_run(source_id, "build", "main", sha)
    require(state == "success" and any(j["name"] == "build (macos-15)" and j["conclusion"] == "success"
            and any(s["name"] == "Run python scripts/smoke.py" and s["conclusion"] == "success"
                    for s in j["steps"]) for j in jobs), "Native ARM source build and smoke must pass")
    state, jobs, assets = check_run(release_id, "release", tag, sha)
    arm = [j for j in jobs if j["name"].startswith("bundle (") and ARM in j["name"]]
    require(state in {"cancelled", "failure"} and len(arm) == 1 and arm[0]["conclusion"] == "cancelled"
            and not arm[0]["steps"], "Recovery requires a cancelled ARM job that never acquired a runner")
    packages = {
        "x86_64-apple-darwin": ("macos-x86_64", [".dmg", ".app.tar.gz", ".app.tar.gz.sig", "-portable.zip"]),
        "x86_64-pc-windows-msvc": ("windows-x86_64", [".msi", ".msi.sig", "-portable.zip"]),
        "x86_64-unknown-linux-gnu": ("linux-x86_64", [".deb", ".AppImage", ".AppImage.sig", "-portable.tar.gz"]),
        "aarch64-unknown-linux-gnu": ("linux-arm64", [".deb", ".AppImage", ".AppImage.sig", "-portable.tar.gz"]),
    }
    require(set(assets) == {"release-" + t for t in packages}, "Expected four native release artifacts")
    for target in packages:
        require(any(j["name"].startswith("bundle (") and target in j["name"] and j["conclusion"] == "success"
                    for j in jobs), f"Missing successful release job for {target}")
    require(any(j["name"] == "validate" and j["conclusion"] == "success" for j in jobs), "Tag validation failed")
    run("git", "worktree", "add", "--detach", SOURCE, sha, cwd=ROOT)
    run("python3", SOURCE / "scripts/release.py", "version", tag)
    OUT.mkdir(parents=True, exist_ok=False)
    TARGET.mkdir(parents=True, exist_ok=False)
    version = tag[1:]
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        archive = tmp / "download.zip"
        for target, (flavor, suffixes) in packages.items():
            names = [f"Cusage-{version}-{flavor}{ext}" for ext in suffixes]
            if flavor.startswith("windows"):
                names.append(f"cusage.{version}.nupkg")
            download(assets["release-" + target], archive, names, OUT)
        name = "Cusage-macos-arm64.zip"
        download(ci_assets["Cusage-macOS-ARM64"], archive, [name], tmp)
        run("ditto", "-x", "-k", tmp / name, tmp)
        app = tmp / "Cusage-macos-arm64/Cusage.app"
        verify_app(app, version)
        for binary in ["cusage", "cusage-desktop"]:
            shutil.copy2(app / "Contents/MacOS" / binary, TARGET / binary)
    run("python3", SOURCE / "scripts/release.py", "stage", ARM)
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        print("sha=" + sha, file=output)


def collect(tag):
    version = tag[1:]
    bundle = TARGET / "bundle"
    app = bundle / "macos/Cusage.app"
    verify_app(app, version)
    prefix = f"Cusage-{version}-macos-arm64"
    for folder, suffix in [("dmg", ".dmg"), ("macos", ".app.tar.gz"), ("macos", ".app.tar.gz.sig")]:
        matches = list((bundle / folder).glob("*" + suffix))
        require(len(matches) == 1, f"Expected one bundled {suffix}")
        shutil.copy2(matches[0], OUT / (prefix + suffix))
    with tarfile.open(OUT / (prefix + ".app.tar.gz")) as archive:
        for binary in ["cusage", "cusage-desktop"]:
            relative = "Contents/MacOS/" + binary
            item = next((m for m in archive if m.name.removeprefix("./") == "Cusage.app/" + relative), None)
            require(item is not None and item.isfile() and bool(item.mode & 0o111), f"Missing executable {binary} in update")
            with (app / relative).open("rb") as on_disk, archive.extractfile(item) as packed:
                require(hashlib.file_digest(on_disk, "sha256").digest() == hashlib.file_digest(packed, "sha256").digest(),
                        f"Signed update contains a different {binary}")
    with tempfile.TemporaryDirectory() as tmp:
        run("python3", SOURCE / "scripts/package.py", "--platform", "macos", "--arch", "arm64",
            "--bin-dir", TARGET, "--app-bundle", app, "--out-dir", tmp)
        shutil.copy2(Path(tmp) / "Cusage-macos-arm64.zip", OUT / (prefix + "-portable.zip"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["prepare", "collect"])
    parser.add_argument("tag")
    parser.add_argument("run_ids", nargs="*")
    args = parser.parse_args()
    require(re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?", args.tag),
            "Invalid release tag")
    if args.command == "prepare":
        require(len(args.run_ids) == 2, "Provide the source and release Actions run IDs")
        prepare(args.tag, *args.run_ids)
    else:
        collect(args.tag)
