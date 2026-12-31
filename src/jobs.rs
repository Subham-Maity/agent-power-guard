//! Recognises real work by *which program* is running and whether it is doing anything,
//! instead of guessing from hardware load. Works with no setup on any PC; keywords the
//! user adds in Settings are used on top of this list.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How much CPU a program must use before it counts as working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    /// Tools that start, do one thing and exit (a compiler, a converter). Any activity counts.
    OneShot,
    /// Programs that can also sit idle for hours (an agent, a dev server, a local AI model).
    Worker,
    /// Large editors that use some CPU just by being open. Only a render or export counts.
    Editor,
}

impl JobKind {
    /// Threshold in percent of the *whole* processor. `user_pct` is the value from Settings.
    pub fn threshold_pct(self, cores: f32, user_pct: f32) -> f32 {
        let one_core = 100.0 / cores.max(1.0);
        match self {
            JobKind::OneShot => one_core * 0.04,
            // On processors with many cores a busy single-threaded program is a tiny share of
            // the total, so a quarter of one core is always enough.
            JobKind::Worker => user_pct.min(one_core * 0.25),
            JobKind::Editor => 8.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct JobRule {
    /// Program name without `.exe`, lower case.
    pub stem: &'static str,
    pub label: &'static str,
    pub kind: JobKind,
}

const fn one(stem: &'static str, label: &'static str) -> JobRule {
    JobRule {
        stem,
        label,
        kind: JobKind::OneShot,
    }
}
const fn worker(stem: &'static str, label: &'static str) -> JobRule {
    JobRule {
        stem,
        label,
        kind: JobKind::Worker,
    }
}
const fn editor(stem: &'static str, label: &'static str) -> JobRule {
    JobRule {
        stem,
        label,
        kind: JobKind::Editor,
    }
}

const RULES: &[JobRule] = &[
    // AI agents
    worker("claude", "Claude"),
    worker("codex", "Codex"),
    worker("gemini", "Gemini"),
    worker("aider", "Aider"),
    worker("goose", "Goose"),
    worker("opencode", "OpenCode"),
    worker("copilot", "Copilot"),
    worker("cursor", "Cursor"),
    worker("cursor-agent", "Cursor agent"),
    worker("windsurf", "Windsurf"),
    worker("antigravity", "Antigravity"),
    worker("code", "VS Code"),
    // Local AI models
    worker("ollama", "Ollama"),
    worker("ollama_llama_server", "Ollama"),
    worker("llama-server", "llama.cpp"),
    worker("llama-cli", "llama.cpp"),
    worker("lm studio", "LM Studio"),
    worker("lms", "LM Studio"),
    worker("koboldcpp", "KoboldCpp"),
    worker("vllm", "vLLM"),
    worker("whisper-cli", "Whisper"),
    // Languages, builds and tests
    one("cargo", "Cargo"),
    one("rustc", "Rust compiler"),
    one("cl", "C++ compiler"),
    one("link", "Linker"),
    one("rust-lld", "Linker"),
    one("lld", "Linker"),
    one("ld", "Linker"),
    one("gcc", "GCC"),
    one("g++", "GCC"),
    one("cc1", "GCC"),
    one("cc1plus", "GCC"),
    one("clang", "Clang"),
    one("clang++", "Clang"),
    one("make", "Make"),
    one("ninja", "Ninja"),
    one("cmake", "CMake"),
    one("javac", "Java compiler"),
    one("go", "Go"),
    one("swiftc", "Swift compiler"),
    one("xcodebuild", "Xcode build"),
    one("pip", "pip"),
    one("uv", "uv"),
    one("terraform", "Terraform"),
    worker("node", "Node.js"),
    worker("bun", "Bun"),
    worker("deno", "Deno"),
    worker("esbuild", "esbuild"),
    worker("python", "Python"),
    worker("pythonw", "Python"),
    worker("java", "Java"),
    worker("javaw", "Java"),
    worker("dotnet", ".NET"),
    worker("msbuild", "MSBuild"),
    worker("git", "Git"),
    worker("julia", "Julia"),
    worker("rscript", "R"),
    worker("rsession", "R"),
    worker("matlab", "MATLAB"),
    worker("dockerd", "Docker"),
    worker("com.docker.backend", "Docker"),
    worker("com.docker.build", "Docker build"),
    worker("vmmem", "Virtual machine"),
    worker("vmmemwsl", "Linux (WSL)"),
    worker("vmware-vmx", "Virtual machine"),
    worker("virtualboxvm", "Virtual machine"),
    // Video, images, 3D
    one("ffmpeg", "FFmpeg"),
    one("handbrakecli", "HandBrake"),
    one("mkvmerge", "MKVToolNix"),
    one("magick", "ImageMagick"),
    one("aerender", "After Effects render"),
    one("yt-dlp", "yt-dlp"),
    worker("remotion", "Remotion"),
    worker("chrome-headless-shell", "Headless Chrome"),
    editor("handbrake", "HandBrake"),
    editor("resolve", "DaVinci Resolve"),
    editor("adobe premiere pro", "Premiere Pro"),
    editor("adobe media encoder", "Media Encoder"),
    editor("afterfx", "After Effects"),
    editor("blender", "Blender"),
    editor("capcut", "CapCut"),
    editor("kdenlive", "Kdenlive"),
    editor("shotcut", "Shotcut"),
    editor("unrealeditor", "Unreal Editor"),
    editor("unity", "Unity"),
    // Copying, archiving, sharing
    one("robocopy", "Robocopy"),
    one("xcopy", "XCopy"),
    one("rsync", "rsync"),
    one("7z", "7-Zip"),
    one("7zg", "7-Zip"),
    one("winrar", "WinRAR"),
    one("tar", "tar"),
    one("wget", "wget"),
    one("curl", "curl"),
    worker("rclone", "rclone"),
    worker("localsend_app", "LocalSend"),
];

/// Record the screen. They use some processor just by being open, so only writing counts.
const RECORDERS: &[&str] = &[
    "obs",
    "obs32",
    "obs64",
    "streamlabs desktop",
    "bdcam",
    "camtasia",
    "camtasiarecorder",
    "simplescreenrecorder",
    "kooha",
];
/// A recording of a still picture is about this large (KB/s).
pub const RECORDING_KBPS: f32 = 60.0;

pub fn is_recorder(process_name: &str) -> bool {
    RECORDERS.contains(&program_stem(process_name).as_str())
}

/// Other programs that only need a readable name.
const NAMES: &[(&str, &str)] = &[
    ("chrome", "Chrome"),
    ("msedge", "Edge"),
    ("microsoftedge", "Edge"),
    ("msedgewebview2", "Edge web view"),
    ("firefox", "Firefox"),
    ("brave", "Brave"),
    ("opera", "Opera"),
    ("vivaldi", "Vivaldi"),
    ("vlc", "VLC"),
    ("mpv", "mpv"),
    ("mpc-hc64", "MPC-HC"),
    ("spotify", "Spotify"),
    ("telegram", "Telegram"),
    ("whatsapp", "WhatsApp"),
    ("discord", "Discord"),
    ("slack", "Slack"),
    ("zoom", "Zoom"),
    ("ms-teams", "Teams"),
    ("teams", "Teams"),
    ("powerpnt", "PowerPoint"),
    ("winword", "Word"),
    ("excel", "Excel"),
    ("explorer", "File Explorer"),
    ("svchost", "Windows services"),
    ("dwm", "Windows desktop"),
    ("msmpeng", "Windows virus scanner"),
    ("memcompression", "Windows memory compression"),
    ("memory compression", "Windows memory compression"),
    ("searchindexer", "Windows Search"),
    ("audiodg", "Windows sound"),
    ("tiworker", "Windows Update"),
    ("wmiprvse", "Windows management"),
    ("taskmgr", "Task Manager"),
    ("idman", "Internet Download Manager"),
    ("qbittorrent", "qBittorrent"),
    ("aria2c", "aria2"),
    ("fdm", "Free Download Manager"),
    ("steam", "Steam"),
    ("agent-power-guard", "Agent Power Guard"),
    ("agent-power-gua", "Agent Power Guard"),
    ("wallpaper32", "Wallpaper Engine"),
    ("wallpaper64", "Wallpaper Engine"),
    ("obs64", "OBS Studio"),
    ("obs32", "OBS Studio"),
    ("obs", "OBS Studio"),
    ("bdcam", "Bandicam"),
    ("zunemusic", "Media Player"),
    ("microsoft.media.player", "Media Player"),
];

/// `C:\x\Python3.12.exe` -> `python3.12`
pub fn program_stem(name: &str) -> String {
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
    let lower = base.to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

/// `python3.12` and `ffmpeg-7.1` match `python` and `ffmpeg`; `codegen` does not match `code`.
fn stem_matches(stem: &str, rule: &str) -> bool {
    match stem.strip_prefix(rule) {
        Some("") => true,
        Some(rest) => {
            rest.trim_start_matches(['-', '_', ' '])
                .starts_with(|c: char| c.is_ascii_digit())
                && rest
                    .chars()
                    .all(|c| c.is_ascii_digit() || "-_. v".contains(c))
        }
        None => false,
    }
}

pub fn find_rule(process_name: &str) -> Option<&'static JobRule> {
    let stem = program_stem(process_name);
    RULES.iter().find(|r| stem_matches(&stem, r.stem))
}

/// A name a person recognises. Accepts process names and Windows media app ids.
pub fn friendly_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "None" {
        return "An app".to_string();
    }
    if let Some(rule) = find_rule(trimmed) {
        return rule.label.to_string();
    }
    let stem = program_stem(trimmed);
    if let Some((_, label)) = NAMES.iter().find(|(k, _)| stem_matches(&stem, k)) {
        return label.to_string();
    }
    // Store app ids look like "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic".
    if let Some((family, _)) = trimmed.split_once('!') {
        let pkg = family.split('_').next().unwrap_or(family);
        let last = pkg.rsplit('.').next().unwrap_or(pkg);
        let key = last.to_lowercase();
        return NAMES
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, l)| l.to_string())
            .unwrap_or_else(|| last.to_string());
    }
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let base = if base.to_lowercase().ends_with(".exe") {
        &base[..base.len() - 4]
    } else {
        base
    };
    let mut chars = base.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => "An app".to_string(),
    }
}

/// A program that is doing work right now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunningJob {
    /// Real process name, used by "Ignore".
    pub process: String,
    pub label: String,
    pub cpu_pct: f32,
}

// ----------------------------------------------------------------------------
// Agent session files
// ----------------------------------------------------------------------------

/// An AI agent that is waiting for its model uses almost no CPU, so CPU cannot show that it is
/// working. Command-line agents do append to a session file on every step. Only the
/// *modification time* of those files is read, never what is in them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentSession {
    pub label: String,
    pub last_write_epoch: u64,
}

/// A step can take a while, so a session counts as working for this long after a write.
pub const SESSION_FRESH_SECS: u64 = 120;

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn session_roots() -> Vec<(&'static str, PathBuf)> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"));
    vec![
        ("Claude Code", claude.join("projects")),
        ("Codex", home.join(".codex").join("sessions")),
        ("Gemini CLI", home.join(".gemini").join("tmp")),
        ("OpenCode", home.join(".local/share/opencode/storage")),
    ]
}

fn newest_write(dir: &Path, depth: u8, newest: &mut u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth > 0 {
                newest_write(&entry.path(), depth - 1, newest);
            }
        } else if kind.is_file() {
            let is_session = entry
                .path()
                .extension()
                .is_some_and(|e| e == "jsonl" || e == "json");
            if !is_session {
                continue;
            }
            if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                let secs = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                *newest = (*newest).max(secs);
            }
        }
    }
}

pub fn latest_agent_session() -> Option<AgentSession> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    session_roots()
        .into_iter()
        .filter_map(|(label, root)| {
            let mut newest = 0;
            newest_write(&root, 4, &mut newest);
            (newest > 0).then(|| AgentSession {
                label: label.to_string(),
                last_write_epoch: newest.min(now),
            })
        })
        .max_by_key(|s| s.last_write_epoch)
}

pub fn start_agent_session_worker() -> Arc<Mutex<Option<AgentSession>>> {
    let shared = Arc::new(Mutex::new(None));
    let out = Arc::clone(&shared);
    std::thread::spawn(move || loop {
        let found = latest_agent_session();
        if let Ok(mut g) = out.lock() {
            *g = found;
        }
        std::thread::sleep(Duration::from_secs(15));
    });
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_match_but_lookalikes_do_not() {
        assert_eq!(find_rule("python3.12.exe").unwrap().label, "Python");
        assert_eq!(find_rule("FFMPEG.exe").unwrap().label, "FFmpeg");
        assert_eq!(find_rule("Code.exe").unwrap().label, "VS Code");
        assert!(find_rule("codegen.exe").is_none());
        assert!(find_rule("goodsync.exe").is_none());
        assert!(find_rule("dwm.exe").is_none());
        assert!(is_recorder("obs64.exe") && !is_recorder("obsidian.exe"));
    }

    #[test]
    fn names_are_readable() {
        assert_eq!(friendly_name("msedge.exe"), "Edge");
        assert_eq!(friendly_name("MSEdge"), "Edge");
        assert_eq!(
            friendly_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Media Player"
        );
        assert_eq!(friendly_name("mybackup.exe"), "Mybackup");
        assert_eq!(friendly_name(""), "An app");
    }

    #[test]
    fn thresholds_follow_core_count() {
        // One busy thread on a 32-thread processor is about 3 % of the total.
        assert!(JobKind::Worker.threshold_pct(32.0, 2.0) < 1.0);
        assert_eq!(JobKind::Worker.threshold_pct(4.0, 2.0), 2.0);
        assert!(JobKind::OneShot.threshold_pct(12.0, 2.0) < 0.5);
    }

    #[test]
    fn newest_session_file_is_found_in_subfolders() {
        let dir = std::env::temp_dir().join(format!("apg-sessions-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("project/sub")).unwrap();
        std::fs::write(dir.join("project/sub/a.jsonl"), "{}").unwrap();
        std::fs::write(dir.join("project/notes.txt"), "x").unwrap();
        let mut newest = 0;
        newest_write(&dir, 4, &mut newest);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(newest > 0);
    }
}
