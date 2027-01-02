# Architecture

## How it decides

Once a second the app looks at the system and passes everything to one function, `evaluate` in `src/evaluator.rs`. That function has no access to the system itself, so every situation can be tested without a real PC. It answers three questions: may the screen turn off, may the PC sleep, and why not.

What it looks at, from the most to the least exact:

1. **Reports.** Connected tools say when they work, wait or are done.
2. **Agent sessions.** Claude Code, Codex, Gemini CLI and OpenCode write to a session file while they work. Only the time of the last change is read.
3. **Known programs** that are doing something, such as compilers, renderers, local models, backups and recorders.
4. **The whole PC:** processor, disk and network. A second counts as busy above the limit, and only enough busy seconds in a short window count as work.
5. **Screen and sound:** programs that ask for the screen, sound per program, microphone and camera, full screen and controllers.

The graphics card is shown but never counts, because drawing the desktop uses it too.

### Time limits

Signals that can go wrong end by themselves:

| Signal | Ends after |
|---|---|
| Music without a touch | 2 hours, then the question and the slow fade |
| Film without a touch | 4 hours, the same |
| A program keeps the screen on without a sound | 30 minutes |
| Full-screen app without a touch | 15 minutes |
| A report without news | 20 minutes, 2 hours for one long command |
| An agent that waits for an answer | 15 minutes after the last touch |

## Systems

| | Windows | Linux | macOS |
|---|---|---|---|
| Sleep | `SetSuspendState` | `systemctl suspend` | `pmset sleepnow` |
| Staying awake | `SetThreadExecutionState` | `systemd-inhibit` | `caffeinate` |
| Last touch | `GetLastInputInfo` | D-Bus, `xprintidle` | `ioreg` |
| Controllers | XInput | `/dev/input/js*` | |
| Who asks for the screen | `CallNtPowerInformation`, `powercfg /requests` as administrator | | `pmset -g assertions` |
| Who plays sound | Windows audio sessions on every output, media controls | `pactl` | `pmset -g assertions` |
| Sound down and up | per program | whole PC, `pactl` | whole PC, `osascript` |
| Screen off | `SC_MONITORPOWER`, `powercfg` | `xset dpms` | `pmset displaysleepnow` |
| Graphics card (only shown) | NVML | DRM sysfs | IOAccelerator |
| Start with the system | Task Scheduler or Startup | `~/.config/autostart` | `~/Library/LaunchAgents` |

## Code structure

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
│   ├── situations.rs          tests: situations from daily life, second by second
│   ├── signal.rs              tells a short burst from real work
│   ├── probes.rs              what the system is doing: sound, calls, processes, network
│   ├── jobs.rs                which programs do real work, agent sessions
│   ├── fade.rs                turning the sound down and back up
│   ├── pads.rs                game controllers
│   ├── agents.rs              connecting coding tools
│   ├── reports.rs             what agents report, and for how long it counts
│   ├── usage.rs               what programs used, hour by hour, and the insights
│   ├── story.rs               the timeline: what happened when, and why it slept
│   ├── power.rs               plug or battery, on all three systems
│   ├── checkup.rs             settings worth a second look, and the report to copy
│   ├── usb.rs                 "Restart USB", with the rules for what is never touched
│   ├── advisor.rs             which programs could be ignored
│   ├── display.rs             is the screen on, turning it off, the system's screen timer
│   ├── diag.rs                self-test
│   ├── watt_calc.rs           watts and currencies
│   ├── hardware.rs            finds the parts of the PC, the scans for Windows are in hardware/
│   ├── qr.rs                  QR codes
│   └── ui/                    the window: one file per page
├── assets/
│   ├── dashboard.html         remote dashboard (single static file)
│   ├── screenshots/*.png      pictures for the guides, taken by CI
│   └── ...                    app.ico, icon_32.png and other icons
├── docs/
│   └── *.md                   guides
├── packaging/                 .deb, macOS .app, systemd, launchd, winget, Scoop,
│                              Chocolatey, Homebrew and AUR manifests
├── wix/                       main.wxs and license.rtf for the MSI
└── .github/workflows/         ci.yml and release.yml
```

## Building from source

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

## Tests and releases

`ci.yml` runs the tests and a release build on Windows, Linux and macOS for every push and pull request to `main`. Started by hand, it also opens the app on every page and takes the pictures for the guides, and it plays a real sound to check that it goes down slowly and comes back with a touch.

Pushing a tag such as `v1.5.0` starts `release.yml`, which builds all files, writes `SHA256SUMS.txt` and publishes the release with the text of `RELEASE_NOTES.md`.

The version is in `Cargo.toml`, `wix/main.wxs`, `packaging/macos/Info.plist` and the manifests in `packaging/`.
