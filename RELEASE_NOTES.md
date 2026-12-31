The screen now really turns off and the PC really sleeps, and the app has a new interface.

### Why it did not work before

- **Clicking Balanced changed nothing.** The app stayed in "Best Performance", which keeps everything on. Choosing a profile now always switches back to Automatic.
- **The graphics card blocked sleep nearly all the time.** Its use is never zero, because drawing the desktop needs it. It no longer counts and is only shown for information.
- **The app kept the screen on by itself.** A running job now keeps the PC awake but lets the screen turn off. The screen stays on only for videos, presentations and calls.
- **Balanced waited twice.** Now the screen turns off after 2 minutes and the PC sleeps after 3, counted from your last key press or mouse move.
- **Browsers and chat apps blocked sleep long after a video.** A program that asks for the screen but has been silent for a minute is ignored.
- **A short burst of work started the wait again.** Now it only pauses it.

### New

- **New interface** with a sidebar, a dashboard with live graphs, and one sentence that says what keeps the PC awake.
- **Coding tools.** One click connects Claude Code, Codex or Gemini CLI, so that they report when a task starts and ends. Antigravity, Cursor, Windsurf and VS Code connect through MCP. The app sees running work without this too.
- **Ignored programs.** Put a live wallpaper or any other program on the list and it never keeps the PC awake again.
- **Suggestions.** The app shows from its history which programs kept the PC awake. If you like, Claude Code or a model on your PC judges them and looks them up on the web. You always decide.
- **Known jobs are recognised by program**, such as compilers, renderers, local models, backups and downloads.
- New page for the phone, with the same names and graphs as the app.

### Good to know

- Your settings are kept. If the app was left in the old "Best Performance", it asks once whether to switch to **Automatic**.
- In Automatic the app sets the screen timer of the system to your profile, and puts the old value back when you exit or switch it off.
- Older savings can be too high, because time with the screen on was counted too. You can delete them under Savings.
- Not included yet: a local model that decides about sleep itself.

### Download

| System | File |
|---|---|
| Windows, installer | `AgentPowerGuard-windows-x64.msi` |
| Windows, without installing | `agent-power-guard-windows-x64.exe` |
| Debian, Ubuntu | `agent-power-guard_*_amd64.deb` |
| Other Linux | `agent-power-guard-linux-x86_64.tar.gz` |
| macOS | `AgentPowerGuard-macos-universal.zip` |

The files are not signed, so Windows may warn at the first start. Choose **More info**, then **Run anyway**. `SHA256SUMS.txt` has the checksums.
