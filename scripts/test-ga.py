"""Offline GA smoke test using a private daemon, Git fixture and fake CLI."""
import http.client
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time


def exercise(exe, base):
    root = base / "project"
    root.mkdir()
    mock = base / "mock"
    mock.write_text("""#!/bin/sh
set -eu
test -z "${STARS_SLACK_BOT_TOKEN:-}"
stty -icanon -echo min 1 time 0
printf 'ready\\n'
read -r goal
case "$goal" in
  *offline-plan*) "$STARS_CLI" worker done "$(cat .fixture-plan)"; exit 0 ;;
  *permission*) "$STARS_CLI" worker approval "test approval"; read -r answer ;;
  *ask*) "$STARS_CLI" worker question "which branch"; read -r answer ;;
esac
"$STARS_CLI" worker done "offline success"
while read -r line; do echo "echo $line"; done
""")
    mock.chmod(0o700)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("STARS_", "GIT_"))}
    env.update(HOME=str(base), STARS_DATA_DIR=str(base / "store"), STARS_BIN_CODEX=str(mock),
               STARS_SLACK_BOT_TOKEN="fake-token", GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL=os.devnull, SHELL="/bin/sh", STARS_CODEX_LOG_DIR=str(base / "log"))
    # A local sink replaces Node and never contacts a push provider.
    sink = base / "push-fixture"
    sink.write_text("cat > \"$HOME/notification.json\"\n")
    public = base / ".stars-bridge" / "vapid.json.pub"
    public.parent.mkdir()
    public.write_text("A" * 87)
    env.update(STARS_PUSH_NODE="/bin/sh", STARS_PUSH_WORKER=str(sink))
    def run(*args):
        return subprocess.check_output(args, cwd=root, env=env, timeout=15, text=True).strip()
    def cli(*args):
        return run(exe, *args)
    run("git", "init", "-q", "-b", "main")
    run("git", "config", "user.name", "Stars fixture")
    run("git", "config", "user.email", "test@example.invalid")
    run("git", "commit", "--allow-empty", "-qm", "base")
    daemon = subprocess.Popen([exe, "daemon", "--listen", "127.0.0.1:0", "--root", root],
                              cwd=root, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    def wait(pred):
        for _ in range(100):
            value = pred()
            if value:
                return value
            if daemon.poll() is not None:
                raise RuntimeError(daemon.stderr.read())
            time.sleep(0.12)
        raise RuntimeError("timeout")
    try:
        wait(lambda: (base / "store/control.path").exists())
        addr = cli("daemon", "status").splitlines()[0]
        token = ""
        def api(path, body=None, status=200, **headers):
            client = http.client.HTTPConnection(addr, timeout=10)
            if token:
                headers["Authorization"] = "Bearer " + token
            if body is not None:
                headers["Content-Type"] = "application/json"
            client.request("GET" if body is None else "POST", path,
                           json.dumps(body) if body is not None else None, headers)
            resp = client.getresponse()
            data = resp.read()
            client.close()
            assert resp.status == status, (path, resp.status, data[:240])
            return json.loads(data) if path.startswith("/api") else data
        def action(key, status=200, **fields):
            return api("/api/action", dict(action=key, **fields), status)
        def state():
            return api("/api/state")
        def card(kind):
            return next((c for c in state()["feed"] if c["kind"] == kind), None)
        for f in ["", "style.css", "app.js", "i18n.js", "icon.svg", "icon-192.png", "icon-512.png", "sw.js", "manifest.webmanifest"]:
            assert api("/"+f)
        icons = Path(__file__).resolve().parents[1] / "mobile/web/agents"
        for icon in icons.iterdir():
            if icon.suffix in (".png", ".svg"):
                assert api("/agents/" + icon.name) == icon.read_bytes(), icon.name
        api("/agents/unknown.svg", status=404)
        for flag in (icons.parent / "flags").glob("*.svg"):
            assert api("/flags/" + flag.name) == flag.read_bytes(), flag.name
        api("/flags/unknown.svg", status=404)
        api("/../Cargo.toml", status=404)
        api("/api/state", status=401)
        code = cli("pair")
        assert re.fullmatch(r"\d{8}", code)
        api("/api/pair", dict(code=code), 403, Origin="https://untrusted.invalid")
        api("/api/pair", dict(code="bad"), 403)
        token = api("/api/pair", dict(code=code, name="test"))["token"]
        api("/api/pair", dict(code=code), 403)
        assert state()["profile"] == 0
        action("profile", profile=0)
        sub = {"endpoint":"https://web.push.apple.com/fixture", "keys":{"p256dh":"A"*87, "auth":"B"*22}}
        action("subscribe", 409, subscription=dict(sub, endpoint="http://localhost/"))
        action("subscribe", subscription=sub)
        assert state()["pushEnabled"] is True
        time.sleep(5.2)  # notification baseline
        action("shell", 409)
        print("PWA assets, origin checks, authentication, profile OK", flush=True)
        def attach(*args):
            return subprocess.Popen([exe, "attach", *args], cwd=root, env=env,
                                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        reader = attach("--new", "codex", "--cwd", str(root), "--name", "build")
        try:
            wait(lambda: "1 running" in cli("status"))
            before = cli("status")
            reader.communicate(b"\x1d", timeout=5)
            assert reader.returncode == 0
            assert before == cli("status")
            reader = attach("--new", "codex", "--cwd", str(root), "--name", "build")
            time.sleep(0.25)
            assert cli("status") == before
            reader.stdin.write(b"start\n")
            reader.stdin.flush()
            time.sleep(0.3)
            out, err = reader.communicate(b"\x1d", timeout=5)
            assert b"ready" in out and reader.returncode == 0, (out[-120:], err)
        finally:
            if reader.poll() is None:
                reader.kill()
                reader.wait()
        for _ in range(12):
            reader = attach("1")
            reader.communicate(b"\x1d", timeout=5)
            assert reader.returncode == 0
        print("named PTY detach, frame reconstruction and same-PID reattach OK", flush=True)
        session = state()["sessions"][0]["id"]
        action("reply", session=session, text="more")
        (root/"hello.txt").write_text("hello\n")
        run("git", "add", "hello.txt")
        snapshot = action("diff", session=session)
        assert snapshot["added"] == 1 and "+hello" in snapshot["diff"]
        action("commit", 409, session=session, revision="wrong", text="not now")
        action("commit", session=session, revision=snapshot["revision"], text="approved")
        assert run("git", "log", "-1", "--format=%s") == "approved"
        print("staged diff, stale-tree rejection and commit OK", flush=True)
        cli("bot","create","--agent","codex","--name","dev")
        current = state()
        project = current["projects"][0]["id"]
        bot = next(b["id"] for b in current["bots"] if b["name"] == "dev")
        coordinator, = [b["id"] for b in current["bots"] if b["project"] == project]
        action("bot", 409, bot=bot, project=project+1000, text="ask")
        action("bot", bot=bot, project=project, text="ask")
        q = wait(lambda: card("question"))
        action("answer", job=q["job"], event=q["id"], text="main")
        wait(lambda: any(c.get("job") == q["job"] and c["kind"] == "done" for c in state()["feed"]))
        action("answer", 409, job=q["job"], event=q["id"], text="again")
        action("bot", bot=bot, project=project, text="permission")
        approval = wait(lambda: card("approval"))
        action("approval", job=approval["job"], event=approval["id"], decision="approve")
        action("approval", 409, job=approval["job"], event=approval["id"], decision="approve")
        # The coordinator submits two dependent jobs for one assistant. A queued
        # chat must not start while that assistant is waiting for an answer.
        steps = [dict(id="prepare", bot=bot, prompt="ask-prepare"),
                 dict(id="review", bot=bot, prompt="verify-result", after=["prepare"])]
        (root / ".fixture-plan").write_text("STARS_PLAN " + json.dumps(steps))
        action("bot", bot=coordinator, project=project, text="offline-plan")
        try:
            first = wait(lambda: card("question"))
        except RuntimeError as exc:
            raise AssertionError(state()["feed"]) from exc
        assert "ask-prepare" in first["title"]
        action("bot", bot=bot, project=project, text="another-request")
        def job_status(prompt):
            return next((c.get("status") for c in state()["feed"] if prompt in c["title"]), None)
        wait(lambda: job_status("another-request") == "queued")
        assert job_status("verify-result") == "blocked"
        action("answer", job=first["job"], event=first["id"], text="ready")
        wait(lambda: job_status("offline-plan") == "done" and job_status("another-request") == "done")
        assert job_status("verify-result") == "done"
        print("project coordinator, dependencies, single-assistant queue and rollup OK", flush=True)
        plan = [dict(id="work", prompt="offline", agent="codex", gate="confirm")]
        cli("run","dispatch","--json",json.dumps(plan))
        g = wait(lambda: card("gate"))
        fields = dict(run=g["run"], task=g["task"], decision="approve")
        action("gate", 409, event="stale", **fields)
        action("gate", event=g["id"], **fields)
        action("gate", 409, event=g["id"], **fields)
        print("bot dispatch, reply, gate approval and replay rejection OK", flush=True)
        wait(lambda: (base / "notification.json").is_file())
        notice = json.loads((base / "notification.json").read_text())
        assert notice["subscription"] == sub
        assert set(notice["notification"]) == {"title","body","id"}
        assert notice["notification"]["body"] in ["任务已完成", "有任务需要你处理"]
        action("unsubscribe")
        assert state()["pushEnabled"] is False
        print("opt-in Web Push subscription, generic payload and unsubscribe OK", flush=True)
        cli("revoke", "1")
        api("/api/state", status=401)
        token = api("/api/pair", dict(code=cli("pair")))["token"]
        action("unpair")
        api("/api/state", status=401)
        cli("daemon", "stop", "--confirm", "stop")
        assert daemon.wait(timeout=10) == 0
        print("revocation, unpair, clean shutdown OK")
    finally:
        if daemon.poll() is None:
            daemon.terminate()
            daemon.wait(timeout=5)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="stars-ga-") as d:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(d).resolve())
