The PC no longer goes dark or back to sleep right after you wake it up. You see at a glance whether it runs on battery or on the charger, and the app tells you when a setting does not fit.

### Fixed: waking up

- **Woken up, and asleep again at once.** When the charger was pulled out during sleep, or the system reported it wrongly, the waiting time was already over on waking up. Now it always begins again.
- **Black screen two seconds after waking up.** The time asleep counted as "nobody touched the PC". Now it counts from the moment you woke it up.
- **Asleep after one minute on battery.** That was the old default. It is now 3 minutes, like with the charger. If you chose your own time, it stays.
- **Charging, but treated as on battery.** Some laptops answer "unknown" for a moment, and on Linux the battery of a wireless mouse was mixed up with the one of the PC. Now only a clear answer that lasts 10 seconds counts.
- **Pulling the plug** always leaves you the warning time before the PC sleeps.
- **Almost empty battery:** the PC no longer sleeps while you are using it, so you can still save your work.

### New: plug or battery

- **A plug or a battery with its charge** on every page, and as a small sign on the tray icon. Point at it to see why.
- **The times you see are the real ones,** with the reason: "sleep after 1 minute (shorter on battery)".
- **The history remembers it too,** so you can see later that the PC slept sooner because of the battery.

### New: settings that look after themselves

- **Worth checking:** if something will surprise you, such as sleeping after only 15 seconds, the dashboard says so. One click puts it right.
- **Reset to default** for a page or for everything. Your ignored programs, connected tools, notifications and history stay.
- **A small arrow** next to each changed value brings back that one.
- **Try it: 15 seconds** now works one time. Your own times come back by themselves.
- **Copy a report** under **App and updates**: your settings and the last 24 hours, to send to someone who helps you. Without keys or addresses.
- **Copy as table** and **Copy as JSON** in the history now copy the timeline you are looking at.

### Download

| System | File |
|---|---|
| Windows, installer | `AgentPowerGuard-windows-x64.msi` |
| Windows, without installing | `agent-power-guard-windows-x64.exe` |
| Debian, Ubuntu | `agent-power-guard_*_amd64.deb` |
| Other Linux | `agent-power-guard-linux-x86_64.tar.gz` |
| macOS | `AgentPowerGuard-macos-universal.zip` |

The files are not signed, so Windows may warn at the first start. Choose **More info**, then **Run anyway**. `SHA256SUMS.txt` has the checksums.
