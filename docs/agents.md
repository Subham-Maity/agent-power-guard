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

- **Claude Code, Codex and Gemini CLI** get a hook. The tool itself runs `agent-power-guard hook "<name>"` when something happens. This costs no tokens and does not depend on the model. Codex asks once whether it may run the hook: type `/hooks` and allow it.
- **Antigravity, Cursor, Windsurf and VS Code** get an MCP server. The agent is asked to report the start and the end of a task.

The app adds one entry to the settings file of the tool and saves the old file next to it as `<file>.before-power-guard`. **Disconnect** removes only this entry.

### What Claude Code reports

| When | What the app does |
|---|---|
| You send a prompt, a tool ends | The PC stays awake |
| One command runs for a long time | Stays awake for up to 2 hours without other news |
| It asks for permission or asks a question | Sends you a message and stays awake for 15 minutes, or until you answer |
| It answered, but a background task or a subagent is still running | Stays awake until that is done, for up to 2 hours |
| It planned to go on within the hour | Stays awake for it |
| You press Esc, or the usage limit is reached | Counts as done at once |
| The window is closed or crashes | Counts as done within seconds |

The report for Esc needs Claude Code 2.1.335 or newer. Codex and Gemini CLI report the start, each tool and the end.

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

Works with any agent and any long task:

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

- Ends together with the command, also when it crashes.
- `Ctrl+C` works as usual.
- The exit code of the command is passed on.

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
