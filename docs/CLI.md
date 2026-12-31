# Command line and web API

## Commands

The app must be running, with or without a window.

```bash
agent-power-guard status                              # what is going on now
agent-power-guard lease 30 "Compiling LLVM"           # stay awake for 30 minutes
agent-power-guard release                             # end that early
agent-power-guard postpone 15                         # do not sleep for 15 minutes
agent-power-guard sleep                               # sleep now
agent-power-guard usb                                 # list what "Restart USB" would restart, changes nothing
agent-power-guard run -- <command>                    # stay awake until a command ends
agent-power-guard wol 00:11:22:33:44:55               # wake another PC
agent-power-guard wol 00:11:22:33:44:55 192.168.1.255 # the same, through one network
agent-power-guard relay 49282                         # pass wake-up packets on
agent-power-guard mcp                                 # MCP server for coding tools
```

### Stay awake for one command

```bash
agent-power-guard run -- cargo test --workspace
agent-power-guard run --max-mins 120 --reason "Nightly render" -- blender -b scene.blend -a
```

The PC stays awake until the command ends, also when it crashes. The exit code is passed on.

## Without a window

```bash
agent-power-guard daemon              # run in this terminal
agent-power-guard service install     # start with the system
agent-power-guard service status
agent-power-guard service uninstall
```

`service install` uses a scheduled task on Windows, systemd on Linux and launchd on macOS. Ready-made files are in [`packaging/`](../packaging/).

## Web API

The address is `http://127.0.0.1:49281`. Every `/api/*` request needs the key from `api_token.txt` ([where it is](INSTALLATION.md#where-data-is-stored)), either as `Authorization: Bearer <key>` or as `X-APG-Token: <key>`. A wrong key gets `401`, and more than 10 wrong keys in a minute get `429`.

| Endpoint | Method | Parameters | Description |
|---|---|---|---|
| `/` | GET | `#t=<token>` | Remote dashboard (token read from the URL fragment) |
| `/api/status` | GET | | Mode, countdown, reasons, live values and graphs |
| `/api/agent` | POST | `event=<what>&id=<session>&name=<tool>` | What a coding tool is doing, see [below](#reports-from-agents) |
| `/api/operational_mode` | POST | `mode=smart_guard\|guard_off\|best_performance&hours=N` | Switch top-level operational mode (`best_performance` is Always on, with optional hours) |
| `/api/media_prompt` | POST | `action=keep\|sleep` | Answer the question "Still there?" |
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

### Reports from agents

| `event` | Meaning | Counts for |
|---|---|---|
| `started` | working | 20 minutes, then it needs a new report |
| `tool` | one long command is running | 2 hours |
| `waiting` | waits for an answer | the time chosen under **Coding tools** |
| `background` | answered, but something is still running | 2 hours |
| `scheduled&secs=600` | goes on by itself in this many seconds, up to 1 hour | that time and 5 minutes |
| `finished` | done | ends at once |

Add `pid=<process number>` and the report also ends when that process is gone.

### Examples

```bash
TOKEN=$(cat ~/.config/agent-power-guard/api_token.txt)
curl -X POST -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:49281/api/lease?mins=45&reason=Build"
curl -H "Authorization: Bearer $TOKEN" http://127.0.0.1:49281/api/status
curl -X POST -H "Authorization: Bearer $TOKEN" http://127.0.0.1:49281/api/release
```

More examples, also for Python, are in [Coding tools and agents](agents.md#4-scripts-and-the-web-api).
