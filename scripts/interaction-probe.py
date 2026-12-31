"""Drive a real Ember window: header order, find, live theme and guarded close."""
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import time

from PIL import Image

target = Path(os.environ["TARGET"]) / "debug"
logs = Path(os.environ["LOGS"])
host = dict(os.environ, WAYLAND_DISPLAY="bd-host")
nested = dict(os.environ, WAYLAND_DISPLAY="bd-dragon-1")
settings = Path(os.environ["XDG_CONFIG_HOME"]) / "baby-dragon/settings.json"
comp = sys.argv[1]


def windows():
    for pid in Path(f"/proc/{comp}/task/{comp}/children").read_text().split():
        raw = Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
        env = dict(e.split(b"=", 1) for e in raw if b"=" in e)
        if b"BD_CONTROL_SOCKET" not in env:
            continue
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(1)
            s.connect(env[b"BD_CONTROL_SOCKET"])
            request = {"version": 1, "token": env[b"BD_CONTROL_TOKEN"].decode(), "action": {"kind": "snapshot"}}
            s.sendall(json.dumps(request).encode() + b"\n")
            state = json.loads(s.makefile("rb").readline())
            return state, [w for w in state["windows"] if w.get("committed_geometry")]
    return {}, []


def wait(count, label):
    for _ in range(100):
        try:
            state, found = windows()
            if state and len(found) == count:
                return state, found
        except (OSError, ValueError):
            pass
        time.sleep(0.1)
    raise SystemExit(f"FAIL {label}")


def key(*args):
    subprocess.run([target / "examples/overview-input", *map(str, args)], env=host, check=True, timeout=5)


def shot(name):
    time.sleep(0.4)
    path = logs / f"{name}.png"
    subprocess.run([target / "examples/private-capture", path], env=nested, check=True, timeout=8)
    return Image.open(path).convert("RGB")


def start(title, script):
    # Interactive bash gives the running command its own foreground group.
    return subprocess.Popen(
        [target / "bd-ember", "--title", title, "--", "/bin/bash", "--norc", "-ic", script],
        env=nested, stdout=subprocess.DEVNULL, stderr=(logs / "app.log").open("ab"))


long_path = "~/" + "/".join(f"a-long-directory-name-{n}" for n in range(9)) + "/bd-ember"
app = start(long_path, "printf 'file files file\\n'; sleep 50; true")
state, found = wait(1, "Ember window did not open")
time.sleep(0.8)
query = subprocess.Popen(
    ["busctl", "--address", os.environ["DBUS_SESSION_BUS_ADDRESS"], "call", "org.kde.KWin", "/KWin", "org.kde.KWin", "queryWindowInfo"],
    stdout=subprocess.PIPE)
time.sleep(0.3)
key("click", 720, 450)
info = query.communicate(timeout=3)[0].decode()
values = {n: float(re.search(rf'"{n}" d (-?[0-9.]+)', info)[1]) for n in ("x", "y", "height")}
offset = (values["x"], values["y"] + values["height"] - state["output_height"])
g = found[0]["committed_geometry"]


def click(x, y):
    key("click", g["x"] + x + offset[0], g["y"] + y + offset[1])


before = shot("long-path")
# Every leading action and trailing control paints even beside a long path.
for name, x in [("new tab", 24), ("split right", 60), ("split down", 96), ("find", 132), ("settings", 168),
                ("minimize", g["width"] - 96), ("maximize", g["width"] - 60), ("close", g["width"] - 24)]:
    icon = before.crop((g["x"] + x - 9, g["y"] + 11, g["x"] + x + 10, g["y"] + 31))
    colors = icon.getcolors(1000)
    assert len(colors) > 1, f"{name} icon missing"
print("PASS header keeps all actions and window controls beside a long path")

settings.write_text('{"theme": "dawn"}\n')
time.sleep(1)
themed = shot("live-theme")
spot = (g["x"] + 600, g["y"] + 400)
assert before.getpixel(spot) != themed.getpixel(spot), "Open terminal ignored the live theme"
print("PASS open terminal follows a live desktop theme change")

click(132, 21)
time.sleep(0.3)
key("files")
shot("find")
key("escape")

click(g["width"] - 24, 21)
shot("close-review")
wait(1, "Close ignored a running command")
assert app.poll() is None
key("escape")
click(g["width"] - 24, 21)
time.sleep(0.4)
app.terminate()
app.wait(timeout=5)
wait(0, "Terminated window remained")
print("PASS close asks while a command runs")

app = start("idle", "exec /bin/bash --norc")
wait(1, "Second window did not open")
time.sleep(0.8)
_, found = windows()
g = found[0]["committed_geometry"]
click(g["width"] - 24, 21)
wait(0, "Idle window did not close at once")
print("PASS idle window closes without a question")
