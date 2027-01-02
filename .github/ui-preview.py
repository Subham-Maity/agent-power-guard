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

# The timeline: what the PC did in the last 300 days
def timeline():
    jobs = [
        ["Claude Code was working"], ["FFmpeg was working"], ["Chrome was downloading"],
        ["Claude Code was working", "Something was using the network"], ["VLC was showing a video"], ["Docker was working"],
    ]
    shares = {"here": {"chrome": 7, "code": 5, "claude": 4, "spotify": 1, "discord": 1}, "wait": {"chrome": 1.5, "explorer": 0.5}}
    mine = {"Claude": {"claude": 14, "code": 4, "node": 9}, "FFmpeg": {"ffmpeg": 62}, "Chrome": {"chrome": 6}, "VLC": {"vlc": 4}, "Docker": {"docker": 21, "node": 6}}
    lines = []

    def add(kind, start, secs, why=()):
        end = min(start + secs, NOW - 30)
        while start < end:
            stop = min(end, start - start % 900 + 900) if kind != "sleep" and start > NOW - 86400 * 31 else end
            part = {"k": kind, "a": start, "b": stop}
            if why:
                part["w"] = [[w, 0 if kind == "sleep" else int((stop - start) * (1 if i == 0 else 0.4))] for i, w in enumerate(why)]
            if kind != "sleep" and start > NOW - 86400 * 31:
                use = shares.get(kind) or mine[why[0].split()[0]]
                part["p"] = [[n, round(v * random.uniform(0.6, 1.4), 1), random.randint(1, 400)] for n, v in use.items()]
            if kind == "sleep":
                part["s"] = {
                    "idle": 183, "limit": 180, "cpu": 3.4, "disk_kbps": 42.0, "net_kbps": 11.0,
                    "before": [random.randint(35, 70) for _ in range(26)] + [6, 4, 3, 3], "woke": "keyboard, mouse or power button",
                }
            lines.append(part)
            start = stop
        return end

    def away(start, minutes, why, asleep):
        end = add("work", start, minutes * 60, why)
        if asleep:
            end = add("wait", end, 185)
            end = add("sleep", end, asleep * 60, ["Nobody was there and nothing was running"])
        lines.append({"k": "dark", "a": min(start + 300, end - 1), "b": end, "w": [["Nobody touched the PC for 5 min", 0]]})
        return end

    # Ends with a morning that always looks the same
    last = NOW - 9 * 3600
    at = NOW - 86400 * 300
    while at < last:
        hour = at // 3600 % 24
        if 1 <= hour < 7:
            at = away(at, random.randint(20, 110), random.choice(jobs), 60 * (8 - hour) + random.randint(0, 70))
            if random.random() < 0.15:
                at += 3600 * random.randint(2, 20)
            continue
        at = add("here", at, random.randint(30, 150) * 60)
        at = away(at, random.randint(5, 70), random.choice(jobs), random.choice([0, 25, 50, 120]))
    lines[:] = [p for p in lines if p["b"] <= last]
    at = add("here", last, 5400)
    at = away(at, 34, jobs[3], 48)
    at = add("here", at, 4800)
    at = away(at, 22, jobs[4], 0)
    at = add("here", at, 4200)
    at = away(at, 52, jobs[1], 65)
    add("here", at, 86400)
    lines.sort(key=lambda p: p["a"])
    return lines


(DATA / "timeline.jsonl").write_text("".join(json.dumps(p) + "\n" for p in timeline()))

# USB devices for "Restart USB"
USB = pathlib.Path(tempfile.mkdtemp())
for port, name, vendor, product, parts in [
    ("1-2", "", "048d", "5702", [("03", "00")]), ("1-3", "Wireless mouse", "046d", "c539", [("03", "02")]),
    ("1-4", "Mechanical keyboard", "3554", "fa09", [("03", "01")]), ("1-5", "HD webcam", "046d", "081b", [("0e", "00"), ("01", "00")]),
    ("1-6", "USB headset", "0d8c", "0005", [("01", "00")]), ("1-7", "Wi-Fi adapter", "2357", "012d", [("02", "00")]),
    ("1-8", "External drive", "1058", "25a2", [("08", "50")]),
]:
    for folder, files in [(port, {"product": name, "idVendor": vendor, "idProduct": product, "bDeviceClass": "00"})] + [
        (f"{port}:1.{i}", {"bInterfaceClass": kind, "bInterfaceProtocol": protocol}) for i, (kind, protocol) in enumerate(parts)
    ]:
        (USB / folder).mkdir()
        for file, text in files.items():
            (USB / folder / file).write_text(text + "\n")

(pathlib.Path.home() / ".claude").mkdir(exist_ok=True)
(pathlib.Path.home() / ".cursor").mkdir(exist_ok=True)


# Where things are in the tall window
USB_BUTTON = range(555, 640, 14)
HISTORY_CLICKS = [
    ("hour", 275, 105), ("week", 403, 105), ("month", 478, 105), ("year", 546, 105),
    ("day", 335, 105), ("yesterday", 278, 143), ("open", 565, 375),
]


CLICKS = {
    "checkup": ([(1008, 383)], {"battery_idle_threshold_secs": 180}),
    "checkup-timing": (
        [(878, 35), (878, 35)],
        {"battery_idle_threshold_secs": 180, "idle_threshold_secs": 180, "monitor_timeout_mins": 2, "active_mode": "Balanced"},
    ),
}


def calculator(env, folder, picture):
    """Copying and pasting in the watt calculator, as another program sees it."""
    def do(*args):
        subprocess.run(["xdotool", *map(str, args)], check=False, env=env)
        time.sleep(0.2)

    click = lambda x, y: do("mousemove", x, y, "click", 1)
    save = lambda what: subprocess.run([*picture, "-crop", "1120x760+0+0", "+repage", str(OUT / f"watts-{what}.png")], check=False, env=env)
    put = lambda text: subprocess.run(["xclip", "-selection", "clipboard"], input=text, text=True, env=env)
    get = lambda: subprocess.run(["xclip", "-selection", "clipboard", "-o"], capture_output=True, text=True, env=env, timeout=10).stdout

    def whole():
        time.sleep(0.5)
        text = get()
        return text.startswith("Estimate accurate") and "Reply ONLY" in text and text.endswith("}")

    def row(y):
        for x in range(520, 930, 40):
            click(x, y)

    do("search", "--name", "Power Guard", "windowfocus")
    click(998, 35)
    time.sleep(1)
    click(560, 332)
    time.sleep(12)
    save("found")
    # Left of everything else that can be scrolled
    do("mousemove", 173, 400, "click", "--repeat", 80, "--delay", 20, 5)
    time.sleep(1)
    save("end")
    # The heights depend on the fonts and on what was found, so a few are tried
    problems = []
    put("something else")
    for y in range(350, 510, 30):
        click(400, y)
        do("key", "ctrl+a")
        do("key", "ctrl+c")
        if whole():
            break
    else:
        problems.append(f"Ctrl+C copied only {get()[-60:]!r}")
    save("copied")
    put("something else")
    for y in range(255, 350, 14):
        row(y)
        if whole():
            break
    else:
        problems.append(f"the button copied only {get()[-60:]!r}")
    (OUT / "watts-prompt.txt").write_text(get())
    put('Here it is: {"active_watts": 77, "monitor_watts": 11, "sleep_watts": 2}')
    for y in (700, 680, 660):
        click(400, y)
        do("key", "ctrl+a")
        do("key", "ctrl+v")
    save("pasted")
    # So that only Ctrl+V can have brought it in
    put("something else")
    used = lambda: json.loads((folder / "config.json").read_text())["active_watts"]
    for y in range(540, 620, 14):
        for x in (780, 820, 860, 900):
            click(x, y)
        time.sleep(1.5)
        if used() == 77:
            break
    else:
        problems.append(f"the pasted answer was not used, still {used()}")
    save("applied")
    return "watts: " + ", ".join(problems) if problems else None


def ask(folder, port, path):
    key = (folder / "api_token.txt").read_text().strip()
    request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", headers={"X-APG-Token": key})
    if "?" in path:
        request.method = "POST"
    return json.loads(urllib.request.urlopen(request, timeout=10).read())


def shoot(job):
    """Every picture gets its own screen, settings folder and port, so that they can run together."""
    number, (name, page, config, secs, power) = job
    home = pathlib.Path(tempfile.mkdtemp())
    folder = home / "agent-power-guard"
    shutil.copytree(DATA, folder)
    (folder / "config.json").write_text(json.dumps({"run_at_startup": True} | config | {"web_server_port": 50000 + number}))
    env = os.environ | {"XDG_CONFIG_HOME": str(home), "DISPLAY": f":{50 + number}", "APG_USB_FOLDER": str(USB), "APG_POWER": power}
    tall = 3700 if page == "dashboard" else 2300 if page == "history" else 1900
    screen = subprocess.Popen(["Xvfb", env["DISPLAY"], "-screen", "0", f"1120x{tall}x24"], stderr=subprocess.DEVNULL)
    time.sleep(1)
    with open(OUT / f"{name}.log", "w") as log:
        app = subprocess.Popen([APP, "--page", page], stdout=log, stderr=log, env=env)
        if page in ("dashboard", "tools"):
            began = time.monotonic()
            while True:
                try:
                    ask(folder, 50000 + number, "/api/agent?event=tool&id=1&name=Claude%20Code")
                    break
                except OSError:
                    if time.monotonic() - began > 40:
                        return f"{name}: the app does not answer"
                    time.sleep(0.5)
            print(f"{name}: answered after {time.monotonic() - began:.1f} s", flush=True)
            time.sleep(5)
        time.sleep(secs)
        picture = ["import", "-window", "root"]
        subprocess.run([*picture, "-crop", "1120x760+0+0", "+repage", str(OUT / f"{name}.png")], check=False, env=env)
        if name == "watts":
            problem = calculator(env, folder, picture)
            app.kill()
            screen.kill()
            return problem
        # Once more in a tall window, to see the whole page
        subprocess.run(["xdotool", "search", "--name", "Power Guard", "windowsize", "1120", str(tall)], check=False, env=env)
        time.sleep(3)
        subprocess.run([*picture, str(OUT / f"{name}-full.png")], check=False, env=env)
        if page == "dashboard" and name != "checkup":
            # The insights of a week, with one program opened
            click = lambda x, y: subprocess.run(["xdotool", "mousemove", str(x), str(y), "click", "1"], check=False, env=env)
            # A reason more or less above moves the buttons by one row
            for y in range(1350, 1500, 18):
                click(335, y)
            time.sleep(3)
            click(400, 2695)
            time.sleep(3)
            subprocess.run([*picture, str(OUT / f"{name}-week.png")], check=False, env=env)
            for y in range(1350, 1500, 18):
                click(482, y)
            time.sleep(3)
            subprocess.run([*picture, str(OUT / f"{name}-year.png")], check=False, env=env)
            for y in USB_BUTTON:
                click(1010, y)
            time.sleep(2)
            subprocess.run([*picture, str(OUT / f"{name}-usb.png")], check=False, env=env)
        if page == "history":
            click = lambda x, y: subprocess.run(["xdotool", "mousemove", str(x), str(y), "click", "1"], check=False, env=env)
            for what, x, y in HISTORY_CLICKS:
                click(x, y)
                time.sleep(2)
                subprocess.run([*picture, str(OUT / f"{name}-{what}.png")], check=False, env=env)
        if name == "dashboard":
            # The same page on a phone
            key = (folder / "api_token.txt").read_text().strip()
            subprocess.run([
                "google-chrome", "--headless=new", "--no-sandbox", "--hide-scrollbars", "--force-dark-mode",
                "--window-size=500,1000", "--virtual-time-budget=6000", f"--screenshot={OUT / 'phone.png'}",
                f"http://127.0.0.1:{50000 + number}/#t={key}",
            ], check=False, env=env, timeout=60)
        if name in CLICKS:
            # The buttons really change the settings
            places, wanted = CLICKS[name]
            for x, y in places:
                subprocess.run(["xdotool", "mousemove", str(x), str(y), "click", "1"], check=False, env=env)
                time.sleep(2)
            subprocess.run([*picture, str(OUT / f"{name}-clicked.png")], check=False, env=env)
            now = json.loads((folder / "config.json").read_text())
            wrong = {key: now[key] for key, value in wanted.items() if now[key] != value}
            if wrong:
                return f"{name}: still {wrong}"
        ended = app.poll()
        app.kill()
        app.wait()
    screen.kill()
    if page == "dashboard" and '"at"' not in (folder / "usage_now.json").read_text():
        return f"{name}: nothing was recorded"
    if len((folder / "timeline.jsonl").read_text().splitlines()) < 1000:
        return f"{name}: the timeline got lost"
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
jobs = [
    (p, p, {"dark_mode": True} | (extra if p == "ignored" else {}), 30 if p == "dashboard" else 12, "battery 64" if p == "timing" else "plug 82")
    for p in pages
]
jobs += [(p + "-light", p, {"dark_mode": False}, 12, "battery 30") for p in ["dashboard", "history", "rules"]]
# Settings that need a second look
short = {"settings_version": 1, "battery_idle_threshold_secs": 60, "run_at_startup": False}
jobs += [
    ("checkup", "dashboard", short, 12, "battery 64"),
    ("watts", "savings", {"dark_mode": True}, 12, "plug 82"),
    ("checkup-timing", "timing", short | {"active_mode": "Custom", "idle_threshold_secs": 90, "monitor_timeout_mins": 5}, 12, "battery 64"),
]
with ThreadPoolExecutor(6) as pool:
    sound = pool.submit(fade)
    problems = [p for p in [*pool.map(shoot, enumerate(jobs)), sound.result()] if p]
print("\n".join(problems) or "All pages opened.")
raise SystemExit(1 if problems else 0)
