<div align="center">

<img src="assets/icon_32.png" alt="Agent Power Guard" width="72" height="72" />

# Agent Power Guard

### Your PC should sleep when the *work* is done, not when a timer says so.

**Turns the screen off and puts the PC to sleep when you have left _and_ nothing is running.**<br/>
Claude Code, Cursor, Ollama, long builds, renders and downloads: they all finish. Then your PC sleeps.

[![Release](https://img.shields.io/github/v/release/Subham-Maity/agent-power-guard?label=release&color=10b981)](https://github.com/Subham-Maity/agent-power-guard/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/Subham-Maity/agent-power-guard/ci.yml?label=build)](https://github.com/Subham-Maity/agent-power-guard/actions)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/built%20with-Rust-orange?logo=rust)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-informational)
![No Electron](https://img.shields.io/badge/Electron-none-lightgrey)

[**Download**](https://github.com/Subham-Maity/agent-power-guard/releases) ·
[**What it does**](#what-it-does) ·
[**Coding tools**](#coding-tools) ·
[**Ignored programs**](#ignored-programs) ·
[**Troubleshooting**](#troubleshooting)

<br/>

<img width="1120" alt="The dashboard: what keeps the PC awake, the modes and live graphs" src="assets/screenshot.png" />

</div>

---

## <img src="assets/icons/sparkles.svg" width="22" height="22" align="absmiddle" alt="" /> What it does

You start a long task and walk away. A normal sleep timer stops it halfway. "Never sleep" burns power all night after it is done. Agent Power Guard looks at what is really running and then decides:

| | The screen | The PC |
|---|---|---|
| You are using it | stays on | stays awake |
| You left, nothing is running | turns off after 2 minutes | sleeps after 3 minutes |
| You left, a job is running | turns off after 2 minutes | stays awake until the job ends |
| A film, a presentation or a call | stays on | stays awake |

These are the times of the **Balanced** profile. **Work** (5 and 10 minutes), **Night** (1 minute) and **Away** (30 seconds) are one click away, and you can set your own.

There are three modes:

- **Automatic** does what the table says.
- **Always on** keeps the screen and the PC on, for as long as you like or for some hours.
- **Off** leaves everything to the power settings of your system.

Choosing a profile always switches back to Automatic.

## <img src="assets/icons/brain.svg" width="22" height="22" align="absmiddle" alt="" /> How it knows that something is running

Every second it looks at:

1. **Your coding tools.** Connected tools report when a task starts and when it ends. This is the most exact way. See [Coding tools](#coding-tools).
2. **Agent sessions.** Claude Code, Codex, Gemini CLI and OpenCode write to a session file while they work. Only the time of the last change is read, never the content.
3. **Programs that work.** Compilers, package managers, renderers, local models, backups, downloads and your own list. A program that is only open does not count.
4. **The whole PC.** A busy processor, disk or network, for work that no other rule knows. A burst of a few seconds is ignored.
5. **Calls, recordings and video.** A program that asks to keep the screen on, but has been silent for a minute, is ignored. Browsers and chat apps often forget to take that request back.

**The graphics card never keeps the PC awake.** Its use is never really zero, because drawing the desktop needs it too. It is shown on the dashboard for information.

The dashboard always says in one sentence what keeps the PC awake, and has an **Ignore** button next to it.

## <img src="assets/icons/bot.svg" width="22" height="22" align="absmiddle" alt="" /> Coding tools

Open **Coding tools** in the app. It lists the tools it finds on your PC, and **Connect** sets one up:

| Tool | How it reports |
|---|---|
| Claude Code, Codex, Gemini CLI | By a hook that the tool runs itself. Costs no tokens and does not depend on the model. |
| Antigravity, Cursor, Windsurf, VS Code | Through MCP. The agent is asked to call `task_started` and `task_finished`, so it depends on the model. |

Connecting adds one entry to the tool's own settings file and keeps a copy of the old file next to it. **Disconnect** removes only that entry. Nothing is connected without your click, and the app also works without it.

For everything else, put the command behind `run`. The PC stays awake until it ends, also when it crashes:

```bash
agent-power-guard run -- npm run build
```

More in [docs/agents.md](docs/agents.md).

## <img src="assets/icons/pause.svg" width="22" height="22" align="absmiddle" alt="" /> Ignored programs

Some programs always do a little, like a live wallpaper. Put them on the list under **Ignored programs** and they never keep the PC awake again.

The app also looks through its own history and shows which programs kept the PC awake while you were away. If you like, a model judges them:

- **Claude Code**, if it is installed. It searches the web for programs it does not know and uses a little of your plan.
- **A model on your PC**, through Ollama or LM Studio. Only the program names are looked up on the web (DuckDuckGo and Wikipedia).

The model gets the measurements of each program and answers with a reason. It only suggests. You decide, and without a model you still see the measurements.

---

## <img src="assets/icons/package.svg" width="22" height="22" align="absmiddle" alt="" /> Installation

Every release on the [Releases page](https://github.com/Subham-Maity/agent-power-guard/releases) includes the files below plus a `SHA256SUMS.txt` for verification.

| Platform | File | Notes |
|---|---|---|
| Windows 10 / 11 (x64) | `AgentPowerGuard-windows-x64.msi` | Installer with Start Menu and Desktop shortcuts, installs to `C:\Program Files\AgentPowerGuard`. **Recommended.** |
| Windows 10 / 11 (x64) | `agent-power-guard-windows-x64.exe` | Portable single executable. |
| Linux (x86_64) | `agent-power-guard-linux-x86_64.tar.gz` | X11 and Wayland. Contains `agent-power-guard/` with the binary, `README.md` and `LICENSE`. |
| Linux (amd64) | `agent-power-guard_<version>_amd64.deb` | Debian/Ubuntu package with desktop entry, icon and systemd user unit. |
| macOS (Apple Silicon) | `agent-power-guard-macos-aarch64.tar.gz` | M1 and newer. |
| macOS (Intel) | `agent-power-guard-macos-x86_64.tar.gz` | |
| macOS (universal) | `AgentPowerGuard-macos-universal.zip` | `Agent Power Guard.app` bundle (arm64 + x86_64 via `lipo`). |

### Windows

Run the `.msi`, then start **Agent Power Guard** from the Start Menu. Silent install:

```powershell
msiexec /i AgentPowerGuard-windows-x64.msi /qn
```

> **Windows Defender / SmartScreen note:** Release binaries are currently unsigned. When downloading manually in Chrome/Edge, Windows Defender may warn before saving the `.exe` or `.msi` — click **`...` → Keep → Show more → Keep anyway**, and if Windows SmartScreen prompts on first launch, click **More info → Run anyway** (see [Troubleshooting](#troubleshooting) for antivirus folder exclusions).

The executable embeds an application manifest for standard-user execution (`ExecutionLevel::AsInvoker`). The GUI, CLI subcommands (`status`, `lease`, `wol`, `run`, `mcp`, `postpone`) and the background `daemon` all run **without UAC prompts**. `SeShutdownPrivilege` is acquired at runtime when an interactive session triggers sleep.

### Linux

```bash
tar -xzf agent-power-guard-linux-x86_64.tar.gz
cd agent-power-guard
./agent-power-guard
```

Input idle time is read through `xprintidle` under X11 (Wayland sessions query D-Bus first). The tray icon needs GTK 3 and AppIndicator libraries, which most desktop distributions already ship:

```bash
sudo apt install xprintidle   # Debian / Ubuntu
```

### macOS

```bash
tar -xzf agent-power-guard-macos-aarch64.tar.gz
./agent-power-guard
```

On first launch Gatekeeper may block the binary. Open **System Settings → Privacy & Security** and choose **Open Anyway**.

### From source

```bash
cargo install --git https://github.com/Subham-Maity/agent-power-guard
```

### Package managers

Manifests for winget, Scoop, Chocolatey, Homebrew and the AUR are maintained in [`packaging/`](packaging/). Their SHA-256 values are filled in per release, so use the GitHub Releases downloads above if a package manager has not caught up yet.

```bash
winget install SubhamMaity.AgentPowerGuard      # Windows (WinGet)
scoop install agent-power-guard                 # Windows (Scoop)
choco install agent-power-guard                 # Windows (Chocolatey)
brew install subham-maity/tap/agent-power-guard # macOS & Linux (Homebrew)
yay -S agent-power-guard-bin                    # Arch Linux (AUR)
```

### Verify a download

```bash
sha256sum -c SHA256SUMS.txt                       # Linux (shasum -a 256 -c on macOS)
Get-FileHash .\AgentPowerGuard-windows-x64.msi    # Windows (PowerShell)
```

Release binaries are not signed with a paid code-signing certificate (see [Troubleshooting](#troubleshooting)).

---

## <img src="assets/icons/smartphone.svg" width="22" height="22" align="absmiddle" alt="" /> Phone and web

The same controls work in a browser on this PC. After you allow other devices, scan the QR code with your phone. The page can also show your other PCs, and wake a sleeping one with Wake-on-LAN. See [docs/remote-wake.md](docs/remote-wake.md).

---

## <img src="assets/icons/leaf.svg" width="22" height="22" align="absmiddle" alt="" /> Savings

The app records how long the screen was really off and how long the PC slept, and works out the electricity, money and CO₂ from your watts and your price. **Work out my PC's watts** reads the parts of your PC and prepares a question for any AI chat, whose answer you paste back.

Versions before 1.4 also counted time in which the screen was really on. Old entries can therefore be too high. You can delete them under **Savings**.

---

## <img src="assets/icons/terminal.svg" width="22" height="22" align="absmiddle" alt="" /> CLI reference

```bash
agent-power-guard lease 30 "Compiling LLVM release"   # hold for 30 minutes
agent-power-guard release                             # release immediately
agent-power-guard status                              # formatted status summary from /api/status
agent-power-guard postpone 15                         # delay sleep by 15 minutes
agent-power-guard sleep                               # suspend now
agent-power-guard wol 00:11:22:33:44:55               # send Wake-on-LAN magic packet
agent-power-guard wol 00:11:22:33:44:55 192.168.1.255 # ... to a specific broadcast address
agent-power-guard daemon                              # headless watchdog (no GUI)
agent-power-guard service install                     # register background autostart service/task
agent-power-guard service uninstall                   # unregister background service
agent-power-guard service status                      # inspect background service status
agent-power-guard relay 49282                         # Wake-on-LAN micro-relay server
agent-power-guard mcp                                 # stdio MCP server
agent-power-guard run [--max-mins N] [--reason TEXT] -- <command>
```

`wol` accepts standard MAC formats (`00:11:22:33:44:55`, `00-11-22-33-44-55`, or `001122334455`) with an optional custom broadcast target (for example `192.168.1.255:9`).

---

## <img src="assets/icons/plug.svg" width="22" height="22" align="absmiddle" alt="" /> HTTP API

A local API is served on port `49281`. It answers only this PC until you allow other devices, and generates a random 256-bit token on first run.

**Authentication.** All `/api/*` endpoints require the token in `Authorization: Bearer <token>` or `X-APG-Token: <token>`. The CLI reads the token from `api_token.txt` (see [Configuration](#configuration-and-data-files)). Missing or invalid tokens return `401 Unauthorized`; IPs exceeding 10 failed attempts per minute return `429 Too Many Requests` (`Retry-After: 60`). Comparison is constant-time to prevent timing attacks. When LAN access is enabled, `/api/*` endpoints and `OPTIONS` preflights emit `Access-Control-Allow-Origin: *` for multi-machine fleet polling; otherwise cross-origin browser requests are rejected with `403`.

| Endpoint | Method | Parameters | Description |
|---|---|---|---|
| `/` | GET | `#t=<token>` | Remote dashboard (token read from the URL fragment) |
| `/api/status` | GET | | Mode, countdown, reasons, live values and graphs |
| `/api/agent` | POST | `event=started\|finished&id=<session>&name=<tool>` | A coding tool starts or finishes a task |
| `/api/operational_mode` | POST | `mode=smart_guard\|guard_off\|best_performance&hours=N` | Switch top-level operational mode (`best_performance` is Always on, with optional hours) |
| `/api/media_prompt` | POST | `action=keep\|sleep\|hide` | Respond to an active passive-media prompt |
| `/api/guide` | GET | | The texts of "How it works" |
| `/api/sleep` | POST | | Suspend immediately |
| `/api/postpone` | POST | `mins=15` | Postpone sleep |
| `/api/toggle_guard` | POST | | Toggle between Automatic and Off |
| `/api/lease` | POST | `mins=30&reason=Build&pid=1234` | Grant a sleep lease (optionally PID-bound with zombie detection) |
| `/api/release` | POST | | Clear all leases |
| `/api/mode` | POST | `name=balanced\|work\|night\|away` | Choose a profile and switch to Automatic |
| `/api/schedule/stay_awake` | POST | `mins=60` | Schedule a temporary keep-awake |
| `/api/wake_timer/add` | POST | `time=02:00&label=Backup` | Schedule an OS RTC / Task Scheduler wake timer |
| `/api/wake_timer/delete` | POST | `id=<timer_id>` | Delete a scheduled wake timer |
| `/api/history` | GET | | Recent block-reason history and wake records |
| `/api/history/clear` | POST | | Clear block-reason history |
| `/api/ignore/add` | POST | `process=<name>` | Never let this program keep the PC awake |
| `/api/ignore/remove` | POST | `process=<name>` | Take a program off that list |
| `/api/peers` | GET | | Configured fleet peers |
| `/api/peers/add` | POST | `name=&url=&token=&permission=&mac=` | Add or update a fleet peer |
| `/api/peers/remove` | POST | `id=<peer_id>` | Remove a fleet peer |
| `/api/wol` | POST | `mac=&bcast=` | Broadcast a Wake-on-LAN magic packet |
| `/api/notify/test` | POST | | Send a test notification on all configured channels |
| `/api/energy/clear` | POST | | Clear energy history |

**curl**

```bash
TOKEN=$(cat ~/.config/agent-power-guard/api_token.txt)
curl -X POST -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:49281/api/lease?mins=45&reason=Build"
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:49281/api/status
curl -X POST -H "Authorization: Bearer $TOKEN" http://127.0.0.1:49281/api/release
```

**Python** (Windows uses `%APPDATA%`; elsewhere `~/.config`)

```python
import os
import urllib.request
from pathlib import Path

appdata = os.environ.get("APPDATA")
token_path = (
    Path(appdata) / "AgentPowerGuard" / "api_token.txt"
    if appdata
    else Path.home() / ".config" / "agent-power-guard" / "api_token.txt"
)
token = token_path.read_text().strip()

base = "http://127.0.0.1:49281"
headers = {"Authorization": f"Bearer {token}"}

req = urllib.request.Request(f"{base}/api/lease?mins=45&reason=PyTorch+Training", data=b"", headers=headers)
urllib.request.urlopen(req)

# ... run long job ...

req = urllib.request.Request(f"{base}/api/release", data=b"", headers=headers)
urllib.request.urlopen(req)
```

---

## <img src="assets/icons/puzzle.svg" width="22" height="22" align="absmiddle" alt="" /> Background service and packaging

### Headless service and UI split

```bash
agent-power-guard daemon              # run the watchdog without the GUI
agent-power-guard service install     # Windows Scheduled Task / Linux systemd / macOS launchd
agent-power-guard service uninstall
agent-power-guard service status
```

In service mode, closing the GUI does not stop the watchdog; protection persists across logoff and window close.

### Linux and Wayland

- Idle detection queries `org.freedesktop.ScreenSaver` over D-Bus and `systemd-logind` session hints on GNOME, KDE Plasma and wlroots, falling back to `xprintidle` under X11.
- Systemd user unit: `packaging/systemd/agent-power-guard.service`. It runs `/usr/bin/agent-power-guard daemon` for `.deb` installs; for a standalone binary in `~/.local/bin`, switch `ExecStart` to `%h/.local/bin/agent-power-guard daemon`. Enable with `systemctl --user enable --now agent-power-guard`.
- `packaging/build-deb.sh` builds the `.deb` (binary, XDG desktop entry, 32x32 icon, systemd unit).

### macOS

- `packaging/launchd/com.agentpowerguard.watchdog.plist` runs `/usr/local/bin/agent-power-guard daemon` at load with `KeepAlive`; install the binary there first. Logs go to `/tmp/agent-power-guard.stdout.log` and `.stderr.log`.
- `packaging/build-macos-app.sh` bundles `Agent Power Guard.app` (minimum macOS 11.0) and creates a universal binary with `lipo` when both architecture builds exist.

---

## <img src="assets/icons/database.svg" width="22" height="22" align="absmiddle" alt="" /> Configuration and data files

Agent Power Guard needs **zero mandatory environment variables**. Everything is saved to `config.json`.

| File | Purpose | Windows | Linux | macOS |
|---|---|---|---|---|
| `config.json` | Watchdog thresholds, profiles and settings | `%APPDATA%\AgentPowerGuard\` | `~/.config/agent-power-guard/` | `~/Library/Application Support/AgentPowerGuard/` |
| `api_token.txt` | 256-bit API auth token (0600 on Unix) | `%APPDATA%\AgentPowerGuard\` | `~/.config/agent-power-guard/` | `~/Library/Application Support/AgentPowerGuard/` |
| `energy_history.json` | Energy tracking data | `%APPDATA%\AgentPowerGuard\` | `~/.config/agent-power-guard/` | `~/Library/Application Support/AgentPowerGuard/` |
| `block_history.jsonl` | Block-reason history (JSON Lines) | `%APPDATA%\AgentPowerGuard\` | `~/.config/agent-power-guard/` | `~/Library/Application Support/AgentPowerGuard/` |

| Network item | Value |
|---|---|
| HTTP API and dashboard port | `49281` |
| Who may connect | Only this PC. Other devices get `403` until you allow them under **Phone and web** |
| Wake relay port | passed as an argument (`agent-power-guard relay 49282` in the examples) |
| Wake-on-LAN default | broadcast `255.255.255.255`, UDP port `9` |

---

## <img src="assets/icons/monitor.svg" width="22" height="22" align="absmiddle" alt="" /> Platform support

| Capability | Windows | Linux | macOS |
|---|---|---|---|
| System sleep | `SetSuspendState` (never disables wake events) | `systemctl suspend` | `pmset sleepnow` |
| Staying awake | Dedicated thread, `SetThreadExecutionState` | `systemd-inhibit` | `caffeinate` |
| Input idle | `GetLastInputInfo` | `xprintidle` / X11, Wayland D-Bus | `ioreg` (`HIDIdleTime`) |
| Wake classification | `PowerRegisterSuspendResumeNotification` | Resume wall-clock jump + idle heuristic | Resume wall-clock jump + idle heuristic |
| Display timeout | `powercfg` + `SendMessageTimeoutW` (`SC_MONITORPOWER`) + HDMI speaker check | `xset dpms` / Wayland DBus | `pmset displaysleep` |
| Graphics card (information only) | Multi-adapter NVML (`nvml.dll` + board power) | DRM sysfs | IOAccelerator |
| Audio / media / meeting | CoreAudio render and capture RMS, WinRT SMTC, `ConsentStore` | PulseAudio / PipeWire | CoreAudio |
| Network filtering | `GetIpForwardTable2` + `GetAdaptersAddresses` (default route) | `sysinfo` filtered NICs | `sysinfo` filtered NICs |
| Autostart | Task Scheduler / Startup | `~/.config/autostart` | `~/Library/LaunchAgents` |

---

## <img src="assets/icons/folder.svg" width="22" height="22" align="absmiddle" alt="" /> Project structure

```
.
├── Cargo.toml                 package manifest (binary: src/app.rs)
├── build.rs                   Windows manifest (AsInvoker) and icon resources
├── build-msi.ps1              builds the Windows MSI with WiX v3.14
├── generate-icon.ps1          regenerates assets\app.ico (Windows PowerShell, System.Drawing)
├── src/
│   ├── app.rs                 start, settings, web server, command line, watchdog loop
│   ├── evaluator.rs           the decision: screen off, sleep or stay awake (pure, with tests)
│   ├── intent.rs              modes, reasons and the texts of the guide
│   ├── signal.rs              tells a short burst from real work
│   ├── probes.rs              what the system is doing: sound, calls, processes, network
│   ├── jobs.rs                which programs do real work, agent sessions
│   ├── agents.rs              connecting coding tools
│   ├── advisor.rs             which programs could be ignored
│   ├── display.rs             is the screen on, turning it off, the system's screen timer
│   ├── diag.rs                self-test
│   ├── watt_calc.rs           watts and currencies
│   ├── qr.rs                  QR codes
│   └── ui/                    the window: one file per page
├── assets/
│   ├── dashboard.html         remote dashboard (single static file)
│   ├── icons/*.svg            README SVG icons
│   └── ...                    app.ico, icon_32.png and other icons
├── docs/
│   ├── agents.md              agent integration guide
│   └── remote-wake.md         Wake-on-LAN guide
├── packaging/                 .deb, macOS .app, systemd, launchd, winget, Scoop,
│                              Chocolatey, Homebrew and AUR manifests
├── wix/                       main.wxs and license.rtf for the MSI
└── .github/workflows/         ci.yml and release.yml
```

---

## <img src="assets/icons/hammer.svg" width="22" height="22" align="absmiddle" alt="" /> Building from source

Requires a stable Rust toolchain at or above the `rust-version` declared in `Cargo.toml` (currently 1.95).

```bash
git clone https://github.com/Subham-Maity/agent-power-guard.git
cd agent-power-guard
cargo build --release
```

On Linux, install the build dependencies first:

```bash
sudo apt install -y pkg-config libx11-dev libxext-dev libxrandr-dev libxinerama-dev \
  libxcursor-dev libxi-dev libgl1-mesa-dev libglu1-mesa-dev libxss-dev libxkbcommon-dev \
  libwayland-dev xprintidle libgtk-3-dev libayatana-appindicator3-dev
```

Packaging (run after `cargo build --release`):

```powershell
# Windows MSI: requires WiX Toolset v3.14 at C:\Program Files (x86)\WiX Toolset v3.14\bin
.\build-msi.ps1          # writes target\installer\AgentPowerGuard-<version>-x64.msi
```

```bash
mkdir -p dist
bash packaging/build-deb.sh          # Linux: dist/agent-power-guard_<version>_amd64.deb (needs dpkg-deb)
bash packaging/build-macos-app.sh    # macOS: dist/AgentPowerGuard-macos-universal.zip (uses lipo)
```

---

## <img src="assets/icons/flask.svg" width="22" height="22" align="absmiddle" alt="" /> Development, CI and releases

CI (`.github/workflows/ci.yml`) runs the tests and a release build on Windows, Linux and macOS for every push and pull request to `main`. Started by hand, it also opens the app on every page and saves pictures of them, so that a change to the window can be looked at without building it.

**Releases.** Pushing a tag matching `v*`, or running the workflow manually with `tag_name`, triggers `.github/workflows/release.yml`. It builds the Windows MSI and portable EXE, the Linux `.tar.gz` and `.deb`, and the macOS `aarch64` and `x86_64` archives plus the universal `.app` zip. It then generates `SHA256SUMS.txt` and publishes a GitHub Release. A code-signing step exists as a placeholder and does not sign anything yet.

<details>
<summary><b>Version bump checklist (for maintainers)</b></summary>

<br/>

The version is in `Cargo.toml`, `wix/main.wxs` (`Version="x.y.z.0"`), `packaging/macos/Info.plist`, and the winget, Scoop, Chocolatey, Homebrew and AUR manifests. The text of the release is in `RELEASE_NOTES.md`. Package-manager manifests also need real SHA-256 values after release checksums are published.

</details>

---

## <img src="assets/icons/lock.svg" width="22" height="22" align="absmiddle" alt="" /> Security

- The port is open on all network addresses, but every request from another device is refused with `403` until you allow it under **Phone and web**. After that the page is reachable in your network over plain HTTP; use a VPN or Tailscale Serve for access outside your LAN.
- Every `/api/*` request needs the 256-bit token. Treat `api_token.txt`, the pairing URL and the QR code as credentials: they grant control over sleep, leases and power modes.
- `Host` validation protects against DNS rebinding, and cross-origin browser requests are rejected with `403` when LAN access is off (LAN mode permits authenticated fleet polling via CORS).
- The dashboard keeps the token (and, if the peers API is unavailable, fleet peer tokens) in browser `localStorage`. Pair only browsers you trust.
- On Windows the application embeds an `AsInvoker` manifest, so the GUI, CLI and background daemon launch without UAC prompts. Suspend (`SetSuspendState`) requests `SeShutdownPrivilege` as a standard user when local policy allows; `powercfg /requests` probing degrades to a **Probe Unavailable** badge when unprivileged.
- **No telemetry.** Outbound requests go only to the notification services you set up, to GitHub for updates if you allow it, and to the model you choose for suggestions.
- Release binaries are not signed with a paid code-signing certificate.

---

## <img src="assets/icons/stethoscope.svg" width="22" height="22" align="absmiddle" alt="" /> Troubleshooting

**The PC never sleeps.** Look at the first sentence on the dashboard: it names the reason. Check that the mode is **Automatic**. If a program is named that should not count, press **Ignore** next to it. **History** shows what kept the PC awake while you were away. The **Self-test** checks all steps on your PC and writes a report.

**The PC sleeps too early.** Connect your coding tool, or put the program on "Also watch these" under **What keeps it awake**.

**Antivirus flags or removes the executable.** The app suspends the machine, acquires `SeShutdownPrivilege`, writes a startup entry and polls hardware and registry state. Those are legitimate for a power tool but look similar to suspicious behaviour to heuristic scanners, and the binary is not signed with a paid code-signing certificate. The project is open source and makes no network calls other than those you configure.

> [!NOTE]
> **Windows Defender SmartScreen & Browser Warning:** Because Agent Power Guard is a free open-source tool without an expensive commercial EV certificate, Windows Defender SmartScreen or your browser may say *"Windows protected your PC"* or flag the downloaded `.exe` / `.msi`. Click **"More info"** and choose **"Run anyway"** (or in your browser download bar, select **"Keep anyway"**). All binaries are compiled transparently from public source code on GitHub Actions.

To add an exclusion for the install folder:

- **Microsoft Defender:**
  1. Open **Windows Security → Virus & threat protection → Manage settings**.
  2. Under **Exclusions**, choose **Add or remove exclusions** and add `C:\Program Files\AgentPowerGuard`.
- **Bitdefender Total Security:**
  1. Open Bitdefender → **Protection** tab.
  2. Under **Antivirus**, open **Settings** → **Manage exceptions** → **Add an Exception** → add `C:\Program Files\AgentPowerGuard` (check *On-access*, *On-demand*, *Embedded scripts*).
  3. Under **Advanced Threat Defense**, open **Settings** → **Manage exceptions** → add the same folder (check *Advanced Threat Defense*).
  4. If files were quarantined, go to **Protection** → **Antivirus** → **Quarantine** / **Notifications** and choose **Restore**.

**Linux: idle time is never detected.** Install `xprintidle` (X11). On Wayland the app uses D-Bus and `systemd-logind` hints first.

**Linux: no tray icon.** Install GTK 3 and the AppIndicator libraries (`libgtk-3-dev` and `libayatana-appindicator3-dev` for building; the runtime equivalents otherwise).

**macOS: binary blocked on first launch.** Open **System Settings → Privacy & Security** and choose **Open Anyway**.

**Wake-on-LAN doesn't work.** Check that it is enabled in both the BIOS/UEFI and the adapter properties, that Windows Fast Startup is disabled, and that the PC is on Ethernet rather than Wi-Fi. See [`docs/remote-wake.md`](docs/remote-wake.md).

**The web page asks for a key.** Open it with the link or the QR code under **Phone and web**, or paste the key from there.

---

## <img src="assets/icons/handshake.svg" width="22" height="22" align="absmiddle" alt="" /> Contributing

Bug reports, ideas and pull requests are very welcome.

1. Fork the repository.
2. Create a branch: `git checkout -b feat/my-feature`.
3. Commit your changes: `git commit -m "feat: add my feature"`.
4. Push the branch and open a pull request.

CI builds every pull request on Windows (x64), Linux (x86_64) and macOS (Apple Silicon).

**Good first contributions:** rules for more programs in `jobs.rs`, more coding tools in `agents.rs`, Linux and macOS probe improvements, translations of the in-app guide, and packaging manifests.

---

## <img src="assets/icons/file-text.svg" width="22" height="22" align="absmiddle" alt="" /> License

Released under the [MIT License](LICENSE).

---

<div align="center">

### If Agent Power Guard saved you a night of lost work or a month of wasted electricity,<br/>**please consider giving it a <img src="assets/icons/star.svg" width="18" height="18" align="absmiddle" alt="" /> star**. It is the best way to help other developers discover it.

[<img src="assets/icons/star.svg" width="15" height="15" align="absmiddle" alt="" /> **Star on GitHub**](https://github.com/Subham-Maity/agent-power-guard) ·
[<img src="assets/icons/download.svg" width="15" height="15" align="absmiddle" alt="" /> **Download**](https://github.com/Subham-Maity/agent-power-guard/releases) ·
[<img src="assets/icons/bug.svg" width="15" height="15" align="absmiddle" alt="" /> **Report an issue**](https://github.com/Subham-Maity/agent-power-guard/issues)

<sub>Built with Rust <img src="assets/icons/cog.svg" width="13" height="13" align="absmiddle" alt="" /> by <a href="https://github.com/Subham-Maity">Subham Maity</a>. Native, tiny and fast.</sub>

</div>
