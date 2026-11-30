"""Exercise the compiled CLI, native messaging, identity pinning and SQLite together."""
import concurrent.futures
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time

root = Path(__file__).resolve().parents[1]
cli = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else root / "target/release" / ("cusage.exe" if os.name == "nt" else "cusage")
origin = "chrome-extension://fcjohlebkbefhgbfodhkgjnofgaabdhe/"
with tempfile.TemporaryDirectory(prefix="cusage-smoke-") as folder:
    env = dict(os.environ, CUSAGE_DATA_DIR=folder)

    def run(*args):
        return subprocess.check_output([str(cli), *args], env=env).decode("utf-8").strip()

    def send(message):
        data = json.dumps(message).encode()
        raw = subprocess.check_output([str(cli), origin], input=struct.pack("=I", len(data))+data, env=env)
        assert int.from_bytes(raw[:4], sys.byteorder) == len(raw)-4
        return json.loads(raw[4:])

    def snapshot(data, email="work@example.test"):
        return send(dict(op="ingest", id=work, email=email, data=data))

    def account():
        return json.loads(run("show", work, "--json"))

    assert json.loads(run("list", "--json")) == []
    work = run("add", "Work")
    personal = run("add", "Особистий")
    assert work != personal
    assert len(send({"op":"list"})["result"]["accounts"]) == 2
    end = int(time.time()) + 7200
    window = dict(key="five_hour", label="Current session", used_percent=31.5, reset_at=end)
    assert snapshot({"windows":[window], "bonus":{"available":True,"expires_at":end}})["ok"]
    assert snapshot({"windows":[], "billing":{"detail":"Pro · USD 20/month","plan":"Pro","price":"USD 20/month"}})["ok"]
    a = account()
    assert a["windows"][0]["used_percent"] == 31.5 and a["bonus"]["available"] and a["billing"]["plan"] == "Pro"
    assert not snapshot({"windows":[window]}, "someone@example.test")["ok"]
    assert not snapshot({"windows":[dict(window,used_percent=105)]})["ok"]
    assert account()["bonus"]["available"]
    assert snapshot({"windows":[dict(window,used_percent=80)]})["ok"]
    assert account()["bonus"] is None and account()["billing"]["plan"] == "Pro"
    assert json.loads(run("show", personal, "--json"))["windows"] == []
    run("rename", work, "Робота")
    assert account()["name"] == "Робота"
    with concurrent.futures.ThreadPoolExecutor(max_workers=5) as pool:
        ids = list(pool.map(lambda _:run("add","Team"),range(5)))
    assert len(set(ids)) == 5
    path=Path(run("browser","path"))
    manifest=json.loads((path/"manifest.json").read_text(encoding="utf-8"))
    assert (path/manifest["background"]["service_worker"]).exists()
    assert "cookies" not in manifest["permissions"]
    print("PASS: framed native host, snapshots, identity, billing, CLI, concurrent writes and embedded extension")
