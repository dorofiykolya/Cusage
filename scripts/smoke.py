"""Exercise the compiled CLI, native messaging, identity pinning and SQLite together."""
import concurrent.futures
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time
import zipfile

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
    initial = json.loads(run("chats", "code", "sync", "status", "--json"))
    assert initial["accounts"] == [] and initial["background"] == "off" and initial["last_run"] is None
    assert initial["finder"]["enabled"] is False and initial["pending_restarts"] == []
    assert json.loads(run("chats", "code", "sync", "history", "--json")) == {"runs": [], "next_before": None}
    all_empty = subprocess.run([cli, "chats", "code", "sync", "configure", "--all"], env=env, capture_output=True)
    assert all_empty.returncode and b"panic" not in all_empty.stderr
    run("chats", "code", "sync", "tick")
    gui = cli.with_name("cusage-desktop.exe" if os.name == "nt" else "cusage-desktop")
    if gui.is_file():
        subprocess.run([gui, "--chat-sync-tick"], env=env, check=True, timeout=15)
    assert json.loads(run("chats", "code", "sync", "status", "--json")) == initial
    work = run("add", "Work")
    personal = run("add", "Особистий")
    assert work != personal
    assert len(send({"op":"list"})["result"]["accounts"]) == 2
    # Exercise select → import → copy → export → confirmed removal through the shipped CLI.
    chosen = "79b93b4f-ed82-48c5-aacd-0f6add1b5ef4"
    skipped = "27cb0dbc-21f7-49d7-a46f-09b5b745e5c1"
    export_zip = Path(folder) / "Synthetic Claude export.zip"
    with zipfile.ZipFile(export_zip, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("conversations.json", json.dumps([
            {"uuid": chat_id, "name": title, "chat_messages": [{"sender": "human", "text": title}]}
            for chat_id, title in [(chosen, "Shared fixture"), (skipped, "Unselected fixture")]
        ]))
    def chat_list(account_id):
        return [chat["id"] for chat in json.loads(run("chats", "list", account_id, "--json"))]

    assert {c["id"] for c in json.loads(run("chats", "preview", str(export_zip), "--json"))} == {chosen, skipped}
    assert run("chats", "import", work, str(export_zip), chosen) == "1"
    assert chat_list(work) == [chosen] and chat_list(personal) == []
    assert run("chats", "copy", work, personal, chosen) == "1"
    assert run("chats", "copy", work, personal, chosen) == "0"
    output = Path(folder) / "Selected conversation.txt"
    run("chats", "export", personal, chosen, str(output))
    transcript = output.read_text(encoding="utf-8")
    assert "Shared fixture" in transcript and "Unselected fixture" not in transcript
    refused = subprocess.run([cli, "chats", "remove", work, chosen], env=env,
                             stdin=subprocess.DEVNULL, capture_output=True)
    assert refused.returncode and chat_list(work) == [chosen]
    assert run("chats", "remove", work, chosen, "--yes") == "1"
    assert chat_list(work) == [] and chat_list(personal) == [chosen]
    end = int(time.time()) + 7200
    window = dict(key="five_hour", label="Current session", used_percent=31.5, reset_at=end)
    assert snapshot({"windows":[window], "bonus":{"available":True,"expires_at":end}})["ok"]
    assert snapshot({"windows":[], "billing":{"detail":"Pro · USD 20/month","plan":"Pro","price":"USD 20/month"}})["ok"]
    a = account()
    assert a["windows"][0]["used_percent"] == 31.5 and a["bonus"]["available"] and a["billing"]["plan"] == "Pro"
    observed = a["windows"][0]["observed_at"]
    elapsed = (18000 - (end - observed)) * 100 // 18000
    assert a["windows"][0]["elapsed_percent_at_observation"] == elapsed
    assert f"{elapsed}% of the period had elapsed and 31.5% of the quota was used" in run("--lang", "en", "show", work)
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
    project = Path(folder) / "shared project 'é' $(literal)"
    project.mkdir()
    for account_id in (work, personal):
        run("code", "workspace", account_id, str(project))
        assert run("code", "workspace", account_id) == str(project)
    assert account()["workspace_dir"] == str(project)
    local_profile = Path(folder) / "old Claude Code profile"
    env["CLAUDE_CONFIG_DIR"] = str(local_profile)
    local_bucket = local_profile / "projects" / "archived-project"
    local_bucket.mkdir(parents=True)
    session_id = "05246035-219b-4863-815f-83c08782a9cb"
    transcript = local_bucket / f"{session_id}.jsonl"
    # Discovery and import also cover old projects whose folders have been moved.
    turn = {"type": "user", "sessionId": session_id, "cwd": str(Path(folder) / "former project"),
            "message": {"role": "user", "content": "Earlier terminal session"}}
    transcript.write_text(json.dumps(turn) + "\n", encoding="utf-8")
    discovered = json.loads(run("chats", "code", "discover", "--json"))
    assert [row["id"] for row in discovered] == [session_id]
    assert discovered[0]["title"] == "Earlier terminal session"
    if os.name == "posix":
        # The scanner must find a real Code-tab descriptor, not just an unrelated
        # terminal transcript. Give this subprocess a completely synthetic home.
        fake_home = Path(folder) / "desktop-home"
        fake_home.mkdir()
        scoped = dict(env, HOME=str(fake_home), XDG_CONFIG_HOME=str(fake_home / ".config"))
        key = hashlib.sha256(work.encode()).hexdigest()
        desktop = Path(folder) / "launch-profiles" / key / "desktop"
        desktop_id = "local_2cf0daa4-73ef-403d-89a7-5dc40d47b2ee"
        org = desktop / "claude-code-sessions" / "1316ca4a-3b95-4931-b2f5-2c3e347c930a" / "052e7c97-4fb3-4b8b-8e4c-b28232bd6833"
        org.mkdir(parents=True)
        (org / (desktop_id + ".json")).write_text(json.dumps({
            "sessionId": desktop_id, "cliSessionId": session_id, "title": "Desktop fixture", "cwd": str(project),
        }), encoding="utf-8")
        bucket = desktop / "code" / "projects" / "fixture"
        bucket.mkdir(parents=True)
        (bucket / (session_id + ".jsonl")).write_text(json.dumps(dict(turn, cwd=str(project))) + "\n", encoding="utf-8")
        desktop_rows = json.loads(subprocess.check_output([cli, "chats", "code", "desktop", "list", work, "--json"], env=scoped))
        assert len(desktop_rows) == 1 and desktop_rows[0]["title"] == "Desktop fixture"
        assert desktop_rows[0]["source"] == "profile" and desktop_rows[0]["unavailable"] is None
        assert not json.loads(subprocess.check_output([cli, "chats", "code", "desktop", "list", personal, "--json"], env=scoped))
        blocked = subprocess.run([cli, "chats", "code", "desktop", "continue", work, personal, desktop_rows[0]["id"]],
                                 env=scoped, stdin=subprocess.DEVNULL, capture_output=True)
        assert blocked.returncode and not (desktop.parent.parent / hashlib.sha256(personal.encode()).hexdigest()).exists()
        if sys.platform == "darwin":
            # A renamed upstream shortcut keeps its original Desktop folder. Only
            # this folder's index selects conversations from the shared Code store.
            wrapper = fake_home / "Applications/Claude Studio.app/Contents/MacOS/launcher"
            wrapper.parent.mkdir(parents=True)
            wrapper.write_text(
                '#!/bin/bash\n# claude-multi-desktop launcher (https://github.com/jackson-cmd/claude-multi-desktop)\n'
                'exec open -n -a "/Applications/Claude.app" --args --user-data-dir="$HOME/Library/Application Support/Claude-Old"\n',
                encoding="utf-8")
            wrapper.chmod(0o755)
            shared_desktop = fake_home / "Library/Application Support/Claude-Old"
            shared_org = shared_desktop / org.relative_to(desktop)
            shared_org.mkdir(parents=True)
            (shared_org / (desktop_id + ".json")).write_text(json.dumps({
                "sessionId": desktop_id, "cliSessionId": session_id, "title": "Renamed launcher", "cwd": str(project),
            }), encoding="utf-8")
            shared_bucket = fake_home / ".claude/projects/shared"
            shared_bucket.mkdir(parents=True)
            (shared_bucket / (session_id + ".jsonl")).write_bytes((bucket / (session_id + ".jsonl")).read_bytes())
            shared_rows = json.loads(subprocess.check_output(
                [cli, "chats", "code", "desktop", "list", work, "--launcher", "Studio", "--json"], env=scoped))
            assert [(r["title"], r["source"], r["launcher"], r["unavailable"]) for r in shared_rows] == [
                ("Renamed launcher", "launcher", "Studio", None)]
            assert shared_rows[0]["id"] != desktop_rows[0]["id"]
            registry = fake_home / ".claude" / "sessions"
            registry.mkdir(parents=True)
            (registry / f"{os.getpid()}.json").write_text(json.dumps({
                "hostSessionId": desktop_id, "status": "idle", "name": "Fixture review",
            }), encoding="utf-8")
            peers = json.loads(subprocess.check_output([cli, "desktop", "peers", "--json"], env=scoped))
            assert peers == [{"account": "Studio", "status": "idle", "session": "Fixture review"}]
            displayed = subprocess.check_output([cli, "--lang", "uk", "desktop", "peers"], env=scoped).decode()
            assert "Studio\tВільна\tFixture review" in displayed
            rows = json.loads(subprocess.check_output([cli, "chats", "code", "desktop", "list", work, "--json"], env=scoped))
            assert rows == desktop_rows
        # Exercise the real CLI without a Claude installation or credentials.
        fake = Path(folder) / "bin" / "claude"
        fake.parent.mkdir()
        fake.write_text("""#!/bin/sh
set -eu
if [ "$1" = auth ] && [ "$2" = status ]; then
    [ -f "$CLAUDE_CONFIG_DIR/test-login" ] || { echo '{"loggedIn":false}'; exit 1; }
    printf '{"loggedIn":true,"authMethod":"claude.ai","email":"%s@example.test"}' "${TEST_ID:-$CUSAGE_TEST_ACCOUNT}"
elif [ "$1" = auth ] && [ "$2" = login ]; then
    touch "$CLAUDE_CONFIG_DIR/test-login"
elif [ "$1" = agents ] && [ "$2" = --json ]; then
    echo '[]'
else
    printf '%s\\n' "$PWD" "$CLAUDE_CONFIG_DIR" "$1"
fi
""", encoding="utf-8")
        fake.chmod(0o755)
        env.update(PATH=str(fake.parent) + os.pathsep + env["PATH"], CUSAGE_GUI_CODE="1")
        for account_id in (work, personal):
            env["CUSAGE_TEST_ACCOUNT"] = account_id
            lines = run("code", "run", account_id, "quoted $argument").splitlines()
            assert Path(lines[0]).samefile(project)
            assert Path(lines[1]).samefile(Path(folder) / "claude-code" / account_id)
            assert lines[2] == "quoted $argument"
        original = transcript.read_bytes()
        for _ in range(2):
            run("chats", "code", "import", personal, session_id)
        listed = json.loads(run("chats", "code", "list", personal, "--json"))
        assert [row["id"] for row in listed] == [session_id]
        assert transcript.read_bytes() == original
        if sys.platform == "darwin":
            # A Finder member uses its Desktop identity and works alongside just one managed profile.
            finder_env = dict(env, HOME=str(fake_home), CUSAGE_TEST_ACCOUNT=personal)
            native = fake_home / "Library/Application Support/Claude"
            person = "3279a884-f3a1-4427-84a3-f19c3ac8d26e"
            org = "9026c6fc-95d5-4e63-93e1-c6ab5ffc6abf"
            (native / "claude-code-sessions" / person / org).mkdir(parents=True)
            (native / "config.json").write_text(json.dumps({"lastKnownAccountUuid":person}))
            def configure_finder(*args):
                return json.loads(subprocess.check_output(
                    [cli, "chats", "code", "sync", "configure", *args, "--json"], env=finder_env))
            enabled = configure_finder(personal, "--include-finder")
            assert enabled["accounts"] == [personal] and enabled["finder"]["enabled"]
            assert configure_finder(personal)["finder"] == enabled["finder"]
            cleared = configure_finder("--clear")
            assert cleared["accounts"] == [] and not cleared["finder"]["enabled"]
            lone = subprocess.run([cli, "chats", "code", "sync", "configure", personal],
                                  env=finder_env, capture_output=True)
            assert lone.returncode and b"panic" not in lone.stderr
        env["TEST_ID"] = "different"
        wrong = subprocess.run([cli, "code", "run", personal, "probe"], env=env, capture_output=True)
        assert wrong.returncode and not wrong.stdout
    run("code", "workspace", personal, "--clear")
    assert not run("code", "workspace", personal) and account()["workspace_dir"] == str(project)
    project.rmdir()
    missing = subprocess.run([cli, "code", "run", work], env=env, capture_output=True)
    assert missing.returncode
    # Two new browser profiles may confirm the same Claude identity simultaneously.
    # An explicit pairing advances the onboarding receipt; usage refreshes do not.
    email = "New.User@example.test"
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        bindings = list(pool.map(lambda _:send(dict(op="bind",email=email))["result"],range(2)))
    browser_id = bindings[0]["id"]
    assert bindings == [dict(id=browser_id,name=email.lower())] * 2
    verified = json.loads(run("show",browser_id,"--json"))
    assert verified["authenticated"] and verified["browser_paired"]
    with closing(sqlite3.connect(Path(folder)/"usage.sqlite3")) as db:
        def receipt():
            return db.execute("SELECT account_id,sequence FROM browser_pairings ORDER BY sequence DESC LIMIT 1").fetchone()
        assert receipt() == (browser_id,2)
        assert send(dict(op="ingest",id=browser_id,email=email,data={"windows":[window]}))["ok"]
        assert receipt() == (browser_id,2)
        assert not send(dict(op="bind",id=work,email=email))["ok"]
        assert receipt() == (browser_id,2)
        other = run("add", "Another organization")
        assert send(dict(op="bind",id=other,email=email))["ok"]
        assert not send(dict(op="bind",email=email))["ok"]
        assert receipt() == (other,3)
    # Remove through the CLI and check the view from both collectors, including stale writes.
    subprocess.run([cli, "remove", work], input="\n", env=env, text=True, capture_output=True)
    assert account()["id"] == work
    workspace = Path(folder) / "kept project"
    workspace.mkdir()
    file = workspace / "notes.txt"
    file.write_text("shared project", encoding="utf-8")
    run("code", "workspace", work, str(workspace))
    before = {row["id"] for row in json.loads(run("list", "--json"))}
    run("remove", work, "--yes")
    assert {row["id"] for row in json.loads(run("list", "--json"))} == before - {work}
    assert file.read_text(encoding="utf-8") == "shared project"
    assert work not in {row["id"] for row in send({"op":"list"})["result"]["accounts"]}
    assert not snapshot({"windows":[window]})["ok"]
    assert not send(dict(op="bind",id=work,email="work@example.test"))["ok"]
    assert run("add", "Work") != work
    assert not snapshot({"windows":[window]})["ok"]
    generation = send(dict(op="list"))["result"]["removal_sequence"]
    assert generation > 0
    stale = dict(op="bind",email="work@example.test",removal_sequence=generation-1)
    accounts_before_retry = send(dict(op="list"))["result"]["accounts"]
    assert send(stale)["result"] == {"verify_again": True}
    assert send(dict(op="list"))["result"]["accounts"] == accounts_before_retry
    again = send(dict(stale,removal_sequence=generation))["result"]["id"]
    assert again != work
    # A stale sequence is harmless if we're confirming an existing identity.
    assert send(stale)["result"]["id"] == again
    assert send(dict(stale,id=again))["result"]["id"] == again
    print("PASS: native messaging, account removal and isolation, billing, CLI, concurrent writes and browser extension")
