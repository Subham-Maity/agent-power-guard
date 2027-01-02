# Installation

Get the files from the [latest release](https://github.com/Subham-Maity/agent-power-guard/releases/latest).

## Windows 10 and 11

Run `AgentPowerGuard-windows-x64.msi` and start **Agent Power Guard** from the Start menu. If you do not want to install anything, `agent-power-guard-windows-x64.exe` runs as it is.

Without any windows, for example for many PCs:

```powershell
msiexec /i AgentPowerGuard-windows-x64.msi /qn
```

## macOS

Unpack `AgentPowerGuard-macos-universal.zip` and move **Agent Power Guard** to your programs. It works on Apple Silicon and Intel, from macOS 11.

## Linux

Debian and Ubuntu:

```bash
sudo apt install ./agent-power-guard_*_amd64.deb
```

Everything else:

```bash
tar -xzf agent-power-guard-linux-x86_64.tar.gz
cd agent-power-guard
./agent-power-guard
```

On X11 install `xprintidle` too, so that the app knows when you were last there (`sudo apt install xprintidle`). `pactl`, which most desktops already have, tells it which program is playing.

## First start

The files are not signed with a paid certificate, so the system asks once:

- **Browser:** choose **Keep**, then **Keep anyway**.
- **Windows:** choose **More info**, then **Run anyway**.
- **macOS:** open **System Settings → Privacy & Security** and choose **Open Anyway**.

To check a download, compare it with `SHA256SUMS.txt`:

```powershell
Get-FileHash .\AgentPowerGuard-windows-x64.msi
```

```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
```

## Updating

Install the new version over the old one, or use **App and updates** in the app. Your settings stay. If **Coding tools** says **New version, connect once more**, click the button next to it.

## Package managers

Templates for winget, Scoop, Chocolatey, Homebrew and the AUR are in [`packaging/`](../packaging/). Put in the checksum of the release before you use one. With Rust installed you can also build it with one command:

```bash
cargo install --git https://github.com/Subham-Maity/agent-power-guard
```

## Where data is stored

| System | Folder |
|---|---|
| Windows | `%APPDATA%\AgentPowerGuard\` |
| Linux | `~/.config/agent-power-guard/` |
| macOS | `~/Library/Application Support/AgentPowerGuard/` |

| File | What is in it |
|---|---|
| `config.json` | Your settings |
| `api_token.txt` | The key for the phone and for scripts |
| `timeline.jsonl`, `timeline_now.json` | The timeline of the history |
| `block_history.jsonl` | What kept the PC awake, for the suggestions under Ignored programs |
| `energy_history.json` | Savings |
| `usage.jsonl`, `usage_now.json` | What programs used, for the insights |

## Troubleshooting

**The PC never sleeps.** Read the first sentence on the dashboard: it names the reason. Check that the mode is **Automatic**. If a program is named that should not count, press **Ignore** next to it. **History** shows what it was while you were away.

**It says that a program keeps the screen on.** Close open video pages first. Without administrator rights Windows does not say which program it is. Start the app once as administrator to see the name.

**A laptop sleeps too early.** On battery another time can apply. The dashboard shows a battery and names the time. Change it under **When to sleep**, or click **Reset to default** there.

**The screen goes dark before the time you set.** Another program or the maker of your laptop may switch it off. **History** says when it was not this app.

**The PC sleeps during a job.** Connect your coding tool, or add the program to **Also watch these** under **What keeps it awake**.

**A laptop sleeps when the lid is closed.** Windows decides that by itself. Change it under **Control Panel → Power Options → Choose what closing the lid does**.

**The virus scanner complains.** The app puts the PC to sleep, starts with the system and looks at running programs. That is normal for a power tool, but some scanners find it suspicious. The code is open, and the files are built by GitHub. You can add the install folder to the exceptions of your scanner.

**Still stuck?** Click **Copy a report** under **App and updates**, or run the **Self-test** and [open an issue](https://github.com/Subham-Maity/agent-power-guard/issues) with its report.
