"""Opens the app on every page with made-up data and saves a picture of each one."""

import json
import os
import pathlib
import random
import shutil
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

APP = "target/debug/agent-power-guard"
OUT = pathlib.Path("preview")
DATA = pathlib.Path(tempfile.mkdtemp())
NOW = int(time.time())
OUT.mkdir(exist_ok=True)
random.seed(4)

reasons = [
    ("FFmpeg is working", "ffmpeg.exe", "Job running", "88% CPU"),
    ("Claude Code is working", "Claude Code", "Job running", "session active"),
    ("The processor is busy, mostly Wallpaper Engine", "wallpaper64.exe", "Processor busy", "22% CPU"),
    ("Something is using the network", "", "Network busy", "1.2 MB/s"),
]
with open(DATA / "block_history.jsonl", "w") as f:
    for i in range(40):
        text, process, how, value = random.choice(reasons)
        secs = random.randint(60, 5000)
        end = NOW - 86400 * 9 + i * 19000
        f.write(json.dumps({
            "start_epoch_secs": end - secs, "end_epoch_secs": end, "duration_secs": secs,
            "primary_blocker": text, "all_blockers": [text],
            "programs": [{"process": process, "how": how, "secs": secs, "value": value}] if process else [],
        }) + "\n")

energy = []
for i in range(40):
    sleep = i % 2 == 0
    secs = random.randint(1200, 26000) if sleep else random.randint(200, 3000)
    kwh = secs / 3600 * (0.147 if sleep else 0.05)
    energy.append({
        "id": i, "timestamp": NOW - 86400 * 12 + i * 26000, "event_type": "sleep" if sleep else "monitor_off",
        "start_time": "", "duration_secs": secs, "active_watts": 150.0, "idle_watts": 3.0,
        "watts_saved_avg": 147.0, "kwh_saved": kwh, "cost_saved": kwh * 0.15,
    })
(DATA / "energy_history.json").write_text(json.dumps(energy))
(pathlib.Path.home() / ".claude").mkdir(exist_ok=True)
(pathlib.Path.home() / ".cursor").mkdir(exist_ok=True)


def shoot(job):
    """Every picture gets its own screen, settings folder and port, so that they can run together."""
    number, (name, page, config, secs) = job
    home = pathlib.Path(tempfile.mkdtemp())
    folder = home / "agent-power-guard"
    shutil.copytree(DATA, folder)
    (folder / "config.json").write_text(json.dumps(config | {"web_server_port": 50000 + number}))
    env = os.environ | {"XDG_CONFIG_HOME": str(home), "DISPLAY": f":{50 + number}"}
    screen = subprocess.Popen(["Xvfb", env["DISPLAY"], "-screen", "0", "1120x1900x24"], stderr=subprocess.DEVNULL)
    time.sleep(1)
    with open(OUT / f"{name}.log", "w") as log:
        app = subprocess.Popen([APP, "--page", page], stdout=log, stderr=log, env=env)
        time.sleep(secs)
        picture = ["import", "-window", "root"]
        subprocess.run([*picture, "-crop", "1120x760+0+0", "+repage", str(OUT / f"{name}.png")], check=False, env=env)
        # Once more in a tall window, to see the whole page
        subprocess.run(["xdotool", "search", "--name", "Power Guard", "windowsize", "1120", "1900"], check=False, env=env)
        time.sleep(3)
        subprocess.run([*picture, str(OUT / f"{name}-full.png")], check=False, env=env)
        ended = app.poll()
        app.kill()
        app.wait()
    screen.kill()
    crash = folder / "crash.log"
    if crash.exists():
        return f"{name}: {crash.read_text()}"
    return None if ended is None else f"{name}: ended by itself with {ended}"


extra = {"ignored_apps": ["wallpaper64.exe"], "advisor": "claude_code"}
pages = ["dashboard", "history", "savings", "timing", "rules", "ignored", "tools", "remote", "alerts", "selftest", "app"]
jobs = [(p, p, {"dark_mode": True} | (extra if p == "ignored" else {}), 30 if p == "dashboard" else 12) for p in pages]
jobs += [(p + "-light", p, {"dark_mode": False}, 12) for p in ["dashboard", "history", "rules"]]
with ThreadPoolExecutor(4) as pool:
    problems = [p for p in pool.map(shoot, enumerate(jobs)) if p]
print("\n".join(problems) or "All pages opened.")
raise SystemExit(1 if problems else 0)
