"""Check PID-bound native session link delivery in a logged-in macOS GUI session."""
import plistlib
import subprocess
import sys
import tempfile
import time
from pathlib import Path


HERE = Path(__file__).resolve().parent
HANDLER = HERE.parents[1] / "crates/core/src/launch/session-event.js"
URL = "claude://resume?session=00000000-0000-4000-8000-000000000001"


def check(root):
    contents = root / "SessionReceiver.app/Contents"
    binary = contents / "MacOS/SessionReceiver"
    binary.parent.mkdir(parents=True)
    (contents / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleIdentifier": "app.cusage.test.session-receiver",
        "CFBundleExecutable": binary.name,
        "CFBundlePackageType": "APPL",
        "LSUIElement": True,
    }))
    subprocess.run(["xcrun", "swiftc", HERE / "SessionReceiver.swift", "-o", binary], check=True)
    profiles = [root / "first", root / "second"]
    children = []
    try:
        for profile in profiles:
            profile.mkdir()
            children.append(subprocess.Popen([binary, profile], stderr=subprocess.DEVNULL))
        deadline = time.monotonic() + 15
        while any(not (p / "ready").is_file() for p in profiles):
            if time.monotonic() >= deadline or any(p.poll() is not None for p in children):
                raise RuntimeError("Both fixture processes must start in a logged-in GUI session")
            time.sleep(0.1)
        command = ["/usr/bin/osascript", "-l", "JavaScript", "-e", HANDLER.read_text(), "--"]
        target = str(children[1].pid)
        subprocess.run(command + [target, binary], check=True, timeout=20)
        wrong = subprocess.run(command + [target, root / "wrong-executable", URL],
                               capture_output=True, timeout=20)
        if wrong.returncode == 0 or any((p / "received").exists() for p in profiles):
            raise AssertionError("A mismatched executable passed the readiness check")
        subprocess.run(command + [target, binary, URL], check=True, timeout=20)
        if (profiles[0] / "received").exists() or (profiles[1] / "received").read_text() != URL:
            raise AssertionError("The selected receiver did not get the expected session")
        children[1].terminate()
        children[1].wait(timeout=3)
        stale = subprocess.run(command + [target, binary, URL], capture_output=True, timeout=20)
        if stale.returncode == 0 or (profiles[0] / "received").exists():
            raise AssertionError("A closed process was allowed to redirect the session")
    finally:
        for child in children:
            if child.poll() is None:
                child.terminate()
        for child in children:
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


if __name__ == "__main__":
    if sys.platform != "darwin":
        sys.exit("This test requires macOS with Xcode Command Line Tools")
    with tempfile.TemporaryDirectory(prefix="cusage-routing-") as folder:
        check(Path(folder))
    print("Only the selected process received the session link.")
