use crate::jobs::friendly_name;
use crate::signal::{MicSignalState, ProbeHealth};

/// Top-level user operational mode (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OperationalMode {
    /// Normal watchdog evaluation managing Stage 1 (display-off) and Stage 2 (sleep).
    #[default]
    SmartGuard,
    /// Watchdog inactive; the operating system's normal power plan applies.
    GuardOff,
    /// Stage 1 and Stage 2 disabled; an explicit OS wake lock keeps display and PC awake.
    BestPerformance,
}

impl OperationalMode {
    pub fn name(self) -> &'static str {
        match self {
            OperationalMode::SmartGuard => "Automatic",
            OperationalMode::GuardOff => "Off",
            OperationalMode::BestPerformance => "Always on",
        }
    }

    pub fn api_key(self) -> &'static str {
        match self {
            OperationalMode::SmartGuard => "smart_guard",
            OperationalMode::GuardOff => "guard_off",
            OperationalMode::BestPerformance => "best_performance",
        }
    }

    pub fn status_note(self) -> &'static str {
        match self {
            OperationalMode::SmartGuard => {
                "The screen turns off and the PC sleeps when you are away and nothing is running."
            }
            OperationalMode::GuardOff => {
                "Not doing anything. Your normal system power settings apply."
            }
            OperationalMode::BestPerformance => {
                "The screen and the PC stay on until you change this."
            }
        }
    }

    pub fn from_api_str(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "smart" | "smart_guard" | "smartguard" | "on" | "automatic" => Some(Self::SmartGuard),
            "off" | "guard_off" | "guardoff" | "paused" => Some(Self::GuardOff),
            "best" | "best_performance" | "bestperformance" | "never_sleep" | "always_on" => {
                Some(Self::BestPerformance)
            }
            _ => None,
        }
    }
}

/// Unified intent state emitted by the intent classification step (§3) in precedence order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UserIntent {
    BestPerformance,
    GuardOff,
    ExplicitHold {
        reason: String,
    },
    MeetingLive {
        app: String,
    },
    PassiveMedia {
        app: String,
    },
    ActiveWork {
        summary: String,
    },
    HumanActive,
    #[default]
    IdleReady,
}

impl UserIntent {
    pub fn code(&self) -> &'static str {
        match self {
            UserIntent::BestPerformance => "BestPerformance",
            UserIntent::GuardOff => "GuardOff",
            UserIntent::ExplicitHold { .. } => "ExplicitHold",
            UserIntent::MeetingLive { .. } => "MeetingLive",
            UserIntent::PassiveMedia { .. } => "PassiveMedia",
            UserIntent::ActiveWork { .. } => "ActiveWork",
            UserIntent::HumanActive => "HumanActive",
            UserIntent::IdleReady => "IdleReady",
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            UserIntent::BestPerformance => "Always on".to_string(),
            UserIntent::GuardOff => "Off".to_string(),
            UserIntent::ExplicitHold { reason } => format!("On hold: {}", reason),
            UserIntent::MeetingLive { app } => format!("In a call ({})", friendly_name(app)),
            UserIntent::PassiveMedia { app } => format!("Playing ({})", friendly_name(app)),
            UserIntent::ActiveWork { summary } => format!("Working: {}", summary),
            UserIntent::HumanActive => "You're using the PC".to_string(),
            UserIntent::IdleReady => "Nothing is running".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaPromptAction {
    KeepAwake,
    SleepNow,
}

impl MediaPromptAction {
    pub fn from_api_str(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            // "hide" comes from pages of older versions.
            "keep" | "keep_awake" | "keepawake" | "hide" => Some(Self::KeepAwake),
            "sleep" | "sleep_now" | "sleepnow" => Some(Self::SleepNow),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicAppCategory {
    Meeting,
    Creative,
    Unknown,
}

pub fn classify_mic_app(
    app_name: &str,
    meeting_keywords_csv: &str,
    creative_keywords_csv: &str,
) -> MicAppCategory {
    let lower = app_name.to_lowercase();
    if lower.is_empty() {
        return MicAppCategory::Unknown;
    }
    if meeting_keywords_csv
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .any(|k| lower.contains(&k))
    {
        return MicAppCategory::Meeting;
    }
    if creative_keywords_csv
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .any(|k| lower.contains(&k))
    {
        return MicAppCategory::Creative;
    }
    MicAppCategory::Unknown
}

pub fn is_browser_process(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        "chrome", "msedge", "edge", "firefox", "brave", "opera", "vivaldi", "arc", "chromium",
        "waterfox", "zen",
    ]
    .iter()
    .any(|b| lower.contains(b))
}

pub fn is_video_app(name: &str) -> bool {
    let lower = name.to_lowercase();
    is_browser_process(&lower)
        || [
            "vlc",
            "mpv",
            "mpc-hc",
            "mpc-be",
            "potplayer",
            "wmplayer",
            "microsoft.media.player",
            "movies & tv",
            "netflix",
            "prime",
            "disney",
            "stremio",
            "plex",
            "kodi",
            "iina",
            "quicktime",
        ]
        .iter()
        .any(|v| lower.contains(v))
}

/// Shows slides without making a sound, and releases the screen when the show ends.
pub fn is_presentation_app(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        "powerpnt", "soffice", "simpress", "keynote", "zoom", "ms-teams", "webex", "mstsc",
    ]
    .iter()
    .any(|v| lower.contains(v))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PowerRequestOwner {
    pub category: String,    // "DISPLAY", "SYSTEM", "AWAYMODE"
    pub caller_type: String, // "PROCESS", "DRIVER", "SRV"
    pub name: String,        // e.g. "chrome.exe" or "Realtek Audio"
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PowerRequestSnapshot {
    pub health: ProbeHealth,
    pub display_active: bool,
    pub system_active: bool,
    pub owners: Vec<PowerRequestOwner>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaSessionSnapshot {
    pub health: ProbeHealth,
    pub render_active: bool,
    pub render_peak: f32,
    pub render_app: String,
    /// Every program that can be heard right now.
    pub audible_apps: Vec<String>,
    pub monitor_speaker_active: bool,
    pub browser_audio_active: bool,
    pub smtc_playing: bool,
    pub smtc_paused_or_stopped: bool,
    pub smtc_app: String,
    pub smtc_title: String,
}

impl MediaSessionSnapshot {
    pub fn is_playing_or_audible(&self) -> bool {
        self.render_active || self.smtc_playing
    }

    pub fn effective_app_name(&self) -> &str {
        if !self.smtc_app.is_empty() {
            &self.smtc_app
        } else if !self.render_app.is_empty() {
            &self.render_app
        } else {
            "Media Player"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MicCamSnapshot {
    pub health: ProbeHealth,
    pub mic_held: bool,
    pub cam_held: bool,
    pub holder_app: String,
    pub holder_render_audio_active: bool,
    pub capture_peak: f32,
    pub capture_signal: MicSignalState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WakeClassification {
    #[default]
    UserInput,
    ScheduledTimer,
    UnattendedUnknown,
}

impl WakeClassification {
    pub fn label(self) -> &'static str {
        match self {
            WakeClassification::UserInput => "User Input",
            WakeClassification::ScheduledTimer => "Scheduled Wake Timer",
            WakeClassification::UnattendedUnknown => "Unattended / Network / Background",
        }
    }

    /// For the timeline
    pub fn text(self) -> &'static str {
        match self {
            WakeClassification::UserInput => "keyboard, mouse or power button",
            WakeClassification::ScheduledTimer => "the time you set",
            WakeClassification::UnattendedUnknown => "the network or the system, nobody was there",
        }
    }
}

/// Transparent structured blocker row exposed in GUI, Block History, and `/api/status` (§6 & §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockerInfo {
    pub condition: u8,
    pub name: String,
    pub who: String,
    pub value: String,
    pub since_secs: u64,
    pub ignore_target: Option<String>,
    pub ignore_kind: Option<String>,
}

impl BlockerInfo {
    /// One sentence for the history, without numbers so that equal reasons add up.
    pub fn past_text(&self) -> String {
        match (self.condition, self.name.as_str()) {
            (2, _) | (0, "Agent Lease") => {
                format!(
                    "{} was working",
                    self.who.split(" [PID").next().unwrap_or("")
                )
            }
            (3, _) => format!("{} was downloading", self.who),
            (4, _) if self.ignore_target.is_some() => {
                format!("The processor was busy, mostly {}", self.who)
            }
            (4, _) => "The processor was busy".to_string(),
            (5, _) => format!("{} was reading or writing files", self.who),
            (6, _) => "Something was using the network".to_string(),
            (9, _) if self.ignore_target.is_none() => "A program kept the screen on".to_string(),
            (9, _) => format!("{} was showing a video", self.who),
            (11, "Call") => format!("You were in a call ({})", friendly_name(&self.who)),
            (11, _) => format!("{} was recording", friendly_name(&self.who)),
            (0, "Keep awake") => "You asked to keep the PC awake".to_string(),
            (0, "Paused") => "You paused sleep".to_string(),
            (0, "Playing") => format!("{} was playing", self.who),
            _ => format!("{}: {}", self.name, self.who),
        }
    }
}

/// Turns a reason written by an older version into the current wording. `None` for entries that
/// only say that someone was using the PC.
pub fn modern_reason(old: &str) -> Option<String> {
    let inside = |s: &str| -> String {
        s.split_once('(')
            .map(|(_, r)| r.split([')', ',']).next().unwrap_or("").trim().to_string())
            .unwrap_or_default()
    };
    if old.starts_with("Human Idle") || old.starts_with("Human Activity") {
        return None;
    }
    if old.starts_with("Agent CPU") {
        let who = inside(old);
        let who = who.split(" at ").next().unwrap_or("").trim();
        return Some(format!("{} was working", friendly_name(who)));
    }
    if old.starts_with("Active Download") {
        let who = inside(old);
        let who = who.split(" at ").next().unwrap_or("").trim();
        return Some(format!("{} was downloading", friendly_name(who)));
    }
    if old.starts_with("Whole-PC CPU") {
        return Some("The processor was busy".to_string());
    }
    if let Some(rest) = old.strip_prefix("Blocked by disk I/O: ") {
        // "Resolve.exe 12.0 MB/s (Disk 14.0 MB/s)"
        let who = rest
            .split_whitespace()
            .take_while(|w| !w.starts_with(|c: char| c.is_ascii_digit()))
            .collect::<Vec<_>>()
            .join(" ");
        let who = if who.is_empty() || who == "Physical Disk" {
            "A program".to_string()
        } else {
            friendly_name(&who)
        };
        return Some(format!("{} was reading or writing files", who));
    }
    if old.starts_with("Whole-PC Network") {
        return Some("Something was using the network".to_string());
    }
    if old.starts_with("Watched GPU") {
        return Some("The graphics card was in use (no longer counts)".to_string());
    }
    if old.starts_with("Power Request") {
        let who = inside(old);
        let who = who.trim_start_matches("DISPLAY:").trim();
        return Some(format!("{} was showing a video", friendly_name(who)));
    }
    if old.starts_with("Passive Media") {
        return Some(format!("{} was playing", friendly_name(&inside(old))));
    }
    if old.starts_with("Mic/Cam In Use") || old.starts_with("Meeting Audio Active") {
        return Some(format!(
            "You were in a call ({})",
            friendly_name(&inside(old))
        ));
    }
    if old.starts_with("Scheduled Stay-Awake") {
        return Some("You asked to keep the PC awake".to_string());
    }
    if old.starts_with("Postponed") {
        return Some("You paused sleep".to_string());
    }
    if let Some(rest) = old.strip_prefix("Agent Lease: \"") {
        return Some(format!(
            "{} was working",
            rest.split('"').next().unwrap_or("An agent")
        ));
    }
    Some(old.to_string())
}

/// The program and the check in a reason written by an older version.
pub fn old_program(old: &str) -> Option<(String, &'static str)> {
    let (rest, how) = if let Some(r) = old.strip_prefix("Agent CPU (") {
        (r, "Job running")
    } else if let Some(r) = old.strip_prefix("Active Download (") {
        (r, "Download")
    } else if let Some(r) = old.strip_prefix("Power Request (DISPLAY: ") {
        (r, "Video")
    } else if let Some(r) = old.strip_prefix("Blocked by disk I/O: ") {
        (r, "Disk busy")
    } else {
        return None;
    };
    let lower = rest.to_lowercase();
    let end = lower.find(".exe").map(|i| i + 4)?;
    rest.get(..end).map(|name| (name.to_string(), how))
}

/// Structured Guide Section shared across in-app `(i)` modal, web dashboard, and documentation (§6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideSection {
    pub title: &'static str,
    pub body: &'static str,
}

pub fn get_info_guide_sections() -> Vec<GuideSection> {
    vec![
        GuideSection {
            title: "What this app does",
            body: "It turns the screen off and puts the PC to sleep when you have left and nothing is running. \
                   It keeps the PC awake while an AI agent, a build, a render, a download, a call or a video is still going.",
        },
        GuideSection {
            title: "The three modes",
            body: "Automatic: the app decides. This is the normal setting.\n\
                   Always on: the screen and the PC stay on, for one hour, two hours or until you change it.\n\
                   Off: the app does nothing and your system's own power settings apply.",
        },
        GuideSection {
            title: "The four profiles",
            body: "A profile only sets how long to wait after your last key press or mouse move.\n\
                   Balanced: screen off after 2 minutes, sleep after 3.\n\
                   Work: screen off after 5 minutes, sleep after 10.\n\
                   Night: screen off and sleep after 1 minute.\n\
                   Away: sleep after 30 seconds.\n\
                   Choosing a profile also switches the mode back to Automatic.",
        },
        GuideSection {
            title: "Plug or battery",
            body: "The sign at the bottom left and in the tray shows whether the PC is plugged in or runs on battery.\n\
                   On battery it can sleep sooner than with the charger. You choose the time under \"When to sleep\".",
        },
        GuideSection {
            title: "What keeps the PC awake",
            body: "Jobs: known programs that are really working, such as Claude, Node, Cargo, Python, FFmpeg, Ollama, Blender or Premiere. Programs that are only open do not count.\n\
                   Agents: coding tools that report when they start and finish.\n\
                   Downloads, a busy processor, a busy disk and a busy network.\n\
                   Calls and recordings, films, music and games, also with a controller.\n\
                   Graphics card load is shown on the dashboard but never keeps the PC awake, because the desktop itself always uses it.",
        },
        GuideSection {
            title: "Screen and PC are separate",
            body: "During a job the screen still turns off, and only the PC stays awake. During a video or a call the screen stays on too. \
                   In a full-screen window nobody has to touch the PC for 15 minutes. \
                   A program that keeps the screen on without a sound counts for half an hour.",
        },
        GuideSection {
            title: "Music and films",
            body: "Nobody can see from a PC whether you are still listening. So after 2 hours of music or 4 hours of film without a touch, the app asks. \
                   The sound goes down slowly for 2 minutes. Move the mouse, press a key or change the volume and it is back at once.\n\
                   If nobody reacts, the PC sleeps. A new song does not count as you, because players start the next one by themselves. \
                   You can change both times under What keeps it awake.",
        },
        GuideSection {
            title: "When an agent asks you something",
            body: "A connected coding tool says when it waits for your answer. You get a message, and the PC stays awake for 15 more minutes. \
                   If you answer from your phone, choose Until I answer under Coding tools.",
        },
        GuideSection {
            title: "Short bursts",
            body: "A spike of a second or two is ignored. A short job pauses the countdown and it continues afterwards. \
                   After a longer job the full waiting time starts again, so you can still come back to it.",
        },
        GuideSection {
            title: "If the PC does not sleep",
            body: "1. The Dashboard names what is keeping it awake. If that program should not count, choose Ignore next to it.\n\
                   2. Check that the mode is Automatic.\n\
                   3. The History page lists what kept the PC awake while you were away.\n\
                   4. If it says that a program keeps the screen on, close open video pages. \
                   Started as administrator, the app can also name that program.",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_operational_mode_notes() {
        assert_eq!(
            OperationalMode::GuardOff.status_note(),
            "Not doing anything. Your normal system power settings apply."
        );
        assert_eq!(
            OperationalMode::SmartGuard.status_note(),
            "The screen turns off and the PC sleeps when you are away and nothing is running."
        );
        assert_eq!(
            OperationalMode::BestPerformance.status_note(),
            "The screen and the PC stay on until you change this."
        );
    }

    #[test]
    fn old_history_reasons_become_readable() {
        assert_eq!(modern_reason("Human Idle (0s < 180s)"), None);
        assert_eq!(
            modern_reason("Agent CPU (ffmpeg.exe at 30.1% >= 2.0%)").unwrap(),
            "FFmpeg was working"
        );
        assert_eq!(
            modern_reason("Power Request (DISPLAY: vlc.exe)").unwrap(),
            "VLC was showing a video"
        );
        assert_eq!(
            modern_reason("Blocked by disk I/O: Adobe Premiere Pro.exe 9.1 MB/s (Disk 9.9 MB/s)")
                .unwrap(),
            "Premiere Pro was reading or writing files"
        );
        assert_eq!(
            modern_reason("Passive Media ()").unwrap(),
            "An app was playing"
        );
        assert_eq!(
            old_program("Blocked by disk I/O: Adobe Premiere Pro.exe 9.1 MB/s (Disk 9.9 MB/s)"),
            Some(("Adobe Premiere Pro.exe".to_string(), "Disk busy"))
        );
        assert_eq!(old_program("Whole-PC CPU (70% >= 60%)"), None);
    }

    #[test]
    fn test_mic_category_classification() {
        let meet = "zoom, teams, discord, slack, whatsapp, meet";
        let creative = "premiere, resolve, audacity, obs, reaper";
        assert_eq!(
            classify_mic_app("ms-teams.exe", meet, creative),
            MicAppCategory::Meeting
        );
        assert_eq!(
            classify_mic_app("Adobe Premiere Pro.exe", meet, creative),
            MicAppCategory::Creative
        );
        assert_eq!(
            classify_mic_app("random-tool.exe", meet, creative),
            MicAppCategory::Unknown
        );
    }
}
