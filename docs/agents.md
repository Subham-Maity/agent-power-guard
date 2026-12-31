# Coding tools and agents

The PC stays awake while an agent works and sleeps when it is done. There are four ways to tell the app about a task. You need only one.

| Way | Good for |
|---|---|
| 1. **Connect** in the app | Claude Code, Codex, Gemini CLI, Antigravity, Cursor, Windsurf, VS Code |
| 2. MCP by hand | any other tool that speaks MCP |
| 3. `agent-power-guard run` | any command |
| 4. Commands and web API | your own scripts |

Without any of them the app still notices most work: it recognises running programs and sees when Claude Code, Codex, Gemini CLI or OpenCode write to their session files.

---

## 1. Connect in the app

Open **Coding tools** and press **Connect** next to a tool.

- **Claude Code, Codex and Gemini CLI** get a hook. The tool itself runs `agent-power-guard hook "<name>"` when you send a prompt and when the answer is done. This costs no tokens and does not depend on the model. Codex asks once whether it may run the hook: type `/hooks` and allow it.
- **Antigravity, Cursor, Windsurf and VS Code** get an MCP server. The agent is asked to report the start and the end of a task.

The app adds one entry to the settings file of the tool and saves the old file next to it as `<file>.before-power-guard`. **Disconnect** removes only this entry.

If a tool crashes and never reports the end, its report runs out by itself.

---

## 2. MCP by hand

```json
{
  "mcpServers": {
    "agent-power-guard": {
      "command": "agent-power-guard",
      "args": ["mcp"]
    }
  }
}
```

On Windows use the full path, for example `C:\\Program Files\\AgentPowerGuard\\agent-power-guard.exe`.

| Tool | What it does |
|---|---|
| `task_started` | The PC stays awake until the task is finished |
| `task_finished` | The task is done |
| `keep_awake(minutes, reason)` | Stay awake for some minutes |
| `release()` | End that early |
| `postpone(minutes)` | Do not sleep for some minutes |
| `status()` | What the app is doing now |

---

## 3. A command that keeps the PC awake

The simplest and most resilient way to run any agent or long task:

```bash
# Wrap Claude Code
agent-power-guard run -- claude

# Wrap with custom reason and max safety timeout (e.g. 2 hours)
agent-power-guard run --max-mins 120 --reason "Refactoring auth system" -- claude

# Wrap long build or test suites
agent-power-guard run -- cargo test --workspace

# Wrap Python training / inference
agent-power-guard run --reason "LoRA fine-tuning" -- python train.py
```

### Key Advantages
- **PID-Bound Auto-Release:** Automatically acquires a lease tied to the spawned child's Process ID.
- **Crash-Proof:** If the agent exits, panics, or crashes, the watchdog detects the dead PID within 1–2 seconds and immediately releases the lease.
- **Ctrl+C Propagation:** Pressing `Ctrl+C` terminates the child gracefully and releases the power lease.
- **Exit Code Forwarding:** Preserves and forwards the child's exact exit code.

---

## 4. Scripts and the web API

You can script Agent Power Guard from any shell or language using the CLI or REST API.

### CLI Commands
```bash
# Acquire a 30-minute lease
agent-power-guard lease 30 "Running database migrations"

# Check status
agent-power-guard status

# Release lease
agent-power-guard release

# Postpone sleep by 15 minutes
agent-power-guard postpone 15
```

### Python REST API Example
```python
import os
import requests
from pathlib import Path

# Load auth token automatically across Windows, macOS, and Linux
token_path = Path(os.environ.get("APPDATA", "")) / "AgentPowerGuard" / "api_token.txt"
if not token_path.exists():
    token_path = Path.home() / "Library" / "Application Support" / "AgentPowerGuard" / "api_token.txt"
if not token_path.exists():
    token_path = Path.home() / ".config" / "agent-power-guard" / "api_token.txt"

token = token_path.read_text().strip()
headers = {"Authorization": f"Bearer {token}"}

# Request a 45-minute lease
resp = requests.post(
    "http://127.0.0.1:49281/api/lease",
    params={"mins": 45, "reason": "Autonomous batch task"},
    headers=headers
)
print(resp.json())

# Check status
status = requests.get("http://127.0.0.1:49281/api/status", headers=headers).json()
print("Countdown:", status["countdown_secs"])

# Release lease when finished
requests.post("http://127.0.0.1:49281/api/release", headers=headers)
```
