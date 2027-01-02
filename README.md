<div align="center">

<img src="assets/icon_32.png" alt="Agent Power Guard logo" width="80" />

# Agent Power Guard

**Free, open-source app that puts your PC to sleep when the work is done, not when a timer says so.**

Start a long job, walk away, and stop thinking about it.<br/>
Runs on Windows, macOS and Linux. No account, no subscription, no Electron.

[![Release](https://img.shields.io/github/v/release/Subham-Maity/agent-power-guard?label=release&color=e2b05e)](https://github.com/Subham-Maity/agent-power-guard/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/Subham-Maity/agent-power-guard/ci.yml?label=build)](https://github.com/Subham-Maity/agent-power-guard/actions)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-informational)

[**Download**](#download) ·
[**Quick start**](#quick-start) ·
[**Features**](#features) ·
[**User guide**](GUIDE.md) ·
[**FAQ**](#faq)

<img src="assets/screenshots/dashboard.png" alt="Dashboard: one sentence says what keeps the PC awake, with modes, profiles and live graphs below" width="880" />

</div>

## What is Agent Power Guard?

A normal sleep timer only watches your mouse. It cuts off a build at 90%, and it lets the PC run all night after the build is done.

Agent Power Guard looks at what is really going on. While an AI agent is coding, a video is rendering or a file is downloading, the PC stays awake. When that ends and you are away, the screen turns off and the PC sleeps.

**Use it to:**

- Let Claude Code, Codex or Cursor work overnight and have the PC sleep the minute they finish
- Leave a build, a render, a backup or a model download running and go to bed
- Fall asleep to music without the PC playing until morning
- Watch a film without the screen going dark
- Cut the power bill of a PC that is on all day

> **Small by design.** One file of about 7 MB, about 30 MB of RAM and 0.2% of the processor. <sub>Measured on Windows 11 with the window open, version 1.4.0.</sub>

## What happens when…

| You | The screen | The PC |
|---|---|---|
| are using it | stays on | stays awake |
| left, and nothing is running | off after 2 minutes | sleeps after 3 minutes |
| left, and an agent or a job is working | off after 2 minutes | awake until it is done, then sleeps |
| watch a film or are in a call | stays on | stays awake |
| play with a controller | stays on | stays awake |
| listen to music and fell asleep | off after 2 minutes | asks after 2 hours, turns the sound down slowly, then sleeps |

These are the times of the **Balanced** profile. You can change all of them.

## Download

| System | Recommended | Other formats |
|---|---|---|
| **Windows 10 / 11** (x64) | `AgentPowerGuard-windows-x64.msi` | portable `.exe` |
| **macOS** (Apple Silicon and Intel) | `AgentPowerGuard-macos-universal.zip` | `.tar.gz` |
| **Linux** (x86_64) | `agent-power-guard_*_amd64.deb` | `.tar.gz` |

**[Get the latest release →](https://github.com/Subham-Maity/agent-power-guard/releases/latest)** Downloads are 3 to 7 MB.

Windows or macOS may ask for a confirmation the first time. [How to open it](docs/INSTALLATION.md#first-start).

## Quick start

1. **Install and open it.** It starts in **Automatic** with the **Balanced** profile, so it already works.
2. **Pick how long to wait.** Choose **Balanced**, **Work**, **Night** or **Away** on the dashboard.
3. **Connect your coding tool.** Open **Coding tools** and click **Connect** next to Claude Code, Codex, Gemini CLI, Cursor or another one.
4. **Close the window.** The app keeps working in the tray.

Want to see it before you trust it? Click **Try it: 15 seconds** under **When to sleep** and take your hands off.

## Features

### Knows when work is really done

- **Coding agents:** connected tools report by themselves when they start, finish, wait for you or leave something running in the background. For Claude Code, Codex and Gemini CLI this costs no tokens.
- **Builds, renders and models:** knows compilers, package managers, FFmpeg, Blender, Ollama, backups and many more. A program that is only open does not count.
- **Downloads and everything else:** a busy disk, network or processor counts too. Short bursts are ignored.
- **One clear sentence:** the dashboard always says what keeps the PC awake, with an **Ignore** button next to it.

<div align="center">
<img src="assets/screenshots/tools.png" alt="Coding tools page with a Connect button for each tool found on the PC" width="760" />
</div>

### Tells you when an agent needs you

- **A message on your phone** when an agent asks a question while you are away, through ntfy, Telegram, Discord, Slack or a webhook.
- **You choose how long to wait:** 15 minutes, some hours, or until you answered.

### Understands music, films and games

- **"Still there?"** After 2 hours of music or 4 hours of film without a touch, a small window asks. The sound goes down slowly over 2 minutes, then the PC sleeps.
- **One touch brings it back:** move the mouse, press a key or change the volume, and the sound is back as it was.
- **Music with the screen off:** songs keep playing while the screen rests.
- **Games and slides:** a controller counts as you (Windows and Linux), and full-screen apps get more time (Windows).
- **Recordings:** OBS and other recorders keep the PC awake while they write their file.

<div align="center">
<img src="assets/screenshots/still-there.png" alt="Small window: Spotify is still playing. Still there? With the buttons Keep playing and Sleep now" width="430" />
</div>

### Gives you control

- **Three modes:** Automatic, Always on (for as long as you like or for some hours) and Off.
- **Four profiles:** Balanced, Work, Night and Away, or your own times. Shorter times at night and on battery, if you like.
- **Plug or battery at a glance:** on every page and as a small sign on the tray icon, with the time that applies right now.
- **Ignored programs:** a live wallpaper never keeps the PC awake again. The app finds candidates in its own history.
- **Wake up at a set time** for a nightly job, and sleep again afterwards.

### Looks after its own settings

- **Worth checking:** the app tells you when a setting will surprise you, and one click puts it right.
- **Reset to default** for one value, one page or everything. Your ignored programs, connected tools and history stay.
- **Copy a report** and send it to a friend who helps you. It has no keys and no addresses.

<div align="center">
<img src="assets/screenshots/checkup.png" alt="Dashboard of a laptop on battery: a short sleep time is pointed out, with a button to change it" width="760" />
</div>

### Shows what your PC is really doing

- **Which programs use the most:** processor, memory, files and how long each one kept the PC awake.
- **From one day to a whole year:** charts by hour, day or month, and you can go back to earlier ones.
- **Time on for nothing:** see when the PC ran with nobody there and nothing to do.
- **Advice you can act on:** short sentences such as "FFmpeg kept the PC awake for 4 hours", with the button to change it next to them.

<div align="center">
<img src="assets/screenshots/insights.png" alt="Insights of a week: advice, when the PC was on and how busy it was" width="620" />
<br/>
<img src="assets/screenshots/programs.png" alt="Which programs used the most, with all numbers of one program" width="620" />
</div>

### Shows what you save

- **Electricity, money and CO₂** for every hour the screen was off and the PC slept, with your own price.

### Tells you why it slept

- **A timeline of your PC:** when you were there, what kept it awake, when the screen went off and when it slept. By hour, day, week, month or year.
- **The whole story, step by step:** "Claude Code worked for 34 minutes, then nothing was running, then the PC slept". Click any moment to see it.
- **What ran just before:** the busiest programs of the half hour before each sleep.

<div align="center">
<img src="assets/screenshots/history.png" alt="Timeline of a day: who was there, what kept the PC awake, when it slept and why" width="760" />
</div>

### Fixes what hangs after sleep

- **Restart USB:** case lights, a mouse, a headset or a camera that stopped reacting come back in seconds, without restarting the PC (Windows and Linux).
- **Safe by design:** you choose the devices, and drives and phones are never touched.

<div align="center">
<img src="assets/screenshots/usb.png" alt="Restart USB: a list of devices to restart, with the drive protected" width="620" />
</div>

### Works from the sofa

- **On your phone:** scan a code and see the same dashboard in the browser. Pause, sleep or keep awake from there.
- **From the terminal and scripts:** a command line, a web API and an MCP server are built in.
- **Wake-on-LAN:** turn a sleeping PC on from another one.

## Screenshots

| A month in the history | Savings |
|---|---|
| <img src="assets/screenshots/history-month.png" alt="Timeline of a month with one line per day" /> | <img src="assets/screenshots/savings.png" alt="Savings page: electricity, money and CO2 saved per day" /> |
| **Ignored programs** | **What keeps it awake** |
| <img src="assets/screenshots/ignored.png" alt="Ignored programs page with suggestions from the history" /> | <img src="assets/screenshots/rules.png" alt="Settings for jobs, downloads, calls, films and music" /> |
| **When to sleep** | **On the phone** |
| <img src="assets/screenshots/timing.png" alt="Times for screen off and sleep, at night and on battery" /> | <div align="center"><img src="assets/screenshots/phone.png" alt="The same dashboard in the browser of a phone" width="260" /></div> |

<sub>Screenshots show sample data.</sub>

## Command line

The same program works in a terminal:

```bash
agent-power-guard run -- npm run build     # stay awake until this command ends
agent-power-guard lease 60 "Nightly backup" # stay awake for 60 minutes
agent-power-guard status                   # what is going on right now
agent-power-guard sleep                    # sleep now
```

See the [command line and web API](docs/CLI.md) for everything else.

## FAQ

<details>
<summary><strong>Is it free?</strong></summary>

Yes. It is open source under the MIT License, with no paid plan and no account.
</details>

<details>
<summary><strong>Will it interrupt my agent or my build?</strong></summary>

It is made to avoid exactly that. A connected tool keeps the PC awake until it says that it is done. For commands of your own, put `agent-power-guard run --` in front, and the PC stays awake until the command ends.
</details>

<details>
<summary><strong>My agent asks for permission at night. What happens?</strong></summary>

You get a message, and the PC stays awake for 15 more minutes. If you answer from your phone, choose **Until I answer** under **Coding tools**.
</details>

<details>
<summary><strong>I listen to music for hours without touching the PC. Will it stop?</strong></summary>

After 2 hours it asks and turns the sound down slowly. Touch anything and it plays on for another 2 hours. You can choose a longer time, or **As long as it plays**, under **What keeps it awake**.
</details>

<details>
<summary><strong>How do I stop the PC from sleeping during a long task on Windows, macOS or Linux?</strong></summary>

Leave the app on **Automatic**. It sees the task and keeps the PC awake until it is over. **Always on** keeps everything on, no matter what.
</details>

<details>
<summary><strong>Does it send my data anywhere?</strong></summary>

There is no telemetry. It only talks to the message services you set up, to GitHub if you let it look for updates, and to the model you choose if you want suggestions for ignored programs.
</details>

<details>
<summary><strong>My RGB lights, mouse or headset hang after sleep. What can I do?</strong></summary>

Click **Restart USB** on the dashboard. It unplugs and plugs in the devices by software. For lights, open your lighting program afterwards and click **Apply** once.
</details>

<details>
<summary><strong>My laptop sleeps too soon. What can I do?</strong></summary>

Look at the sign at the bottom left: a plug or a battery. On battery another time can apply, and the dashboard names it. Change it under **When to sleep**, or click **Reset to default** there.
</details>

<details>
<summary><strong>The PC does not sleep. How do I find out why?</strong></summary>

Read the first sentence on the dashboard: it names the reason. **History** shows step by step what it was while you were away, and the **Self-test** checks your PC step by step. More in [troubleshooting](docs/INSTALLATION.md#troubleshooting).
</details>

## Documentation

| Guide | What it covers |
|---|---|
| [User guide](GUIDE.md) | Every page of the app, with pictures |
| [Coding tools and agents](docs/agents.md) | Connecting tools, MCP, scripts |
| [Installation](docs/INSTALLATION.md) | All systems, first start, where data is stored, troubleshooting |
| [Command line and web API](docs/CLI.md) | All commands and addresses, running without a window |
| [Wake from anywhere](docs/remote-wake.md) | Setting up Wake-on-LAN |
| [Architecture](docs/ARCHITECTURE.md) | How it decides, code structure, building from source |
| [Security](SECURITY.md) | How access is protected, reporting a problem |

## Contributing

Bug reports, ideas and pull requests are welcome. [Open an issue](https://github.com/Subham-Maity/agent-power-guard/issues), best with the report of the **Self-test**. If the app saves you a night of electricity, a star helps other people find it.

Agent Power Guard is written in Rust with [egui](https://github.com/emilk/egui). To build it yourself, see [building from source](docs/ARCHITECTURE.md#building-from-source).

## License

[MIT](LICENSE) © [Subham Maity](https://github.com/Subham-Maity)
