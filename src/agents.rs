//! Lets coding tools report when they start and finish a task, and sets the tools up for it.
//!
//! Tools with hooks call `agent-power-guard hook <name>` by themselves, which costs no tokens.
//! The others get this app's MCP server and are asked to call it at the start and the end.

use serde_json::{json, Map, Value};
use std::io::Read;
use std::path::PathBuf;

/// Runs as a tool's hook command: reads the event on stdin and passes it to the running app.
/// Must never disturb the tool, so every problem is ignored.
pub fn run_hook(name: &str) {
    let mut input = String::new();
    let _ = std::io::stdin()
        .take(1024 * 1024)
        .read_to_string(&mut input);
    let event: Value =
        serde_json::from_str(input.trim_start_matches('\u{feff}')).unwrap_or_default();
    let (hour, minute) = crate::get_local_hour_minute();
    if let Some(mut path) = report_path(name, &event, hour * 60 + minute) {
        // Once per task is enough, the app remembers it.
        if event["hook_event_name"] == "UserPromptSubmit" {
            if let Some(pid) = tool_process() {
                path.push_str(&format!("&pid={}", pid));
            }
        }
        let _ = crate::send_cli_request(&path);
    }
    // Codex and Gemini CLI expect JSON.
    println!("{{}}");
}

/// The tool that started this hook. In between there can be a shell that ends at once.
fn tool_process() -> Option<u32> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    const SHELLS: &[&str] = &[
        "cmd",
        "powershell",
        "pwsh",
        "sh",
        "bash",
        "zsh",
        "dash",
        "fish",
    ];
    let mut sys = System::new().ok()?;
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut process = sys.process(Pid::from_u32(std::process::id()))?;
    for _ in 0..8 {
        process = sys.process(process.parent()?)?;
        let name = crate::jobs::program_stem(&process.name().to_string_lossy());
        if process.run_time() >= 10 && !SHELLS.contains(&name.as_str()) {
            return Some(process.pid().as_u32());
        }
    }
    None
}

/// `None` when the event says nothing about the work.
fn report_path(name: &str, event: &Value, minute_of_day: u32) -> Option<String> {
    let text = |key: &str| event.get(key).and_then(|v| v.as_str()).unwrap_or("");
    let mut secs = 0;
    let what = match text("hook_event_name") {
        // The turn is over, but it can have left something running.
        "Stop" => {
            let list = |key: &str| {
                event
                    .get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
            };
            let next = list("session_crons")
                .filter_map(|c| minutes_until(c["schedule"].as_str()?, minute_of_day))
                .min();
            if list("background_tasks").any(runs_on_this_pc) {
                "background"
            } else if let Some(minutes) = next {
                secs = minutes * 60;
                "scheduled"
            } else {
                "finished"
            }
        }
        "StopFailure" | "Interrupt" | "SessionEnd" | "AfterAgent" => "finished",
        "PreToolUse" => match text("tool_name") {
            "AskUserQuestion" | "ExitPlanMode" => "waiting",
            _ => "tool",
        },
        "Notification" => match text("notification_type") {
            "permission_prompt"
            | "elicitation_dialog"
            | "elicitation_url_dialog"
            | "agent_needs_input" => "waiting",
            "idle_prompt" => "idle",
            _ => return None,
        },
        _ => "started",
    };
    let id = match text("session_id") {
        "" => "default",
        id => id,
    };
    let mut path = agent_path(name, &format!("{}:{}", name, id), what);
    if secs > 0 {
        path.push_str(&format!("&secs={}", secs));
    }
    Some(path)
}

fn runs_on_this_pc(task: &Value) -> bool {
    let is = |key: &str, words: &[&str]| words.contains(&task[key].as_str().unwrap_or(""));
    !is(
        "status",
        &["completed", "failed", "stopped", "killed", "idle"],
    ) && !is("type", &["cloud session", "remote_agent"])
}

/// Minutes until a cron time comes up, if that is within the next hour. Days are not looked at:
/// a wrong guess costs one hour, a missed one would cost the work.
fn minutes_until(cron: &str, minute_of_day: u32) -> Option<u64> {
    let mut fields = cron.split_whitespace();
    let (minutes, hours) = (fields.next()?, fields.next()?);
    (1..=60).find_map(|ahead| {
        let at = (minute_of_day + ahead) % 1440;
        (in_field(minutes, at % 60, 60) && in_field(hours, at / 60, 24)).then_some(ahead as u64)
    })
}

/// One cron field: "*", "5", "1-5", "*/15", "0,30".
fn in_field(field: &str, value: u32, end: u32) -> bool {
    field.split(',').any(|part| {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse().unwrap_or(0)),
            None => (part, 1),
        };
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (Some(0), Some(end)),
            Some((a, b)) => (a.parse().ok(), b.parse().ok()),
            None if part.contains('/') => (range.parse().ok(), Some(end)),
            None => (range.parse().ok(), range.parse().ok()),
        };
        match (from, to) {
            (Some(from), Some(to)) if step > 0 => {
                (from..=to).contains(&value) && (value - from) % step == 0
            }
            _ => false,
        }
    })
}

/// The app's own address for what an agent is doing (see `reports.rs`).
pub fn agent_path(name: &str, id: &str, what: &str) -> String {
    format!(
        "/api/agent?event={}&id={}&name={}",
        what,
        encode(id),
        encode(name)
    )
}

/// Percent-encodes everything except plain letters, digits and `-_.~`.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{:02X}", b),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Method {
    /// See `report_path` for what each event means.
    Hooks {
        events: &'static [&'static str],
        timeout: u64,
        /// Claude Code starts the program directly, so a path with spaces needs no quoting.
        direct: bool,
    },
    Mcp {
        key: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    /// Relative to the home folder.
    config: &'static str,
    /// Any of these in the home folder means that the tool is installed.
    traces: &'static [&'static str],
    program: &'static str,
    method: Method,
    /// What the person still has to do after connecting.
    pub after: &'static str,
}

const VS_CODE_CONFIG: &str = if cfg!(windows) {
    "AppData/Roaming/Code/User/mcp.json"
} else if cfg!(target_os = "macos") {
    "Library/Application Support/Code/User/mcp.json"
} else {
    ".config/Code/User/mcp.json"
};
const VS_CODE_FOLDER: &str = if cfg!(windows) {
    "AppData/Roaming/Code/User"
} else if cfg!(target_os = "macos") {
    "Library/Application Support/Code/User"
} else {
    ".config/Code/User"
};

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "Claude Code",
        config: ".claude/settings.json",
        traces: &[".claude"],
        program: "claude",
        method: Method::Hooks {
            events: &[
                "UserPromptSubmit",
                "PreToolUse",
                "PostToolUse",
                "Notification",
                "Stop",
                "StopFailure",
                "Interrupt",
                "SessionEnd",
            ],
            timeout: 10,
            direct: true,
        },
        after: "Works from the next session you start.",
    },
    Tool {
        name: "Codex",
        config: ".codex/hooks.json",
        traces: &[".codex"],
        program: "codex",
        method: Method::Hooks {
            events: &["UserPromptSubmit", "PostToolUse", "Stop"],
            timeout: 10,
            direct: false,
        },
        after: "Codex skips new hooks until you trust them: type /hooks in Codex once.",
    },
    Tool {
        name: "Gemini CLI",
        config: ".gemini/settings.json",
        traces: &[".gemini/settings.json"],
        program: "gemini",
        method: Method::Hooks {
            events: &["BeforeAgent", "AfterTool", "AfterAgent", "SessionEnd"],
            timeout: 10_000,
            direct: false,
        },
        after: "Works from the next session you start.",
    },
    Tool {
        name: "Antigravity",
        config: ".gemini/config/mcp_config.json",
        traces: &[".gemini/antigravity", ".gemini/antigravity-ide"],
        program: "antigravity",
        method: Method::Mcp { key: "mcpServers" },
        after: "Restart Antigravity to load it.",
    },
    Tool {
        name: "Cursor",
        config: ".cursor/mcp.json",
        traces: &[".cursor"],
        program: "cursor",
        method: Method::Mcp { key: "mcpServers" },
        after: "Restart Cursor to load it.",
    },
    Tool {
        name: "Windsurf",
        config: ".codeium/windsurf/mcp_config.json",
        traces: &[".codeium/windsurf"],
        program: "windsurf",
        method: Method::Mcp { key: "mcpServers" },
        after: "Restart Windsurf to load it.",
    },
    Tool {
        name: "VS Code",
        config: VS_CODE_CONFIG,
        traces: &[VS_CODE_FOLDER],
        program: "code",
        method: Method::Mcp { key: "servers" },
        after: "Restart VS Code and allow the server when it asks.",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    NotInstalled,
    NotConnected,
    Connected,
    /// Set up by an older version, or for a copy of this app at another place.
    OtherCopy,
}

pub fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from)
}

/// Finds a program the way a shell does.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let extensions: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    let mut folders: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    // Programs started from the desktop often miss this folder.
    if let Some(home) = home_dir() {
        folders.push(home.join(".local").join("bin"));
    }
    folders
        .iter()
        .flat_map(|f| {
            extensions
                .iter()
                .map(move |e| f.join(format!("{}{}", name, e)))
        })
        .find(|p| p.is_file())
}

/// A path that every shell accepts without quotes, where Windows offers one.
#[cfg(windows)]
fn path_without_spaces(path: &str) -> String {
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    if !path.contains(' ') {
        return path.to_string();
    }
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut buf = [0u16; 1024];
    let n =
        unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let short = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
    if n == 0 || n >= buf.len() || short.contains(' ') {
        format!("\"{}\"", path)
    } else {
        short
    }
}

#[cfg(not(windows))]
fn path_without_spaces(path: &str) -> String {
    if path.contains(' ') {
        format!("\"{}\"", path)
    } else {
        path.to_string()
    }
}

fn own_path() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "agent-power-guard".to_string())
}

impl Tool {
    pub fn uses_hooks(&self) -> bool {
        matches!(self.method, Method::Hooks { .. })
    }

    fn config_path(&self) -> Option<PathBuf> {
        Some(home_dir()?.join(self.config))
    }

    pub fn link(&self) -> Link {
        let Some(home) = home_dir() else {
            return Link::NotInstalled;
        };
        let installed = self.traces.iter().any(|t| home.join(t).exists())
            || find_program(self.program).is_some();
        if !installed {
            return Link::NotInstalled;
        }
        let root = std::fs::read_to_string(home.join(self.config))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or_default();
        self.link_in(&root, &own_path())
    }

    fn link_in(&self, root: &Value, exe: &str) -> Link {
        let mut wanted = root.clone();
        if self.add_to(&mut wanted, exe).is_ok() && &wanted == root {
            return Link::Connected;
        }
        let mut without = root.clone();
        self.remove_from(&mut without);
        if &without != root {
            Link::OtherCopy
        } else {
            Link::NotConnected
        }
    }

    fn handler(&self, exe: &str) -> Value {
        match self.method {
            Method::Hooks {
                timeout, direct, ..
            } if direct => json!({
                "type": "command",
                "command": exe,
                "args": ["hook", self.name],
                "timeout": timeout,
                "async": true,
            }),
            Method::Hooks { timeout, .. } => json!({
                "type": "command",
                "command": format!("{} hook {}", path_without_spaces(exe), self.name.split(' ').next().unwrap_or("")),
                "timeout": timeout,
            }),
            Method::Mcp { .. } => json!({ "command": exe, "args": ["mcp"] }),
        }
    }

    fn is_own_handler(&self, handler: &Value) -> bool {
        let text = |v: &Value| v.as_str().unwrap_or("").to_lowercase();
        let command = text(&handler["command"]);
        let is_hook = handler["args"].get(0).map(&text).as_deref() == Some("hook")
            || command.contains(" hook ");
        // The short form of the name is "AGENT-~1.EXE".
        is_hook && (command.contains("agent-power-guard") || command.contains("agent-~"))
    }

    fn add_to(&self, root: &mut Value, exe: &str) -> Result<(), String> {
        self.remove_from(root);
        if root.is_null() {
            *root = Value::Object(Map::new());
        }
        let bad =
            || "The settings file has an unexpected layout, so nothing was changed.".to_string();
        let top = root.as_object_mut().ok_or_else(bad)?;
        match self.method {
            Method::Hooks { events, .. } => {
                let hooks = top
                    .entry("hooks")
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .ok_or_else(bad)?;
                for event in events {
                    hooks
                        .entry(*event)
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                        .ok_or_else(bad)?
                        .push(json!({ "hooks": [self.handler(exe)] }));
                }
            }
            Method::Mcp { key } => {
                top.entry(key)
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .ok_or_else(bad)?
                    .insert("agent-power-guard".to_string(), self.handler(exe));
            }
        }
        Ok(())
    }

    /// Takes out only what this app added.
    fn remove_from(&self, root: &mut Value) {
        let Some(top) = root.as_object_mut() else {
            return;
        };
        match self.method {
            Method::Hooks { .. } => {
                let Some(hooks) = top.get_mut("hooks").and_then(Value::as_object_mut) else {
                    return;
                };
                let mut changed = false;
                for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
                    groups.retain_mut(|group| {
                        let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut)
                        else {
                            return true;
                        };
                        let before = list.len();
                        list.retain(|h| !self.is_own_handler(h));
                        changed |= list.len() != before;
                        list.len() == before || !list.is_empty()
                    });
                }
                if changed {
                    hooks.retain(|_, g| g.as_array().is_none_or(|a| !a.is_empty()));
                    if hooks.is_empty() {
                        top.shift_remove("hooks");
                    }
                }
            }
            Method::Mcp { key } => {
                if let Some(servers) = top.get_mut(key).and_then(Value::as_object_mut) {
                    if servers.shift_remove("agent-power-guard").is_some() && servers.is_empty() {
                        top.shift_remove(key);
                    }
                }
            }
        }
    }

    fn edit(&self, change: impl FnOnce(&mut Value) -> Result<(), String>) -> Result<(), String> {
        let path = self.config_path().ok_or("The home folder was not found.")?;
        let old = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("{} could not be read: {}", path.display(), e)),
        };
        let mut root: Value = if old.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(old.trim_start_matches('\u{feff}')).map_err(|_| {
                format!(
                    "{} is not plain JSON (it may contain comments), so nothing was changed.",
                    path.display()
                )
            })?
        };
        change(&mut root)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if !old.is_empty() {
            let backup = path.with_extension("json.before-power-guard");
            if !backup.exists() {
                std::fs::write(&backup, &old).map_err(|e| {
                    format!("No backup could be made, so nothing was changed: {}", e)
                })?;
            }
        }
        // Write next to the file first, so that a crash cannot leave half a settings file.
        let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())? + "\n";
        let temp = path.with_extension("json.power-guard-tmp");
        std::fs::write(&temp, text)
            .and_then(|_| std::fs::rename(&temp, &path))
            .map_err(|e| format!("{} could not be written: {}", path.display(), e))
    }

    pub fn connect(&self) -> Result<(), String> {
        let exe = own_path();
        self.edit(|root| self.add_to(root, &exe))
    }

    pub fn disconnect(&self) -> Result<(), String> {
        self.edit(|root| {
            self.remove_from(root);
            Ok(())
        })
    }
}

/// Before the app is removed: a hook to a missing program would report errors.
pub fn disconnect_all() {
    for tool in TOOLS {
        if matches!(tool.link(), Link::Connected | Link::OtherCopy) {
            let _ = tool.disconnect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reported(event: Value) -> String {
        let path = report_path("Claude Code", &event, 9 * 60 + 50).unwrap_or_default();
        let what = path.trim_start_matches("/api/agent?event=");
        what.split('&').next().unwrap_or("").to_string()
    }

    #[test]
    fn events_become_reports() {
        let e = json!({"session_id": "a b", "hook_event_name": "Stop"});
        assert_eq!(
            report_path("Claude Code", &e, 0).unwrap(),
            "/api/agent?event=finished&id=Claude%20Code%3Aa%20b&name=Claude%20Code"
        );
        for (event, wanted) in [
            ("UserPromptSubmit", "started"),
            ("PostToolUse", "started"),
            ("PreToolUse", "tool"),
            ("BeforeAgent", "started"),
            ("AfterAgent", "finished"),
            // The key Esc, and a usage limit
            ("Interrupt", "finished"),
            ("StopFailure", "finished"),
            ("SessionEnd", "finished"),
        ] {
            assert_eq!(
                reported(json!({"hook_event_name": event})),
                wanted,
                "{}",
                event
            );
        }
    }

    #[test]
    fn questions_are_waiting() {
        for kind in [
            "permission_prompt",
            "elicitation_dialog",
            "agent_needs_input",
        ] {
            let e = json!({"hook_event_name": "Notification", "notification_type": kind});
            assert_eq!(reported(e), "waiting");
        }
        let e = json!({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion"});
        assert_eq!(reported(e), "waiting");
        let e = json!({"hook_event_name": "Notification", "notification_type": "auth_success"});
        assert_eq!(reported(e), "");
    }

    #[test]
    fn work_that_goes_on_after_the_answer() {
        let stop = |tasks: Value, crons: Value| json!({"hook_event_name": "Stop", "background_tasks": tasks, "session_crons": crons});
        let shell = json!([{"id": "1", "type": "shell", "status": "running"}]);
        assert_eq!(reported(stop(shell, json!([]))), "background");
        let done = json!([{"id": "1", "type": "shell", "status": "completed"}]);
        assert_eq!(reported(stop(done, json!([]))), "finished");
        // It is 9:50.
        let soon = json!([{"id": "1", "schedule": "10 10 * * *", "recurring": false}]);
        let path = report_path("x", &stop(json!([]), soon), 9 * 60 + 50).unwrap();
        assert!(path.contains("event=scheduled") && path.ends_with("&secs=1200"));
        let tomorrow = json!([{"id": "1", "schedule": "0 9 * * *", "recurring": true}]);
        assert_eq!(reported(stop(json!([]), tomorrow)), "finished");
    }

    #[test]
    fn cron_times_are_read() {
        assert_eq!(minutes_until("*/15 * * * *", 50), Some(10));
        assert_eq!(minutes_until("0,30 * * * *", 50), Some(10));
        assert_eq!(minutes_until("5 0 * * *", 23 * 60 + 55), Some(10));
        assert_eq!(minutes_until("0 9-17 * * 1-5", 8 * 60 + 30), Some(30));
        assert_eq!(minutes_until("0 12 * * *", 8 * 60), None);
        assert_eq!(minutes_until("not a time", 0), None);
    }

    #[test]
    fn the_tool_is_found_without_a_crash() {
        let _ = tool_process();
    }

    #[test]
    fn connecting_keeps_everything_else_and_can_be_undone() {
        let exe = "C:\\Program Files\\AgentPowerGuard\\agent-power-guard.exe";
        for tool in TOOLS {
            let original = json!({
                "theme": "dark",
                "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say done"}]}]},
                "mcpServers": {"other": {"command": "x"}},
                "servers": {"other": {"command": "x"}},
            });
            let mut root = original.clone();
            assert_eq!(
                tool.link_in(&root, exe),
                Link::NotConnected,
                "{}",
                tool.name
            );
            tool.add_to(&mut root, exe).unwrap();
            assert_ne!(root, original);
            assert_eq!(tool.link_in(&root, exe), Link::Connected, "{}", tool.name);
            assert_eq!(
                tool.link_in(&root, "D:\\new\\agent-power-guard.exe"),
                Link::OtherCopy
            );
            // Connecting twice changes nothing.
            let once = root.clone();
            tool.add_to(&mut root, exe).unwrap();
            assert_eq!(root, once);
            tool.remove_from(&mut root);
            assert_eq!(root, original, "{}", tool.name);
        }
    }

    #[test]
    fn unexpected_layout_is_refused() {
        let mut root = json!({"hooks": "text"});
        assert!(TOOLS[0].add_to(&mut root, "x").is_err());
    }
}
