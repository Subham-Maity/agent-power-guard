"""Opens the app on every page with made-up data and saves a picture of each one.

Also plays a sound for a while and checks that it goes down slowly and comes back."""

import json
import os
import pathlib
import random
import shutil
import subprocess
import tempfile
import time
import urllib.request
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

# What programs used: name, percent of the processor, MB, MB read and written per hour
used = [
    ("chrome.exe", 5, 3400, 900), ("claude.exe", 4, 700, 300), ("code.exe", 3, 1500, 250), ("ffmpeg.exe", 9, 400, 5200),
    ("wallpaper64.exe", 3.5, 350, 60), ("spotify.exe", 0.7, 420, 90), ("discord.exe", 0.9, 600, 70), ("explorer.exe", 0.4, 180, 20),
    ("system", 0.8, 120, 400), ("onedrive.exe", 0.3, 160, 150), ("steam.exe", 0.6, 380, 110), ("docker.exe", 1.2, 900, 500),
]
with open(DATA / "usage.jsonl", "w") as f:
    for ago in range(24 * 300, 0, -1):
        at = NOW - NOW % 3600 - ago * 3600
        hour, day = at // 3600 % 24, at // 86400 % 7
        if hour in (3, 4, 5, 6, 7) or random.random() < 0.12:
            continue
        here = random.randint(1500, 3500) if hour >= 9 and (day not in (2, 3) or hour > 15) else random.randint(0, 300)
        work = random.randint(0, 3600 - here) if hour > 19 or hour < 3 else random.randint(0, (3600 - here) // 4)
        idle = random.randint(0, min(500, 3600 - here - work))
        on = here + work + idle
        if on < 60:
            continue
        busy = (0.5 + here / 3600 + work / 1800) * random.uniform(0.6, 1.4) * (1.6 if hour in (21, 22) else 1)
        programs = {
            name.removesuffix(".exe"): [
                cpu * busy * on * random.uniform(0.5, 1.5), mem * on * random.uniform(0.8, 1.2), data * random.uniform(0.2, 2), on,
                work if name in ("ffmpeg.exe", "claude.exe") and random.random() < 0.6 else 0,
            ]
            for name, cpu, mem, data in used if random.random() < 0.8
        }
        f.write(json.dumps({
            "at": at, "here": here, "work": work, "idle": idle, "dark": work * 0.8,
            "cpu": sum(p[0] for p in programs.values()), "mem": 52 * on * random.uniform(0.8, 1.2), "gpu": 9 * busy * on,
            "disk": random.randint(200, 9000), "net": random.randint(20, 2500), "p": programs,
        }) + "\n")

(pathlib.Path.home() / ".claude").mkdir(exist_ok=True)
(pathlib.Path.home() / ".cursor").mkdir(exist_ok=True)


def ask(folder, port, path):
    key = (folder / "api_token.txt").read_text().strip()
    request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", headers={"X-APG-Token": key})
    if "?" in path:
        request.method = "POST"
    return json.loads(urllib.request.urlopen(request, timeout=10).read())


def shoot(job):
    """Every picture gets its own screen, settings folder and port, so that they can run together."""
    number, (name, page, config, secs) = job
    home = pathlib.Path(tempfile.mkdtemp())
    folder = home / "agent-power-guard"
    shutil.copytree(DATA, folder)
    (folder / "config.json").write_text(json.dumps(config | {"web_server_port": 50000 + number}))
    env = os.environ | {"XDG_CONFIG_HOME": str(home), "DISPLAY": f":{50 + number}"}
    tall = 3400 if page == "dashboard" else 1900
    screen = subprocess.Popen(["Xvfb", env["DISPLAY"], "-screen", "0", f"1120x{tall}x24"], stderr=subprocess.DEVNULL)
    time.sleep(1)
    with open(OUT / f"{name}.log", "w") as log:
        app = subprocess.Popen([APP, "--page", page], stdout=log, stderr=log, env=env)
        if page in ("dashboard", "tools"):
            time.sleep(6)
            ask(folder, 50000 + number, "/api/agent?event=tool&id=1&name=Claude%20Code")
        time.sleep(secs)
        picture = ["import", "-window", "root"]
        subprocess.run([*picture, "-crop", "1120x760+0+0", "+repage", str(OUT / f"{name}.png")], check=False, env=env)
        # Once more in a tall window, to see the whole page
        subprocess.run(["xdotool", "search", "--name", "Power Guard", "windowsize", "1120", str(tall)], check=False, env=env)
        time.sleep(3)
        subprocess.run([*picture, str(OUT / f"{name}-full.png")], check=False, env=env)
        if page == "dashboard":
            # The insights of a week, with one program opened
            click = lambda x, y: subprocess.run(["xdotool", "mousemove", str(x), str(y), "click", "1"], check=False, env=env)
            # A reason more or less above moves the buttons by one row
            for y in (1275, 1311, 1347, 1383):
                click(335, y)
            time.sleep(3)
            click(400, 2600)
            time.sleep(3)
            subprocess.run([*picture, str(OUT / f"{name}-week.png")], check=False, env=env)
            for y in (1275, 1311, 1347, 1383):
                click(482, y)
            time.sleep(3)
            subprocess.run([*picture, str(OUT / f"{name}-year.png")], check=False, env=env)
        if name == "dashboard":
            # The same page on a phone
            key = (folder / "api_token.txt").read_text().strip()
            subprocess.run([
                "google-chrome", "--headless=new", "--no-sandbox", "--hide-scrollbars", "--force-dark-mode",
                "--window-size=500,1000", "--virtual-time-budget=6000", f"--screenshot={OUT / 'phone.png'}",
                f"http://127.0.0.1:{50000 + number}/#t={key}",
            ], check=False, env=env, timeout=60)
        ended = app.poll()
        app.kill()
        app.wait()
    screen.kill()
    if page == "dashboard" and '"at"' not in (folder / "usage_now.json").read_text():
        return f"{name}: nothing was recorded"
    crash = folder / "crash.log"
    if crash.exists():
        return f"{name}: {crash.read_text()}"
    return None if ended is None else f"{name}: ended by itself with {ended}"


def loudness():
    text = subprocess.run(["pactl", "get-sink-volume", "@DEFAULT_SINK@"], capture_output=True, text=True).stdout
    return int(text.split("%")[0].split()[-1])


def fade():
    """Music and nobody at the PC: it asks, the sound goes down, and one touch brings it back."""
    subprocess.run(["pulseaudio", "--start", "--exit-idle-time=-1"], check=True)
    subprocess.run(["pactl", "load-module", "module-null-sink", "sink_name=test"], check=True)
    subprocess.run(["pactl", "set-default-sink", "test"], check=True)
    subprocess.run(["pactl", "set-sink-volume", "@DEFAULT_SINK@", "80%"], check=True)
    # The app goes by the name of the program
    player = pathlib.Path(tempfile.mkdtemp()) / "spotify"
    shutil.copy(os.path.realpath(shutil.which("pacat")), player)
    music = subprocess.Popen([str(player), "--playback", "/dev/urandom"])

    home = pathlib.Path(tempfile.mkdtemp())
    folder = home / "agent-power-guard"
    shutil.copytree(DATA, folder)
    (folder / "config.json").write_text(json.dumps({"dark_mode": True, "music_limit_mins": 1, "web_server_port": 50100}))
    env = os.environ | {"XDG_CONFIG_HOME": str(home), "DISPLAY": ":90"}
    screen = subprocess.Popen(["Xvfb", ":90", "-screen", "0", "1120x760x24"], stderr=subprocess.DEVNULL)
    time.sleep(1)
    log = open(OUT / "fade.log", "w")
    app = subprocess.Popen([APP], stdout=log, stderr=log, env=env)
    seen = []
    try:
        for _ in range(110):
            time.sleep(1)
            if len(seen) < 5:
                seen.append(0)
                continue
            media = ask(folder, 50100, "/api/status")["media"]
            log.write(f"{media} volume {loudness()}\n")
            if media["prompt_active"] and loudness() <= 60:
                break
        else:
            return f"fade: the sound did not go down: {media}, volume {loudness()}"
        if media["app"] != "spotify":
            return f"fade: wrong program: {media}"
        subprocess.run(["import", "-window", "root", str(OUT / "still-there.png")], check=False, env=env)
        found = subprocess.run(["xdotool", "search", "--name", "Power Guard"], capture_output=True, text=True, env=env)
        for i, window in enumerate(found.stdout.split()):
            subprocess.run(["import", "-window", window, str(OUT / f"window-{i}.png")], check=False, env=env)
        subprocess.run(["xdotool", "mousemove", "500", "500"], check=False, env=env)
        time.sleep(7)
        media = ask(folder, 50100, "/api/status")["media"]
        if loudness() != 80 or not media["answered"]:
            return f"fade: the sound did not come back: {media}, volume {loudness()}"
        return None
    finally:
        app.kill()
        music.kill()
        screen.kill()


extra = {"ignored_apps": ["wallpaper64"], "advisor": "claude_code"}
pages = ["dashboard", "history", "savings", "timing", "rules", "ignored", "tools", "remote", "alerts", "selftest", "app"]
jobs = [(p, p, {"dark_mode": True} | (extra if p == "ignored" else {}), 30 if p == "dashboard" else 12) for p in pages]
jobs += [(p + "-light", p, {"dark_mode": False}, 12) for p in ["dashboard", "history", "rules"]]
with ThreadPoolExecutor(5) as pool:
    sound = pool.submit(fade)
    problems = [p for p in [*pool.map(shoot, enumerate(jobs)), sound.result()] if p]
print("\n".join(problems) or "All pages opened.")
raise SystemExit(1 if problems else 0)
