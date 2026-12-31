"""Opens the app on every page with made-up data and saves a picture of each one."""

import json
import os
import pathlib
import random
import subprocess
import time

APP = "target/debug/agent-power-guard"
OUT = pathlib.Path("preview")
CONFIG = pathlib.Path(os.environ.get("XDG_CONFIG_HOME", pathlib.Path.home() / ".config"))
DATA = CONFIG / "agent-power-guard"
NOW = int(time.time())
OUT.mkdir(exist_ok=True)
DATA.mkdir(parents=True, exist_ok=True)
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
        "watts_saved_avg": 147.0, "kwh_saved": kwh, "cost_saved": kwh * 9,
    })
(DATA / "energy_history.json").write_text(json.dumps(energy))
(pathlib.Path.home() / ".claude").mkdir(exist_ok=True)
(pathlib.Path.home() / ".cursor").mkdir(exist_ok=True)


def shoot(name, page, config, secs):
    (DATA / "config.json").write_text(json.dumps(config))
    with open(OUT / f"{name}.log", "w") as log:
        app = subprocess.Popen([APP, "--page", page], stdout=log, stderr=log)
        time.sleep(secs)
        subprocess.run(["import", "-window", "root", str(OUT / f"{name}.png")], check=False)
        print(name, "still running" if app.poll() is None else f"ended with {app.poll()}")
        app.kill()
        app.wait()


extra = {"ignored_apps": ["wallpaper64.exe"], "advisor": "claude_code"}
for page in ["dashboard", "history", "savings", "timing", "rules", "ignored", "tools", "remote", "alerts", "selftest", "app"]:
    shoot(page, page, {"dark_mode": True} | (extra if page == "ignored" else {}), 25 if page == "dashboard" else 6)
for page in ["dashboard", "history", "rules"]:
    shoot(page + "-light", page, {"dark_mode": False}, 12)
crash = DATA / "crash.log"
if crash.exists():
    print(crash.read_text())
    raise SystemExit(1)
