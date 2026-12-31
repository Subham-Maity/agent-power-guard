The app now understands what you and your agents are doing in many more situations, and it asks nicely before it stops your music.

### Music, films and games

- **"Still there?"** After 2 hours of music or 4 hours of film without a touch, a small window asks. The sound goes down slowly over 2 minutes, then the PC sleeps. Move the mouse, press a key or change the volume, and the sound is back as it was.
- **The question no longer disappears** the moment you touch the mouse. Touching the PC is the answer: it keeps playing, and **Sleep now** stays there for a few seconds.
- **Autoplay** no longer keeps the PC awake all night. A new song does not count as you.
- **Music in the background** lets the screen turn off. **Films** keep it on, also without sound and without administrator rights.
- **Paused players** stop counting after a minute, on Linux too.
- **Headsets, HDMI and second sound cards:** all sound outputs are checked, not only the main one.
- **Controllers** count as you, on Windows and Linux. A worn stick does not.
- **Full-screen apps** such as slides get 15 minutes before the screen turns off (Windows).
- **OBS and other recorders** keep the PC awake while they write their file, also when nothing moves.
- A program that forgets to let the screen go is ignored after 30 minutes.

### Coding agents

- **An agent that waits for you** sends you a message. The PC stays awake for 15 more minutes, or until you answer. You choose under **Coding tools**.
- **Background tasks** of Claude Code count until they are done, also after the answer.
- **One very long command** no longer runs out after 20 minutes.
- **Esc, the usage limit and a closed window** count as done at once.
- **An agent that goes on later** is waited for, if that is within the hour.

### Also

- **Self-test:** a result is only green if it was really measured. Otherwise it says so.
- **macOS:** the app could mistake its own request for a video and keep the screen on. Fixed. Music is noticed now.
- **New README and guides** with pictures of every page.

### After updating

Open **Coding tools** and click **Connect again** next to your tools once. The new reports start from the next session.

### Download

| System | File |
|---|---|
| Windows, installer | `AgentPowerGuard-windows-x64.msi` |
| Windows, without installing | `agent-power-guard-windows-x64.exe` |
| Debian, Ubuntu | `agent-power-guard_*_amd64.deb` |
| Other Linux | `agent-power-guard-linux-x86_64.tar.gz` |
| macOS | `AgentPowerGuard-macos-universal.zip` |

The files are not signed, so Windows may warn at the first start. Choose **More info**, then **Run anyway**. `SHA256SUMS.txt` has the checksums.
