#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![recursion_limit = "256"]

// Agent Power Guard - Native Entry Point

pub mod advisor;
pub mod agents;
pub mod checkup;
pub mod diag;
pub mod display;
pub mod evaluator;
pub mod fade;
pub mod intent;
pub mod jobs;
pub mod pads;
pub mod power;
pub mod probes;
pub mod qr;
pub mod reports;
pub mod signal;
#[cfg(test)]
mod situations;
pub mod story;
pub mod ui;
pub mod usage;
pub mod usb;
pub mod watt_calc;

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::diag::{open_browser_url, DiagSeverity, DiagnosticPhase, DiagnosticSession};
#[cfg(test)]
use crate::evaluator::Decision;
use crate::evaluator::{
    evaluate, ConditionStatus, EvalConfig, EvaluationState, LimitFrom, Metrics,
};
use crate::intent::{
    get_info_guide_sections, modern_reason, old_program, BlockerInfo, MediaPromptAction,
    MicCamSnapshot, OperationalMode, PowerRequestOwner, UserIntent, WakeClassification,
};
use crate::power::{get_battery_status, BatteryStatus};
use crate::signal::SuggestedThresholds;
use crate::ui::AgentPowerGuardApp;
use crate::watt_calc::{
    build_ai_watt_prompt, compute_power_projection, dedupe_clean_list, format_ram_sticks_summary,
    normalize_currency_input, parse_ai_watt_response, DetectedSystemSpecs, WattCalculatorState,
    MAJOR_CURRENCIES,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use eframe::egui;
use serde::{Deserialize, Serialize};
use sysinfo::{DiskRefreshKind, Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System};

#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LUID};
#[cfg(windows)]
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
#[cfg(windows)]
use windows_sys::Win32::System::Power::SetSuspendState;
#[cfg(windows)]
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
#[cfg(windows)]
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};
#[cfg(windows)]
use windows_sys::Win32::System::SystemInformation::GetTickCount;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
#[cfg(windows)]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;
/// Five minutes of live graphs, one value per second.
const HISTORY_LEN: usize = 300;
const DASHBOARD_HTML: &str = include_str!("../assets/dashboard.html");

// ----------------------------------------------------------------------------
// Configuration & Persistence
// ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerMode {
    Balanced,
    Work,
    Night,
    Away,
    Custom,
}

impl PowerMode {
    pub fn name(&self) -> &'static str {
        match self {
            PowerMode::Balanced => "Balanced",
            PowerMode::Work => "Work",
            PowerMode::Night => "Night",
            PowerMode::Away => "Away",
            PowerMode::Custom => "Custom",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name.trim().to_lowercase().as_str() {
            "work" => PowerMode::Work,
            "night" => PowerMode::Night,
            "away" => PowerMode::Away,
            "custom" => PowerMode::Custom,
            _ => PowerMode::Balanced,
        }
    }

    pub fn apply_to_config(&self, cfg: &mut AppConfig) {
        match self {
            PowerMode::Balanced => {
                cfg.idle_threshold_secs = 180;
                cfg.monitor_timeout_mins = 2;
                cfg.agent_cpu_threshold = 2.0;
                cfg.active_mode = PowerMode::Balanced;
            }
            PowerMode::Work => {
                cfg.idle_threshold_secs = 600;
                cfg.monitor_timeout_mins = 5;
                cfg.agent_cpu_threshold = 1.0;
                cfg.active_mode = PowerMode::Work;
            }
            PowerMode::Night => {
                cfg.idle_threshold_secs = 60;
                cfg.monitor_timeout_mins = 1;
                cfg.agent_cpu_threshold = 1.0;
                cfg.active_mode = PowerMode::Night;
            }
            PowerMode::Away => {
                cfg.idle_threshold_secs = 30;
                cfg.monitor_timeout_mins = 1;
                cfg.agent_cpu_threshold = 1.0;
                cfg.active_mode = PowerMode::Away;
            }
            PowerMode::Custom => {
                cfg.active_mode = PowerMode::Custom;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeTimer {
    pub id: String,
    pub time_str: String,
    pub label: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerMachine {
    pub id: String,
    pub name: String,
    pub url: String,
    pub token: String,
    pub permission: String, // "control" or "view"
    pub mac: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub guard_enabled: bool,

    // Thresholds
    pub idle_threshold_secs: u32,       // 10..=1800, default 180
    pub agent_cpu_threshold: f32,       // 0.5..=50.0, default 2.0
    pub agent_keywords: String,         // comma-separated
    pub download_threshold_kbps: f32,   // 50..=10000, default 100
    pub download_keywords: String,      // comma-separated (e.g. "idman, aria2, qbittorrent")
    pub pc_cpu_threshold: f32,          // 5..=90, default 30
    pub pc_disk_threshold_kbps: f32,    // 100..=50000, default 5000
    pub pc_net_threshold_kbps: f32,     // 10..=10000, default 100
    pub spike_filter_secs: u32,         // 1..=60, default 15
    pub monitor_timeout_mins: u32,      // 1..=30, default 3
    pub respect_display_requests: bool, // default true
    pub dark_mode: bool,                // default true
    pub run_at_startup: bool,           // default false

    // Per-condition toggles
    pub cond1_idle_enabled: bool,
    pub cond2_agent_cpu_enabled: bool,
    pub cond3_download_enabled: bool,
    pub cond4_pc_cpu_enabled: bool,
    pub cond5_pc_disk_enabled: bool,
    pub cond6_pc_net_enabled: bool,
    pub cond7_spike_filter_enabled: bool,
    pub cond8_monitor_timeout_enabled: bool,
    pub cond9_power_requests_enabled: bool,

    // Advanced features: GPU, Mic/Cam, Grace, Energy, Web Server
    pub cond11_mic_cam_enabled: bool,
    pub grace_period_secs: u32,    // 5..=60, default 30
    pub record_energy_data: bool,  // default true
    pub active_watts: f32,         // default 150.0
    pub monitor_watts: f32,        // default 50.0
    pub sleep_watts: f32,          // default 3.0
    pub electricity_rate_kwh: f32, // default 0.15
    pub web_server_port: u16,      // default 49281
    pub allow_lan_access: bool,    // default false (loopback only)
    pub ignored_processes: String, // comma-separated parts of system process names
    /// Programs the person does not want to count, without ".exe", in lower case.
    pub ignored_apps: Vec<String>,
    /// The mode was picked in this version. Before 1.4 a profile did not leave "Always on".
    pub mode_chosen: bool,

    // Suggestions for the ignore list (see `advisor.rs`)
    pub advisor: advisor::Advisor,
    pub advisor_auto: bool,
    pub advisor_url: String,
    pub advisor_model: String,
    pub suggestions: Vec<advisor::Suggestion>,

    // Phase 2.1: Block History
    pub block_history_enabled: bool,
    /// What the PC and its programs used, for the insights
    pub record_usage: bool,
    pub block_history_retention_days: u32,
    /// How long the timeline is kept
    pub timeline_days: u32,

    // Phase 2.2: Notifications
    pub notify_ntfy_url: String,
    pub notify_ntfy_token: String,
    pub notify_telegram_token: String,
    pub notify_telegram_chat_id: String,
    pub notify_webhook_url: String,
    pub notify_on_sleep_imminent: bool,
    pub notify_on_blocked_long: bool,
    pub notify_blocked_long_hours: u32,
    pub notify_on_lease_ended: bool,
    pub notify_on_pc_woke: bool,
    pub notify_on_guard_paused_long: bool,
    pub notify_guard_paused_hours: u32,

    // Phase 2.3: Opt-in Update Check
    pub check_for_updates: bool,
    pub last_update_check_epoch_secs: u64,

    // Phase 3.1: Modes & Schedules
    pub active_mode: PowerMode,
    pub quiet_hours_enabled: bool,
    pub quiet_hours_start: String,
    pub quiet_hours_end: String,
    pub quiet_hours_mode: PowerMode,
    pub stay_awake_until_epoch_secs: Option<u64>,
    pub sleep_after_lease: bool,

    // Phase 3.2: Wake Timers
    pub wake_timers: Vec<WakeTimer>,

    // Phase 3.3: Laptop Awareness & Battery Profile
    pub battery_profile_enabled: bool,
    pub battery_idle_threshold_secs: u32,
    pub battery_agent_cpu_threshold: f32,
    pub low_battery_auto_sleep_enabled: bool,
    pub low_battery_percent_threshold: u8,

    // Phase 3.4: Accurate Energy, Carbon Grid & Currency
    pub carbon_region: String,
    pub custom_carbon_g_kwh: f32,
    pub currency_symbol: String,

    // Phase 5.3: Multi-Machine Dashboard Peers
    pub peers: Vec<PeerMachine>,

    // Intent-Aware Sleep Engine & Adaptive Controls
    pub operational_mode_name: String, // "smart_guard" | "guard_off" | "best_performance"
    /// Recognise well-known programs that are working (see `jobs.rs`).
    pub detect_known_jobs: bool,
    /// Notice agents by the time their session files were last written.
    pub detect_agent_sessions: bool,
    /// The system's own screen-off times (plugged in, battery) from before this app set them, in
    /// seconds. Put back when the app is off, closed or removed.
    pub original_display_timeouts: Option<(u32, u32)>,
    pub filter_busy_count: u32,
    pub filter_quiet_count: u32,
    pub disk_noise_processes: String,
    pub nic_allowlist_override: String,
    /// How long music and films count without a touch. 0 means as long as they play.
    pub music_limit_mins: u32,
    pub video_limit_mins: u32,
    /// How long to stay awake for an agent that waits for an answer. 0 means until it has one.
    pub agent_wait_mins: u32,
    pub notify_on_agent_waiting: bool,
    pub mic_meeting_apps: String,
    pub mic_creative_apps: String,
    pub lease_idle_mins: u32,
    pub lease_auto_expire_enabled: bool,
    pub lease_auto_expire_mins: u32,
    pub ignored_power_owners: String,
    pub protect_monitor_audio: bool,
    pub unattended_wake_secs: u32,
    /// Suggestions the person does not want to see again
    pub hidden_tips: Vec<String>,
    /// Counts up when a better default replaces an old one. Missing in old files, so 0 there.
    #[serde(default)]
    pub settings_version: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            guard_enabled: true,
            idle_threshold_secs: 180,
            agent_cpu_threshold: 2.0,
            // Common tools are recognised without being listed here.
            agent_keywords: String::new(),
            download_threshold_kbps: 100.0,
            download_keywords: "idman, aria2, qbittorrent, fdm".to_string(),
            pc_cpu_threshold: 30.0,
            pc_disk_threshold_kbps: 10000.0,
            pc_net_threshold_kbps: 200.0,
            spike_filter_secs: 15,
            monitor_timeout_mins: 2,
            respect_display_requests: true,
            dark_mode: true,
            run_at_startup: false,

            cond1_idle_enabled: true,
            cond2_agent_cpu_enabled: true,
            cond3_download_enabled: true,
            cond4_pc_cpu_enabled: true,
            cond5_pc_disk_enabled: true,
            cond6_pc_net_enabled: true,
            cond7_spike_filter_enabled: true,
            cond8_monitor_timeout_enabled: true,
            cond9_power_requests_enabled: true,

            cond11_mic_cam_enabled: true,
            grace_period_secs: 30,
            record_energy_data: true,
            active_watts: 150.0,
            monitor_watts: 50.0,
            sleep_watts: 3.0,
            electricity_rate_kwh: 0.15,
            web_server_port: 49281,
            allow_lan_access: false,
            ignored_processes: "system, registry, smss, csrss, wininit, services, lsass, svchost, fontdrvhost, dwm".to_string(),
            ignored_apps: Vec::new(),
            mode_chosen: false,
            advisor: advisor::Advisor::Off,
            advisor_auto: false,
            advisor_url: String::new(),
            advisor_model: String::new(),
            suggestions: Vec::new(),

            block_history_enabled: true,
            record_usage: true,
            block_history_retention_days: 14,
            timeline_days: 400,

            notify_ntfy_url: String::new(),
            notify_ntfy_token: String::new(),
            notify_telegram_token: String::new(),
            notify_telegram_chat_id: String::new(),
            notify_webhook_url: String::new(),
            notify_on_sleep_imminent: true,
            notify_on_blocked_long: true,
            notify_blocked_long_hours: 2,
            notify_on_lease_ended: true,
            notify_on_pc_woke: false,
            notify_on_guard_paused_long: false,
            notify_guard_paused_hours: 2,

            check_for_updates: false,
            last_update_check_epoch_secs: 0,

            active_mode: PowerMode::Balanced,
            quiet_hours_enabled: false,
            quiet_hours_start: "23:00".to_string(),
            quiet_hours_end: "07:00".to_string(),
            quiet_hours_mode: PowerMode::Night,
            stay_awake_until_epoch_secs: None,
            sleep_after_lease: false,

            wake_timers: Vec::new(),

            battery_profile_enabled: true,
            battery_idle_threshold_secs: 180,
            battery_agent_cpu_threshold: 1.0,
            low_battery_auto_sleep_enabled: true,
            low_battery_percent_threshold: 15,

            carbon_region: "Global Average".to_string(),
            custom_carbon_g_kwh: 436.0,
            currency_symbol: "$".to_string(),

            peers: Vec::new(),

            operational_mode_name: "smart_guard".to_string(),
            detect_known_jobs: true,
            detect_agent_sessions: true,
            original_display_timeouts: None,
            filter_busy_count: 8,
            filter_quiet_count: 2,
            disk_noise_processes: "msmpeng, mpdefendercoreservice, searchindexer, searchprotocolhost, searchfilterhost, tiworker, trustedinstaller, wuauclt, usoclient, svchost, system, registry, smss, csrss, lsass, vssvc, dwm, fontdrvhost, onedrive, dropbox, googledrivefs".to_string(),
            nic_allowlist_override: String::new(),
            music_limit_mins: 120,
            video_limit_mins: 240,
            agent_wait_mins: 15,
            notify_on_agent_waiting: true,
            mic_meeting_apps: "zoom, teams, ms-teams, webex, discord, slack, meet, whatsapp, skype, facetime".to_string(),
            mic_creative_apps: "premiere, resolve, davinci, audacity, ableton, fl64, reaper, cubase, obs, vegas, audition, protools".to_string(),
            lease_idle_mins: 15,
            lease_auto_expire_enabled: false,
            lease_auto_expire_mins: 30,
            ignored_power_owners: String::new(),
            protect_monitor_audio: true,
            unattended_wake_secs: 120,
            hidden_tips: Vec::new(),
            settings_version: 1,
        }
    }
}

/// Settings that are put back together.
macro_rules! settings_group {
    ($reset:ident, $same:ident: $($field:ident),+ $(,)?) => {
        impl AppConfig {
            pub fn $reset(&mut self) {
                let normal = Self::default();
                $(self.$field = normal.$field;)+
            }

            pub fn $same(&self) -> bool {
                let normal = Self::default();
                $(self.$field == normal.$field)&&+
            }
        }
    };
}

settings_group!(reset_timing, timing_is_normal:
    active_mode, idle_threshold_secs, monitor_timeout_mins, cond1_idle_enabled,
    cond8_monitor_timeout_enabled, grace_period_secs, quiet_hours_enabled, quiet_hours_start,
    quiet_hours_end, quiet_hours_mode, sleep_after_lease, unattended_wake_secs,
    battery_profile_enabled, battery_idle_threshold_secs, battery_agent_cpu_threshold,
    low_battery_auto_sleep_enabled, low_battery_percent_threshold,
);

settings_group!(reset_rules, rules_are_normal:
    detect_known_jobs, detect_agent_sessions, agent_keywords, agent_cpu_threshold,
    download_threshold_kbps, download_keywords, pc_cpu_threshold, pc_disk_threshold_kbps,
    pc_net_threshold_kbps, spike_filter_secs, filter_busy_count, filter_quiet_count,
    respect_display_requests, cond2_agent_cpu_enabled, cond3_download_enabled,
    cond4_pc_cpu_enabled, cond5_pc_disk_enabled, cond6_pc_net_enabled,
    cond7_spike_filter_enabled, cond9_power_requests_enabled, cond11_mic_cam_enabled,
    disk_noise_processes, nic_allowlist_override, music_limit_mins, video_limit_mins,
    mic_meeting_apps, mic_creative_apps, lease_idle_mins, lease_auto_expire_enabled,
    lease_auto_expire_mins, ignored_power_owners, ignored_processes, protect_monitor_audio,
);

impl AppConfig {
    /// "screen off after 2 minutes, sleep after 3 minutes"
    pub fn timing_text(&self) -> String {
        self.timing_text_for(self.idle_threshold_secs)
    }

    /// The same with another time for sleep, for example the one on battery.
    pub fn timing_text_for(&self, sleep: u32) -> String {
        use checkup::span;
        let screen = self.monitor_timeout_mins.saturating_mul(60);
        if !self.cond8_monitor_timeout_enabled || screen >= sleep {
            format!("sleep after {}", span(sleep))
        } else {
            format!(
                "screen off after {}, sleep after {}",
                span(screen),
                span(sleep)
            )
        }
    }

    /// Takes over a better default, unless the person chose something else. True if changed.
    fn bring_up_to_date(&mut self) -> bool {
        if self.settings_version >= 1 {
            return false;
        }
        // One minute on battery was too short for almost everyone
        if self.battery_idle_threshold_secs == 60 {
            self.battery_idle_threshold_secs = 180;
        }
        self.settings_version = 1;
        true
    }

    pub fn resolved_operational_mode(&self) -> OperationalMode {
        let parsed = OperationalMode::from_api_str(&self.operational_mode_name)
            .unwrap_or(OperationalMode::SmartGuard);
        if !self.guard_enabled && parsed == OperationalMode::SmartGuard {
            OperationalMode::GuardOff
        } else {
            parsed
        }
    }

    pub fn set_operational_mode(&mut self, mode: OperationalMode) {
        self.operational_mode_name = mode.api_key().to_string();
        self.guard_enabled = mode != OperationalMode::GuardOff;
    }

    pub fn to_eval_config(&self, in_quiet_hours: bool) -> EvalConfig {
        let qm_id = match self.quiet_hours_mode {
            PowerMode::Night => 1,
            PowerMode::Away => 2,
            _ => 0,
        };
        EvalConfig {
            operational_mode: self.resolved_operational_mode(),
            guard_enabled: self.guard_enabled,
            idle_threshold_secs: self.idle_threshold_secs,
            agent_cpu_threshold: self.agent_cpu_threshold,
            download_threshold_kbps: self.download_threshold_kbps,
            pc_cpu_threshold: self.pc_cpu_threshold,
            pc_disk_threshold_kbps: self.pc_disk_threshold_kbps,
            pc_net_threshold_kbps: self.pc_net_threshold_kbps,
            spike_filter_secs: self.spike_filter_secs,
            monitor_timeout_mins: self.monitor_timeout_mins,
            respect_display_requests: self.respect_display_requests,
            grace_period_secs: self.grace_period_secs,

            filter_busy_count: self.filter_busy_count,
            filter_quiet_count: self.filter_quiet_count,
            fast_filter_window_secs: 10,
            fast_filter_busy_count: 4,
            fast_filter_quiet_count: 1,

            cond1_idle_enabled: self.cond1_idle_enabled,
            cond2_agent_cpu_enabled: self.cond2_agent_cpu_enabled,
            cond3_download_enabled: self.cond3_download_enabled,
            cond4_pc_cpu_enabled: self.cond4_pc_cpu_enabled,
            cond5_pc_disk_enabled: self.cond5_pc_disk_enabled,
            cond6_pc_net_enabled: self.cond6_pc_net_enabled,
            cond7_spike_filter_enabled: self.cond7_spike_filter_enabled,
            cond8_monitor_timeout_enabled: self.cond8_monitor_timeout_enabled,
            cond9_power_requests_enabled: self.cond9_power_requests_enabled,
            cond11_mic_cam_enabled: self.cond11_mic_cam_enabled,

            in_quiet_hours,
            quiet_hours_mode_id: qm_id,
            sleep_after_lease: self.sleep_after_lease,
            battery_profile_enabled: self.battery_profile_enabled,
            battery_idle_threshold_secs: self.battery_idle_threshold_secs,
            battery_agent_cpu_threshold: self.battery_agent_cpu_threshold,
            low_battery_auto_sleep_enabled: self.low_battery_auto_sleep_enabled,
            low_battery_percent_threshold: self.low_battery_percent_threshold,

            music_limit_mins: self.music_limit_mins,
            video_limit_mins: self.video_limit_mins,

            mic_meeting_apps: self.mic_meeting_apps.clone(),
            mic_creative_apps: self.mic_creative_apps.clone(),

            lease_idle_mins: self.lease_idle_mins,
            lease_auto_expire_enabled: self.lease_auto_expire_enabled,
            lease_auto_expire_mins: self.lease_auto_expire_mins,

            ignored_power_owners: self.ignored_power_owners.clone(),
            protect_monitor_audio: self.protect_monitor_audio,
            unattended_wake_secs: self.unattended_wake_secs,
        }
    }
}

fn get_config_path() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let dir = PathBuf::from(appdata).join("AgentPowerGuard");
            let _ = std::fs::create_dir_all(&dir);
            return dir.join("config.json");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let dir = PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("AgentPowerGuard");
            let _ = std::fs::create_dir_all(&dir);
            return dir.join("config.json");
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            let dir = PathBuf::from(xdg).join("agent-power-guard");
            let _ = std::fs::create_dir_all(&dir);
            return dir.join("config.json");
        } else if let Ok(home) = std::env::var("HOME") {
            let dir = PathBuf::from(home)
                .join(".config")
                .join("agent-power-guard");
            let _ = std::fs::create_dir_all(&dir);
            return dir.join("config.json");
        }
    }

    PathBuf::from("config.json")
}

fn get_energy_history_path() -> PathBuf {
    get_config_path()
        .parent()
        .unwrap_or(&PathBuf::from("."))
        .join("energy_history.json")
}

fn get_block_history_path() -> PathBuf {
    get_config_path()
        .parent()
        .unwrap_or(&PathBuf::from("."))
        .join("block_history.jsonl")
}

fn get_api_token_path() -> PathBuf {
    get_config_path()
        .parent()
        .unwrap_or(&PathBuf::from("."))
        .join("api_token.txt")
}

#[cfg(unix)]
fn set_user_only_permissions(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_user_only_permissions(_path: &std::path::Path) {}

fn fallback_random_token() -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut s = String::new();
    for i in 0..4 {
        let mut hasher = DefaultHasher::new();
        SystemTime::now().hash(&mut hasher);
        std::process::id().hash(&mut hasher);
        i.hash(&mut hasher);
        (&s as *const _ as usize).hash(&mut hasher);
        use std::fmt::Write;
        let _ = write!(s, "{:016x}", hasher.finish());
    }
    s.truncate(64);
    s
}

pub fn generate_crypto_token() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{
            BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        };
        let mut buf = [0u8; 32];
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status == 0 {
            let mut s = String::with_capacity(64);
            for byte in buf {
                use std::fmt::Write;
                let _ = write!(s, "{:02x}", byte);
            }
            return s;
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let mut buf = [0u8; 32];
            if f.read_exact(&mut buf).is_ok() {
                let mut s = String::with_capacity(64);
                for byte in buf {
                    use std::fmt::Write;
                    let _ = write!(s, "{:02x}", byte);
                }
                return s;
            }
        }
    }

    fallback_random_token()
}

pub fn get_or_create_api_token() -> String {
    let path = get_api_token_path();
    if let Ok(content) = std::fs::read_to_string(&path) {
        let trimmed = content.trim();
        if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return trimmed.to_string();
        }
    }

    let token = generate_crypto_token();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(&path, &token).is_ok() {
        set_user_only_permissions(&path);
    }
    token
}

pub fn regenerate_api_token() -> String {
    let path = get_api_token_path();
    let token = generate_crypto_token();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(&path, &token).is_ok() {
        set_user_only_permissions(&path);
    }
    token
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

use std::collections::HashMap;
use std::net::IpAddr;

pub struct RateLimiter {
    failures: Mutex<HashMap<IpAddr, Vec<Instant>>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self {
            failures: Mutex::new(HashMap::new()),
        }
    }

    pub fn check_allowed(&self, ip: IpAddr) -> bool {
        let mut map = self.failures.lock().unwrap();
        let now = Instant::now();
        if let Some(timestamps) = map.get_mut(&ip) {
            timestamps.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
            timestamps.len() < 10
        } else {
            true
        }
    }

    pub fn record_failure(&self, ip: IpAddr) {
        let mut map = self.failures.lock().unwrap();
        let now = Instant::now();
        let timestamps = map.entry(ip).or_default();
        timestamps.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        timestamps.push(now);
    }

    pub fn record_success(&self, ip: IpAddr) {
        let mut map = self.failures.lock().unwrap();
        map.remove(&ip);
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let path = get_config_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content) {
                cfg.currency_symbol = match normalize_currency_input(&cfg.currency_symbol) {
                    sign if sign.is_empty() => Self::default().currency_symbol,
                    sign => sign,
                };
                if cfg.bring_up_to_date() {
                    cfg.save();
                }
                return cfg;
            }
        }
        let default_cfg = Self::default();
        let _ = default_cfg.save();
        default_cfg
    }

    pub fn save(&self) -> bool {
        let path = get_config_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            return std::fs::write(path, json).is_ok();
        }
        false
    }
}

// ----------------------------------------------------------------------------
// Energy History & Data Models
// ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    History,
    Savings,
    Timing,
    Rules,
    Ignored,
    Tools,
    Remote,
    Alerts,
    SelfTest,
    App,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockRecord {
    pub start_epoch_secs: u64,
    pub end_epoch_secs: u64,
    pub duration_secs: u64,
    pub primary_blocker: String,
    pub all_blockers: Vec<String>,
    /// Which programs were responsible, and for how long.
    #[serde(default)]
    pub programs: Vec<advisor::BlockedBy>,
}

/// Shorter waits are not worth a line in the history.
const MIN_HISTORY_SECS: u64 = 10;

#[derive(Debug, Clone)]
pub struct LastNightSummary {
    pub total_blocked_secs: u64,
    pub top_blocker: Option<String>,
    pub event_count: usize,
}

pub fn calculate_last_night_summary(history: &[BlockRecord], now_epoch: u64) -> LastNightSummary {
    let window_start = now_epoch.saturating_sub(12 * 3600);
    let overnight_records: Vec<&BlockRecord> = history
        .iter()
        .filter(|r| r.end_epoch_secs >= window_start)
        .collect();

    let total_secs: u64 = overnight_records.iter().map(|r| r.duration_secs).sum();
    let mut map: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    for r in &overnight_records {
        *map.entry(r.primary_blocker.clone()).or_insert(0) += r.duration_secs;
    }
    let top_blocker = map
        .into_iter()
        .max_by_key(|(_, secs)| *secs)
        .map(|(name, _)| name);

    LastNightSummary {
        total_blocked_secs: total_secs,
        top_blocker,
        event_count: overnight_records.len(),
    }
}

pub fn format_human_duration(secs: u64) -> String {
    if secs >= 3600 {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{}h {}m", h, m)
    } else if secs >= 60 {
        let m = secs / 60;
        let s = secs % 60;
        format!("{}m {}s", m, s)
    } else {
        format!("{}s", secs)
    }
}

pub fn is_newer_version(remote: &str, current: &str) -> bool {
    let parse_parts = |s: &str| -> Vec<u32> {
        s.trim()
            .trim_start_matches('v')
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .filter_map(|p| p.parse::<u32>().ok())
            .collect()
    };
    let r = parse_parts(remote);
    let c = parse_parts(current);
    for i in 0..r.len().max(c.len()) {
        let rv = r.get(i).copied().unwrap_or(0);
        let cv = c.get(i).copied().unwrap_or(0);
        if rv > cv {
            return true;
        } else if rv < cv {
            return false;
        }
    }
    false
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum NotificationEvent {
    SleepImminent { countdown_secs: u32 },
    BlockedLong { hours: u32, blocker: String },
    LeaseEnded { reason: String },
    ZombieLease { reason: String, idle_mins: u64 },
    MediaPrompt { app: String, title: String },
    AgentWaiting { agent: String },
    PcWoke,
    GuardPausedLong { hours: u32 },
    BestPerfLockedLong { hours: u32 },
    TestMessage,
}

impl NotificationEvent {
    pub fn title_and_message(&self) -> (String, String) {
        match self {
            NotificationEvent::SleepImminent { countdown_secs } => (
                "Agent Power Guard: Sleep Imminent".to_string(),
                format!(
                    "All conditions pass. PC will sleep in {} seconds.",
                    countdown_secs
                ),
            ),
            NotificationEvent::BlockedLong { hours, blocker } => (
                "Agent Power Guard: Machine Blocked".to_string(),
                format!(
                    "PC has been kept awake for > {} hours by: {}",
                    hours, blocker
                ),
            ),
            NotificationEvent::LeaseEnded { reason } => (
                "Agent Power Guard: Lease Concluded".to_string(),
                format!("Agent lease '{}' has concluded.", reason),
            ),
            NotificationEvent::ZombieLease { reason, idle_mins } => (
                "Agent Power Guard: Lease Looks Hung".to_string(),
                format!(
                    "PID-bound lease '{}' has used ~0% CPU & disk for {} minutes.",
                    reason, idle_mins
                ),
            ),
            NotificationEvent::MediaPrompt { app, title } => (
                "Agent Power Guard: Still listening?".to_string(),
                format!(
                    "{} is still playing{}. The sound goes down slowly, and then the PC sleeps.",
                    jobs::friendly_name(app),
                    if title.is_empty() {
                        String::new()
                    } else {
                        format!(" '{}'", title)
                    }
                ),
            ),
            NotificationEvent::AgentWaiting { agent } => (
                format!("Agent Power Guard: {} is waiting", agent),
                format!("{} asked you something and waits for your answer.", agent),
            ),
            NotificationEvent::PcWoke => (
                "Agent Power Guard: System Resumed".to_string(),
                "PC has resumed from sleep and monitoring is active.".to_string(),
            ),
            NotificationEvent::GuardPausedLong { hours } => (
                "Agent Power Guard: Guard Paused".to_string(),
                format!("Watchdog has been in Guard Off mode for > {} hours.", hours),
            ),
            NotificationEvent::BestPerfLockedLong { hours } => (
                "Agent Power Guard: Best Performance Lock Active".to_string(),
                format!(
                    "Best Performance (locked awake) has remained active for > {} hours.",
                    hours
                ),
            ),
            NotificationEvent::TestMessage => (
                "Agent Power Guard: Test Alert".to_string(),
                "This is a test notification from Agent Power Guard.".to_string(),
            ),
        }
    }

    pub fn event_name(&self) -> &'static str {
        match self {
            NotificationEvent::SleepImminent { .. } => "sleep_imminent",
            NotificationEvent::BlockedLong { .. } => "blocked_long",
            NotificationEvent::LeaseEnded { .. } => "lease_ended",
            NotificationEvent::ZombieLease { .. } => "zombie_lease",
            NotificationEvent::MediaPrompt { .. } => "media_prompt",
            NotificationEvent::AgentWaiting { .. } => "agent_waiting",
            NotificationEvent::PcWoke => "pc_woke",
            NotificationEvent::GuardPausedLong { .. } => "guard_paused_long",
            NotificationEvent::BestPerfLockedLong { .. } => "best_perf_locked_long",
            NotificationEvent::TestMessage => "test",
        }
    }
}

pub fn send_notification(config: &AppConfig, event: &NotificationEvent) {
    let ntfy_url = config.notify_ntfy_url.trim().to_string();
    let ntfy_token = config.notify_ntfy_token.trim().to_string();
    let tg_token = config.notify_telegram_token.trim().to_string();
    let tg_chat = config.notify_telegram_chat_id.trim().to_string();
    let webhook_url = config.notify_webhook_url.trim().to_string();

    if ntfy_url.is_empty() && (tg_token.is_empty() || tg_chat.is_empty()) && webhook_url.is_empty()
    {
        return;
    }

    let (title, message) = event.title_and_message();
    let event_name = event.event_name().to_string();
    let now_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    std::thread::spawn(move || {
        // 1. ntfy
        if !ntfy_url.is_empty() {
            let mut cmd = Command::new("curl");
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.args([
                "-s",
                "--max-time",
                "10",
                "--connect-timeout",
                "5",
                "-X",
                "POST",
            ]);
            cmd.args(["-H", &format!("Title: {}", title)]);
            if !ntfy_token.is_empty() {
                cmd.args(["-H", &format!("Authorization: Bearer {}", ntfy_token)]);
            }
            cmd.args(["-d", &message, &ntfy_url]);
            let _ = cmd.status();
        }

        // 2. Telegram
        if !tg_token.is_empty() && !tg_chat.is_empty() {
            let url = format!("https://api.telegram.org/bot{}/sendMessage", tg_token);
            let mut cmd = Command::new("curl");
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.args([
                "-s",
                "--max-time",
                "10",
                "--connect-timeout",
                "5",
                "-X",
                "POST",
                &url,
            ]);
            cmd.args(["-d", &format!("chat_id={}", tg_chat)]);
            cmd.args([
                "--data-urlencode",
                &format!("text={}\n\n{}", title, message),
            ]);
            let _ = cmd.status();
        }

        // 3. Webhook
        if !webhook_url.is_empty() {
            let payload = serde_json::json!({
                "event": event_name,
                "title": title,
                "message": message,
                "timestamp": now_epoch,
            });
            let mut cmd = Command::new("curl");
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.args([
                "-s",
                "--max-time",
                "10",
                "--connect-timeout",
                "5",
                "-X",
                "POST",
                &webhook_url,
            ]);
            cmd.args(["-H", "Content-Type: application/json"]);
            cmd.args(["-d", &payload.to_string()]);
            let _ = cmd.status();
        }
    });
}

pub fn check_and_rotate_block_history() {
    let path = get_block_history_path();
    if let Ok(metadata) = std::fs::metadata(&path) {
        if metadata.len() > 5 * 1024 * 1024 {
            if let Ok(content) = std::fs::read_to_string(&path) {
                let lines: Vec<&str> = content.lines().collect();
                if lines.len() > 1000 {
                    let keep = &lines[lines.len() - 1000..];
                    let new_content = keep.join("\n") + "\n";
                    let _ = std::fs::write(&path, new_content);
                }
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Phase 3: Battery Status, Carbon Grid & Scheduling
// ----------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct CarbonRegion {
    pub name: &'static str,
    pub g_per_kwh: f32,
    pub source: &'static str,
}

pub fn get_carbon_regions() -> &'static [CarbonRegion] {
    &[
        CarbonRegion {
            name: "Global Average",
            g_per_kwh: 436.0,
            source: "IEA 2024",
        },
        CarbonRegion {
            name: "United States (Avg)",
            g_per_kwh: 368.0,
            source: "EPA eGRID 2023",
        },
        CarbonRegion {
            name: "US - California (CAMX)",
            g_per_kwh: 205.0,
            source: "EPA eGRID 2023",
        },
        CarbonRegion {
            name: "US - Texas (ERCO)",
            g_per_kwh: 380.0,
            source: "EPA eGRID 2023",
        },
        CarbonRegion {
            name: "European Union (Avg)",
            g_per_kwh: 230.0,
            source: "EEA 2023",
        },
        CarbonRegion {
            name: "United Kingdom",
            g_per_kwh: 148.0,
            source: "National Grid ESO 2023",
        },
        CarbonRegion {
            name: "Germany",
            g_per_kwh: 380.0,
            source: "UBA 2023",
        },
        CarbonRegion {
            name: "France",
            g_per_kwh: 52.0,
            source: "RTE 2023",
        },
        CarbonRegion {
            name: "India",
            g_per_kwh: 713.0,
            source: "CEA 2023",
        },
        CarbonRegion {
            name: "Australia",
            g_per_kwh: 510.0,
            source: "DCCEEW 2023",
        },
        CarbonRegion {
            name: "Custom",
            g_per_kwh: 400.0,
            source: "User Configured",
        },
    ]
}

pub fn get_carbon_factor_kg(config: &AppConfig) -> f64 {
    if config.carbon_region == "Custom" {
        (config.custom_carbon_g_kwh.max(0.0) as f64) / 1000.0
    } else {
        let regions = get_carbon_regions();
        let g = regions
            .iter()
            .find(|r| r.name == config.carbon_region)
            .map(|r| r.g_per_kwh)
            .unwrap_or(436.0);
        (g as f64) / 1000.0
    }
}

/// How far the local clock is ahead of UTC.
pub fn local_offset_secs() -> i64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
        let (utc, local) = unsafe {
            let mut utc: SYSTEMTIME = std::mem::zeroed();
            let mut local: SYSTEMTIME = std::mem::zeroed();
            GetSystemTime(&mut utc);
            GetLocalTime(&mut local);
            (utc, local)
        };
        let date = |t: &SYSTEMTIME| (t.wYear, t.wMonth, t.wDay);
        let minute = |t: &SYSTEMTIME| t.wHour as i64 * 60 + t.wMinute as i64;
        let day = match date(&local).cmp(&date(&utc)) {
            std::cmp::Ordering::Less => -1440,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1440,
        };
        // Zones are whole quarters of an hour. Rounding hides a minute that just changed.
        let minutes = minute(&local) - minute(&utc) + day;
        (minutes as f64 / 15.0).round() as i64 * 900
    }
    #[cfg(not(windows))]
    {
        // Read again every hour, for the change to summer time.
        static LAST: Mutex<Option<(Instant, i64)>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap();
        if let Some((at, offset)) = *last {
            if at.elapsed() < Duration::from_secs(3600) {
                return offset;
            }
        }
        let text = Command::new("date").arg("+%z").output();
        let offset = text
            .ok()
            .and_then(|o| parse_zone(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or(0);
        *last = Some((Instant::now(), offset));
        offset
    }
}

/// "+0530" as seconds
#[cfg(any(not(windows), test))]
fn parse_zone(text: &str) -> Option<i64> {
    let text = text.trim();
    let value: i64 = text.get(1..5)?.parse().ok()?;
    let secs = value / 100 * 3600 + value % 100 * 60;
    Some(if text.starts_with('-') { -secs } else { secs })
}

pub fn get_local_hour_minute() -> (u32, u32) {
    let secs = (now_epoch() as i64 + local_offset_secs()).rem_euclid(86_400) as u32;
    (secs / 3600, secs % 3600 / 60)
}

pub fn is_in_quiet_hours(cur_h: u32, cur_m: u32, start_hhmm: &str, end_hhmm: &str) -> bool {
    let cur_mins = cur_h * 60 + cur_m;

    let parse_hhmm = |s: &str| -> Option<u32> {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() == 2 {
            let h = parts[0].trim().parse::<u32>().ok()?;
            let m = parts[1].trim().parse::<u32>().ok()?;
            Some(h * 60 + m)
        } else {
            None
        }
    };

    let start = parse_hhmm(start_hhmm).unwrap_or(23 * 60);
    let end = parse_hhmm(end_hhmm).unwrap_or(7 * 60);

    if start <= end {
        cur_mins >= start && cur_mins < end
    } else {
        cur_mins >= start || cur_mins < end
    }
}

pub fn schedule_os_wake(timer: &WakeTimer) {
    if !timer.enabled {
        return;
    }
    #[cfg(windows)]
    {
        let parts: Vec<&str> = timer.time_str.split(':').collect();
        if parts.len() == 2 {
            let task_name = format!("AgentPowerGuard_Wake_{}", timer.id);
            let time_formatted = format!("{}:00", timer.time_str);
            let ps_cmd = format!(
                "try {{ $action = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument '/c exit'; \
                 $trigger = New-ScheduledTaskTrigger -Daily -At '{}'; \
                 $settings = New-ScheduledTaskSettingsSet -WakeToRun; \
                 Register-ScheduledTask -TaskName '{}' -Action $action -Trigger $trigger -Settings $settings -Force }} catch {{}}",
                time_formatted, task_name
            );
            let _ = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("rtcwake").args(["-m", "no", "-l"]).status();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("pmset")
            .args(["schedule", "wake", &timer.time_str])
            .status();
    }
}

pub fn remove_os_wake(timer_id: &str) {
    let _ = timer_id;
    #[cfg(windows)]
    {
        let task_name = format!("AgentPowerGuard_Wake_{}", timer_id);
        let _ = Command::new("schtasks")
            .args(["/Delete", "/TN", &task_name, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnergyFilter {
    All,
    Today,
    Last7Days,
    ThisMonth,
    ThisYear,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnergyRecord {
    pub id: u64,
    pub timestamp: u64,
    pub event_type: String, // "sleep", "monitor_off"
    pub start_time: String,
    pub duration_secs: u64,
    pub active_watts: f32,
    pub idle_watts: f32,
    pub watts_saved_avg: f32,
    pub kwh_saved: f64,
    pub cost_saved: f64,
}

fn format_epoch_local(epoch: u64) -> String {
    let epoch = epoch.saturating_add_signed(local_offset_secs());
    let days = epoch / 86400;
    let secs_of_day = epoch % 86400;
    let hours = secs_of_day / 3600;
    let minutes = (secs_of_day % 3600) / 60;
    let seconds = secs_of_day % 60;

    let mut year = 1970;
    let mut d = days;
    loop {
        let leap = if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
            1
        } else {
            0
        };
        let days_in_year = 365 + leap;
        if d >= days_in_year {
            d -= days_in_year;
            year += 1;
        } else {
            break;
        }
    }
    let leap = if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
        1
    } else {
        0
    };
    let month_days = [31, 28 + leap, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 1;
    for &md in &month_days {
        if d >= md {
            d -= md;
            month += 1;
        } else {
            break;
        }
    }
    let day = d + 1;
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, month, day, hours, minutes, seconds
    )
}

// ----------------------------------------------------------------------------
// Shared State & Condition Evaluation
// ----------------------------------------------------------------------------

// ConditionStatus, Metrics, EvaluationState, Decision, and evaluate() live in src/evaluator.rs.

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcessCpuInfo {
    pub name: String,
    pub cpu_pct: f32,
    pub is_agent: bool,
    pub is_ignored: bool,
}

#[derive(Debug, Clone)]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ReleaseEntry {
    pub tag: String,
    pub name: String,
    pub published_at: String,
    pub body: String,
    pub prerelease: bool,
    pub assets: Vec<ReleaseAssetInfo>,
}

pub struct SharedState {
    pub config: AppConfig,
    pub config_dirty: bool,

    // Sleep countdown
    pub countdown_secs: u32,
    pub countdown_max: u32,

    // Real-time metrics
    pub live_idle_secs: u32,
    pub live_agent_cpu_pct: f32,
    pub live_agent_process_name: String,
    pub live_gpu_pct: f32,
    pub live_download_kbps: f32,
    pub live_download_process_name: String,
    pub live_pc_cpu_pct: f32,
    pub live_pc_disk_kbps: f32,
    pub live_pc_net_kbps: f32,
    pub live_mic_active: bool,
    pub live_cam_active: bool,
    pub live_mic_cam_app: String,
    pub live_power_display_active: bool,
    pub live_audio_render_active: bool,
    pub live_audio_render_peak: f32,
    pub live_audio_render_app: String,

    // Conditions
    pub cond1_idle: ConditionStatus,
    pub cond2_agent_cpu: ConditionStatus,
    pub cond3_download: ConditionStatus,
    pub cond4_pc_cpu: ConditionStatus,
    pub cond5_pc_disk: ConditionStatus,
    pub cond6_pc_net: ConditionStatus,
    pub cond7_spike_filter: ConditionStatus,
    pub cond8_monitor_timeout: ConditionStatus,
    pub cond9_power_requests: ConditionStatus,
    pub cond11_mic_cam: ConditionStatus,

    // Graphs history (120 seconds rolling)
    pub history_agent_cpu: VecDeque<f32>,
    pub history_gpu: VecDeque<f32>,
    pub history_pc_cpu: VecDeque<f32>,
    pub history_pc_disk: VecDeque<f32>,
    pub history_pc_net: VecDeque<f32>,

    // Blocker inspector banner
    pub blocker_banner_text: String,
    pub all_conditions_pass: bool,

    // Grace period & wall clock sleep detection
    pub last_wall_clock_secs: u64,
    pub pc_spike_sustained_counter: u32,
    pub grace_active: bool,
    pub postponed_until: Option<Instant>,

    // Agent Lease
    pub agent_lease_until: Option<Instant>,
    pub agent_lease_reason: String,
    pub agent_lease_pid: Option<u32>,

    // Security & Auth
    pub api_token: String,

    // Network / WoL
    pub local_ip: String,
    pub mac_address: String,

    // Energy Tracking
    pub energy_history: Vec<EnergyRecord>,
    pub energy_filter: EnergyFilter,
    pub page: Page,
    pub monitor_standby_start: Option<Instant>,

    // Phase 2.1: Block History
    pub block_history: Vec<BlockRecord>,
    pub current_block_start_epoch_secs: Option<u64>,
    pub current_primary_blocker: Option<String>,
    pub current_all_blockers: Vec<String>,
    pub current_programs: Vec<advisor::BlockedBy>,
    pub usage: usage::Log,
    pub story: story::Log,

    pub advisor_busy: bool,
    pub advisor_error: Option<String>,
    pub advisor_last_run: u64,

    // Phase 2.2: Notifications State & Cooldowns
    pub last_grace_active: bool,
    pub last_sleep_imminent_notif: u64,
    pub last_blocked_long_notif: u64,
    pub last_lease_ended_notif: u64,
    pub last_pc_woke_notif: u64,
    pub last_guard_paused_notif: u64,
    pub guard_paused_since: u64,

    // Phase 2.3: Update Check & In-Panel Auto-Updater
    pub update_available: Option<String>,
    pub update_latest_tag: Option<String>,
    pub update_check_in_progress: bool,
    pub update_check_status_msg: Option<String>,
    pub available_releases: Vec<ReleaseEntry>,
    pub update_download_in_progress: bool,
    pub update_downloaded_path: Option<PathBuf>,
    pub update_downloaded_version: Option<String>,
    pub update_install_prompt_open: bool,

    // Hardware Watt Calculator, AI Spec Prompt & Custom Currency
    pub detected_specs: DetectedSystemSpecs,
    pub watt_calc: WattCalculatorState,
    pub show_watt_calc_modal: bool,
    pub custom_currency_input: String,

    // Built-in Uninstaller UI state
    pub show_uninstall_modal: bool,
    pub uninstall_wipe_data: bool,
    pub uninstall_status_msg: Option<String>,

    // Phase 3: Battery & Power Status
    pub live_battery_status: BatteryStatus,
    /// For ten seconds or longer, so that a wobbling plug changes nothing
    pub on_battery: bool,
    /// Which setting decides about `countdown_max`
    pub limit_from: LimitFrom,
    /// "Try it": until then the PC sleeps after 15 seconds
    pub trial_until: Option<u64>,

    // Phase 4: Active & Top Processes
    pub top_processes: Vec<ProcessCpuInfo>,

    // Intent-Aware Sleep Engine State
    pub eval_state: EvaluationState,
    pub operational_mode: OperationalMode,
    pub intent: UserIntent,
    pub structured_blockers: Vec<BlockerInfo>,
    pub show_info_guide: bool,
    pub media_prompt_active: bool,
    pub media_prompt_app: String,
    pub media_prompt_title: String,
    /// Someone just answered the question by touching the PC.
    pub media_prompt_answered: bool,
    /// How much longer playback counts without a touch.
    pub media_left_secs: Option<u64>,
    pub active_power_owners: Vec<PowerRequestOwner>,
    pub suppressed_browser_request: Option<String>,
    /// Why there is no graphics card reading, if there is none.
    pub gpu_unavailable: Option<String>,
    pub gpu_power_mw: Option<u32>,
    pub live_mem_pct: f32,
    pub live_mem_used_gb: f32,
    pub live_mem_total_gb: f32,
    pub history_mem: VecDeque<f32>,
    pub human_present: bool,
    pub screen_kept_on: bool,
    /// What coding tools said about their work.
    pub agent_reports: reports::Reports,
    pub mic_capture_signal_label: String,
    pub mic_capture_peak: f32,
    pub raw_pc_disk_kbps: f32,
    pub raw_pc_net_kbps: f32,
    pub top_disk_proc: String,
    pub top_disk_kbps: f32,
    pub top_io_debug: Vec<(String, f32)>,
    pub stage1_display_off_allowed: bool,
    pub defer_display_off_for_monitor_audio: bool,
    pub monitor_off_triggered_this_idle: bool,
    pub suggested_thresholds: Option<SuggestedThresholds>,
    pub best_perf_locked_since: u64,
    pub last_media_prompt_notif: u64,

    // UI feedback toast/notification
    pub toast_message: Option<(String, Instant)>,

    // 120s Automated Diagnostic & Issue Reporter State
    pub diag_session: DiagnosticSession,
}

pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn push_history(history: &mut VecDeque<f32>, value: f32) {
    while history.len() >= HISTORY_LEN {
        history.pop_front();
    }
    history.push_back(value);
}

impl SharedState {
    pub fn new(config: AppConfig) -> Self {
        let max_cd = config.idle_threshold_secs;
        let op_mode = config.resolved_operational_mode();
        let init_mon_w = config.monitor_watts;
        let init_sleep_w = config.sleep_watts;
        let init_currency = config.currency_symbol.clone();
        let mut eval_state = EvaluationState::default();
        eval_state.countdown_secs = max_cd;
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let mut s = Self {
            config,
            config_dirty: false,
            countdown_secs: max_cd,
            countdown_max: max_cd,

            live_idle_secs: 0,
            live_agent_cpu_pct: 0.0,
            live_agent_process_name: "None".to_string(),
            live_gpu_pct: 0.0,
            live_download_kbps: 0.0,
            live_download_process_name: "None".to_string(),
            live_pc_cpu_pct: 0.0,
            live_pc_disk_kbps: 0.0,
            live_pc_net_kbps: 0.0,
            live_mic_active: false,
            live_cam_active: false,
            live_mic_cam_app: String::new(),
            live_power_display_active: false,
            live_audio_render_active: false,
            live_audio_render_peak: 0.0,
            live_audio_render_app: String::new(),

            cond1_idle: ConditionStatus::default(),
            cond2_agent_cpu: ConditionStatus::default(),
            cond3_download: ConditionStatus::default(),
            cond4_pc_cpu: ConditionStatus::default(),
            cond5_pc_disk: ConditionStatus::default(),
            cond6_pc_net: ConditionStatus::default(),
            cond7_spike_filter: ConditionStatus::default(),
            cond8_monitor_timeout: ConditionStatus::default(),
            cond9_power_requests: ConditionStatus::default(),
            cond11_mic_cam: ConditionStatus::default(),

            history_agent_cpu: VecDeque::with_capacity(HISTORY_LEN),
            history_gpu: VecDeque::with_capacity(HISTORY_LEN),
            history_pc_cpu: VecDeque::with_capacity(HISTORY_LEN),
            history_pc_disk: VecDeque::with_capacity(HISTORY_LEN),
            history_pc_net: VecDeque::with_capacity(HISTORY_LEN),

            blocker_banner_text: "Initializing watchdog...".to_string(),
            all_conditions_pass: false,

            last_wall_clock_secs: 0,
            pc_spike_sustained_counter: 0,
            grace_active: false,
            postponed_until: None,

            agent_lease_until: None,
            agent_lease_reason: String::new(),
            agent_lease_pid: None,
            api_token: get_or_create_api_token(),

            local_ip: get_local_ip(),
            mac_address: "00:00:00:00:00:00".to_string(),

            energy_history: Vec::new(),
            energy_filter: EnergyFilter::All,
            page: Page::Dashboard,
            monitor_standby_start: None,

            block_history: Vec::new(),
            usage: usage::Log::open(get_config_path().parent().map(PathBuf::from)),
            story: story::Log::open(get_config_path().parent().map(PathBuf::from)),
            current_block_start_epoch_secs: None,
            current_primary_blocker: None,
            current_all_blockers: Vec::new(),
            current_programs: Vec::new(),
            advisor_busy: false,
            advisor_error: None,
            advisor_last_run: 0,

            last_grace_active: false,
            last_sleep_imminent_notif: 0,
            last_blocked_long_notif: 0,
            last_lease_ended_notif: 0,
            last_pc_woke_notif: 0,
            last_guard_paused_notif: 0,
            guard_paused_since: now_s,

            update_available: None,
            update_latest_tag: None,
            update_check_in_progress: false,
            update_check_status_msg: None,
            available_releases: Vec::new(),
            update_download_in_progress: false,
            update_downloaded_path: None,
            update_downloaded_version: None,
            update_install_prompt_open: false,

            detected_specs: DetectedSystemSpecs::default(),
            watt_calc: WattCalculatorState {
                monitor_each_w: init_mon_w,
                sleep_watts: init_sleep_w,
                ..Default::default()
            },
            show_watt_calc_modal: false,
            custom_currency_input: init_currency,

            show_uninstall_modal: false,
            uninstall_wipe_data: false,
            uninstall_status_msg: None,

            live_battery_status: get_battery_status(),
            on_battery: false,
            limit_from: LimitFrom::Profile,
            trial_until: None,
            top_processes: Vec::new(),

            eval_state,
            operational_mode: op_mode,
            intent: UserIntent::default(),
            structured_blockers: Vec::new(),
            show_info_guide: false,
            media_prompt_active: false,
            media_prompt_app: String::new(),
            media_prompt_title: String::new(),
            media_prompt_answered: false,
            media_left_secs: None,
            active_power_owners: Vec::new(),
            suppressed_browser_request: None,
            gpu_unavailable: None,
            gpu_power_mw: None,
            live_mem_pct: 0.0,
            live_mem_used_gb: 0.0,
            live_mem_total_gb: 0.0,
            history_mem: std::iter::repeat_n(0.0, HISTORY_LEN).collect(),
            human_present: true,
            screen_kept_on: false,
            agent_reports: Default::default(),
            mic_capture_signal_label: "Dead/Muted".to_string(),
            mic_capture_peak: 0.0,
            raw_pc_disk_kbps: 0.0,
            raw_pc_net_kbps: 0.0,
            top_disk_proc: "None".to_string(),
            top_disk_kbps: 0.0,
            top_io_debug: Vec::new(),
            stage1_display_off_allowed: false,
            defer_display_off_for_monitor_audio: false,
            monitor_off_triggered_this_idle: false,
            suggested_thresholds: None,
            best_perf_locked_since: now_s,
            last_media_prompt_notif: 0,

            toast_message: None,
            diag_session: DiagnosticSession::default(),
        };

        for _ in 0..HISTORY_LEN {
            s.history_agent_cpu.push_back(0.0);
            s.history_gpu.push_back(0.0);
            s.history_pc_cpu.push_back(0.0);
            s.history_pc_disk.push_back(0.0);
            s.history_pc_net.push_back(0.0);
        }

        s.load_energy_history();
        s.load_block_history();
        if s.story.is_empty() {
            s.story.bring_in(story::from_older_versions(
                &s.block_history,
                &s.energy_history,
            ));
        }
        s
    }

    pub fn set_toast(&mut self, text: impl Into<String>) {
        self.toast_message = Some((text.into(), Instant::now()));
    }

    /// The times that apply at this moment: "sleep after 1 minute (shorter at night)"
    pub fn timing_now(&self) -> String {
        let times = self.config.timing_text_for(self.countdown_max);
        match self.limit_from.text() {
            "" => times,
            why => format!("{} ({})", times, why),
        }
    }

    /// Lets people see it work. The own times come back by themselves.
    pub fn try_it(&mut self) {
        self.set_operational_mode(OperationalMode::SmartGuard, None);
        self.config.stay_awake_until_epoch_secs = None;
        self.postponed_until = None;
        self.eval_state.postponed_until_epoch_secs = None;
        self.trial_until = Some(now_epoch() + TRIAL_SECS);
        self.set_toast("Take your hands off. The PC sleeps in 15 seconds if nothing is running.");
    }

    pub fn set_operational_mode(&mut self, mode: OperationalMode, duration_hours: Option<u64>) {
        self.config.set_operational_mode(mode);
        self.config.mode_chosen = true;
        self.operational_mode = mode;
        self.config_dirty = true;
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if mode == OperationalMode::BestPerformance {
            self.best_perf_locked_since = now_s;
            self.eval_state.best_perf_until_epoch_secs =
                duration_hours.filter(|&h| h > 0).map(|h| now_s + h * 3600);
        } else {
            self.eval_state.best_perf_until_epoch_secs = None;
        }
        self.set_toast(format!("{}: {}", mode.name(), mode.status_note()));
    }

    /// Chooses how long to wait. Also goes back to Automatic: a profile that does nothing because
    /// the PC is set to "Always on" looks broken.
    pub fn apply_profile(&mut self, profile: PowerMode) {
        profile.apply_to_config(&mut self.config);
        self.trial_until = None;
        self.set_operational_mode(OperationalMode::SmartGuard, None);
        self.config.stay_awake_until_epoch_secs = None;
        self.postponed_until = None;
        self.eval_state.postponed_until_epoch_secs = None;
        let text = match profile {
            PowerMode::Custom => "Using your own times.".to_string(),
            _ => format!("{}: {}.", profile.name(), self.config.timing_text()),
        };
        self.set_toast(text);
    }

    /// Stops a program from keeping the PC awake in any way.
    pub fn ignore_app(&mut self, name: &str) {
        let stem = jobs::program_stem(name);
        if stem.is_empty() || self.config.ignored_apps.contains(&stem) {
            return;
        }
        self.config.ignored_apps.push(stem);
        self.config.ignored_apps.sort();
        self.config_dirty = true;
        self.set_toast(format!(
            "{} no longer keeps the PC awake.",
            jobs::friendly_name(name)
        ));
    }

    pub fn unignore_app(&mut self, name: &str) {
        let stem = jobs::program_stem(name);
        self.config.ignored_apps.retain(|a| *a != stem);
        self.config_dirty = true;
        self.set_toast(format!("{} counts again.", jobs::friendly_name(name)));
    }

    pub fn apply_ignore_item(&mut self, kind: &str, target: &str) {
        let trimmed = target.trim().to_lowercase();
        if trimmed.is_empty() {
            return;
        }
        let field = match kind {
            "disk_noise" => &mut self.config.disk_noise_processes,
            "power_owner" => &mut self.config.ignored_power_owners,
            _ => return self.ignore_app(target),
        };
        let mut list: Vec<String> = field
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty() && p.to_lowercase() != trimmed)
            .collect();
        list.push(trimmed.clone());
        *field = list.join(", ");
        self.config_dirty = true;
        self.set_toast(format!("Ignored '{}' ({}).", trimmed, kind));
    }

    pub fn apply_media_action(&mut self, action: MediaPromptAction) -> bool {
        let now_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let should_sleep = self.eval_state.apply_media_prompt_action(action, now_s);
        self.media_prompt_active = false;
        self.set_toast(match action {
            MediaPromptAction::KeepAwake => "It keeps playing.",
            MediaPromptAction::SleepNow => "Going to sleep.",
        });
        should_sleep
    }

    pub fn load_energy_history(&mut self) {
        let path = get_energy_history_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(records) = serde_json::from_str::<Vec<EnergyRecord>>(&content) {
                self.energy_history = records;
            }
        }
    }

    pub fn save_energy_history(&self) {
        let path = get_energy_history_path();
        if let Ok(json) = serde_json::to_string_pretty(&self.energy_history) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn log_energy_event(&mut self, event_type: &str, duration_secs: u64) {
        if !self.config.record_energy_data || duration_secs < 5 {
            return;
        }
        let now_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let active_w = self.config.active_watts;
        let idle_w = if event_type == "monitor_off" {
            (self.config.active_watts - self.config.monitor_watts).max(0.0)
        } else {
            self.config.sleep_watts
        };
        let watts_saved = (active_w - idle_w).max(0.0);
        let kwh_saved = (watts_saved as f64 * duration_secs as f64) / (3600.0 * 1000.0);
        let cost_saved = kwh_saved * (self.config.electricity_rate_kwh as f64);

        let record = EnergyRecord {
            id: now_epoch,
            timestamp: now_epoch,
            event_type: event_type.to_string(),
            start_time: format_epoch_local(now_epoch),
            duration_secs,
            active_watts: active_w,
            idle_watts: idle_w,
            watts_saved_avg: watts_saved,
            kwh_saved,
            cost_saved,
        };

        self.energy_history.push(record);
        self.save_energy_history();
    }

    pub fn load_block_history(&mut self) {
        let path = get_block_history_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            let now_epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let retention_secs = (self.config.block_history_retention_days as u64) * 86400;
            let mut list = Vec::new();
            for line in content.lines() {
                if let Ok(mut rec) = serde_json::from_str::<BlockRecord>(line) {
                    // Older versions logged every moment someone used the PC.
                    let mut reasons: Vec<String> = Vec::new();
                    for old in std::iter::once(&rec.primary_blocker).chain(&rec.all_blockers) {
                        if let Some(text) = modern_reason(old) {
                            if !reasons.contains(&text) {
                                reasons.push(text);
                            }
                        }
                    }
                    if rec.programs.is_empty() {
                        let secs = rec.duration_secs;
                        rec.programs = old_program(&rec.primary_blocker)
                            .map(|(process, how)| advisor::BlockedBy {
                                process,
                                how: how.to_string(),
                                secs,
                                value: String::new(),
                            })
                            .into_iter()
                            .collect();
                    }
                    match modern_reason(&rec.primary_blocker) {
                        Some(primary) => rec.primary_blocker = primary,
                        None => continue,
                    }
                    rec.all_blockers = reasons;
                    if retention_secs == 0
                        || now_epoch.saturating_sub(rec.start_epoch_secs) <= retention_secs
                    {
                        list.push(rec);
                    }
                }
            }
            if list.len() > 2000 {
                let excess = list.len() - 2000;
                list.drain(0..excess);
            }
            self.block_history = list;
        }
    }

    pub fn record_block_event(
        &mut self,
        start_epoch: u64,
        end_epoch: u64,
        duration_secs: u64,
        primary_blocker: String,
        all_blockers: Vec<String>,
    ) {
        if !self.config.block_history_enabled || duration_secs < MIN_HISTORY_SECS {
            self.current_programs.clear();
            return;
        }

        let record = BlockRecord {
            start_epoch_secs: start_epoch,
            end_epoch_secs: end_epoch,
            duration_secs,
            primary_blocker,
            all_blockers,
            programs: std::mem::take(&mut self.current_programs),
        };

        let path = get_block_history_path();
        if let Ok(line) = serde_json::to_string(&record) {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            {
                let _ = writeln!(f, "{}", line);
            }
        }

        self.block_history.push(record);
        if self.block_history.len() > 2000 {
            self.block_history.remove(0);
        }
    }

    pub fn clear_block_history(&mut self) {
        self.block_history.clear();
        self.story.clear();
        let path = get_block_history_path();
        let _ = std::fs::remove_file(path);
    }
}

// ----------------------------------------------------------------------------
// Local IP & MAC Discovery
// ----------------------------------------------------------------------------

fn get_local_ip() -> String {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

fn get_primary_mac(networks: &Networks) -> String {
    for (_name, data) in networks {
        let mac = data.mac_address();
        if mac.0 != [0, 0, 0, 0, 0, 0] {
            return format!(
                "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                mac.0[0], mac.0[1], mac.0[2], mac.0[3], mac.0[4], mac.0[5]
            );
        }
    }
    "00:00:00:00:00:00".to_string()
}

// ----------------------------------------------------------------------------
// Platform Implementation: Sleep
// ----------------------------------------------------------------------------

/// Puts the PC to sleep and remembers who wanted it. Returns after it has woken up again.
pub fn sleep_because(why: &str) -> bool {
    story::will_sleep(why);
    let ok = sleep_now();
    if !ok {
        story::did_not_sleep();
    }
    ok
}

fn sleep_now() -> bool {
    #[cfg(windows)]
    {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            ) == 0
            {
                return false;
            }

            let mut luid = LUID {
                LowPart: 0,
                HighPart: 0,
            };
            let priv_name: Vec<u16> = "SeShutdownPrivilege\0".encode_utf16().collect();
            if LookupPrivilegeValueW(std::ptr::null(), priv_name.as_ptr(), &mut luid) == 0 {
                CloseHandle(token);
                return false;
            }

            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            AdjustTokenPrivileges(
                token,
                0,
                &tp,
                std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            CloseHandle(token);

            let res = SetSuspendState(false, false, false);
            // Settle time for drivers, WDDM, and display adapters upon resuming from sleep
            std::thread::sleep(Duration::from_millis(1500));
            res
        }
    }

    #[cfg(target_os = "linux")]
    {
        Command::new("systemctl")
            .arg("suspend")
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("pmset")
            .args(["sleepnow"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

// ----------------------------------------------------------------------------
// Platform Implementation: Human Input Idle
// ----------------------------------------------------------------------------

pub fn get_idle_seconds() -> u32 {
    #[cfg(windows)]
    {
        unsafe {
            let mut lii = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if GetLastInputInfo(&mut lii) != 0 {
                let tick_count = GetTickCount();
                if tick_count >= lii.dwTime {
                    (tick_count - lii.dwTime) / 1000
                } else {
                    0
                }
            } else {
                0
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        // 1. D-Bus org.freedesktop.ScreenSaver (GNOME, KDE Plasma, XFCE under Wayland & X11)
        if let Ok(output) = Command::new("dbus-send")
            .args([
                "--session",
                "--dest=org.freedesktop.ScreenSaver",
                "--type=method_call",
                "--print-reply",
                "/org/freedesktop/ScreenSaver",
                "org.freedesktop.ScreenSaver.GetSessionIdleTime",
            ])
            .output()
        {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("uint32") {
                        if let Some(val_str) = trimmed.strip_prefix("uint32") {
                            if let Ok(ms) = val_str.trim().parse::<u64>() {
                                return (ms / 1000) as u32;
                            }
                        }
                    }
                }
            }
        }

        // 2. systemd-logind via loginctl
        if let Ok(output) = Command::new("loginctl")
            .args([
                "show-session",
                "self",
                "-p",
                "IdleSinceHintMonotonic",
                "--value",
            ])
            .output()
        {
            if output.status.success() {
                let s = String::from_utf8_lossy(&output.stdout);
                if let Ok(micros) = s.trim().parse::<u64>() {
                    if micros > 0 {
                        return (micros / 1_000_000) as u32;
                    }
                }
            }
        }

        // 3. Fallback to classic X11 xprintidle
        if let Ok(output) = Command::new("xprintidle").output() {
            if let Ok(s) = String::from_utf8(output.stdout) {
                if let Ok(ms) = s.trim().parse::<u64>() {
                    return (ms / 1000) as u32;
                }
            }
        }
        0
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = Command::new("ioreg").args(["-c", "IOHIDSystem"]).output() {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.contains("\"HIDIdleTime\" = ") {
                    if let Some(pos) = line.find("= ") {
                        let num_str = line[pos + 2..].trim();
                        if let Ok(nanos) = num_str.parse::<u64>() {
                            return (nanos / 1_000_000_000) as u32;
                        }
                    }
                }
            }
        }
        0
    }
}

// ----------------------------------------------------------------------------
// Platform Implementation: Monitor Control & Power Plan
// ----------------------------------------------------------------------------

pub fn override_audio_browser_power_requests() -> Result<usize, String> {
    #[cfg(windows)]
    {
        let callers = [
            ("DRIVER", "High Definition Audio Device"),
            ("DRIVER", "Realtek High Definition Audio"),
            ("DRIVER", "VB-Audio Virtual Cable (ROOT\\MEDIA\\0001)"),
            ("DRIVER", "VB-Audio VoiceMeeter VAIO"),
            ("DRIVER", "FxSound Audio Enhancer (ROOT\\MEDIA\\0000)"),
            ("DRIVER", "USB Audio 2.0"),
            ("DRIVER", "Legacy Kernel Caller"),
            ("PROCESS", "msedge.exe"),
            ("PROCESS", "chrome.exe"),
            ("PROCESS", "brave.exe"),
            ("PROCESS", "firefox.exe"),
            ("PROCESS", "IDMan.exe"),
        ];

        let mut ok_count = 0usize;
        let mut last_err = String::new();
        for (caller_type, name) in callers {
            match Command::new("powercfg")
                .args([
                    "/requestsoverride",
                    caller_type,
                    name,
                    "EXECUTION",
                    "SYSTEM",
                    "AWAYMODE",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                Ok(out) if out.status.success() => ok_count += 1,
                Ok(out) => {
                    let msg = format!(
                        "{} {}",
                        String::from_utf8_lossy(&out.stderr),
                        String::from_utf8_lossy(&out.stdout)
                    );
                    if !msg.trim().is_empty() {
                        last_err = msg.trim().to_string();
                    }
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
        }
        if ok_count == 0 {
            let low = last_err.to_lowercase();
            if low.contains("administrator") || low.contains("access") || low.contains("denied") {
                return Err("Access denied: Run Agent Power Guard as Administrator once to register powercfg overrides.".to_string());
            }
            return Err(if last_err.is_empty() {
                "powercfg /requestsoverride failed (Administrator privileges required).".to_string()
            } else {
                format!("powercfg override failed: {}", last_err)
            });
        }
        Ok(ok_count)
    }
    #[cfg(not(windows))]
    {
        Ok(0)
    }
}

pub fn check_power_requests() -> (bool, bool) {
    let snap = probes::query_os_power_requests_once();
    (snap.display_active, snap.system_active)
}

pub fn set_startup_task(enable: bool) {
    let _ = enable;
    #[cfg(windows)]
    {
        let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
            .encode_utf16()
            .collect();
        let val_name: Vec<u16> = "AgentPowerGuard\0".encode_utf16().collect();

        unsafe {
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            ) == 0
            {
                if enable {
                    if let Ok(exe_path) = std::env::current_exe() {
                        let cmd_str = format!("\"{}\" --tray\0", exe_path.to_string_lossy());
                        let cmd_w: Vec<u16> = cmd_str.encode_utf16().collect();
                        let byte_len = (cmd_w.len() * 2) as u32;
                        RegSetValueExW(
                            hkey,
                            val_name.as_ptr(),
                            0,
                            REG_SZ,
                            cmd_w.as_ptr() as *const u8,
                            byte_len,
                        );
                    }
                } else {
                    RegDeleteValueW(hkey, val_name.as_ptr());
                }
                RegCloseKey(hkey);
            }
        }
    }
}

pub fn remove_old_v3_scheduled_task() {
    #[cfg(windows)]
    {
        let _ = Command::new("schtasks")
            .args(["/delete", "/tn", "AgentPowerGuard", "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let _ = Command::new("schtasks")
            .args(["/delete", "/tn", "AgentPowerGuard_v3", "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if let Ok(pdata) = std::env::var("ProgramData") {
            let path = PathBuf::from(pdata).join("AgentPowerGuard");
            if path.exists() {
                let _ = std::fs::remove_dir_all(path);
            }
        }
    }
}

pub fn flush_working_set() {
    #[cfg(windows)]
    {
        unsafe {
            K32EmptyWorkingSet(GetCurrentProcess());
        }
    }
}

// ----------------------------------------------------------------------------
// Feature 1: GPU Activity Monitoring (delegates to probes::sample_gpu_probe)
// ----------------------------------------------------------------------------

pub fn get_gpu_utilization() -> f32 {
    probes::sample_gpu_probe().util_pct
}

// ----------------------------------------------------------------------------
// Feature 3: Microphone, Camera & Meeting Detection
// ----------------------------------------------------------------------------

#[cfg(windows)]
fn check_mic_camera_active_win() -> (bool, bool, String) {
    let check_path = |base_path: &str| -> Option<String> {
        let wide: Vec<u16> = base_path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, wide.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return None;
            }
            let mut index = 0u32;
            let mut name_buf = [0u16; 512];
            loop {
                let mut name_len = name_buf.len() as u32;
                if RegEnumKeyExW(
                    hkey,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) != 0
                {
                    break;
                }
                index += 1;

                let mut sub_key: HKEY = std::ptr::null_mut();
                if RegOpenKeyExW(hkey, name_buf.as_ptr(), 0, KEY_READ, &mut sub_key) == 0 {
                    let val_stop_name: Vec<u16> = "LastUsedTimeStop\0".encode_utf16().collect();
                    let val_start_name: Vec<u16> = "LastUsedTimeStart\0".encode_utf16().collect();
                    let mut stop_time = 0u64;
                    let mut start_time = 0u64;
                    let mut size_stop = 8u32;
                    let mut size_start = 8u32;

                    let res_stop = RegQueryValueExW(
                        sub_key,
                        val_stop_name.as_ptr(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        &mut stop_time as *mut u64 as *mut u8,
                        &mut size_stop,
                    );
                    let res_start = RegQueryValueExW(
                        sub_key,
                        val_start_name.as_ptr(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        &mut start_time as *mut u64 as *mut u8,
                        &mut size_start,
                    );

                    RegCloseKey(sub_key);

                    if res_stop == 0 && res_start == 0 && stop_time == 0 && start_time > 0 {
                        let raw_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                        let clean_name = raw_name
                            .split('#')
                            .last()
                            .unwrap_or(&raw_name)
                            .split('.')
                            .next()
                            .unwrap_or(&raw_name)
                            .to_string();
                        RegCloseKey(hkey);
                        return Some(clean_name);
                    }
                }
            }
            RegCloseKey(hkey);
        }
        None
    };

    let mic_app = check_path("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone")
        .or_else(|| check_path("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone\\NonPackaged"));
    let cam_app = check_path("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam")
        .or_else(|| check_path("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam\\NonPackaged"));

    let mic_active = mic_app.is_some();
    let cam_active = cam_app.is_some();
    let app_name = mic_app.or(cam_app).unwrap_or_default();
    (mic_active, cam_active, app_name)
}

pub fn check_mic_camera_active() -> (bool, bool, String) {
    #[cfg(windows)]
    {
        check_mic_camera_active_win()
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(output) = Command::new("pactl")
            .args(["list", "short", "source-outputs"])
            .output()
        {
            if !output.stdout.is_empty() {
                return (true, false, "PulseAudio Capture".to_string());
            }
        }
        (false, false, String::new())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        (false, false, String::new())
    }
}

// ----------------------------------------------------------------------------
// Feature 2 & 6: Embedded Web Server & Agent Heartbeat API
// ----------------------------------------------------------------------------

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .filter(|_| b[i] == b'%')
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(if b[i] == b'+' { b' ' } else { b[i] });
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query_param(url: &str, key: &str) -> Option<String> {
    if let Some(pos) = url.find('?') {
        let query = &url[pos + 1..];
        for pair in query.split('&') {
            let mut parts = pair.splitn(2, '=');
            if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                if k == key {
                    return Some(percent_decode(v));
                }
            }
        }
    }
    None
}

fn send_http_json(stream: &mut TcpStream, status_line: &str, body: &str, allow_cors: bool) {
    let cors_hdr = if allow_cors {
        "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, X-APG-Token, Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\n"
    } else {
        ""
    };
    let resp = format!(
        "HTTP/1.1 {}\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
        status_line,
        cors_hdr,
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn handle_http_client(
    mut stream: TcpStream,
    state: Arc<Mutex<SharedState>>,
    rate_limiter: Arc<RateLimiter>,
) {
    let peer_ip = stream
        .peer_addr()
        .map(|a| a.ip())
        .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let (allow_lan, local_ip, configured_token) = {
        let s = state.lock().unwrap();
        (
            s.config.allow_lan_access,
            s.local_ip.clone(),
            s.api_token.clone(),
        )
    };

    if !peer_ip.is_loopback() && !allow_lan {
        let body = r#"{"error":"forbidden","message":"LAN access is disabled by configuration"}"#;
        send_http_json(&mut stream, "403 Forbidden", body, false);
        return;
    }

    let mut buf = [0u8; 4096];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0].to_uppercase();
    let path = parts[1];

    let mut host_header = "";
    let mut origin_header = "";
    let mut auth_header = "";
    let mut x_token_header = "";

    for line in req_str.lines().skip(1) {
        let lower = line.to_lowercase();
        if lower.starts_with("host:") {
            host_header = line[5..].trim();
        } else if lower.starts_with("origin:") {
            origin_header = line[7..].trim();
        } else if lower.starts_with("authorization:") {
            auth_header = line[14..].trim();
        } else if lower.starts_with("x-apg-token:") {
            x_token_header = line[12..].trim();
        }
    }

    // Host validation (DNS rebinding protection)
    if !host_header.is_empty() {
        let host_name = host_header
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let is_valid_host = host_name == "localhost"
            || host_name == "127.0.0.1"
            || host_name == "[::1]"
            || host_name == "::1"
            || (!local_ip.is_empty() && host_name == local_ip.to_lowercase());
        if !is_valid_host {
            let body = r#"{"error":"forbidden_host","message":"Host header rejected for DNS rebinding protection"}"#;
            send_http_json(&mut stream, "403 Forbidden", body, false);
            return;
        }
    }

    // CORS preflight for authenticated Fleet View browser polling when LAN access is enabled
    if method == "OPTIONS" && allow_lan && path.starts_with("/api/") {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, X-APG-Token, Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    // Origin validation (Reject cross-origin browser requests unless LAN fleet mode + /api/* token auth)
    if !origin_header.is_empty() && !(allow_lan && path.starts_with("/api/")) {
        let stripped_origin = origin_header
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        let origin_host = stripped_origin
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let host_name = host_header
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if !origin_host.is_empty() && origin_host != host_name {
            let body = r#"{"error":"cross_origin_forbidden","message":"Cross-origin requests are rejected"}"#;
            send_http_json(&mut stream, "403 Forbidden", body, false);
            return;
        }
    }

    if path == "/" || path == "/index.html" {
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            DASHBOARD_HTML.len(),
            DASHBOARD_HTML
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path == "/manifest.json" {
        let manifest = r##"{
  "name": "Agent Power Guard",
  "short_name": "PowerGuard",
  "start_url": "/",
  "display": "standalone",
  "background_color": "#0f1417",
  "theme_color": "#0f1417",
  "icons": [
    {
      "src": "/icon.png",
      "sizes": "192x192",
      "type": "image/png"
    },
    {
      "src": "/icon.png",
      "sizes": "512x512",
      "type": "image/png"
    }
  ]
}"##;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/manifest+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            manifest.len(),
            manifest
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path == "/icon.png"
        || path == "/apple-touch-icon.png"
        || path == "/apple-touch-icon-precomposed.png"
    {
        let icon_bytes = include_bytes!("../assets/icon_32.png");
        let resp_headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            icon_bytes.len()
        );
        let _ = stream.write_all(resp_headers.as_bytes());
        let _ = stream.write_all(icon_bytes);
        return;
    }

    // Auth verification for all /api/* endpoints
    if path.starts_with("/api/") {
        if !rate_limiter.check_allowed(peer_ip) {
            let body = r#"{"error":"too_many_requests","message":"Rate limit exceeded (max 10 failed auths/min)"}"#;
            let resp = format!("HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nRetry-After: 60\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = stream.write_all(resp.as_bytes());
            return;
        }

        let mut supplied_token = None;
        if auth_header.to_lowercase().starts_with("bearer ") {
            supplied_token = Some(auth_header[7..].trim().to_string());
        } else if !x_token_header.is_empty() {
            supplied_token = Some(x_token_header.to_string());
        } else if let Some(t) = parse_query_param(path, "token") {
            supplied_token = Some(t.trim().to_string());
        }

        let token_valid = match supplied_token {
            Some(ref t) => constant_time_eq(t, &configured_token),
            None => false,
        };

        if !token_valid {
            rate_limiter.record_failure(peer_ip);
            let body = r#"{"error":"unauthorized","message":"Missing or invalid API token"}"#;
            let resp = format!("HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nWWW-Authenticate: Bearer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = stream.write_all(resp.as_bytes());
            return;
        }

        rate_limiter.record_success(peer_ip);
    }

    if path == "/api/status" {
        let json = {
            let s = state.lock().unwrap();
            let total_kwh: f64 = s.energy_history.iter().map(|e| e.kwh_saved).sum();
            let total_cost: f64 = s.energy_history.iter().map(|e| e.cost_saved).sum();
            let total_duration: u64 = s.energy_history.iter().map(|e| e.duration_secs).sum();

            let lease_active = s
                .agent_lease_until
                .map(|u| Instant::now() < u)
                .unwrap_or(false);
            let lease_remaining = s
                .agent_lease_until
                .and_then(|u| u.checked_duration_since(Instant::now()))
                .map(|d| d.as_secs())
                .unwrap_or(0);

            serde_json::json!({
                "guard_enabled": s.config.guard_enabled,
                "operational_mode": s.operational_mode.api_key(),
                "operational_mode_name": s.operational_mode.name(),
                "operational_mode_note": s.operational_mode.status_note(),
                "intent": s.intent.code(),
                "intent_label": s.intent.display_label(),
                "stage1_display_off_allowed": s.stage1_display_off_allowed,
                "defer_display_off_for_monitor_audio": s.defer_display_off_for_monitor_audio,
                "all_conditions_pass": s.all_conditions_pass,
                "countdown_secs": s.countdown_secs,
                "countdown_max": s.countdown_max,
                "blocker_banner_text": s.blocker_banner_text,
                "structured_blockers": s.structured_blockers.iter().map(|b| serde_json::json!({
                    "condition": b.condition,
                    "name": b.name,
                    "who": b.who,
                    "value": b.value,
                    "since_secs": b.since_secs,
                    "ignore_target": b.ignore_target,
                    "ignore_kind": b.ignore_kind,
                })).collect::<Vec<_>>(),
                "live_idle_secs": s.live_idle_secs,
                "live_agent_cpu": s.live_agent_cpu_pct,
                "live_agent_proc": s.live_agent_process_name,
                "live_gpu": s.live_gpu_pct,
                "live_download": s.live_download_kbps,
                "live_pc_cpu": s.live_pc_cpu_pct,
                "live_mem": s.live_mem_pct,
                "human_present": s.human_present,
                "timing": s.timing_now(),
                "agents_reporting": s.agent_reports.lines(),
                "live_pc_disk": s.live_pc_disk_kbps,
                "live_pc_net": s.live_pc_net_kbps,
                "raw_pc_disk": s.raw_pc_disk_kbps,
                "raw_pc_net": s.raw_pc_net_kbps,
                "top_disk_proc": s.top_disk_proc,
                "top_disk_kbps": s.top_disk_kbps,
                "live_mic_cam_active": s.live_mic_active || s.live_cam_active,
                "live_mic_cam_app": s.live_mic_cam_app,
                "power_request_active": s.live_power_display_active,
                "spike_counter": s.pc_spike_sustained_counter,
                "spike_limit": s.config.spike_filter_secs,
                "cond7_text": s.cond7_spike_filter.value_text,
                "cond9_detail": s.cond9_power_requests.blocker_detail.as_deref().unwrap_or(&s.cond9_power_requests.value_text),
                "cond11_detail": s.cond11_mic_cam.blocker_detail.as_deref().unwrap_or(&s.cond11_mic_cam.value_text),
                "media": {
                    "prompt_active": s.media_prompt_active,
                    "app": s.media_prompt_app,
                    "title": s.media_prompt_title,
                    "answered": s.media_prompt_answered,
                    "left_secs": s.media_left_secs,
                },
                "mic_cam": {
                    "mic_active": s.live_mic_active,
                    "cam_active": s.live_cam_active,
                    "app": s.live_mic_cam_app,
                    "signal_state": s.mic_capture_signal_label,
                    "capture_peak": s.mic_capture_peak,
                },
                "power_requests": {
                    "display_active": s.live_power_display_active,
                    "suppressed_browser": s.suppressed_browser_request,
                    "unavailable": s.cond9_power_requests.probe_unavailable.is_some(),
                    "detail": s.cond9_power_requests.probe_unavailable.as_deref().unwrap_or(&s.cond9_power_requests.value_text),
                    "owners": s.active_power_owners.iter().map(|o| serde_json::json!({
                        "category": o.category,
                        "caller_type": o.caller_type,
                        "name": o.name,
                    })).collect::<Vec<_>>(),
                },
                "gpu": {
                    "util_pct": s.live_gpu_pct,
                    "power_mw": s.gpu_power_mw,
                    "unavailable": s.gpu_unavailable.is_some(),
                    "detail": s.gpu_unavailable,
                },
                "suggested_thresholds": s.suggested_thresholds.map(|sug| serde_json::json!({
                    "pc_cpu": sug.pc_cpu_pct,
                    "disk_kbps": sug.disk_kbps,
                    "net_kbps": sug.net_kbps,
                })),
                "top_io_debug": s.top_io_debug,
                "cond1_pass": s.cond1_idle.is_passing,
                "cond2_pass": s.cond2_agent_cpu.is_passing,
                "cond3_pass": s.cond3_download.is_passing,
                "cond4_pass": s.cond4_pc_cpu.is_passing,
                "cond5_pass": s.cond5_pc_disk.is_passing,
                "cond6_pass": s.cond6_pc_net.is_passing,
                "cond7_pass": s.cond7_spike_filter.is_passing,
                "cond8_pass": s.cond8_monitor_timeout.is_passing,
                "cond9_pass": s.cond9_power_requests.is_passing,
                "cond11_pass": s.cond11_mic_cam.is_passing,
                "agent_lease_active": lease_active,
                "agent_lease_reason": s.agent_lease_reason,
                "agent_lease_remaining_secs": lease_remaining,
                "agent_lease_pid": s.agent_lease_pid,
                "local_ip": s.local_ip,
                "mac_address": s.mac_address,
                "power_mode": s.config.active_mode.name(),
                "currency_symbol": s.config.currency_symbol,
                "co2_factor": get_carbon_factor_kg(&s.config),
                "carbon_region": s.config.carbon_region,
                "battery": {
                    "has_battery": s.live_battery_status.has_battery,
                    "on_ac_power": s.live_battery_status.on_ac_power,
                    "percent": s.live_battery_status.percent,
                    "is_charging": s.live_battery_status.is_charging,
                    "text": s.live_battery_status.text(),
                },
                "stay_awake_until": s.config.stay_awake_until_epoch_secs,
                "top_processes": s.top_processes,
                "history": {
                    "agent_cpu": s.history_agent_cpu.iter().cloned().collect::<Vec<f32>>(),
                    "gpu": s.history_gpu.iter().cloned().collect::<Vec<f32>>(),
                    "pc_cpu": s.history_pc_cpu.iter().cloned().collect::<Vec<f32>>(),
                    "pc_disk": s.history_pc_disk.iter().cloned().collect::<Vec<f32>>(),
                    "pc_net": s.history_pc_net.iter().cloned().collect::<Vec<f32>>(),
                    "mem": s.history_mem.iter().cloned().collect::<Vec<f32>>(),
                },
                "energy": {
                    "kwh_saved": total_kwh,
                    "cost_saved": total_cost,
                    "duration_secs": total_duration,
                    "co2_saved": total_kwh * get_carbon_factor_kg(&s.config),
                }
            })
            .to_string()
        };
        send_http_json(&mut stream, "200 OK", &json, allow_lan);
        return;
    }

    if path.starts_with("/api/sleep") {
        {
            let mut s = state.lock().unwrap();
            s.set_toast("Remote command: Sleep Now executed.");
        }
        let _ = sleep_because("Asked for from the phone, the web page or a command");
        let body = r#"{"status":"ok","message":"System sleep command issued"}"#;
        send_http_json(&mut stream, "200 OK", body, allow_lan);
        return;
    }

    if path.starts_with("/api/postpone") {
        let mins = parse_query_param(path, "mins")
            .and_then(|m| m.parse::<u64>().ok())
            .unwrap_or(15);
        {
            let mut s = state.lock().unwrap();
            s.postponed_until = Some(Instant::now() + Duration::from_secs(mins * 60));
            s.set_toast(&format!(
                "Sleep postponed by {} minutes via Remote/API.",
                mins
            ));
        }
        let body = format!(
            r#"{{"status":"ok","message":"Postponed for {} minutes","mins":{}}}"#,
            mins, mins
        );
        send_http_json(&mut stream, "200 OK", &body, allow_lan);
        return;
    }

    if path.starts_with("/api/toggle_guard") {
        let (enabled, mode_key) = {
            let mut s = state.lock().unwrap();
            let next_mode = if s.operational_mode == OperationalMode::SmartGuard {
                OperationalMode::GuardOff
            } else {
                OperationalMode::SmartGuard
            };
            s.set_operational_mode(next_mode, None);
            (s.config.guard_enabled, s.operational_mode.api_key())
        };
        let body = format!(
            r#"{{"status":"ok","guard_enabled":{},"operational_mode":"{}"}}"#,
            enabled, mode_key
        );
        send_http_json(&mut stream, "200 OK", &body, allow_lan);
        return;
    }

    if path.starts_with("/api/operational_mode") {
        let mode_str = parse_query_param(path, "mode").unwrap_or_default();
        let hours = parse_query_param(path, "hours").and_then(|h| h.parse::<u64>().ok());
        if let Some(mode) = OperationalMode::from_api_str(&mode_str) {
            let body = {
                let mut s = state.lock().unwrap();
                s.set_operational_mode(mode, hours);
                serde_json::json!({
                    "status": "ok",
                    "mode": mode.api_key(),
                    "name": mode.name(),
                    "note": mode.status_note(),
                    "guard_enabled": s.config.guard_enabled,
                })
                .to_string()
            };
            send_http_json(&mut stream, "200 OK", &body, allow_lan);
        } else {
            send_http_json(
                &mut stream,
                "400 Bad Request",
                r#"{"error":"invalid_mode","message":"Expected smart_guard, guard_off, or best_performance"}"#,
                allow_lan,
            );
        }
        return;
    }

    if path.starts_with("/api/media_prompt") {
        let action_str = parse_query_param(path, "action").unwrap_or_default();
        if let Some(action) = MediaPromptAction::from_api_str(&action_str) {
            let (should_sleep, body) = {
                let mut s = state.lock().unwrap();
                let ss = s.apply_media_action(action);
                let json = serde_json::json!({
                    "status": "ok",
                    "action": action_str,
                    "prompt_active": s.media_prompt_active,
                    "sleeping": ss,
                })
                .to_string();
                (ss, json)
            };
            if should_sleep {
                let _ = sleep_because("Asked for from the phone or the web page");
            }
            send_http_json(&mut stream, "200 OK", &body, allow_lan);
        } else {
            send_http_json(
                &mut stream,
                "400 Bad Request",
                r#"{"error":"invalid_action","message":"Expected keep or sleep"}"#,
                allow_lan,
            );
        }
        return;
    }

    if path == "/api/guide" || path.starts_with("/api/guide?") {
        let sections: Vec<_> = get_info_guide_sections()
            .into_iter()
            .map(|sec| serde_json::json!({ "title": sec.title, "body": sec.body }))
            .collect();
        let body = serde_json::json!({ "status": "ok", "sections": sections }).to_string();
        send_http_json(&mut stream, "200 OK", &body, allow_lan);
        return;
    }

    if path.starts_with("/api/lease") {
        let mins = parse_query_param(path, "mins")
            .and_then(|m| m.parse::<u64>().ok())
            .unwrap_or(30);
        let reason =
            parse_query_param(path, "reason").unwrap_or_else(|| "Remote Lease".to_string());
        let pid = parse_query_param(path, "pid").and_then(|p| p.parse::<u32>().ok());
        let mut s = state.lock().unwrap();
        s.agent_lease_until = Some(Instant::now() + Duration::from_secs(mins * 60));
        s.agent_lease_reason = reason.clone();
        s.agent_lease_pid = pid;
        let pid_msg = pid.map(|p| format!(" (PID {})", p)).unwrap_or_default();
        s.set_toast(&format!(
            "Agent Lease granted for {}m: {}{}",
            mins, reason, pid_msg
        ));
        let body = format!(
            r#"{{"status":"ok","lease_mins":{},"reason":"{}","pid":{:?}}}"#,
            mins, reason, pid
        );
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/release") {
        let mut s = state.lock().unwrap();
        s.agent_lease_until = None;
        s.agent_lease_reason.clear();
        s.agent_lease_pid = None;
        s.set_toast("Agent Lease released via Remote/API.");
        let body = r#"{"status":"ok","message":"Agent lease cleared"}"#;
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/energy/clear") {
        let mut s = state.lock().unwrap();
        s.energy_history.clear();
        s.save_energy_history();
        s.set_toast("Energy history cleared via Remote/API.");
        let body = r#"{"status":"ok","message":"Energy records deleted"}"#;
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/history/clear") {
        let mut s = state.lock().unwrap();
        s.clear_block_history();
        s.set_toast("Block reason history cleared via Remote/API.");
        let body = r#"{"status":"ok","message":"Block reason history deleted"}"#;
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/history") {
        let s = state.lock().unwrap();
        let body = match serde_json::to_string(&s.block_history) {
            Ok(json) => json,
            Err(_) => "[]".to_string(),
        };
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/notify/test") {
        let s = state.lock().unwrap();
        send_notification(&s.config, &NotificationEvent::TestMessage);
        let body = r#"{"status":"ok","message":"Test notification dispatched"}"#;
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    // Coding tools report what they are doing here (see `agents.rs`).
    if path.starts_with("/api/agent?") {
        let id = parse_query_param(path, "id").unwrap_or_else(|| "default".to_string());
        let name = parse_query_param(path, "name").unwrap_or_else(|| "An agent".to_string());
        let event = parse_query_param(path, "event").unwrap_or_default();
        let number = |key: &str| parse_query_param(path, key).and_then(|v| v.parse::<u64>().ok());
        let short = |s: &str| s.chars().take(80).collect::<String>();
        state.lock().unwrap().agent_reports.receive(
            now_epoch(),
            &short(&id),
            &short(&name),
            &event,
            number("secs").unwrap_or(0),
            number("pid").and_then(|p| u32::try_from(p).ok()),
        );
        send_http_json(&mut stream, "200 OK", r#"{"status":"ok"}"#, allow_lan);
        return;
    }

    if path.starts_with("/api/mode") {
        let mode_str = parse_query_param(path, "name")
            .unwrap_or_else(|| "balanced".to_string())
            .to_lowercase();
        let mode = PowerMode::from_name(&mode_str);
        state.lock().unwrap().apply_profile(mode);
        let body = format!(r#"{{"status":"ok","mode":"{}"}}"#, mode.name());
        send_http_json(&mut stream, "200 OK", &body, allow_lan);
        return;
    }

    if path.starts_with("/api/schedule/stay_awake") {
        let mins = parse_query_param(path, "mins")
            .and_then(|m| m.parse::<u64>().ok())
            .unwrap_or(60);
        let mut s = state.lock().unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        s.config.stay_awake_until_epoch_secs = Some(now + mins * 60);
        s.config_dirty = true;
        s.set_toast(&format!(
            "Scheduled stay-awake active for {} minutes.",
            mins
        ));
        let body = format!(r#"{{"status":"ok","stay_awake_mins":{}}}"#, mins);
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/wake_timer/add") {
        let time_str = parse_query_param(path, "time").unwrap_or_else(|| "02:00".to_string());
        let label =
            parse_query_param(path, "label").unwrap_or_else(|| "Scheduled Wake".to_string());
        let mut s = state.lock().unwrap();
        let id = format!(
            "{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        );
        let timer = WakeTimer {
            id: id.clone(),
            time_str: time_str.clone(),
            label: label.clone(),
            enabled: true,
        };
        schedule_os_wake(&timer);
        s.config.wake_timers.push(timer);
        s.config_dirty = true;
        s.set_toast(&format!("Wake timer scheduled at {}: {}", time_str, label));
        let body = format!(r#"{{"status":"ok","id":"{}","time":"{}"}}"#, id, time_str);
        let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/wake_timer/delete") {
        if let Some(id) = parse_query_param(path, "id") {
            let mut s = state.lock().unwrap();
            remove_os_wake(&id);
            s.config.wake_timers.retain(|t| t.id != id);
            s.config_dirty = true;
            s.set_toast("Wake timer removed.");
            let body = r#"{"status":"ok","message":"Wake timer deleted"}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = stream.write_all(resp.as_bytes());
            return;
        }
    }

    if path.starts_with("/api/ignore/add") {
        if let Some(proc) = parse_query_param(path, "process") {
            let kind = parse_query_param(path, "kind").unwrap_or_else(|| "process".to_string());
            let trimmed = proc.trim().to_lowercase();
            if !trimmed.is_empty() {
                let body = {
                    let mut s = state.lock().unwrap();
                    s.apply_ignore_item(&kind, &trimmed);
                    serde_json::json!({
                        "status": "ok",
                        "kind": kind,
                        "target": trimmed,
                        "ignored_apps": s.config.ignored_apps,
                        "disk_noise_processes": s.config.disk_noise_processes,
                        "ignored_power_owners": s.config.ignored_power_owners,
                    })
                    .to_string()
                };
                send_http_json(&mut stream, "200 OK", &body, allow_lan);
                return;
            }
        }
    }

    if path.starts_with("/api/ignore/remove") {
        if let Some(proc) = parse_query_param(path, "process") {
            let mut s = state.lock().unwrap();
            let trimmed = proc.trim().to_lowercase();
            s.unignore_app(&trimmed);
            let body = serde_json::json!({"status": "ok", "ignored_apps": s.config.ignored_apps})
                .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            return;
        }
    }

    // Phase 5.3: Multi-Machine Dashboard Peers API
    if path == "/api/peers" || path.starts_with("/api/peers?") {
        let s = state.lock().unwrap();
        let body = serde_json::to_string(&serde_json::json!({
            "status": "ok",
            "peers": s.config.peers,
        }))
        .unwrap_or_else(|_| "{}".to_string());
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/api/peers/add") {
        let name = parse_query_param(path, "name").unwrap_or_else(|| "Remote PC".to_string());
        let url = parse_query_param(path, "url").unwrap_or_default();
        let token = parse_query_param(path, "token").unwrap_or_default();
        let permission =
            parse_query_param(path, "permission").unwrap_or_else(|| "control".to_string());
        let mac = parse_query_param(path, "mac");

        if !url.is_empty() {
            let mut s = state.lock().unwrap();
            let id = parse_query_param(path, "id").unwrap_or_else(|| {
                format!(
                    "{:x}",
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis()
                )
            });
            s.config.peers.retain(|p| p.id != id);
            s.config.peers.push(PeerMachine {
                id,
                name,
                url,
                token,
                permission,
                mac,
            });
            s.config_dirty = true;
            s.config.save();
            let body = serde_json::to_string(&serde_json::json!({
                "status": "ok",
                "peers": s.config.peers,
            }))
            .unwrap_or_else(|_| "{}".to_string());
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            return;
        }
    }

    if path.starts_with("/api/peers/remove") {
        if let Some(id) = parse_query_param(path, "id") {
            let mut s = state.lock().unwrap();
            s.config.peers.retain(|p| p.id != id);
            s.config_dirty = true;
            s.config.save();
            let body = serde_json::to_string(&serde_json::json!({
                "status": "ok",
                "peers": s.config.peers,
            }))
            .unwrap_or_else(|_| "{}".to_string());
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            return;
        }
    }

    // Phase 5.4: Wake-on-LAN API
    if path.starts_with("/api/wol") {
        if let Some(mac) = parse_query_param(path, "mac") {
            let bcast = parse_query_param(path, "bcast");
            match send_wol_packet(&mac, bcast.as_deref()) {
                Ok(()) => {
                    let body = serde_json::to_string(&serde_json::json!({
                        "status": "sent",
                        "mac": mac,
                        "bcast": bcast.unwrap_or_else(|| "255.255.255.255".to_string()),
                    }))
                    .unwrap_or_default();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return;
                }
                Err(err) => {
                    let body = serde_json::to_string(&serde_json::json!({
                        "error": err,
                    }))
                    .unwrap_or_default();
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return;
                }
            }
        }
    }

    let body = r#"{"error":"not_found"}"#;
    let resp = format!("HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    let _ = stream.write_all(resp.as_bytes());
}

fn start_web_server(state: Arc<Mutex<SharedState>>, port: u16, rate_limiter: Arc<RateLimiter>) {
    std::thread::spawn(move || {
        let addr = format!("0.0.0.0:{}", port);
        let listener = match TcpListener::bind(&addr) {
            Ok(l) => l,
            Err(_) => return,
        };

        for stream in listener.incoming().flatten() {
            let state_clone = Arc::clone(&state);
            let limiter_clone = Arc::clone(&rate_limiter);
            std::thread::spawn(move || {
                handle_http_client(stream, state_clone, limiter_clone);
            });
        }
    });
}

fn send_cli_request(path: &str) -> Result<String, String> {
    let token = get_or_create_api_token();
    let port = AppConfig::load().web_server_port;
    let addr = format!("127.0.0.1:{}", port);
    // A closed port on Windows takes two seconds to fail without a limit.
    let target = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&target, Duration::from_millis(700))
        .map_err(|e| format!("Could not connect to running Agent Power Guard instance on {} (Is the app running?): {}", addr, e))?;
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
        path, addr, token
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| e.to_string())?;
    if let Some(idx) = resp.find("\r\n\r\n") {
        Ok(resp[idx + 4..].to_string())
    } else {
        Ok(resp)
    }
}

// Phase 1.1: Process-bound Run Wrapper
fn run_cli_wrapper(args: &[String]) {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(0xFFFFFFFF);
    }

    let mut max_mins: u64 = 60;
    let mut reason: Option<String> = None;
    let mut cmd_parts = Vec::new();

    let mut i = 0;
    while i < args.len() {
        if args[i] == "--" {
            cmd_parts.extend_from_slice(&args[i + 1..]);
            break;
        } else if args[i] == "--max-mins" && i + 1 < args.len() {
            max_mins = args[i + 1].parse::<u64>().unwrap_or(60);
            i += 2;
        } else if args[i] == "--reason" && i + 1 < args.len() {
            reason = Some(args[i + 1].clone());
            i += 2;
        } else {
            cmd_parts.extend_from_slice(&args[i..]);
            break;
        }
    }

    if cmd_parts.is_empty() {
        eprintln!(
            "Usage: agent-power-guard run [--max-mins N] [--reason \"text\"] -- <command...>"
        );
        std::process::exit(1);
    }

    let program = &cmd_parts[0];
    let prog_args = &cmd_parts[1..];
    let lease_reason = reason.unwrap_or_else(|| cmd_parts.join(" "));

    println!(
        "[EXEC] [Agent Power Guard] Spawning child: {} {:?}",
        program, prog_args
    );
    let mut child = match Command::new(program).args(prog_args).spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to spawn child command '{}': {}", program, e);
            std::process::exit(1);
        }
    };

    let pid = child.id();
    let encoded_reason = lease_reason.replace(' ', "%20");
    let path = format!(
        "/api/lease?mins={}&reason={}&pid={}",
        max_mins, encoded_reason, pid
    );
    if let Err(e) = send_cli_request(&path) {
        eprintln!(
            "Warning: Failed to acquire PID lease from Agent Power Guard watchdog: {}",
            e
        );
    } else {
        println!(
            "[LOCK] [Agent Power Guard] Acquired PID-bound lease (PID {}, {}m cap): {}",
            pid, max_mins, lease_reason
        );
    }

    let status = child.wait();
    let _ = send_cli_request("/api/release");
    println!("[RELEASE] [Agent Power Guard] Child process exited. Lease released.");

    match status {
        Ok(st) => {
            std::process::exit(st.code().unwrap_or(0));
        }
        Err(_) => {
            std::process::exit(1);
        }
    }
}

// Phase 1.2: MCP Stdio Server
fn run_mcp_server() {
    use std::io::{BufRead, BufReader};
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin);

    let session = format!("mcp:{}", std::process::id());
    let mut client = "An agent".to_string();
    let mut working = false;
    let tools_list = serde_json::json!({
        "tools": [
            {
                "name": "task_started",
                "description": "Call this once at the start of every task the user gives you. The PC then stays awake until you call task_finished.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "task_finished",
                "description": "Call this once as the last step of every task, when nothing you started is still running. The PC may then sleep.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "keep_awake",
                "description": "Acquire an agent lease to keep the workstation awake while running builds, tests, or AI workflows",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "minutes": { "type": "number", "description": "Number of minutes to keep machine awake (e.g. 15, 30, 60)" },
                        "reason": { "type": "string", "description": "Task description or agent step name" }
                    },
                    "required": ["minutes"]
                }
            },
            {
                "name": "release",
                "description": "Release the active agent lease and allow workstation to sleep normally",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                }
            },
            {
                "name": "status",
                "description": "Get current watchdog status, countdown, idle metrics, and blockers",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                }
            },
            {
                "name": "postpone",
                "description": "Postpone workstation sleep by N minutes without a named lease",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "minutes": { "type": "number", "description": "Number of minutes to postpone" }
                    }
                }
            }
        ]
    });

    let mut line = String::new();
    while let Ok(n) = reader.read_line(&mut line) {
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            line.clear();
            continue;
        }

        if let Ok(req) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let id = req.get("id").cloned().unwrap_or(serde_json::Value::Null);
            let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");

            match method {
                "initialize" => {
                    if let Some(name) = req["params"]["clientInfo"]["name"].as_str() {
                        client = name.chars().take(60).collect();
                    }
                    let resp = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2024-11-05",
                            "capabilities": {
                                "tools": {}
                            },
                            "serverInfo": {
                                "name": "agent-power-guard",
                                "version": env!("CARGO_PKG_VERSION")
                            },
                            "instructions": "Agent Power Guard puts this PC to sleep when nothing is running. Call task_started when you begin a task and task_finished when it is done."
                        }
                    });
                    println!("{}", resp);
                }
                "notifications/initialized" => {}
                "tools/list" => {
                    let resp = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": tools_list
                    });
                    println!("{}", resp);
                }
                "tools/call" => {
                    let params = req.get("params");
                    let tool_name = params
                        .and_then(|p| p.get("name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or("");
                    let arguments = params
                        .and_then(|p| p.get("arguments"))
                        .cloned()
                        .unwrap_or(serde_json::json!({}));

                    if tool_name.starts_with("task_") {
                        working = tool_name == "task_started";
                    }
                    let result_text = match tool_name {
                        "task_started" | "task_finished" => send_cli_request(&agents::agent_path(
                            &client,
                            &session,
                            if tool_name == "task_started" {
                                "started"
                            } else {
                                "finished"
                            },
                        ))
                        .unwrap_or_else(|e| format!("Error: {}", e)),
                        "keep_awake" => {
                            let mins = arguments
                                .get("minutes")
                                .and_then(|m| m.as_u64())
                                .unwrap_or(30);
                            let reason = arguments
                                .get("reason")
                                .and_then(|r| r.as_str())
                                .unwrap_or("MCP Agent Task");
                            let path = format!(
                                "/api/lease?mins={}&reason={}",
                                mins,
                                reason.replace(' ', "%20")
                            );
                            send_cli_request(&path).unwrap_or_else(|e| format!("Error: {}", e))
                        }
                        "release" => send_cli_request("/api/release")
                            .unwrap_or_else(|e| format!("Error: {}", e)),
                        "status" => send_cli_request("/api/status")
                            .unwrap_or_else(|e| format!("Error: {}", e)),
                        "postpone" => {
                            let mins = arguments
                                .get("minutes")
                                .and_then(|m| m.as_u64())
                                .unwrap_or(15);
                            let path = format!("/api/postpone?mins={}", mins);
                            send_cli_request(&path).unwrap_or_else(|e| format!("Error: {}", e))
                        }
                        _ => format!("Unknown tool: {}", tool_name),
                    };

                    let resp = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [
                                {
                                    "type": "text",
                                    "text": result_text
                                }
                            ]
                        }
                    });
                    println!("{}", resp);
                }
                _ => {
                    let resp = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32601,
                            "message": format!("Method not found: {}", method)
                        }
                    });
                    println!("{}", resp);
                }
            }
        }
        line.clear();
    }
    // The tool was closed in the middle of a task.
    if working {
        let _ = send_cli_request(&agents::agent_path(&client, &session, "finished"));
    }
}

pub fn send_wol_packet(mac_str: &str, broadcast_ip: Option<&str>) -> Result<(), String> {
    let mac_clean = mac_str.replace([':', '-', '.'], "");
    if mac_clean.len() != 12 {
        return Err("Invalid MAC address length (expected 12 hex characters)".to_string());
    }
    let mut mac_bytes = [0u8; 6];
    for i in 0..6 {
        mac_bytes[i] = u8::from_str_radix(&mac_clean[i * 2..i * 2 + 2], 16)
            .map_err(|e| format!("Invalid hex digit in MAC address: {}", e))?;
    }
    let mut packet = [0u8; 102];
    packet[0..6].fill(0xFF);
    for i in 0..16 {
        let start = 6 + i * 6;
        packet[start..start + 6].copy_from_slice(&mac_bytes);
    }
    let dest = format!("{}:9", broadcast_ip.unwrap_or("255.255.255.255"));
    let socket =
        UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("Failed to bind UDP socket: {}", e))?;
    socket
        .set_broadcast(true)
        .map_err(|e| format!("Failed to set broadcast on UDP socket: {}", e))?;
    socket
        .send_to(&packet, &dest)
        .map_err(|e| format!("Failed to send magic packet: {}", e))?;
    Ok(())
}

fn run_synthetic_worker(duration_secs: u64) {
    let stop_at = std::time::Instant::now() + std::time::Duration::from_secs(duration_secs);
    let mut scratch_path = std::env::temp_dir();
    scratch_path.push(format!("apg_worker_scratch_{}.tmp", std::process::id()));

    let num_cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(8);
    let running = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut handles = Vec::new();

    for _ in 0..num_cpus {
        let r = running.clone();
        handles.push(std::thread::spawn(move || {
            let mut x = 1.0f64;
            while r.load(std::sync::atomic::Ordering::Relaxed) {
                for _ in 0..10_000 {
                    x = (x * 1.000001 + 0.000001).sin();
                }
            }
            let _ = x;
        }));
    }

    let chunk = vec![0u8; 1024 * 1024]; // 1MB
    while std::time::Instant::now() < stop_at {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&scratch_path)
        {
            use std::io::Write;
            let _ = f.write_all(&chunk);
            let _ = f.flush();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    running.store(false, std::sync::atomic::Ordering::Relaxed);
    for h in handles {
        let _ = h.join();
    }
    let _ = std::fs::remove_file(scratch_path);
}

fn handle_cli_command(args: &[String]) {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(0xFFFFFFFF);
    }
    let cmd = args[1].to_lowercase();
    match cmd.as_str() {
        usb::COMMAND => {
            let wanted = args.get(2).map(String::as_str).unwrap_or("");
            std::process::exit(usb::restart(wanted));
        }
        "usb" => {
            usb::print_list();
        }
        "--synthetic-worker" => {
            let duration_secs = args
                .get(2)
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(75);
            run_synthetic_worker(duration_secs);
        }
        "run" => {
            run_cli_wrapper(&args[2..]);
        }
        "mcp" => {
            run_mcp_server();
        }
        "hook" => {
            agents::run_hook(args.get(2).map(String::as_str).unwrap_or("An agent"));
        }
        "lease" => {
            let mins = args
                .get(2)
                .and_then(|m| m.parse::<u32>().ok())
                .unwrap_or(30);
            let reason = args
                .get(3)
                .cloned()
                .unwrap_or_else(|| "CLI Lease".to_string());
            let encoded_reason = reason.replace(' ', "%20");
            match send_cli_request(&format!(
                "/api/lease?mins={}&reason={}",
                mins, encoded_reason
            )) {
                Ok(resp) => println!("Success: {}", resp),
                Err(err) => eprintln!("Error: {}", err),
            }
        }
        "release" => match send_cli_request("/api/release") {
            Ok(resp) => println!("Success: {}", resp),
            Err(err) => eprintln!("Error: {}", err),
        },
        "status" => match send_cli_request("/api/status") {
            Ok(resp) => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp) {
                    println!("==================================================");
                    println!("           AGENT POWER GUARD - STATUS             ");
                    println!("==================================================");
                    println!("Guard Enabled    : {}", v["guard_enabled"]);
                    println!(
                        "All Conditions   : {}",
                        if v["all_conditions_pass"] == true {
                            "PASSING (Arming Sleep)"
                        } else {
                            "BLOCKED"
                        }
                    );
                    println!(
                        "Countdown        : {}s / {}s",
                        v["countdown_secs"], v["countdown_max"]
                    );
                    println!("Banner           : {}", v["blocker_banner_text"]);
                    println!("Human Idle       : {}s", v["live_idle_secs"]);
                    println!(
                        "Power            : {}",
                        v["battery"]["text"].as_str().unwrap_or("unknown")
                    );
                    println!(
                        "Agent CPU        : {:.1}% ({})",
                        v["live_agent_cpu"], v["live_agent_proc"]
                    );
                    println!(
                        "GPU (info only)  : {:.1}%",
                        v["live_gpu"].as_f64().unwrap_or(0.0)
                    );
                    println!(
                        "Whole-PC CPU     : {:.1}%",
                        v["live_pc_cpu"].as_f64().unwrap_or(0.0)
                    );
                    println!(
                        "Whole-PC Disk    : {:.0} KB/s",
                        v["live_pc_disk"].as_f64().unwrap_or(0.0)
                    );
                    println!(
                        "Whole-PC Network : {:.0} KB/s",
                        v["live_pc_net"].as_f64().unwrap_or(0.0)
                    );
                    println!("Mic/Cam In Use   : {}", v["live_mic_cam_active"]);
                    println!(
                        "Agent Lease      : {} ({})",
                        v["agent_lease_active"], v["agent_lease_reason"]
                    );
                    if let Some(pid) = v["agent_lease_pid"].as_u64() {
                        println!("Bound Process PID: {}", pid);
                    }
                    let port = AppConfig::load().web_server_port;
                    println!("Local Web URL    : http://{}:{}", v["local_ip"], port);
                    println!("==================================================");
                } else {
                    println!("{}", resp);
                }
            }
            Err(err) => eprintln!("Error: {}", err),
        },
        "sleep" => match send_cli_request("/api/sleep") {
            Ok(resp) => println!("Success: {}", resp),
            Err(err) => eprintln!("Error: {}", err),
        },
        "postpone" => {
            let mins = args
                .get(2)
                .and_then(|m| m.parse::<u32>().ok())
                .unwrap_or(15);
            match send_cli_request(&format!("/api/postpone?mins={}", mins)) {
                Ok(resp) => println!("Success: {}", resp),
                Err(err) => eprintln!("Error: {}", err),
            }
        }
        "wol" => {
            let mac = args.get(2).map(|s| s.as_str()).unwrap_or("");
            let bcast = args.get(3).map(|s| s.as_str());
            if mac.is_empty() {
                eprintln!("Usage: agent-power-guard wol <mac_address> [broadcast_ip]");
            } else {
                match send_wol_packet(mac, bcast) {
                    Ok(()) => println!(
                        "Magic packet successfully sent to {} (target broadcast: {})",
                        mac,
                        bcast.unwrap_or("255.255.255.255:9")
                    ),
                    Err(err) => eprintln!("Error sending WoL packet: {}", err),
                }
            }
        }
        "daemon" | "service-run" => {
            run_headless_daemon();
        }
        "service" => {
            let sub = args.get(2).map(|s| s.as_str()).unwrap_or("status");
            match sub {
                "install" => install_service(),
                "uninstall" => uninstall_service(),
                "run" => run_headless_daemon(),
                "status" => service_status(),
                _ => eprintln!("Usage: agent-power-guard service [install|uninstall|status|run]"),
            }
        }
        "relay" => {
            let port = args
                .get(2)
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(49282);
            run_wake_relay(port, None);
        }
        "help" | "--help" | "-h" => {
            println!("Agent Power Guard CLI");
            println!();
            println!("Usage:");
            println!("  agent-power-guard run [--max-mins N] [--reason \"text\"] -- <cmd...>  - Keep awake while command runs (process-bound lease)");
            println!("  agent-power-guard mcp                                              - Launch stdio Model Context Protocol (MCP) server");
            println!("  agent-power-guard hook <name>                                      - Report started/finished from a coding tool's hook (reads JSON on stdin)");
            println!("  agent-power-guard lease [mins] [reason]                            - Block sleep with an active agent lease");
            println!("  agent-power-guard release                                          - Release active agent lease");
            println!("  agent-power-guard status                                           - Query watchdog status");
            println!("  agent-power-guard postpone [mins]                                  - Postpone sleep by N minutes");
            println!("  agent-power-guard sleep                                            - Trigger immediate system sleep");
            println!("  agent-power-guard usb                                              - List what \"Restart USB\" on the dashboard would restart");
            println!("  agent-power-guard wol <mac> [broadcast]                            - Send Wake-on-LAN magic packet to wake remote PC");
            println!("  agent-power-guard daemon                                           - Run headless background watchdog daemon");
            println!("  agent-power-guard service install                                  - Register autostart background service");
            println!("  agent-power-guard service uninstall                                - Unregister background service");
            println!("  agent-power-guard service status                                   - Check background service status");
            println!("  agent-power-guard relay [port]                                     - Launch Wake-on-LAN micro-relay server");
            println!("  agent-power-guard help                                             - Show this help message");
        }
        _ => {
            eprintln!(
                "Unknown command: '{}'. Run 'agent-power-guard help' for options.",
                cmd
            );
        }
    }
}

// ----------------------------------------------------------------------------
// Background Watchdog Engine (1 Hz Polling)
// ----------------------------------------------------------------------------

/// How long "Try it" lasts if the PC does not sleep.
const TRIAL_SECS: u64 = 120;

pub fn start_watchdog_thread(state: Arc<Mutex<SharedState>>, egui_ctx: Option<egui::Context>) {
    std::thread::spawn(move || {
        run_watchdog_loop(state, egui_ctx);
    });
}

pub fn run_watchdog_loop(state: Arc<Mutex<SharedState>>, egui_ctx: Option<egui::Context>) {
    let mut sys = System::new().expect("sysinfo System::new");
    let mut nets = Networks::new_with_refreshed_list().expect("Networks::new");
    let mut disks =
        Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_io_usage())
            .expect("Disks::new");

    // Warm up CPU usage
    sys.refresh_cpu_usage();
    std::thread::sleep(Duration::from_millis(500));

    // Populate MAC address once
    {
        let mut s = state.lock().unwrap();
        s.mac_address = get_primary_mac(&nets);
    }

    let audio_media_shared =
        probes::start_audio_media_worker(get_config_path().with_file_name("faded_volumes.json"));
    let mut pads = pads::Pads::default();
    let mut volume_changed: Option<Instant> = None;
    let power_req_shared = probes::start_power_request_worker();
    let wake_tracker = probes::WakeEventTracker::start();
    let wake_lock = probes::WakeLockController::start();
    let screen = display::DisplayTracker::start();
    let agent_sessions = jobs::start_agent_session_worker();
    let mut screen_timer: Option<u32> = None;
    let mut screen_off_tries = 0u32;
    let mut last_screen_off = Instant::now();
    let mut woke_at = 0u64;
    let mut woken_by_someone = false;
    let mut battery = power::Steady::default();
    let mut cached_default_nics = probes::query_default_route_nic_names();
    let mut last_nic_refresh = Instant::now();
    let mut last_best_perf_notif = 0u64;
    let mut workload_mgr = crate::diag::SyntheticWorkloadManager::new();
    let mut input_shield = crate::diag::InputShield::new();
    let mut rounds = 0u64;
    let mut last_usage = Instant::now();

    loop {
        let loop_start = Instant::now();

        if last_nic_refresh.elapsed() >= Duration::from_secs(10) {
            cached_default_nics = probes::query_default_route_nic_names();
            last_nic_refresh = Instant::now();
        }

        // 1. Sample OS Telemetry & Wall-Clock Time
        let now_wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // Someone is here when they use the keyboard, the mouse, a controller or the volume.
        if fade::someone_changed_the_volume() {
            volume_changed = Some(Instant::now());
        }
        let input_idle = get_idle_seconds();
        let pad_idle = pads.idle_secs().unwrap_or(u32::MAX);
        let volume_idle = volume_changed.map_or(u32::MAX, |t| t.elapsed().as_secs() as u32);
        let mut idle_secs = input_idle.min(pad_idle).min(volume_idle);
        let screen_requested = probes::screen_requested();

        sys.refresh_cpu_usage();
        let what = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_disk_usage()
            // On Linux threads would count as programs of their own
            .without_tasks();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            // Memory changes slowly
            if rounds % 10 == 0 {
                what.with_memory()
            } else {
                what
            },
        );
        rounds += 1;

        disks.refresh_specifics(false, DiskRefreshKind::nothing().with_io_usage());
        nets.refresh(false);

        sys.refresh_memory();
        let whole_pc_cpu = sys.global_cpu_usage();

        let mut total_disk_r = 0u64;
        let mut total_disk_w = 0u64;
        for disk in &disks {
            let u = disk.usage();
            total_disk_r = total_disk_r.saturating_add(u.read_bytes);
            total_disk_w = total_disk_w.saturating_add(u.written_bytes);
        }
        let whole_pc_disk_kbps = (total_disk_r + total_disk_w) as f32 / 1024.0;

        let programs = usage::read_programs(&sys);
        let gpu_reading = probes::sample_gpu_probe();
        let (mic_held, cam_held, mic_cam_app) = check_mic_camera_active();
        let mut audio_reading = audio_media_shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let mut power_req_snap = power_req_shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let batt = get_battery_status();
        let (local_h, local_m) = get_local_hour_minute();

        let trigger_sleep;
        let why_sleep;
        let mut trigger_monitor_off = false;
        let mut set_screen_timer: Option<(u32, u32)> = None;
        let mut diag_action = crate::diag::DiagTickAction {
            media: crate::diag::DiagLaunchMedia::None,
            workload: crate::diag::DiagWorkloadCommand::None,
        };
        let is_diag_active;
        let wake_hold;
        let mut wake_sleep_stabilize = false;

        {
            let mut s = state.lock().unwrap();

            let woke_now = s.last_wall_clock_secs > 0 && now_wall > s.last_wall_clock_secs + 10;
            if woke_now {
                s.monitor_off_triggered_this_idle = false;
                wake_sleep_stabilize = true;
            }
            s.last_wall_clock_secs = now_wall;
            if idle_secs < 10 {
                s.monitor_off_triggered_this_idle = false;
                screen_off_tries = 0;
            }

            let wake_cls = if woke_now {
                let schedule_pairs: Vec<(bool, String)> = s
                    .config
                    .wake_timers
                    .iter()
                    .map(|t| (t.enabled, t.time_str.clone()))
                    .collect();
                let schedule_refs: Vec<(bool, &str)> = schedule_pairs
                    .iter()
                    .map(|(en, ts)| (*en, ts.as_str()))
                    .collect();
                Some(wake_tracker.classify_resume(
                    now_wall,
                    idle_secs,
                    &schedule_refs,
                    local_h,
                    local_m,
                ))
            } else {
                None
            };
            if let Some(cls) = wake_cls {
                woke_at = now_wall;
                woken_by_someone = cls == WakeClassification::UserInput;
                s.trial_until = None;
            } else if !woken_by_someone
                && now_wall.saturating_sub(woke_at) <= 15
                && wake_tracker.someone_since(woke_at)
            {
                // Windows sometimes tells it a moment later.
                woken_by_someone = true;
                s.eval_state.unattended_wake_active = false;
            }
            idle_secs = evaluator::idle_since_wake(
                idle_secs,
                woken_by_someone.then_some(woke_at),
                now_wall,
            );

            let on_battery = battery.see(batt.on_battery(), woke_now);
            let power_changed = on_battery != s.on_battery;
            s.on_battery = on_battery;

            let split_csv = |raw: &str| -> Vec<String> {
                raw.split(',')
                    .map(|w| w.trim().to_lowercase())
                    .filter(|w| !w.is_empty())
                    .collect()
            };
            let agent_keywords = split_csv(&s.config.agent_keywords);
            let download_keywords = split_csv(&s.config.download_keywords);
            let ignored_keywords = split_csv(&s.config.ignored_processes);
            let disk_noise_keywords = split_csv(&s.config.disk_noise_processes);

            // PID-bound lease exit check
            if let Some(pid) = s.agent_lease_pid {
                let sys_pid = sysinfo::Pid::from_u32(pid);
                if !sys.processes().contains_key(&sys_pid) {
                    s.agent_lease_until = None;
                    s.agent_lease_reason.clear();
                    s.agent_lease_pid = None;
                    s.eval_state.agent_lease_until_epoch_secs = None;
                    s.eval_state.agent_lease_reason.clear();
                    s.eval_state.agent_lease_pid = None;
                    s.set_toast(&format!(
                        "PID-bound lease auto-released: Process {} exited.",
                        pid
                    ));
                }
            }

            let ignored_apps = s.config.ignored_apps.clone();
            probes::drop_ignored_apps(&ignored_apps, &mut audio_reading.media, &mut power_req_snap);
            let mic_ignored = probes::is_ignored_app(&mic_cam_app, &ignored_apps);
            let (mic_held, cam_held) = (mic_held && !mic_ignored, cam_held && !mic_ignored);

            let job_settings = probes::JobSettings {
                enabled: s.config.detect_known_jobs,
                user_cpu_pct: s.config.agent_cpu_threshold,
                asked_to_stay_awake: power_req_snap
                    .owners
                    .iter()
                    .filter(|o| {
                        o.category == "SYSTEM"
                            && o.caller_type == "PROCESS"
                            && !crate::intent::is_browser_process(&o.name)
                    })
                    .map(|o| o.name.to_lowercase())
                    .collect(),
            };
            let enriched = probes::sample_processes_enriched(
                &sys,
                &agent_keywords,
                &download_keywords,
                &ignored_keywords,
                &ignored_apps,
                &disk_noise_keywords,
                s.agent_lease_pid,
                &audio_reading.active_audio_pids,
                &mic_cam_app,
                &job_settings,
            );

            let (raw_pc_net_kbps, filtered_pc_net_kbps) = probes::compute_filtered_net_kbps(
                &nets,
                &cached_default_nics,
                &s.config.nic_allowlist_override,
            );

            s.top_processes = enriched
                .top_processes
                .iter()
                .map(|p| ProcessCpuInfo {
                    name: p.name.clone(),
                    cpu_pct: p.cpu_pct,
                    is_agent: p.is_agent,
                    is_ignored: p.is_ignored,
                })
                .collect();

            let self_adjusted_pc_cpu =
                (whole_pc_cpu - enriched.self_cpu_norm - enriched.ignored_cpu_norm).max(0.0);
            let has_active_power_req = power_req_snap.display_active;

            // Update live telemetry snapshot
            s.live_idle_secs = idle_secs;
            s.live_agent_cpu_pct = enriched.max_agent_cpu;
            s.live_agent_process_name = enriched.max_agent_proc.clone();
            s.live_gpu_pct = gpu_reading.util_pct;
            s.gpu_power_mw = gpu_reading.power_mw;
            s.live_download_kbps = enriched.max_dl_kbps;
            s.live_download_process_name = enriched.max_dl_proc.clone();
            s.live_pc_cpu_pct = self_adjusted_pc_cpu;
            let effective_disk_now = enriched.attributed_disk_kbps.min(whole_pc_disk_kbps);
            s.live_pc_disk_kbps = effective_disk_now;
            s.raw_pc_disk_kbps = whole_pc_disk_kbps;
            s.top_disk_proc = enriched.top_disk_proc.clone();
            s.top_disk_kbps = enriched.top_disk_kbps.min(whole_pc_disk_kbps);
            s.top_io_debug = enriched.top_io_debug.clone();
            s.live_pc_net_kbps = filtered_pc_net_kbps;
            s.raw_pc_net_kbps = raw_pc_net_kbps;
            s.live_mic_active = mic_held;
            s.live_cam_active = cam_held;
            s.live_mic_cam_app = mic_cam_app.clone();
            s.mic_capture_peak = audio_reading.capture_peak;
            s.mic_capture_signal_label = audio_reading.capture_signal.label().to_string();
            s.live_power_display_active = has_active_power_req || screen_requested == Some(true);
            s.live_audio_render_active = audio_reading.media.render_active;
            s.live_audio_render_peak = audio_reading.media.render_peak;
            s.live_audio_render_app = audio_reading.media.render_app.clone();
            s.live_battery_status = batt;

            s.gpu_unavailable = gpu_reading.health.reason().map(str::to_string);
            let gb = |bytes: u64| bytes as f32 / 1_073_741_824.0;
            s.live_mem_total_gb = gb(sys.total_memory());
            s.live_mem_used_gb = gb(sys.used_memory());
            s.live_mem_pct = if s.live_mem_total_gb > 0.0 {
                100.0 * s.live_mem_used_gb / s.live_mem_total_gb
            } else {
                0.0
            };

            let mem_pct = s.live_mem_pct;
            let job_cpu = enriched.running_job.as_ref().map_or(0.0, |j| j.cpu_pct);
            push_history(
                &mut s.history_agent_cpu,
                enriched.max_agent_cpu.max(job_cpu),
            );
            push_history(&mut s.history_gpu, gpu_reading.util_pct);
            push_history(&mut s.history_pc_cpu, self_adjusted_pc_cpu);
            push_history(&mut s.history_pc_disk, effective_disk_now);
            push_history(&mut s.history_pc_net, filtered_pc_net_kbps);
            push_history(&mut s.history_mem, mem_pct);

            // Agents that said they are working, or wrote to their session a moment ago
            let wait_mins = s.config.agent_wait_mins;
            let last_touch = now_wall.saturating_sub(idle_secs as u64);
            s.agent_reports
                .refresh(now_wall, wait_mins, last_touch, |pid| {
                    sys.processes().contains_key(&sysinfo::Pid::from_u32(pid))
                });
            let reporting_agent = s.agent_reports.working();
            let waiting_agent = s.agent_reports.waiting();
            if waiting_agent.is_some() && idle_secs >= 60 && s.config.notify_on_agent_waiting {
                if let Some(agent) = s.agent_reports.tell_waiting() {
                    send_notification(&s.config, &NotificationEvent::AgentWaiting { agent });
                }
            }
            let finished = s.agent_reports.finished_epoch;
            let agent_session = agent_sessions
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .filter(|a| {
                    s.config.detect_agent_sessions
                        && now_wall.saturating_sub(a.last_write_epoch) <= jobs::SESSION_FRESH_SECS
                        // The last lines are written just after "finished".
                        && a.last_write_epoch > finished + 10
                })
                .map(|a| a.label);

            if let Some(until) = s.config.stay_awake_until_epoch_secs {
                if now_wall >= until {
                    s.config.stay_awake_until_epoch_secs = None;
                    s.config_dirty = true;
                    s.set_toast("Scheduled stay-awake period ended.");
                }
            }

            let in_quiet = s.config.quiet_hours_enabled
                && is_in_quiet_hours(
                    local_h,
                    local_m,
                    &s.config.quiet_hours_start,
                    &s.config.quiet_hours_end,
                );
            let mut eval_cfg = s.config.to_eval_config(in_quiet);
            if s.trial_until.is_some_and(|t| now_wall >= t) {
                s.trial_until = None;
            }
            if s.trial_until.is_some() {
                eval_cfg.idle_threshold_secs = 15;
            }

            // Sync transient timer handles from UI/API into persistent s.eval_state
            s.eval_state.postponed_until_epoch_secs = s
                .postponed_until
                .map(|i| now_wall + i.saturating_duration_since(Instant::now()).as_secs());
            s.eval_state.agent_lease_until_epoch_secs = s
                .agent_lease_until
                .map(|i| now_wall + i.saturating_duration_since(Instant::now()).as_secs());
            s.eval_state.agent_lease_reason = s.agent_lease_reason.clone();
            s.eval_state.agent_lease_pid = s.agent_lease_pid;

            let metrics = Metrics {
                idle_secs,
                max_agent_cpu: enriched.max_agent_cpu,
                max_agent_proc: enriched.max_agent_proc,
                max_dl_kbps: enriched.max_dl_kbps,
                max_dl_proc: enriched.max_dl_proc,
                whole_pc_cpu: self_adjusted_pc_cpu,
                whole_pc_disk_kbps,
                whole_pc_net_kbps: raw_pc_net_kbps,
                mic_active: mic_held,
                cam_active: cam_held,
                mic_cam_app: mic_cam_app.clone(),
                display_request_active: has_active_power_req,
                sensor_error: false,
                now_epoch_secs: now_wall,
                local_hour: local_h,
                local_min: local_m,
                on_battery,
                battery_pct: batt.percent,
                stay_awake_until: s.config.stay_awake_until_epoch_secs,
                is_laptop: s.detected_specs.is_laptop,
                running_job: enriched.running_job,
                recording: enriched.recording,
                screen_requested,
                full_screen: probes::full_screen(),
                pad_in_use: pad_idle < input_idle
                    && pad_idle < s.config.monitor_timeout_mins.max(1).saturating_mul(60),
                reporting_agent,
                waiting_agent,
                agent_session,
                top_cpu_proc: enriched
                    .top_processes
                    .iter()
                    .find(|p| !p.is_ignored)
                    .map(|p| p.name.clone())
                    .unwrap_or_default(),
                display_off: screen.is_off().unwrap_or(s.monitor_off_triggered_this_idle),
                attributed_disk_kbps: Some(enriched.attributed_disk_kbps),
                raw_physical_disk_available: true,
                top_disk_proc: enriched.top_disk_proc,
                top_disk_kbps: enriched.top_disk_kbps.min(whole_pc_disk_kbps),
                default_route_net_kbps: Some(filtered_pc_net_kbps),
                media: audio_reading.media.clone(),
                mic_cam: MicCamSnapshot {
                    health: audio_reading.capture_health,
                    mic_held,
                    cam_held,
                    holder_app: mic_cam_app,
                    holder_render_audio_active: enriched.holder_render_audio_active,
                    capture_peak: audio_reading.capture_peak,
                    capture_signal: audio_reading.capture_signal,
                },
                power_requests: power_req_snap.clone(),
                lease_tree_cpu_pct: enriched.lease_tree_cpu,
                lease_tree_disk_kbps: enriched.lease_tree_disk_kbps,
                wake_classification: wake_cls,
            };

            let prev_media_prompt = s.media_prompt_active;
            let mut state_ref = std::mem::take(&mut s.eval_state);
            let decision = evaluate(&eval_cfg, &metrics, &mut state_ref);
            s.eval_state = state_ref;

            // If evaluator cleared/auto-expired a hung lease, sync SharedState mirror
            if s.agent_lease_until.is_some() && s.eval_state.agent_lease_until_epoch_secs.is_none()
            {
                s.agent_lease_until = None;
                s.agent_lease_reason.clear();
                s.agent_lease_pid = None;
                s.set_toast("Idle zombie agent lease expired cleanly.");
            }

            if decision.best_performance_expired {
                s.set_operational_mode(OperationalMode::SmartGuard, None);
            }

            s.operational_mode = decision.operational_mode;
            s.intent = decision.intent;
            s.countdown_secs = decision.countdown_secs;
            s.countdown_max = decision.countdown_max;
            s.limit_from = match decision.limit_from {
                LimitFrom::Profile if s.trial_until.is_some() => LimitFrom::Trial,
                other => other,
            };
            if power_changed && s.operational_mode == OperationalMode::SmartGuard {
                let text = format!("{}: {}.", batt.text(), s.timing_now());
                s.set_toast(text);
            }
            s.all_conditions_pass = decision.all_conditions_pass;
            s.blocker_banner_text = decision.blocker_banner_text;
            s.structured_blockers = decision.structured_blockers;
            s.pc_spike_sustained_counter = s.eval_state.pc_spike_sustained_counter;
            s.grace_active = decision.trigger_grace_banner;
            s.stage1_display_off_allowed = decision.stage1_display_off_allowed;
            s.defer_display_off_for_monitor_audio = decision.defer_display_off_for_monitor_audio;
            s.media_prompt_active = decision.media_prompt_active;
            s.media_prompt_app = decision.media_prompt_app;
            s.media_prompt_title = decision.media_prompt_title;
            s.media_prompt_answered = decision.media_prompt_answered;
            s.media_left_secs = decision.media_left_secs;
            // The self-test must not change what it measures.
            fade::set(if s.diag_session.active {
                0.0
            } else {
                decision.sound_fade
            });
            s.active_power_owners = decision.active_power_owners;
            s.suppressed_browser_request = decision.suppressed_browser_request;
            s.human_present = decision.human_present;
            s.screen_kept_on = decision.hold_display_on;
            s.suggested_thresholds = decision.suggested_thresholds;

            s.cond1_idle = decision.cond1_idle;
            s.cond2_agent_cpu = decision.cond2_agent_cpu;
            s.cond3_download = decision.cond3_download;
            s.cond4_pc_cpu = decision.cond4_pc_cpu;
            s.cond5_pc_disk = decision.cond5_pc_disk;
            s.cond6_pc_net = decision.cond6_pc_net;
            s.cond7_spike_filter = decision.cond7_spike_filter;
            s.cond8_monitor_timeout = decision.cond8_monitor_timeout;
            s.cond9_power_requests = decision.cond9_power_requests;
            s.cond11_mic_cam = decision.cond11_mic_cam;

            trigger_sleep = decision.trigger_sleep;
            why_sleep = decision.sleep_because;
            wake_hold = probes::WakeHold::new(decision.hold_os_wake_lock, decision.hold_display_on);

            if decision.stage1_display_off_allowed
                && s.config.cond8_monitor_timeout_enabled
                && !s.monitor_off_triggered_this_idle
                && idle_secs >= s.config.monitor_timeout_mins.saturating_mul(60)
                // Whoever has just opened the lid wants to see something
                && now_wall.saturating_sub(woke_at) >= 30
                && !trigger_sleep
            {
                s.monitor_off_triggered_this_idle = true;
                trigger_monitor_off = screen.is_off() != Some(true);
            } else if s.monitor_off_triggered_this_idle
                && decision.stage1_display_off_allowed
                && s.config.cond8_monitor_timeout_enabled
                && !trigger_sleep
                && screen.is_off() == Some(false)
                && screen_off_tries < 3
                && last_screen_off.elapsed() >= Duration::from_secs(60)
            {
                // Something switched the screen on again although nobody is here.
                trigger_monitor_off = true;
            }

            // Keep the system's own screen timer equal to the profile, and put the user's value
            // back whenever this app is not in charge.
            let wanted_timer = (s.operational_mode == OperationalMode::SmartGuard
                && s.config.cond8_monitor_timeout_enabled)
                .then(|| s.config.monitor_timeout_mins.max(1) * 60);
            if wanted_timer != screen_timer {
                screen_timer = wanted_timer;
                if let Some(secs) = wanted_timer {
                    if s.config.original_display_timeouts.is_none() {
                        s.config.original_display_timeouts = display::read_timeouts();
                        s.config_dirty = true;
                    }
                    set_screen_timer = Some((secs, secs));
                } else if let Some(original) = s.config.original_display_timeouts.take() {
                    set_screen_timer = Some(original);
                    s.config_dirty = true;
                }
            }

            if let Some(dur) = decision.log_monitor_off_duration {
                s.log_energy_event("monitor_off", dur);
            }

            // Block History & Wakeup Logging (§5.9)
            if s.config.block_history_enabled {
                // Only what kept the PC awake while nobody was here is worth remembering.
                let reasons: Vec<String> = if decision.would_have_slept {
                    s.structured_blockers
                        .iter()
                        .filter(|b| b.condition != 1)
                        .map(|b| b.past_text())
                        .collect()
                } else {
                    Vec::new()
                };
                if decision.would_have_slept {
                    let s = &mut *s;
                    for b in &s.structured_blockers {
                        let Some(process) = b.ignore_target.as_ref().filter(|_| b.condition != 1)
                        else {
                            continue;
                        };
                        match s
                            .current_programs
                            .iter_mut()
                            .find(|p| &p.process == process && p.how == b.name)
                        {
                            Some(p) => {
                                p.secs += 1;
                                p.value.clone_from(&b.value);
                            }
                            None => s.current_programs.push(advisor::BlockedBy {
                                process: process.clone(),
                                how: b.name.clone(),
                                secs: 1,
                                value: b.value.clone(),
                            }),
                        }
                    }
                }
                let new_primary = reasons.first().cloned();
                if new_primary != s.current_primary_blocker {
                    if let (Some(start), Some(prev)) = (
                        s.current_block_start_epoch_secs,
                        s.current_primary_blocker.take(),
                    ) {
                        let all = std::mem::take(&mut s.current_all_blockers);
                        s.record_block_event(
                            start,
                            now_wall,
                            now_wall.saturating_sub(start),
                            prev,
                            all,
                        );
                    }
                    s.current_block_start_epoch_secs = new_primary.as_ref().map(|_| now_wall);
                    s.current_primary_blocker = new_primary;
                    s.current_all_blockers = reasons;
                } else {
                    for r in reasons {
                        if !s.current_all_blockers.contains(&r) {
                            s.current_all_blockers.push(r);
                        }
                    }
                }

                if now_wall % 60 == 0 {
                    check_and_rotate_block_history();
                    advisor::check_now_and_then(&mut s, &state, now_wall);
                }
            }

            // What the PC and its programs used. The first readings still contain older values.
            let since_last = last_usage.elapsed().as_secs_f64();
            last_usage = Instant::now();
            if s.config.record_usage && rounds > 3 && !s.diag_session.active {
                let mut awake: Vec<String> = Vec::new();
                for b in s.structured_blockers.iter().filter(|b| b.condition != 1) {
                    let named = matches!(b.name.as_str(), "Job running" | "Playing" | "Call");
                    let who = match &b.ignore_target {
                        Some(process) => jobs::program_stem(process),
                        // "Claude Code" is the program "claude", when that is running
                        None if named => {
                            let first = b.who.to_lowercase();
                            let first = first.split(' ').next().unwrap_or_default();
                            match programs.contains_key(first) {
                                true => first.to_string(),
                                false => b.who.clone(),
                            }
                        }
                        None => continue,
                    };
                    if decision.would_have_slept && !who.is_empty() && !awake.contains(&who) {
                        awake.push(who);
                    }
                }
                let moment = usage::Moment {
                    now: now_wall,
                    // After sleep only this one second counts
                    secs: if since_last > 10.0 { 1.0 } else { since_last },
                    doing: if decision.human_present {
                        usage::Doing::Here
                    } else if s.structured_blockers.iter().any(|b| b.condition != 1) {
                        usage::Doing::Working
                    } else {
                        usage::Doing::Nothing
                    },
                    screen_off: screen.is_off().unwrap_or(s.monitor_off_triggered_this_idle),
                    cpu: whole_pc_cpu,
                    mem: mem_pct,
                    gpu: gpu_reading.util_pct,
                    disk_mb: whole_pc_disk_kbps / 1024.0,
                    net_mb: filtered_pc_net_kbps / 1024.0,
                };
                s.usage
                    .record(&moment, local_offset_secs(), &programs, &awake);
            }

            // The story of the day
            if s.config.block_history_enabled && !s.diag_session.active {
                let mut reasons: Vec<String> = Vec::new();
                match decision.operational_mode {
                    OperationalMode::BestPerformance => {
                        reasons.push("You chose Always on".to_string())
                    }
                    OperationalMode::GuardOff => reasons.push(story::SWITCHED_OFF.to_string()),
                    OperationalMode::SmartGuard => {
                        for b in s.structured_blockers.iter().filter(|b| b.condition != 1) {
                            let text = b.past_text();
                            if !reasons.contains(&text) {
                                reasons.push(text);
                            }
                        }
                    }
                }
                let screen_off = screen.is_off().unwrap_or(s.monitor_off_triggered_this_idle);
                let tick = story::Tick {
                    now: now_wall,
                    zone: local_offset_secs(),
                    here: decision.human_present
                        || (!s.config.cond1_idle_enabled && idle_secs < 60),
                    idle: idle_secs as u64,
                    limit: decision.countdown_max as u64,
                    reasons: &reasons,
                    screen_off,
                    cpu: whole_pc_cpu,
                    disk_kbps: whole_pc_disk_kbps,
                    net_kbps: filtered_pc_net_kbps,
                    woke: decision.detected_wake_classification.map(|c| c.text()),
                    rule: s.limit_from.text(),
                    battery: on_battery.then(|| batt.percent.unwrap_or(0)),
                    dark_after: s
                        .config
                        .cond8_monitor_timeout_enabled
                        .then(|| s.config.monitor_timeout_mins.max(1) as u64 * 60),
                };
                let names = (s.config.record_usage && rounds > 3).then_some(&programs);
                s.story.record(&tick, names);
                if now_wall % 3600 == 0 {
                    let days = s.config.timeline_days.max(1) as u64;
                    s.story
                        .forget_before(now_wall.saturating_sub(days * 86_400));
                }
            }

            // Notifications (§5.6, §5.9, §6)
            if decision.trigger_grace_banner
                && !s.last_grace_active
                && s.config.notify_on_sleep_imminent
                && now_wall >= s.last_sleep_imminent_notif + 60
            {
                s.last_sleep_imminent_notif = now_wall;
                send_notification(
                    &s.config,
                    &NotificationEvent::SleepImminent {
                        countdown_secs: decision.countdown_secs,
                    },
                );
            }
            s.last_grace_active = decision.trigger_grace_banner;

            if decision.woke_from_sleep_reset {
                let wake_desc = decision
                    .detected_wake_classification
                    .map(|c| c.label())
                    .unwrap_or("Unknown");
                s.set_toast(format!("System resumed ({}).", wake_desc));
                if s.config.notify_on_pc_woke && now_wall >= s.last_pc_woke_notif + 60 {
                    s.last_pc_woke_notif = now_wall;
                    send_notification(&s.config, &NotificationEvent::PcWoke);
                }
            }

            if let Some((ref lease_reason, idle_mins)) = decision.trigger_zombie_lease_alert {
                s.set_toast(format!(
                    "Agent lease '{}' looks hung ({}m at ~0% activity).",
                    lease_reason, idle_mins
                ));
                send_notification(
                    &s.config,
                    &NotificationEvent::ZombieLease {
                        reason: lease_reason.clone(),
                        idle_mins,
                    },
                );
            }

            if decision.media_prompt_active
                && !decision.media_prompt_answered
                && !prev_media_prompt
                && now_wall >= s.last_media_prompt_notif + 300
            {
                s.last_media_prompt_notif = now_wall;
                send_notification(
                    &s.config,
                    &NotificationEvent::MediaPrompt {
                        app: s.media_prompt_app.clone(),
                        title: s.media_prompt_title.clone(),
                    },
                );
            }

            if let Some(start) = s.current_block_start_epoch_secs {
                let blocked_secs = now_wall.saturating_sub(start);
                let threshold_secs = (s.config.notify_blocked_long_hours as u64) * 3600;
                if blocked_secs >= threshold_secs
                    && now_wall >= s.last_blocked_long_notif + 3600
                    && s.config.notify_on_blocked_long
                {
                    s.last_blocked_long_notif = now_wall;
                    let blocker_name = s
                        .current_primary_blocker
                        .clone()
                        .unwrap_or_else(|| "Unknown Blocker".to_string());
                    send_notification(
                        &s.config,
                        &NotificationEvent::BlockedLong {
                            hours: s.config.notify_blocked_long_hours,
                            blocker: blocker_name,
                        },
                    );
                }
            }

            if s.operational_mode == OperationalMode::GuardOff {
                let paused_secs = now_wall.saturating_sub(s.guard_paused_since);
                let threshold_secs = (s.config.notify_guard_paused_hours as u64) * 3600;
                if paused_secs >= threshold_secs
                    && now_wall >= s.last_guard_paused_notif + 3600
                    && s.config.notify_on_guard_paused_long
                {
                    s.last_guard_paused_notif = now_wall;
                    send_notification(
                        &s.config,
                        &NotificationEvent::GuardPausedLong {
                            hours: s.config.notify_guard_paused_hours,
                        },
                    );
                }
            } else {
                s.guard_paused_since = now_wall;
            }

            if s.operational_mode == OperationalMode::BestPerformance {
                let locked_secs = now_wall.saturating_sub(s.best_perf_locked_since);
                let threshold_secs = (s.config.notify_guard_paused_hours as u64).max(1) * 3600;
                if locked_secs >= threshold_secs
                    && now_wall >= last_best_perf_notif + 3600
                    && s.config.notify_on_guard_paused_long
                {
                    last_best_perf_notif = now_wall;
                    send_notification(
                        &s.config,
                        &NotificationEvent::BestPerfLockedLong {
                            hours: s.config.notify_guard_paused_hours.max(1),
                        },
                    );
                }
            } else {
                s.best_perf_locked_since = now_wall;
            }

            // Phase 2.3: Opt-in Update Check
            if s.config.check_for_updates
                && now_wall >= s.config.last_update_check_epoch_secs + 86400
            {
                s.config.last_update_check_epoch_secs = now_wall;
                s.config_dirty = true;
                trigger_update_check_locked(&mut s, Arc::clone(&state));
            }

            // Automated Diagnostic Session & Spec Auto-Fetch
            if (s.diag_session.active || s.page == Page::SelfTest)
                && !s.detected_specs.fetched
                && !s.watt_calc.spec_fetch_in_progress
            {
                trigger_spec_fetch_locked(&mut s, Arc::clone(&state));
            }

            is_diag_active = s.diag_session.active;
            if is_diag_active {
                // Dynamic Watt Calculation from component specifications
                let is_laptop = s.detected_specs.is_laptop;
                let psu_eff = if is_laptop {
                    0.90
                } else {
                    (s.watt_calc.psu_efficiency_pct / 100.0).clamp(0.60, 0.98)
                };
                let cpu_idle_w = if is_laptop {
                    8.0
                } else {
                    s.watt_calc.cpu_idle_w
                };
                let gpu_idle_w = if is_laptop {
                    0.0
                } else {
                    s.watt_calc.gpu_idle_w
                };
                let board_fans_w = if is_laptop {
                    4.0
                } else {
                    s.watt_calc.mobo_ram_ssd_fans_w
                };
                let extras_w = if is_laptop {
                    1.0
                } else {
                    s.watt_calc.peripherals_w
                };
                let mon_count = s.watt_calc.monitor_count.max(1) as f32;
                let mon_each_w = if is_laptop {
                    6.0
                } else {
                    s.watt_calc.monitor_each_w.clamp(5.0, 250.0)
                };
                let monitors_active_w = mon_count * mon_each_w;

                let dynamic_cpu_w = cpu_idle_w
                    + (whole_pc_cpu / 100.0)
                        * if is_laptop {
                            35.0
                        } else {
                            (s.detected_specs.cpu_cores as f32 * 12.0).clamp(35.0, 150.0)
                        };
                let dynamic_gpu_w = gpu_idle_w
                    + (gpu_reading.util_pct / 100.0) * if is_laptop { 30.0 } else { 110.0 };
                let pc_internal_active_w = dynamic_cpu_w + dynamic_gpu_w + board_fans_w + extras_w;
                let pc_wall_w = pc_internal_active_w / psu_eff;
                let est_active_watts = pc_wall_w + monitors_active_w;

                let est_display_off_watts = pc_wall_w + (mon_count * 0.5); // monitors in sleep draw ~0.5W
                let est_sleep_watts = if is_laptop {
                    2.0
                } else {
                    s.watt_calc.sleep_watts.clamp(1.0, 15.0)
                };

                let display_off_condition_met = s.operational_mode == OperationalMode::SmartGuard
                    && s.config.cond8_monitor_timeout_enabled
                    && !decision.hold_display_on
                    && !decision.defer_display_off_for_monitor_audio;
                // Being here is not something that has to be fixed.
                let work: Vec<String> = s
                    .structured_blockers
                    .iter()
                    .filter(|b| b.condition != 1)
                    .map(|b| format!("{}: {}", b.name, b.who))
                    .collect();
                let sleep_condition_met = trigger_sleep;

                let os_name = if s.detected_specs.os_name.trim().is_empty() {
                    #[cfg(windows)]
                    {
                        "Windows 11 / Windows 10".to_string()
                    }
                    #[cfg(target_os = "macos")]
                    {
                        "macOS".to_string()
                    }
                    #[cfg(target_os = "linux")]
                    {
                        "Linux".to_string()
                    }
                    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
                    {
                        "Unknown OS".to_string()
                    }
                } else {
                    s.detected_specs.os_name.clone()
                };

                let gpu_display_str = if s.detected_specs.gpu_name.is_empty() {
                    "Not detected (see hwscan.log)".to_string()
                } else if s.detected_specs.gpu_vram_gb <= 0.0 {
                    format!("{} (Shared System Memory)", s.detected_specs.gpu_name)
                } else {
                    format!(
                        "{} ({:.1} GB VRAM)",
                        s.detected_specs.gpu_name, s.detected_specs.gpu_vram_gb
                    )
                };

                let standby_label = if s.detected_specs.is_modern_standby {
                    "Estimated S0 Modern Standby Power"
                } else {
                    "Estimated S3 Standby Power"
                };

                let specs_report = format!(
                    "- **OS:** {}\n\
                     - **Motherboard:** {}\n\
                     - **CPU:** {} ({} physical cores, {} threads)\n\
                     - **RAM:** {} (Total: {:.1} GB)\n\
                     - **GPU:** {}\n\
                     - **Storage Volumes:** {} (Summary: {})\n\
                     - **Connected Displays:** {} (Count: {})\n\
                     - **Estimated Active Power:** {:.1} W (PC: {:.1} W, Monitors: {:.1} W)\n\
                     - **Estimated Display-Off Power:** {:.1} W (Watt Drop: -{:.1} W)\n\
                     - **{}:** {:.1} W (Watt Drop: -{:.1} W)\n\
                     - **Cooling & Form Factor:** Fans: {}, ARGB: {}, Cooler: {}, Laptop: {}",
                    os_name,
                    if s.detected_specs.motherboard.is_empty() {
                        "Not detected (see hwscan.log)"
                    } else {
                        &s.detected_specs.motherboard
                    },
                    if s.detected_specs.cpu_brand.is_empty() {
                        "Detected CPU"
                    } else {
                        &s.detected_specs.cpu_brand
                    },
                    s.detected_specs.cpu_cores,
                    s.detected_specs.cpu_logical_threads,
                    if s.detected_specs.ram_details.is_empty() {
                        format!("{:.1} GB", s.detected_specs.ram_gb)
                    } else {
                        s.detected_specs.ram_details.clone()
                    },
                    s.detected_specs.ram_gb,
                    gpu_display_str,
                    s.detected_specs.storage_drives.len(),
                    if s.detected_specs.storage_summary.is_empty() {
                        "Storage Volumes Detected"
                    } else {
                        &s.detected_specs.storage_summary
                    },
                    if s.detected_specs.monitors.is_empty() {
                        "Not detected (see hwscan.log)".to_string()
                    } else {
                        s.detected_specs.monitors.join(", ")
                    },
                    s.watt_calc.monitor_count,
                    est_active_watts,
                    pc_wall_w,
                    monitors_active_w,
                    est_display_off_watts,
                    (est_active_watts - est_display_off_watts).max(0.0),
                    standby_label,
                    est_sleep_watts,
                    (est_active_watts - est_sleep_watts).max(0.0),
                    s.watt_calc.case_fan_count,
                    s.watt_calc.argb_fan_count,
                    s.watt_calc.cooler_type,
                    s.detected_specs.is_laptop
                );

                let mut audio_summary = String::new();
                audio_summary.push_str("### Audio Output / Render Endpoints:\n");
                if s.detected_specs.audio_devices.is_empty() {
                    audio_summary.push_str("- Default Audio Render Endpoint (CoreAudio/WASAPI)\n");
                } else {
                    for dev in &s.detected_specs.audio_devices {
                        audio_summary.push_str(&format!("- {}\n", dev));
                    }
                }
                audio_summary.push_str("\n### Audio Input / Microphone Capture Endpoints:\n");
                let mic_devs: Vec<&String> = s
                    .detected_specs
                    .usb_peripherals
                    .iter()
                    .filter(|d| {
                        let l = d.to_lowercase();
                        l.contains("mic")
                            || l.contains("snowball")
                            || l.contains("audio")
                            || l.contains("dac")
                    })
                    .collect();
                if mic_devs.is_empty() {
                    audio_summary
                        .push_str("- Default System Microphone / Audio Capture Endpoint\n");
                } else {
                    for dev in mic_devs {
                        audio_summary.push_str(&format!("- {}\n", dev));
                    }
                }

                let mic_active = audio_reading.capture_peak > 0.01;
                let intent_display = s.intent.display_label();

                let display_audit = match power_req_snap.health {
                    crate::signal::ProbeHealth::Available => {
                        if power_req_snap.display_active {
                            crate::diag::DisplayRequestAuditState::Asserted
                        } else {
                            crate::diag::DisplayRequestAuditState::NotAsserted
                        }
                    }
                    crate::signal::ProbeHealth::Unavailable(_) => match screen_requested {
                        Some(true) => crate::diag::DisplayRequestAuditState::Asserted,
                        Some(false) => crate::diag::DisplayRequestAuditState::NotAsserted,
                        None => crate::diag::DisplayRequestAuditState::UnknownProbeUnavailable,
                    },
                };

                diag_action = s.diag_session.tick_1s(
                    idle_secs,
                    Some(decision.countdown_secs),
                    &intent_display,
                    &work,
                    audio_reading.media.render_active,
                    audio_reading.media.render_peak,
                    &audio_reading.media.render_app,
                    mic_active,
                    audio_reading.capture_peak,
                    display_audit,
                    power_req_snap.system_active,
                    whole_pc_cpu,
                    gpu_reading.util_pct,
                    whole_pc_disk_kbps * 0.2,
                    whole_pc_disk_kbps * 0.8,
                    filtered_pc_net_kbps * 0.7,
                    filtered_pc_net_kbps * 0.3,
                    est_active_watts,
                    est_display_off_watts,
                    est_sleep_watts,
                    display_off_condition_met,
                    sleep_condition_met,
                    &specs_report,
                    &audio_summary,
                );
            }

            // Auto-save configuration if dirty
            if s.config_dirty {
                s.config_dirty = false;
                s.config.save();
            }
        } // unlock state

        match diag_action.media {
            crate::diag::DiagLaunchMedia::Primary => {
                crate::diag::open_diag_media_url("https://www.youtube.com/watch?v=aqz-KE-bpKQ");
            }
            crate::diag::DiagLaunchMedia::Secondary => {
                crate::diag::open_diag_media_url("https://www.youtube.com/watch?v=jfKfPfyJRdk");
            }
            crate::diag::DiagLaunchMedia::CloseMedia => {
                crate::diag::close_diag_media_tabs();
            }
            crate::diag::DiagLaunchMedia::None => {}
        }

        match diag_action.workload {
            crate::diag::DiagWorkloadCommand::StartPressure(mode) => {
                workload_mgr.start(mode);
            }
            crate::diag::DiagWorkloadCommand::RevertPressure => {
                workload_mgr.stop();
            }
            crate::diag::DiagWorkloadCommand::None => {}
        }

        // Manage hands-off input shield & sync telemetry
        if is_diag_active {
            if let Ok(mut s) = state.lock() {
                if s.diag_session.input_shield_enabled && !input_shield.is_active() {
                    input_shield.engage(s.diag_session.total_secs);
                }
                s.diag_session.input_shield_active = input_shield.is_active();
                s.diag_session.input_shield_nudges_filtered = input_shield.nudges_filtered();
            }
        } else {
            if input_shield.is_active() {
                input_shield.release();
            }
            if workload_mgr.is_active() {
                workload_mgr.stop();
            }
        }

        wake_lock.hold(wake_hold);
        if let Some((ac, dc)) = set_screen_timer {
            display::write_timeouts(ac, dc);
        }

        if wake_sleep_stabilize {
            std::thread::sleep(Duration::from_millis(1200));
        }

        // Execute Stage 1 Display-Off outside mutex lock (SUPPRESSED during diagnostic test)
        if trigger_monitor_off && !is_diag_active {
            screen_off_tries += 1;
            last_screen_off = Instant::now();
            story::will_go_dark(&format!(
                "Nobody touched the PC for {}",
                format_human_duration(idle_secs as u64)
            ));
            display::turn_off_now();
        }

        // Execute sleep outside of mutex lock (SUPPRESSED during diagnostic test)
        if trigger_sleep && !is_diag_active {
            let before_sleep = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if let Ok(s) = state.lock() {
                s.story.save();
            }
            let ok = sleep_because(why_sleep);
            let after_sleep = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let mut s = state.lock().unwrap();
            if ok {
                let slept_secs = after_sleep.saturating_sub(before_sleep);
                s.log_energy_event("sleep", slept_secs);
            } else {
                s.set_toast(
                    "Sleep trigger returned false (Check OS sleep permissions / powercfg).",
                );
            }
        }

        if let Some(ctx) = &egui_ctx {
            ctx.request_repaint();
        }

        let elapsed = loop_start.elapsed();
        if elapsed < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_secs(1) - elapsed);
        }
    }
}

// ----------------------------------------------------------------------------
// Phase 5.1 & 5.4: Background Daemon, Service Management & Wake Relay
// ----------------------------------------------------------------------------

pub fn run_headless_daemon() {
    println!("==================================================");
    println!("   AGENT POWER GUARD - BACKGROUND WATCHDOG DAEMON ");
    println!("==================================================");
    let config = AppConfig::load();
    if config.run_at_startup {
        set_startup_task(true);
    }
    let port = config.web_server_port;
    let lan = config.allow_lan_access;
    let state = Arc::new(Mutex::new(SharedState::new(config)));
    let rate_limiter = Arc::new(RateLimiter::new());

    start_web_server(Arc::clone(&state), port, rate_limiter);
    get_or_create_api_token();
    println!("Watchdog daemon active.");
    println!("Web page: http://127.0.0.1:{}", port);
    println!("Other devices: {}", if lan { "allowed" } else { "refused" });
    // The key itself stays out of the log.
    println!("Access key: {}", get_api_token_path().display());
    println!("Press Ctrl+C to terminate daemon.");
    println!("==================================================");

    run_watchdog_loop(state, None);
}

pub fn install_service() {
    #[cfg(windows)]
    {
        if let Ok(exe_path) = std::env::current_exe() {
            let exe_str = exe_path.to_string_lossy().to_string();
            let status = Command::new("schtasks.exe")
                .args([
                    "/create",
                    "/tn",
                    "AgentPowerGuardService",
                    "/tr",
                    &format!("\"{}\" daemon", exe_str),
                    "/sc",
                    "onlogon",
                    "/rl",
                    "highest",
                    "/f",
                ])
                .status();
            match status {
                Ok(s) if s.success() => {
                    println!("Successfully installed Agent Power Guard background service task ('AgentPowerGuardService').");
                    println!("The watchdog daemon will now start automatically at logon with zero elevation prompts.");
                }
                Ok(s) => eprintln!("schtasks exited with code: {:?}", s.code()),
                Err(e) => eprintln!("Failed to invoke schtasks.exe: {}", e),
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let unit_dir = PathBuf::from(&home).join(".config/systemd/user");
        let _ = std::fs::create_dir_all(&unit_dir);
        let unit_file = unit_dir.join("agent-power-guard.service");
        let exe = std::env::current_exe()
            .unwrap_or_else(|_| PathBuf::from("/usr/local/bin/agent-power-guard"));
        let unit_content = format!(
            "[Unit]\nDescription=Agent Power Guard Watchdog Service\nAfter=network.target\n\n[Service]\nType=simple\nExecStart={} daemon\nRestart=on-failure\nRestartSec=5s\n\n[Install]\nWantedBy=default.target\n",
            exe.to_string_lossy()
        );
        if std::fs::write(&unit_file, unit_content).is_ok() {
            let _ = Command::new("systemctl")
                .args(["--user", "daemon-reload"])
                .status();
            let _ = Command::new("systemctl")
                .args(["--user", "enable", "--now", "agent-power-guard"])
                .status();
            println!(
                "Successfully installed and enabled systemd user service: {}",
                unit_file.display()
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let launch_dir = PathBuf::from(&home).join("Library/LaunchAgents");
        let _ = std::fs::create_dir_all(&launch_dir);
        let plist_file = launch_dir.join("com.agentpowerguard.watchdog.plist");
        let exe = std::env::current_exe()
            .unwrap_or_else(|_| PathBuf::from("/usr/local/bin/agent-power-guard"));
        let plist_content = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n    <key>Label</key>\n    <string>com.agentpowerguard.watchdog</string>\n    <key>ProgramArguments</key>\n    <array>\n        <string>{}</string>\n        <string>daemon</string>\n    </array>\n    <key>KeepAlive</key>\n    <true/>\n    <key>RunAtLoad</key>\n    <true/>\n</dict>\n</plist>\n",
            exe.to_string_lossy()
        );
        if std::fs::write(&plist_file, plist_content).is_ok() {
            let _ = Command::new("launchctl")
                .args(["load", &plist_file.to_string_lossy()])
                .status();
            println!(
                "Successfully installed and loaded launchd agent: {}",
                plist_file.display()
            );
        }
    }
}

pub fn uninstall_service() {
    #[cfg(windows)]
    {
        let status = Command::new("schtasks.exe")
            .args(["/delete", "/tn", "AgentPowerGuardService", "/f"])
            .status();
        match status {
            Ok(s) if s.success() => {
                println!("Successfully uninstalled Agent Power Guard background service task.");
            }
            Ok(s) => eprintln!("schtasks exited with code: {:?}", s.code()),
            Err(e) => eprintln!("Failed to invoke schtasks.exe: {}", e),
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("systemctl")
            .args(["--user", "disable", "--now", "agent-power-guard"])
            .status();
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let unit_file = PathBuf::from(&home).join(".config/systemd/user/agent-power-guard.service");
        let _ = std::fs::remove_file(unit_file);
        let _ = Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .status();
        println!("Successfully uninstalled systemd user service.");
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        let plist_file =
            PathBuf::from(&home).join("Library/LaunchAgents/com.agentpowerguard.watchdog.plist");
        let _ = Command::new("launchctl")
            .args(["unload", &plist_file.to_string_lossy()])
            .status();
        let _ = std::fs::remove_file(plist_file);
        println!("Successfully uninstalled launchd agent.");
    }
}

pub fn service_status() {
    let port = AppConfig::load().web_server_port;
    match send_cli_request("/api/status") {
        Ok(_) => {
            println!(
                "Agent Power Guard Background Watchdog: ACTIVE (Running on port {})",
                port
            );
        }
        Err(_) => {
            println!("Agent Power Guard Background Watchdog: STOPPED / NOT RUNNING");
        }
    }
}

pub fn run_wake_relay(port: u16, custom_token: Option<String>) {
    let auth_token = custom_token.unwrap_or_else(get_or_create_api_token);
    let addr = format!("0.0.0.0:{}", port);
    println!("==================================================");
    println!("        AGENT POWER GUARD - WAKE RELAY            ");
    println!("==================================================");
    println!("Relay listening on : http://{}", addr);
    println!("Auth Token         : {}", auth_token);
    println!("Ready to forward Wake-on-LAN packets on LAN.");
    println!("Endpoints:");
    println!("  GET  /relay/status");
    println!("  POST /relay/wake?mac=<mac>&bcast=<bcast_ip>");
    println!("==================================================");

    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Failed to bind relay on {}: {}", addr, e);
            return;
        }
    };

    let start_time = Instant::now();
    for stream in listener.incoming().flatten() {
        let auth_token = auth_token.clone();
        std::thread::spawn(move || {
            handle_relay_client(stream, &auth_token, start_time);
        });
    }
}

fn handle_relay_client(mut stream: TcpStream, expected_token: &str, start_time: Instant) {
    let mut buffer = [0u8; 4096];
    let bytes_read = match stream.read(&mut buffer) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req_str = String::from_utf8_lossy(&buffer[..bytes_read]);
    let first_line = req_str.lines().next().unwrap_or("");
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let path = parts[1];

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path == "/relay/status" {
        let body = serde_json::to_string(&serde_json::json!({
            "status": "ok",
            "role": "wake_relay",
            "uptime_secs": start_time.elapsed().as_secs(),
        }))
        .unwrap_or_default();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if path.starts_with("/relay/wake") {
        let auth_header = req_str
            .lines()
            .find(|line| line.to_lowercase().starts_with("authorization:"))
            .and_then(|line| line.split(':').nth(1))
            .map(|val| val.trim())
            .unwrap_or("");
        let query_token = parse_query_param(path, "token").unwrap_or_default();
        let is_authed = if auth_header.starts_with("Bearer ") {
            constant_time_eq(&auth_header[7..], expected_token)
        } else if !query_token.is_empty() {
            constant_time_eq(&query_token, expected_token)
        } else {
            false
        };

        if !is_authed {
            let body = r#"{"error":"unauthorized"}"#;
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            return;
        }

        if let Some(mac) = parse_query_param(path, "mac") {
            let bcast = parse_query_param(path, "bcast");
            match send_wol_packet(&mac, bcast.as_deref()) {
                Ok(()) => {
                    let body = serde_json::to_string(&serde_json::json!({
                        "status": "sent",
                        "mac": mac,
                        "broadcast": bcast.unwrap_or_else(|| "255.255.255.255".to_string()),
                    }))
                    .unwrap_or_default();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return;
                }
                Err(err) => {
                    let body = serde_json::to_string(&serde_json::json!({
                        "error": err,
                    }))
                    .unwrap_or_default();
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return;
                }
            }
        }
    }

    let body = r#"{"error":"not_found"}"#;
    let resp = format!("HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    let _ = stream.write_all(resp.as_bytes());
}

// ----------------------------------------------------------------------------
// GUI Application Implementation
// ----------------------------------------------------------------------------

pub fn open_url(url: &str) {
    #[cfg(windows)]
    let _ = Command::new("cmd")
        .args(["/c", "start", url])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(url).status();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).status();
}

pub fn parse_releases_json(raw: &[u8]) -> Result<Vec<ReleaseEntry>, String> {
    let val: serde_json::Value = serde_json::from_slice(raw)
        .map_err(|e| format!("Failed to parse GitHub releases JSON: {}", e))?;

    if let Some(msg) = val.get("message").and_then(|m| m.as_str()) {
        return Err(format!("GitHub API: {}", msg));
    }

    let items: Vec<serde_json::Value> = if let Some(arr) = val.as_array() {
        arr.clone()
    } else if val.get("tag_name").is_some() {
        vec![val]
    } else {
        return Err("Unexpected GitHub Releases response format.".to_string());
    };

    let mut releases = Vec::new();
    for item in items {
        if item.get("draft").and_then(|d| d.as_bool()).unwrap_or(false) {
            continue;
        }
        let Some(tag) = item.get("tag_name").and_then(|t| t.as_str()) else {
            continue;
        };
        let prerelease = item
            .get("prerelease")
            .and_then(|p| p.as_bool())
            .unwrap_or(false);
        let name = item
            .get("name")
            .and_then(|n| n.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(tag)
            .to_string();
        let published_at = item
            .get("published_at")
            .and_then(|p| p.as_str())
            .map(|s| s.chars().take(10).collect::<String>())
            .unwrap_or_default();
        let body = item
            .get("body")
            .and_then(|b| b.as_str())
            .unwrap_or("")
            .to_string();

        let mut assets = Vec::new();
        if let Some(arr) = item.get("assets").and_then(|a| a.as_array()) {
            for a in arr {
                if let (Some(aname), Some(url)) = (
                    a.get("name").and_then(|n| n.as_str()),
                    a.get("browser_download_url").and_then(|u| u.as_str()),
                ) {
                    assets.push(ReleaseAssetInfo {
                        name: aname.to_string(),
                        download_url: url.to_string(),
                        size_bytes: a.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                    });
                }
            }
        }

        releases.push(ReleaseEntry {
            tag: tag.to_string(),
            name,
            published_at,
            body,
            prerelease,
            assets,
        });
    }

    // Sort highest version first; non-prerelease takes precedence on equal base versions.
    releases.sort_by(|a, b| {
        if is_newer_version(&a.tag, &b.tag) {
            std::cmp::Ordering::Less
        } else if is_newer_version(&b.tag, &a.tag) {
            std::cmp::Ordering::Greater
        } else {
            a.prerelease.cmp(&b.prerelease)
        }
    });

    Ok(releases)
}

pub fn pick_latest_release(releases: &[ReleaseEntry]) -> Option<&ReleaseEntry> {
    releases
        .iter()
        .find(|r| !r.prerelease)
        .or_else(|| releases.first())
}

pub fn select_platform_asset(
    release: &ReleaseEntry,
    running_in_program_files: bool,
) -> Option<&ReleaseAssetInfo> {
    #[cfg(windows)]
    {
        if running_in_program_files {
            if let Some(msi) = release
                .assets
                .iter()
                .find(|a| a.name.to_lowercase().ends_with(".msi"))
            {
                return Some(msi);
            }
        }
        if let Some(exe) = release
            .assets
            .iter()
            .find(|a| a.name.to_lowercase().ends_with(".exe"))
        {
            return Some(exe);
        }
        release
            .assets
            .iter()
            .find(|a| a.name.to_lowercase().ends_with(".msi"))
    }
    #[cfg(target_os = "linux")]
    {
        let _ = running_in_program_files;
        release
            .assets
            .iter()
            .find(|a| a.name.contains("linux") && a.name.ends_with(".tar.gz"))
            .or_else(|| release.assets.iter().find(|a| a.name.ends_with(".deb")))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = running_in_program_files;
        let arch_key = if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else {
            "x86_64"
        };
        release
            .assets
            .iter()
            .find(|a| {
                a.name.contains("macos") && a.name.contains(arch_key) && a.name.ends_with(".tar.gz")
            })
            .or_else(|| release.assets.iter().find(|a| a.name.ends_with(".zip")))
    }
}

pub fn cleanup_old_update_backup() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
        let old_unix = exe.with_extension("old");
        if old_unix.exists() {
            let _ = std::fs::remove_file(&old_unix);
        }
    }
}

fn fetch_github_releases_blocking() -> Result<Vec<ReleaseEntry>, String> {
    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.args([
        "-sL",
        "--max-time",
        "12",
        "--connect-timeout",
        "6",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        &format!("User-Agent: AgentPowerGuard/{}", env!("CARGO_PKG_VERSION")),
        "https://api.github.com/repos/Subham-Maity/agent-power-guard/releases?per_page=20",
    ]);

    let output = cmd.output().map_err(|e| format!("curl failed: {}", e))?;
    if !output.status.success() {
        return Err(format!(
            "GitHub API request failed (exit {:?})",
            output.status.code()
        ));
    }
    parse_releases_json(&output.stdout)
}

pub fn trigger_update_check(state: Arc<Mutex<SharedState>>) {
    let mut s = state.lock().unwrap();
    trigger_update_check_locked(&mut s, Arc::clone(&state));
}

pub fn trigger_update_check_locked(s: &mut SharedState, state: Arc<Mutex<SharedState>>) {
    if s.update_check_in_progress {
        return;
    }
    s.update_check_in_progress = true;
    s.update_check_status_msg = Some("Fetching all releases from GitHub...".to_string());

    std::thread::spawn(move || {
        let res = fetch_github_releases_blocking();
        let mut s = state.lock().unwrap();
        s.update_check_in_progress = false;

        match res {
            Ok(releases) => {
                let current = env!("CARGO_PKG_VERSION");
                if let Some(latest) = pick_latest_release(&releases).cloned() {
                    let clean = latest.tag.trim_start_matches('v');
                    s.update_latest_tag = Some(latest.tag.clone());
                    if is_newer_version(clean, current) {
                        s.update_available = Some(latest.tag.clone());
                        s.update_check_status_msg = Some(format!(
                            "Update available: {} (Installed: v{}, {} releases found)",
                            latest.tag,
                            current,
                            releases.len()
                        ));
                    } else {
                        s.update_available = None;
                        s.update_check_status_msg = Some(format!(
                            "Up to date — Latest: {} (Installed: v{})",
                            latest.tag, current
                        ));
                    }
                } else {
                    s.update_check_status_msg = Some("No published releases found.".to_string());
                }
                s.available_releases = releases;
            }
            Err(err) => {
                s.update_check_status_msg = Some(err);
            }
        }
    });
}

pub fn trigger_update_download_locked(
    s: &mut SharedState,
    state: Arc<Mutex<SharedState>>,
    requested_tag: Option<String>,
) {
    if s.update_download_in_progress {
        return;
    }
    s.update_download_in_progress = true;
    s.update_downloaded_path = None;
    s.update_downloaded_version = None;
    s.update_install_prompt_open = false;
    s.update_check_status_msg = Some("Preparing background download...".to_string());
    let existing_releases = s.available_releases.clone();

    std::thread::spawn(move || {
        let releases = if existing_releases.is_empty() {
            match fetch_github_releases_blocking() {
                Ok(list) => list,
                Err(e) => {
                    let mut s = state.lock().unwrap();
                    s.update_download_in_progress = false;
                    s.update_check_status_msg = Some(format!("Download failed: {}", e));
                    return;
                }
            }
        } else {
            existing_releases
        };

        let target = if let Some(ref tag) = requested_tag {
            releases.iter().find(|r| &r.tag == tag).cloned()
        } else {
            pick_latest_release(&releases).cloned()
        };

        let Some(release) = target else {
            let mut s = state.lock().unwrap();
            s.update_download_in_progress = false;
            s.update_check_status_msg = Some("Target release not found on GitHub.".to_string());
            return;
        };

        let in_prog_files = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().to_lowercase().contains("program files"))
            .unwrap_or(false);

        let Some(asset) = select_platform_asset(&release, in_prog_files).cloned() else {
            let mut s = state.lock().unwrap();
            s.update_download_in_progress = false;
            s.update_check_status_msg = Some(format!(
                "No downloadable asset found for this OS in {}.",
                release.tag
            ));
            return;
        };

        {
            let mut s = state.lock().unwrap();
            s.available_releases = releases;
            s.update_check_status_msg =
                Some(format!("Downloading {} ({})...", release.tag, asset.name));
        }

        let dir = std::env::temp_dir().join("agent-power-guard-updates");
        let _ = std::fs::create_dir_all(&dir);
        let dest = dir.join(&asset.name);
        let dest_str = dest.to_string_lossy().to_string();

        let mut cmd = Command::new("curl");
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args([
            "-fSL",
            "--max-time",
            "180",
            "--connect-timeout",
            "10",
            "-o",
            &dest_str,
            &asset.download_url,
        ]);

        let ok_dl = match cmd.output() {
            Ok(out) if out.status.success() => std::fs::metadata(&dest)
                .map(|m| m.len() > 100_000)
                .unwrap_or(false),
            _ => false,
        };

        let mut s = state.lock().unwrap();
        s.update_download_in_progress = false;
        if ok_dl {
            s.update_downloaded_path = Some(dest);
            s.update_downloaded_version = Some(release.tag.clone());
            s.update_install_prompt_open = true;
            s.update_check_status_msg = Some(format!(
                "Downloaded {} ({}) — click Install Now to finish updating.",
                release.tag, asset.name
            ));
        } else {
            s.update_check_status_msg = Some(format!(
                "Failed to download {}. Note: Windows Defender / SmartScreen may block unsigned binaries.",
                asset.name
            ));
        }
    });
}

pub fn install_downloaded_update(downloaded: &PathBuf) -> Result<(), String> {
    if !downloaded.exists() {
        return Err("Downloaded installer file no longer exists.".to_string());
    }
    let name_lower = downloaded
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    #[cfg(windows)]
    {
        if name_lower.ends_with(".msi") {
            Command::new("msiexec")
                .args(["/i", &downloaded.to_string_lossy(), "/passive"])
                .spawn()
                .map_err(|e| format!("Failed to launch MSI installer: {}", e))?;
            std::process::exit(0);
        }

        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let backup_exe = current_exe.with_extension("exe.old");
        let _ = std::fs::remove_file(&backup_exe);

        if std::fs::rename(&current_exe, &backup_exe).is_ok() {
            if std::fs::copy(downloaded, &current_exe).is_ok() {
                let _ = Command::new(&current_exe).spawn();
                std::process::exit(0);
            } else {
                // Rollback if copy failed
                let _ = std::fs::rename(&backup_exe, &current_exe);
            }
        }

        // Fallback if installed folder needs elevation: elevated PowerShell swap & relaunch
        let ps_cmd = format!(
            "Start-Sleep -Seconds 1; Move-Item -LiteralPath '{}' -Destination '{}' -Force; Start-Process -FilePath '{}'",
            downloaded.to_string_lossy().replace('\'', "''"),
            current_exe.to_string_lossy().replace('\'', "''"),
            current_exe.to_string_lossy().replace('\'', "''"),
        );
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Start-Process powershell -Verb RunAs -ArgumentList '-NoProfile','-WindowStyle','Hidden','-Command',\"{}\"",
                    ps_cmd.replace('"', "`\"")
                ),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to apply update: {}", e))?;
        std::process::exit(0);
    }

    #[cfg(not(windows))]
    {
        if name_lower.ends_with(".tar.gz") {
            let extract_dir = std::env::temp_dir().join("apg-extract");
            let _ = std::fs::remove_dir_all(&extract_dir);
            let _ = std::fs::create_dir_all(&extract_dir);
            let status = Command::new("tar")
                .args([
                    "-xzf",
                    &downloaded.to_string_lossy(),
                    "-C",
                    &extract_dir.to_string_lossy(),
                ])
                .status()
                .map_err(|e| format!("tar failed: {}", e))?;
            if !status.success() {
                return Err("Failed to extract update archive.".to_string());
            }
            let cand1 = extract_dir
                .join("agent-power-guard")
                .join("agent-power-guard");
            let cand2 = extract_dir.join("agent-power-guard");
            let new_bin = if cand1.is_file() { cand1 } else { cand2 };
            if !new_bin.is_file() {
                return Err("Updated binary not found inside extracted archive.".to_string());
            }
            let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let backup_exe = current_exe.with_extension("old");
            let _ = std::fs::remove_file(&backup_exe);
            let _ = std::fs::rename(&current_exe, &backup_exe);
            std::fs::copy(&new_bin, &current_exe).map_err(|e| e.to_string())?;
            let _ = Command::new("chmod")
                .args(["+x", &current_exe.to_string_lossy()])
                .status();
            let _ = Command::new(&current_exe).spawn();
            std::process::exit(0);
        } else {
            open_url(&downloaded.to_string_lossy());
            Ok(())
        }
    }
}

#[derive(Default)]
struct PlatformHwDetails {
    motherboard: String,
    ram_details: String,
    gpu_name: String,
    gpu_vram_gb: f32,
    storage_drives: Vec<String>,
    monitors: Vec<String>,
    network_adapters: Vec<String>,
    bluetooth_devices: Vec<String>,
    audio_devices: Vec<String>,
    usb_peripherals: Vec<String>,
    cabinet_cooling: Vec<String>,
    is_laptop_override: Option<bool>,
    is_modern_standby: bool,
}

/// Move detected USB ARGB/RGB/fan controllers (e.g. Gigabyte ITE Device, Corsair, NZXT, Lian Li)
/// out of generic USB peripherals into `cabinet_cooling` with readable labels.
fn classify_rgb_and_cooling_peripherals(
    usb_peripherals: &mut Vec<String>,
    cabinet_cooling: &mut Vec<String>,
) {
    let mut kept_usb = Vec::with_capacity(usb_peripherals.len());
    for item in usb_peripherals.drain(..) {
        let lower = item.to_ascii_lowercase();
        if lower == "ite device" || lower.contains("ite829") || lower.contains("ite570") {
            cabinet_cooling.push("Motherboard ARGB Controller (ITE Device)".to_string());
        } else if lower.contains("icue")
            || lower.contains("commander")
            || lower.contains("lighting node")
            || lower.contains("kraken")
            || lower.contains("nzxt")
            || lower.contains("lian li")
            || lower.contains("uni fan")
            || lower.contains("aura led")
            || lower.contains("mystic light")
            || lower.contains("rgb controller")
            || lower.contains("argb")
        {
            cabinet_cooling.push(item);
        } else {
            kept_usb.push(item);
        }
    }
    *usb_peripherals = dedupe_clean_list(kept_usb);
    *cabinet_cooling = dedupe_clean_list(std::mem::take(cabinet_cooling));
}

#[cfg(windows)]
fn fetch_platform_hw_details(ram_gb: f32) -> PlatformHwDetails {
    let mut hw = PlatformHwDetails::default();
    let ps = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8;
$OutputEncoding = [System.Text.Encoding]::UTF8;
$ErrorActionPreference = 'SilentlyContinue'
$out = [ordered]@{}

# Section 1: Motherboard & System Model
try {
    $cs = Get-CimInstance Win32_ComputerSystem | Select-Object -First 1 Manufacturer, Model
    $bb = Get-CimInstance Win32_BaseBoard | Select-Object -First 1 Manufacturer, Product
    $mb = ""
    if ($cs -and $cs.Model -and $cs.Model -notmatch 'System Product Name|To be filled by O.E.M.') {
        $mb = ("$($cs.Manufacturer) $($cs.Model)").Trim()
    } elseif ($bb) {
        $mb = ("$($bb.Manufacturer) $($bb.Product)").Trim()
    }
    if ($mb) { $out.motherboard = $mb }
} catch {}

# Section 2: RAM Sticks
try {
    $ddrMap = @{
        20 = 'DDR'; 21 = 'DDR2'; 22 = 'DDR2'; 24 = 'DDR3';
        26 = 'DDR4'; 27 = 'LPDDR'; 28 = 'LPDDR2'; 29 = 'LPDDR3';
        30 = 'LPDDR4'; 34 = 'DDR5'; 35 = 'LPDDR5'
    }
    $out.ram_sticks = @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object {
        $gb = [math]::Round([double]$_.Capacity / 1GB, 1)
        $spd = if ($_.ConfiguredClockSpeed -gt 0) { [int]$_.ConfiguredClockSpeed } else { [int]$_.Speed }
        $gen = $ddrMap[[int]$_.SMBIOSMemoryType]
        if (-not $gen) { $gen = '' }
        [ordered]@{
            gb = $gb
            gen = $gen
            speed = $spd
            mfg = ("$($_.Manufacturer)").Trim()
            part = ("$($_.PartNumber)").Trim()
        }
    })
} catch {}

# Section 3: Storage
try {
    $busMap = @{ 7='USB'; 8='RAID'; 11='SATA'; 12='SAS'; 17='NVMe' }
    $mediaMap = @{ 3='HDD'; 4='SSD'; 5='SCM' }
    $disks = @()
    try {
        $pd = @(Get-CimInstance -Namespace root\Microsoft\Windows\Storage -ClassName MSFT_PhysicalDisk)
        foreach ($d in $pd) {
            $gb = [math]::Round([double]$d.Size / 1GB, 0)
            $bus = $busMap[[int]$d.BusType]
            $med = $mediaMap[[int]$d.MediaType]
            $kindStr = (@($bus, $med) | Where-Object { $_ }) -join ' '
            $name = ("$($d.FriendlyName)").Trim()
            if ($name -and $gb -gt 0 -and $name -notmatch 'Virtual Disk|Msft Virtual') {
                if ($kindStr) { $disks += "$name ($kindStr, $gb GB)" } else { $disks += "$name ($gb GB)" }
            }
        }
    } catch {}
    if ($disks.Count -eq 0) {
        foreach ($d in @(Get-CimInstance Win32_DiskDrive)) {
            $gb = [math]::Round([double]$d.Size / 1GB, 0)
            $name = ("$($d.Model)").Trim()
            $iface = ("$($d.InterfaceType)").Trim()
            if ($name -and $gb -gt 0 -and $name -notmatch 'Virtual Disk|Msft Virtual') {
                if ($iface) { $disks += "$name ($iface, $gb GB)" } else { $disks += "$name ($gb GB)" }
            }
        }
    }
    $out.storage_drives = @($disks | Select-Object -Unique)
} catch {}

# Section 4: GPU & VRAM
try {
    $regVram = @{}
    Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' -ErrorAction SilentlyContinue | ForEach-Object {
        $desc = "$($_.'DriverDesc')".Trim()
        $qw = $_.'HardwareInformation.qwMemorySize'
        if ($desc -and $qw -is [System.ValueType] -and [double]$qw -gt 0) {
            $regVram[$desc] = [math]::Round([double]$qw / 1GB, 1)
        }
    }
    $out.gpus = @(Get-CimInstance Win32_VideoController | ForEach-Object {
        $gname = "$($_.Name)".Trim()
        $vgb = if ($regVram.ContainsKey($gname)) { $regVram[$gname] } else { [math]::Round([double]$_.AdapterRAM / 1GB, 1) }
        [ordered]@{ name = $gname; vram = $vgb }
    })
} catch {}

# Section 5: Displays
try {
    $mons = @()
    try {
        foreach ($m in @(Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorID)) {
            $n = ($m.UserFriendlyName | Where-Object { $_ -ne 0 } | ForEach-Object { [char]$_ }) -join ''
            if ($n.Trim()) { $mons += $n.Trim() }
        }
    } catch {}
    if ($mons.Count -eq 0) {
        $mons = @(Get-CimInstance Win32_DesktopMonitor | ForEach-Object { "$($_.Name)".Trim() } | Where-Object { $_ })
    }
    $out.monitors = @($mons | Select-Object -Unique)
} catch {}

# Section 6: Chassis & Standby Mode
try {
    $ch = (Get-CimInstance Win32_SystemEnclosure | Select-Object -First 1 -ExpandProperty ChassisTypes)
    $out.chassis = @($ch)
} catch {}
try {
    $a = & powercfg /a 2>$null
    $out.is_modern_standby = ($a -match 'Standby \(S0 Low Power Idle\)')
} catch {}

# Section 7: Network & Bluetooth
try {
    $nets = @()
    Get-CimInstance Win32_NetworkAdapter | Where-Object {
        $_.PhysicalAdapter -eq $true -and $_.Name -notmatch 'Virtual|Hyper-V|TAP|VPN|WAN Miniport|Bluetooth|Loopback|Kernel Debug'
    } | ForEach-Object {
        $kind = if ($_.Name -match 'Wi-Fi|WiFi|Wireless|802\.11|WLAN|AX\d{3}|BE\d{3}' -or $_.NetConnectionID -match 'Wi-Fi|WLAN') { 'Wi-Fi' } else { 'LAN' }
        $st = if ($_.NetConnectionStatus -eq 2) { 'Connected' } else { 'Idle' }
        if ($_.Name) { $nets += "${kind}: $($_.Name.Trim()) [$st]" }
    }
    $out.network = @($nets | Select-Object -Unique)
} catch {}
try {
    $bt = @()
    Get-CimInstance Win32_PnPEntity | Where-Object {
        $_.Present -eq $true -and ($_.PNPClass -eq 'Bluetooth' -or $_.Service -match 'BTH|RFCOMM') -and
        $_.Name -notmatch 'Enumerator|Transport|Protocol|Service|Profile|Device Identification|Avrcp|A2dp|Hands-Free|Standard Serial over Bluetooth|RFCOMM'
    } | ForEach-Object {
        if ($_.Name) { $bt += $_.Name.Trim() }
    }
    $out.bluetooth = @($bt | Select-Object -Unique)
} catch {}

# Section 8: Audio & Peripherals
try {
    $aud = @()
    Get-CimInstance Win32_SoundDevice | Where-Object { $_.Status -eq 'OK' } | ForEach-Object {
        if ($_.Name -and $_.Name -notmatch 'Virtual|VB-Audio|FxSound|^High Definition Audio Device$|^USB Audio 2\.0$') { $aud += $_.Name.Trim() }
    }
    Get-CimInstance Win32_PnPEntity | Where-Object {
        $_.Present -eq $true -and $_.PNPClass -eq 'AudioEndpoint' -and $_.Name -notmatch 'VB-Audio|FxSound'
    } | ForEach-Object {
        if ($_.Name) { $aud += $_.Name.Trim() }
    }
    $out.audio = @($aud | Select-Object -Unique)
} catch {}
try {
    $periph = @()
    Get-CimInstance Win32_PointingDevice | ForEach-Object {
        if ($_.Name -and $_.Name -notmatch 'HID-compliant mouse|PS/2|USB Input Device') { $periph += "Mouse: $($_.Name.Trim())" }
    }
    Get-CimInstance Win32_Keyboard | ForEach-Object {
        if ($_.Name -and $_.Name -notmatch 'Enhanced \(101|HID Keyboard Device|Standard PS/2') { $periph += "Keyboard: $($_.Name.Trim())" }
    }
    $usbParents = @(Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match '^USB\\VID_' -and $_.InstanceId -notmatch '&MI_' })
    $usbIds = @($usbParents | ForEach-Object { $_.InstanceId })
    if ($usbIds.Count -gt 0) {
        Get-PnpDeviceProperty -InstanceId $usbIds -KeyName 'DEVPKEY_Device_BusReportedDeviceDesc' | ForEach-Object {
            if ($_.Data) {
                $d = "$($_.Data)".Trim()
                if ($d -and $d -notmatch 'USB Mass Storage|USB Composite|Generic USB|Root Hub|Input Device|UASP') {
                    $periph += $d
                }
            }
        }
    }
    Get-CimInstance Win32_PnPEntity | Where-Object {
        $_.Present -eq $true -and ($_.PNPClass -eq 'Camera' -or $_.PNPClass -eq 'Image')
    } | ForEach-Object {
        if ($_.Name) { $periph += "Camera: $($_.Name.Trim())" }
    }
    $out.peripherals = @($periph | Select-Object -Unique)
} catch {}

$out | ConvertTo-Json -Depth 4 -Compress
"#;

    let json_arr_str = |v: &serde_json::Value, key: &str| -> Vec<String> {
        dedupe_clean_list(
            v.get(key)
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
        )
    };

    if let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        let stdout_str = String::from_utf8_lossy(&out.stdout);
        let parse_result = serde_json::from_str::<serde_json::Value>(&stdout_str);

        // Diagnostic logging: hwscan.log
        let cfg_path = get_config_path();
        let log_dir = cfg_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("logs");
        let _ = std::fs::create_dir_all(&log_dir);
        let log_file = log_dir.join("hwscan.log");
        let log_entry = format!(
            "[{:?}] ExitCode: {:?}, StdoutLen: {}, StderrLen: {}, ParseOk: {}\nStderr: {}\n",
            std::time::SystemTime::now(),
            out.status.code(),
            out.stdout.len(),
            out.stderr.len(),
            parse_result.is_ok(),
            String::from_utf8_lossy(&out.stderr)
        );
        let _ = std::fs::write(&log_file, log_entry);

        if out.status.success() {
            if let Ok(v) = parse_result {
                if let Some(mb) = v.get("motherboard").and_then(|x| x.as_str()) {
                    hw.motherboard = mb.trim().to_string();
                }
                if let Some(arr) = v.get("ram_sticks").and_then(|x| x.as_array()) {
                    let mut sticks = Vec::new();
                    for st in arr {
                        let gb = st.get("gb").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                        if gb <= 0.0 {
                            continue;
                        }
                        let gen = st
                            .get("gen")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        let speed = st.get("speed").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let part = st
                            .get("part")
                            .and_then(|x| x.as_str())
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                            .map(|s| s.to_string())
                            .or_else(|| {
                                st.get("mfg")
                                    .and_then(|x| x.as_str())
                                    .map(|s| s.trim())
                                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                                    .map(|s| s.to_string())
                            })
                            .unwrap_or_default();
                        sticks.push((gb, gen, speed, part));
                    }
                    hw.ram_details = format_ram_sticks_summary(ram_gb, &sticks);
                }
                if let Some(arr) = v.get("gpus").and_then(|g| g.as_array()) {
                    let names: Vec<String> = arr
                        .iter()
                        .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(str::to_string))
                        .collect();
                    hw.gpu_name = names.join(" + ");
                    hw.gpu_vram_gb = arr
                        .iter()
                        .filter_map(|g| g.get("vram").and_then(|x| x.as_f64()))
                        .map(|x| x as f32)
                        .fold(0.0, f32::max);
                }
                hw.storage_drives = json_arr_str(&v, "storage_drives");
                hw.monitors = json_arr_str(&v, "monitors");
                hw.network_adapters = json_arr_str(&v, "network");
                hw.bluetooth_devices = json_arr_str(&v, "bluetooth");
                hw.audio_devices = json_arr_str(&v, "audio");
                hw.usb_peripherals = json_arr_str(&v, "peripherals");
                if let Some(arr) = v.get("chassis").and_then(|c| c.as_array()) {
                    for c in arr {
                        if let Some(code) = c.as_u64() {
                            if matches!(code, 8 | 9 | 10 | 14 | 30 | 31 | 32) {
                                hw.is_laptop_override = Some(true);
                            }
                        }
                    }
                }
                if let Some(ms) = v.get("is_modern_standby").and_then(|x| x.as_bool()) {
                    hw.is_modern_standby = ms;
                }
            }
        }
    }
    hw
}

#[cfg(target_os = "linux")]
fn fetch_platform_hw_details(ram_gb: f32) -> PlatformHwDetails {
    let mut hw = PlatformHwDetails::default();
    let read_trim = |p: &str| -> String {
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .trim()
            .to_string()
    };

    // Motherboard / System model + chassis form factor
    let b_vendor = read_trim("/sys/class/dmi/id/board_vendor");
    let b_name = read_trim("/sys/class/dmi/id/board_name");
    let board = format!("{} {}", b_vendor, b_name).trim().to_string();
    if !board.is_empty() {
        hw.motherboard = board;
    } else {
        let s_vendor = read_trim("/sys/class/dmi/id/sys_vendor");
        let p_name = read_trim("/sys/class/dmi/id/product_name");
        hw.motherboard = format!("{} {}", s_vendor, p_name).trim().to_string();
    }
    if let Ok(ct) = read_trim("/sys/class/dmi/id/chassis_type").parse::<u64>() {
        if matches!(ct, 8 | 9 | 10 | 14 | 30 | 31 | 32) {
            hw.is_laptop_override = Some(true);
        }
    }

    // RAM summary (checks optional non-root lshw if installed, otherwise clear total)
    let mut ram_sticks: Vec<(f32, String, u32, String)> = Vec::new();
    if let Ok(out) = Command::new("lshw")
        .args(["-C", "memory", "-json", "-quiet"])
        .output()
    {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                fn collect_lshw_dimms(
                    v: &serde_json::Value,
                    out: &mut Vec<(f32, String, u32, String)>,
                ) {
                    if let Some(arr) = v.as_array() {
                        for item in arr {
                            collect_lshw_dimms(item, out);
                        }
                        return;
                    }
                    let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    if id.starts_with("bank") {
                        let size_bytes = v.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
                        if size_bytes > 0 {
                            let gb = (size_bytes as f64 / (1024.0 * 1024.0 * 1024.0)) as f32;
                            let desc = v.get("description").and_then(|x| x.as_str()).unwrap_or("");
                            let gen = ["DDR5", "DDR4", "DDR3", "LPDDR5", "LPDDR4"]
                                .iter()
                                .find(|g| desc.to_ascii_uppercase().contains(*g))
                                .unwrap_or(&"")
                                .to_string();
                            let clock_hz = v.get("clock").and_then(|x| x.as_u64()).unwrap_or(0);
                            let mhz = if clock_hz > 1_000_000 {
                                (clock_hz / 1_000_000) as u32
                            } else {
                                0
                            };
                            let part = v
                                .get("product")
                                .or_else(|| v.get("vendor"))
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string();
                            out.push((gb, gen, mhz, part));
                        }
                    }
                    if let Some(children) = v.get("children") {
                        collect_lshw_dimms(children, out);
                    }
                }
                collect_lshw_dimms(&val, &mut ram_sticks);
            }
        }
    }
    hw.ram_details = format_ram_sticks_summary(ram_gb, &ram_sticks);

    // Physical Storage Drives via lsblk -J (never mounted partitions)
    let mut drives = Vec::new();
    if let Ok(out) = Command::new("lsblk")
        .args(["-J", "-b", "-o", "NAME,MODEL,SIZE,ROTA,TYPE,TRAN"])
        .output()
    {
        if out.status.success() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(arr) = v.get("blockdevices").and_then(|b| b.as_array()) {
                    for dev in arr {
                        let dtype = dev.get("type").and_then(|x| x.as_str()).unwrap_or("");
                        if dtype != "disk" {
                            continue;
                        }
                        let name = dev.get("name").and_then(|x| x.as_str()).unwrap_or("");
                        let size_b = dev
                            .get("size")
                            .and_then(|x| x.as_u64().or_else(|| x.as_str()?.parse().ok()))
                            .unwrap_or(0);
                        if size_b < 1_000_000_000 {
                            continue;
                        }
                        let gb = (size_b as f64 / 1_000_000_000.0).round() as u64;
                        let model = dev
                            .get("model")
                            .and_then(|x| x.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(name);
                        let tran = dev
                            .get("tran")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_ascii_uppercase();
                        let rota = dev.get("rota").and_then(|x| x.as_bool());
                        let media = match rota {
                            Some(false) => "SSD",
                            Some(true) => "HDD",
                            None => "",
                        };
                        let kind = [tran.as_str(), media]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if kind.is_empty() {
                            drives.push(format!("{} ({} GB)", model, gb));
                        } else {
                            drives.push(format!("{} ({}, {} GB)", model, kind, gb));
                        }
                    }
                }
            }
        }
    }
    if drives.is_empty() {
        if let Ok(entries) = std::fs::read_dir("/sys/block") {
            for entry in entries.flatten() {
                let bname = entry.file_name().to_string_lossy().to_string();
                if bname.starts_with("loop")
                    || bname.starts_with("ram")
                    || bname.starts_with("zram")
                {
                    continue;
                }
                let base = entry.path();
                let sectors: u64 = std::fs::read_to_string(base.join("size"))
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                let gb = (sectors * 512) / 1_000_000_000;
                if gb == 0 {
                    continue;
                }
                let model = std::fs::read_to_string(base.join("device/model"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let rota = std::fs::read_to_string(base.join("queue/rotational"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let media = if bname.starts_with("nvme") {
                    "NVMe SSD"
                } else if rota == "0" {
                    "SSD"
                } else if rota == "1" {
                    "HDD"
                } else {
                    "Disk"
                };
                let label = if model.is_empty() { &bname } else { &model };
                drives.push(format!("{} ({}, {} GB)", label, media, gb));
            }
        }
    }
    hw.storage_drives = dedupe_clean_list(drives);

    // GPU + optional VRAM via nvidia-smi / AMD sysfs
    let mut gpus = Vec::new();
    if let Ok(out) = Command::new("lspci").arg("-mm").output() {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines() {
                if line.contains("VGA compatible controller")
                    || line.contains("3D controller")
                    || line.contains("Display controller")
                {
                    let fields: Vec<&str> = line.split('"').collect();
                    if fields.len() >= 6 {
                        gpus.push(format!("{} {}", fields[3], fields[5]).trim().to_string());
                    } else {
                        gpus.push(line.to_string());
                    }
                }
            }
        }
    }
    hw.gpu_name = dedupe_clean_list(gpus).join(" + ");
    if let Ok(out) = Command::new("nvidia-smi")
        .args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"])
        .output()
    {
        if out.status.success() {
            if let Some(mb) = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .and_then(|l| l.trim().parse::<f32>().ok())
            {
                hw.gpu_vram_gb = (mb / 1024.0 * 10.0).round() / 10.0;
            }
        }
    }
    if hw.gpu_vram_gb <= 0.0 {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for e in entries.flatten() {
                let p = e.path().join("device/mem_info_vram_total");
                if let Ok(bytes_str) = std::fs::read_to_string(p) {
                    if let Ok(b) = bytes_str.trim().parse::<f64>() {
                        hw.gpu_vram_gb = hw.gpu_vram_gb.max((b / 1073741824.0) as f32);
                    }
                }
            }
        }
    }

    // Monitors (xrandr + DRM sysfs fallback for Wayland)
    let mut mons = Vec::new();
    if let Ok(out) = Command::new("xrandr").arg("--listmonitors").output() {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines().skip(1) {
                let t = line.trim();
                if !t.is_empty() {
                    mons.push(t.to_string());
                }
            }
        }
    }
    if mons.is_empty() {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for e in entries.flatten() {
                let p = e.path();
                if read_trim(&p.join("status").to_string_lossy()) == "connected" {
                    let name = e.file_name().to_string_lossy().to_string();
                    mons.push(name);
                }
            }
        }
    }
    hw.monitors = dedupe_clean_list(mons);

    // Network (Wi-Fi / LAN)
    let mut nets = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        for e in entries.flatten() {
            let ifname = e.file_name().to_string_lossy().to_string();
            if ifname == "lo"
                || ifname.starts_with("docker")
                || ifname.starts_with("veth")
                || ifname.starts_with("br-")
                || ifname.starts_with("virbr")
                || ifname.starts_with("tun")
                || ifname.starts_with("tap")
                || ifname.starts_with("wg")
            {
                continue;
            }
            let base = e.path();
            let is_wifi = base.join("wireless").exists();
            let dev_type = read_trim(&base.join("type").to_string_lossy());
            if !is_wifi && dev_type != "1" {
                continue;
            }
            let kind = if is_wifi { "Wi-Fi" } else { "LAN" };
            let state = if read_trim(&base.join("operstate").to_string_lossy()) == "up" {
                "Connected"
            } else {
                "Idle"
            };
            let driver = std::fs::read_to_string(base.join("device/uevent"))
                .ok()
                .and_then(|u| {
                    u.lines()
                        .find_map(|l| l.strip_prefix("DRIVER="))
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            if driver.is_empty() {
                nets.push(format!("{}: {} [{}]", kind, ifname, state));
            } else {
                nets.push(format!("{}: {} ({}) [{}]", kind, ifname, driver, state));
            }
        }
    }
    hw.network_adapters = dedupe_clean_list(nets);

    // Bluetooth
    let mut bt = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/bluetooth") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.contains(':') {
                bt.push(format!("Bluetooth Adapter ({})", name));
            }
        }
    }
    if let Ok(out) = Command::new("bluetoothctl")
        .args(["devices", "Connected"])
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some(rest) = line.strip_prefix("Device ") {
                    if let Some((_, dev_name)) = rest.split_once(' ') {
                        bt.push(dev_name.trim().to_string());
                    }
                }
            }
        }
    }
    hw.bluetooth_devices = dedupe_clean_list(bt);

    // Audio / Mic
    let mut aud = Vec::new();
    if let Ok(cards) = std::fs::read_to_string("/proc/asound/cards") {
        for line in cards.lines() {
            let t = line.trim();
            if t.starts_with(|c: char| c.is_ascii_digit()) {
                if let Some((_, desc)) = t.split_once("]: ") {
                    aud.push(desc.trim().to_string());
                }
            }
        }
    }
    hw.audio_devices = dedupe_clean_list(aud);

    // USB Peripherals, Mice & Keyboards
    let mut periph = Vec::new();
    if let Ok(out) = Command::new("lsusb").output() {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let lower = line.to_ascii_lowercase();
                if lower.contains("root hub") || lower.contains("linux foundation") {
                    continue;
                }
                if let Some(idx) = line.find("ID ") {
                    let after = &line[idx + 3..];
                    if let Some((_, name)) = after.split_once(' ') {
                        periph.push(name.trim().to_string());
                    }
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/sys/class/input") {
        for e in entries.flatten() {
            let name_path = e.path().join("device/name");
            if let Ok(n) = std::fs::read_to_string(name_path) {
                let t = n.trim();
                let tl = t.to_ascii_lowercase();
                if t.is_empty()
                    || tl.contains("power button")
                    || tl.contains("sleep button")
                    || tl.contains("video bus")
                    || tl.contains("pc speaker")
                    || tl.contains("hda ")
                {
                    continue;
                }
                if tl.contains("mouse")
                    || tl.contains("keyboard")
                    || tl.contains("trackpad")
                    || tl.contains("touchpad")
                {
                    periph.push(t.to_string());
                }
            }
        }
    }
    hw.usb_peripherals = dedupe_clean_list(periph);
    hw
}

#[cfg(target_os = "macos")]
fn fetch_platform_hw_details(ram_gb: f32) -> PlatformHwDetails {
    let mut hw = PlatformHwDetails::default();
    let out = match Command::new("system_profiler")
        .args([
            "SPHardwareDataType",
            "SPMemoryDataType",
            "SPNVMeDataType",
            "SPSerialATADataType",
            "SPDisplaysDataType",
            "SPAudioDataType",
            "SPAirPortDataType",
            "SPEthernetDataType",
            "SPBluetoothDataType",
            "SPUSBDataType",
            "-json",
        ])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return hw,
    };

    let v: serde_json::Value = match serde_json::from_slice(&out.stdout) {
        Ok(val) => val,
        Err(_) => return hw,
    };

    if let Some(first) = v
        .get("SPHardwareDataType")
        .and_then(|x| x.as_array())
        .and_then(|a| a.first())
    {
        let mname = first
            .get("machine_name")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        let mmodel = first
            .get("machine_model")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        hw.motherboard = format!("{} ({})", mname, mmodel)
            .trim()
            .trim_end_matches("()")
            .trim()
            .to_string();
        if mname.to_ascii_lowercase().contains("book")
            || mmodel.to_ascii_lowercase().contains("book")
        {
            hw.is_laptop_override = Some(true);
        }
    }

    // RAM / Unified Memory
    let mut ram_sticks = Vec::new();
    let mut unified_desc = String::new();
    if let Some(arr) = v.get("SPMemoryDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(dimms) = item.get("_items").and_then(|x| x.as_array()) {
                for d in dimms {
                    let size_s = d.get("dimm_size").and_then(|x| x.as_str()).unwrap_or("");
                    let gb: f32 = size_s
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0.0);
                    if gb <= 0.0 {
                        continue;
                    }
                    let gen = d
                        .get("dimm_type")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let spd_s = d.get("dimm_speed").and_then(|x| x.as_str()).unwrap_or("");
                    let mhz: u32 = spd_s
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    let mfg = d
                        .get("dimm_manufacturer")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    ram_sticks.push((gb, gen, mhz, mfg));
                }
            } else if let Some(d_type) = item.get("dimm_type").and_then(|x| x.as_str()) {
                let mfg = item
                    .get("dimm_manufacturer")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                unified_desc = format!("{:.1} GB ({} {})", ram_gb, mfg, d_type)
                    .trim()
                    .to_string();
            }
        }
    }
    hw.ram_details = if !ram_sticks.is_empty() {
        format_ram_sticks_summary(ram_gb, &ram_sticks)
    } else if !unified_desc.is_empty() {
        unified_desc
    } else {
        format!("{:.1} GB", ram_gb)
    };

    // Physical Storage Drives (NVMe + SATA)
    let mut drives = Vec::new();
    for (section_key, bus_lbl) in [("SPNVMeDataType", "NVMe"), ("SPSerialATADataType", "SATA")] {
        if let Some(controllers) = v.get(section_key).and_then(|x| x.as_array()) {
            for ctrl in controllers {
                if let Some(items) = ctrl.get("_items").and_then(|x| x.as_array()) {
                    for d in items {
                        let name = d
                            .get("device_model")
                            .or_else(|| d.get("_name"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .trim();
                        if name.is_empty() {
                            continue;
                        }
                        let size = d.get("size").and_then(|x| x.as_str()).unwrap_or("");
                        if size.is_empty() {
                            drives.push(format!("{} ({})", name, bus_lbl));
                        } else {
                            drives.push(format!("{} ({}, {})", name, bus_lbl, size));
                        }
                    }
                }
            }
        }
    }
    hw.storage_drives = dedupe_clean_list(drives);

    // GPUs & Monitors
    if let Some(arr) = v.get("SPDisplaysDataType").and_then(|d| d.as_array()) {
        let mut gpus = Vec::new();
        let mut mons = Vec::new();
        for card in arr {
            if let Some(m) = card.get("sppci_model").and_then(|x| x.as_str()) {
                gpus.push(m.to_string());
            }
            if let Some(vram_s) = card
                .get("_spdisplays_vram")
                .or_else(|| card.get("spdisplays_vram"))
                .and_then(|x| x.as_str())
            {
                if let Some(num) = vram_s
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<f32>().ok())
                {
                    let gb = if vram_s.contains("MB") {
                        num / 1024.0
                    } else {
                        num
                    };
                    hw.gpu_vram_gb = hw.gpu_vram_gb.max(gb);
                }
            }
            if let Some(ndrvs) = card.get("spdisplays_ndrvs").and_then(|d| d.as_array()) {
                for d in ndrvs {
                    if let Some(n) = d.get("_name").and_then(|x| x.as_str()) {
                        mons.push(n.to_string());
                    }
                }
            }
        }
        hw.gpu_name = dedupe_clean_list(gpus).join(" + ");
        hw.monitors = dedupe_clean_list(mons);
    }

    // Network (Wi-Fi & Ethernet LAN)
    let mut nets = Vec::new();
    if let Some(arr) = v.get("SPAirPortDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(ifaces) = item
                .get("spairport_airport_interfaces")
                .and_then(|x| x.as_array())
            {
                for iface in ifaces {
                    let name = iface.get("_name").and_then(|x| x.as_str()).unwrap_or("en0");
                    let card_t = iface
                        .get("spairport_wireless_card_type")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Wi-Fi");
                    nets.push(format!("Wi-Fi: {} ({})", card_t, name));
                }
            }
        }
    }
    if let Some(arr) = v.get("SPEthernetDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(cards) = item.get("ethernet_cards").and_then(|x| x.as_array()) {
                for c in cards {
                    let name = c
                        .get("spethernet_device-name")
                        .or_else(|| c.get("_name"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("Ethernet");
                    nets.push(format!("LAN: {}", name));
                }
            } else if let Some(name) = item.get("_name").and_then(|x| x.as_str()) {
                nets.push(format!("LAN: {}", name));
            }
        }
    }
    hw.network_adapters = dedupe_clean_list(nets);

    // Bluetooth
    let mut bt = Vec::new();
    if let Some(arr) = v.get("SPBluetoothDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(chip) = item
                .get("controller_properties")
                .and_then(|c| c.get("controller_chipset"))
                .and_then(|x| x.as_str())
            {
                bt.push(chip.to_string());
            }
            if let Some(devs) = item.get("device_connected").and_then(|x| x.as_array()) {
                for dev in devs {
                    if let Some(obj) = dev.as_object() {
                        for k in obj.keys() {
                            bt.push(k.clone());
                        }
                    }
                }
            }
        }
    }
    hw.bluetooth_devices = dedupe_clean_list(bt);

    // Audio / Mic
    let mut aud = Vec::new();
    if let Some(arr) = v.get("SPAudioDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(devs) = item.get("_items").and_then(|x| x.as_array()) {
                for d in devs {
                    if let Some(n) = d.get("_name").and_then(|x| x.as_str()) {
                        aud.push(n.to_string());
                    }
                }
            }
        }
    }
    hw.audio_devices = dedupe_clean_list(aud);

    // USB Peripherals (recursive walk through nested hubs)
    let mut usb = Vec::new();
    fn walk_mac_usb(val: &serde_json::Value, out: &mut Vec<String>) {
        if let Some(arr) = val.as_array() {
            for item in arr {
                walk_mac_usb(item, out);
            }
            return;
        }
        if let Some(name) = val.get("_name").and_then(|x| x.as_str()) {
            let nl = name.to_ascii_lowercase();
            if !nl.contains("bus") && !nl.contains("root hub") && nl != "hub" {
                out.push(name.to_string());
            }
        }
        if let Some(children) = val.get("_items") {
            walk_mac_usb(children, out);
        }
    }
    if let Some(arr) = v.get("SPUSBDataType") {
        walk_mac_usb(arr, &mut usb);
    }
    hw.usb_peripherals = dedupe_clean_list(usb);
    hw
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn fetch_platform_hw_details(ram_gb: f32) -> PlatformHwDetails {
    PlatformHwDetails {
        ram_details: format!("{:.1} GB", ram_gb),
        ..Default::default()
    }
}

pub fn trigger_spec_fetch_locked(s: &mut SharedState, state: Arc<Mutex<SharedState>>) {
    if s.watt_calc.spec_fetch_in_progress {
        return;
    }
    s.watt_calc.spec_fetch_in_progress = true;
    let gpu_pwr_w = s.gpu_power_mw.map(|mw| mw as f32 / 1000.0);

    std::thread::spawn(move || {
        let (cpu_brand, cpu_cores, cpu_logical_threads, ram_gb) = match System::new() {
            Ok(mut sys) => {
                sys.refresh_cpu_list(sysinfo::CpuRefreshKind::everything());
                sys.refresh_memory();
                let brand = sys
                    .cpus()
                    .first()
                    .map(|c| c.brand().trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Unknown CPU".to_string());
                let threads = sys.cpus().len().max(1);
                let cores = System::physical_core_count().ok().unwrap_or(threads);
                let ram = (sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0)) as f32;
                (brand, cores, threads.max(cores), ram)
            }
            Err(_) => {
                let cores = System::physical_core_count().unwrap_or(1);
                ("Unknown CPU".to_string(), cores, cores, 0.0)
            }
        };
        let os_name = System::long_os_version()
            .ok()
            .unwrap_or_else(|| std::env::consts::OS.to_string());

        let storage_summary = match Disks::new_with_refreshed_list() {
            Ok(disks) => {
                let disk_count = disks.len();
                let total_disk_gb: u64 =
                    disks.iter().map(|d| d.total_space()).sum::<u64>() / (1024 * 1024 * 1024);
                format!("{} volume(s) (~{} GB total)", disk_count, total_disk_gb)
            }
            Err(_) => "Unknown".to_string(),
        };

        let mut hw = fetch_platform_hw_details(ram_gb);
        classify_rgb_and_cooling_peripherals(&mut hw.usb_peripherals, &mut hw.cabinet_cooling);
        let is_laptop = hw
            .is_laptop_override
            .unwrap_or_else(|| get_battery_status().has_battery);
        let ram_details = if hw.ram_details.is_empty() {
            format!("{:.1} GB", ram_gb)
        } else {
            hw.ram_details
        };

        let detected_rgb_ctrl = !hw.cabinet_cooling.is_empty();

        let specs = DetectedSystemSpecs {
            fetched: true,
            os_name,
            motherboard: hw.motherboard,
            cpu_brand,
            cpu_cores,
            cpu_logical_threads,
            ram_gb,
            ram_details,
            gpu_name: hw.gpu_name,
            gpu_vram_gb: hw.gpu_vram_gb,
            gpu_live_power_w: gpu_pwr_w,
            storage_summary,
            storage_drives: hw.storage_drives,
            monitors: hw.monitors,
            network_adapters: hw.network_adapters,
            bluetooth_devices: hw.bluetooth_devices,
            audio_devices: hw.audio_devices,
            usb_peripherals: hw.usb_peripherals,
            cabinet_cooling: hw.cabinet_cooling,
            is_laptop,
            is_modern_standby: hw.is_modern_standby,
        };

        let mut s = state.lock().unwrap();
        s.watt_calc.spec_fetch_in_progress = false;
        if detected_rgb_ctrl {
            s.watt_calc.has_rgb_strips_or_hub = true;
            if s.watt_calc.argb_fan_count == 0 && !specs.is_laptop {
                s.watt_calc.argb_fan_count = s.watt_calc.case_fan_count.max(3);
                if s.watt_calc.case_fan_count < s.watt_calc.argb_fan_count {
                    s.watt_calc.case_fan_count = s.watt_calc.argb_fan_count;
                }
            }
        }
        if !specs.monitors.is_empty() {
            let new_count = specs.monitors.len() as u32;
            if !s.detected_specs.fetched
                && s.watt_calc.monitor_count <= 1
                && new_count > 1
                && s.watt_calc.monitor_each_w > 55.0
            {
                // Initial monitor_each_w came from config.monitor_watts (total across monitors);
                // split evenly across newly discovered displays instead of multiplying total by N.
                s.watt_calc.monitor_each_w = (s.watt_calc.monitor_each_w / new_count as f32)
                    .round()
                    .clamp(5.0, 200.0);
            }
            s.watt_calc.monitor_count = new_count;
            s.watt_calc.monitor_models_note = specs.monitors.join(", ");
        }
        if s.watt_calc.extra_gear_note == WattCalculatorState::default().extra_gear_note {
            s.watt_calc.extra_gear_note = if specs.is_laptop {
                "Laptop built-in speakers/mic + external peripherals".to_string()
            } else {
                "Standard PC chassis cooling & desk accessories".to_string()
            };
        }
        if let Some(w) = gpu_pwr_w {
            if w >= 1.0 && w <= 150.0 {
                s.watt_calc.gpu_idle_w = w.round();
            }
        }
        if specs.is_laptop {
            s.watt_calc.smps_model_note = "Laptop Power Brick".to_string();
            s.watt_calc.psu_efficiency_pct = 88.0;
            s.watt_calc.case_fan_count = 0;
            s.watt_calc.argb_fan_count = 0;
            s.watt_calc.cooler_type = "Laptop Internal Cooling".to_string();
        }
        s.detected_specs = specs;
        let prompt = build_ai_watt_prompt(
            &s.detected_specs,
            &s.watt_calc,
            &s.config.currency_symbol,
            s.config.electricity_rate_kwh,
        );
        s.watt_calc.generated_prompt = prompt;
        s.set_toast("Detailed hardware specs, drives, RAM, network & peripherals fetched.");
    });
}

/// Puts the volume and the system's own screen timer back. The app is no longer in charge after this.
pub fn release_system_settings(s: &mut SharedState) {
    fade::restore_before_exit();
    if let Some((ac, dc)) = s.config.original_display_timeouts.take() {
        display::write_timeouts(ac, dc);
        s.config.save();
    }
}

pub fn execute_software_uninstall(wipe_data: bool) -> Result<(), String> {
    set_startup_task(false);
    agents::disconnect_all();
    uninstall_service();

    if wipe_data {
        if let Some(dir) = get_energy_history_path().parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[cfg(windows)]
    {
        // Check Windows MSI Uninstall registry first
        let ps = r#"
$paths = @(
  'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
)
$item = Get-ItemProperty $paths -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -like '*Agent Power Guard*' } | Select-Object -First 1
if ($item -and $item.PSChildName -match '^\{[0-9A-Fa-f-]+\}$') { Write-Output $item.PSChildName }
"#;
        if let Ok(out) = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let guid = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if guid.starts_with('{') && guid.ends_with('}') {
                Command::new("msiexec")
                    .args(["/x", &guid])
                    .spawn()
                    .map_err(|e| format!("Failed to start Windows Uninstaller: {}", e))?;
                std::process::exit(0);
            }
        }

        // Portable EXE self-delete after process exits
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Command::new("cmd")
            .args([
                "/C",
                &format!(
                    "ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\"",
                    exe.to_string_lossy()
                ),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to schedule binary cleanup: {}", e))?;
        std::process::exit(0);
    }

    #[cfg(not(windows))]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        {
            let s = exe.to_string_lossy();
            if let Some(idx) = s.find(".app/Contents/MacOS/") {
                let bundle = &s[..idx + 4];
                let _ = std::fs::remove_dir_all(bundle);
                std::process::exit(0);
            }
        }
        let _ = std::fs::remove_file(&exe);
        std::process::exit(0);
    }
}

pub fn copy_text_reliable(ctx: &egui::Context, text: &str) {
    ctx.copy_text(text.to_string());
    let owned = text.to_string();
    std::thread::spawn(move || {
        use std::io::Write as _;
        #[cfg(windows)]
        {
            if let Ok(mut child) = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())",
                ])
                .stdin(std::process::Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(owned.as_bytes());
                }
                let _ = child.wait();
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Ok(mut child) = Command::new("pbcopy")
                .stdin(std::process::Stdio::piped())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(owned.as_bytes());
                }
                let _ = child.wait();
            }
        }
        #[cfg(target_os = "linux")]
        {
            let mut copied = false;
            if let Ok(mut child) = Command::new("xclip")
                .args(["-selection", "clipboard"])
                .stdin(std::process::Stdio::piped())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(owned.as_bytes());
                }
                if let Ok(st) = child.wait() {
                    copied = st.success();
                }
            }
            if !copied {
                if let Ok(mut child) = Command::new("wl-copy")
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                {
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(owned.as_bytes());
                    }
                    let _ = child.wait();
                }
            }
        }
    });
}

pub fn read_os_clipboard() -> Option<String> {
    #[cfg(windows)]
    {
        if let Ok(out) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-Clipboard -Raw",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).to_string();
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("pbpaste").output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).to_string();
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        for (bin, args) in [
            ("xclip", vec!["-selection", "clipboard", "-o"]),
            ("wl-paste", vec![]),
        ] {
            if let Ok(out) = Command::new(bin).args(&args).output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).to_string();
                    if !s.trim().is_empty() {
                        return Some(s);
                    }
                }
            }
        }
    }
    None
}

// ----------------------------------------------------------------------------
// Application Entry Point
// ----------------------------------------------------------------------------

fn main() -> eframe::Result<()> {
    // 0. Set up Diagnostic Panic Logger
    std::panic::set_hook(Box::new(|info| {
        let log_file = get_config_path()
            .parent()
            .unwrap_or(&PathBuf::from("."))
            .join("crash.log");
        let payload = format!(
            "[{:?}] PANIC: {}\nLocation: {:?}\n",
            SystemTime::now(),
            info,
            info.location()
        );
        if let Some(parent) = log_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&log_file, payload);
    }));

    // 1. Check for CLI Subcommands & Flags
    let args: Vec<String> = std::env::args().collect();
    let mut start_in_tray = false;
    let mut start_page = None;
    if args.len() > 1 {
        let first_arg = args[1].to_lowercase();
        if first_arg == "--tray" || first_arg == "--minimized" || first_arg == "-t" {
            start_in_tray = true;
        } else if first_arg == "--page" {
            start_page = args.get(2).and_then(|name| Page::from_name(name));
        } else {
            handle_cli_command(&args);
            return Ok(());
        }
    } else if std::env::var_os("CLAUDE_PROJECT_DIR").is_some() {
        // Older versions of Claude Code start a hook without its arguments.
        agents::run_hook("Claude Code");
        return Ok(());
    }

    // 2. Load Configuration & Initialize State
    let config = AppConfig::load();
    if config.run_at_startup {
        set_startup_task(true);
    }
    let mut shared = SharedState::new(config);
    if let Some(page) = start_page {
        shared.page = page;
    }
    let state = Arc::new(Mutex::new(shared));

    // 3. Configure GUI Viewport
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Agent Power Guard")
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([780.0, 520.0])
            .with_visible(!start_in_tray)
            .with_active(!start_in_tray),
        ..Default::default()
    };

    let res = eframe::run_native(
        "Agent Power Guard",
        native_options,
        Box::new(move |cc| Ok(Box::new(AgentPowerGuardApp::new(cc, state)))),
    );
    if let Err(e) = &res {
        let log_file = get_config_path()
            .parent()
            .unwrap_or(&PathBuf::from("."))
            .join("error.log");
        let _ = std::fs::write(log_file, format!("run_native error: {:?}\n", e));
    }
    res
}

// ----------------------------------------------------------------------------
// Unit Tests (Decision Evaluator & Security)
// ----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_config() -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.idle_threshold_secs = 180;
        cfg.agent_cpu_threshold = 2.0;
        cfg.download_threshold_kbps = 100.0;
        cfg.pc_cpu_threshold = 30.0;
        cfg.pc_disk_threshold_kbps = 5000.0;
        cfg.pc_net_threshold_kbps = 100.0;
        cfg.spike_filter_secs = 15;
        cfg.grace_period_secs = 30;
        cfg.guard_enabled = true;
        cfg.cond7_spike_filter_enabled = false;
        cfg
    }

    fn eval_app(cfg: &AppConfig, metrics: &Metrics, state: &mut EvaluationState) -> Decision {
        let eval_cfg = cfg.to_eval_config(false);
        evaluate(&eval_cfg, metrics, state)
    }

    fn make_passing_metrics() -> Metrics {
        Metrics {
            idle_secs: 200,
            max_agent_cpu: 0.5,
            max_agent_proc: "None".to_string(),
            max_dl_kbps: 10.0,
            max_dl_proc: "None".to_string(),
            whole_pc_cpu: 5.0,
            whole_pc_disk_kbps: 50.0,
            whole_pc_net_kbps: 20.0,
            mic_active: false,
            cam_active: false,
            mic_cam_app: String::new(),
            display_request_active: false,
            sensor_error: false,
            now_epoch_secs: 1000,
            on_battery: false,
            battery_pct: None,
            stay_awake_until: None,
            local_hour: 12,
            local_min: 0,
            ..Default::default()
        }
    }

    #[test]
    fn test_last_night_summary() {
        let record = |from: u64, to: u64, why: &str| BlockRecord {
            start_epoch_secs: from,
            end_epoch_secs: to,
            duration_secs: to - from,
            primary_blocker: why.to_string(),
            all_blockers: vec![why.to_string()],
            programs: Vec::new(),
        };
        let history = [
            record(1000, 1300, "Node was working"),
            record(1400, 1500, "idman was downloading"),
            record(1600, 1800, "Node was working"),
        ];
        let summary = calculate_last_night_summary(&history, 2000);
        assert_eq!(summary.total_blocked_secs, 600);
        assert_eq!(summary.top_blocker.as_deref(), Some("Node was working"));
        assert_eq!(summary.event_count, 3);
    }

    #[test]
    fn test_all_conditions_pass() {
        let cfg = make_test_config();
        let metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        let decision = eval_app(&cfg, &metrics, &mut state);
        assert!(decision.all_conditions_pass);
        assert!(decision.blockers.is_empty());
        assert_eq!(decision.countdown_secs, 179);
    }

    #[test]
    fn test_cond1_human_idle_boundary() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        // Moments after the last input the PC is in use
        metrics.idle_secs = 20;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.all_conditions_pass);
        assert!(d.human_present);
        assert!(!d.trigger_sleep);

        // 179s idle -> counting down, but not there yet
        metrics.idle_secs = 179;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.human_present);
        assert!(!d.trigger_sleep);
        assert!(!d.cond1_idle.is_passing);

        // 180s idle -> passes
        metrics.idle_secs = 180;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(d.cond1_idle.is_passing);
    }

    #[test]
    fn test_cond2_agent_cpu_boundary() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        // 1.9% -> pass
        metrics.max_agent_cpu = 1.9;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(d.cond2_agent_cpu.is_passing);

        // 2.1% -> blocked
        metrics.max_agent_cpu = 2.1;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond2_agent_cpu.is_passing);
        assert!(!d.all_conditions_pass);
    }

    #[test]
    fn test_cond3_download_boundary() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        // 99 KB/s -> pass
        metrics.max_dl_kbps = 99.0;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(d.cond3_download.is_passing);

        // 101 KB/s -> blocked
        metrics.max_dl_kbps = 101.0;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond3_download.is_passing);
        assert!(!d.all_conditions_pass);
    }

    #[test]
    fn test_cond4_5_6_pc_metrics() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        // PC CPU high
        metrics.whole_pc_cpu = 45.0;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond4_pc_cpu.is_passing);

        // PC Disk high
        metrics.whole_pc_cpu = 5.0;
        metrics.whole_pc_disk_kbps = 6000.0;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond5_pc_disk.is_passing);

        // PC Net high
        metrics.whole_pc_disk_kbps = 50.0;
        metrics.whole_pc_net_kbps = 200.0;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond6_pc_net.is_passing);
    }

    #[test]
    fn test_cond7_sustained_spike_filter() {
        let mut cfg = make_test_config(); // spike_filter_secs = 15, filter_busy_count = 8, filter_quiet_count = 2
        cfg.cond7_spike_filter_enabled = true;
        let mut metrics = make_passing_metrics();
        metrics.whole_pc_cpu = 50.0; // Spiking

        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        // First 7 ticks (< busy_count=8): Pending -> does not reset or block sleep
        for i in 0..7 {
            metrics.now_epoch_secs = 1000 + i;
            let d = eval_app(&cfg, &metrics, &mut state);
            assert!(d.cond7_spike_filter.is_passing);
            assert!(d.all_conditions_pass);
        }

        // 8th busy tick: signal conditioning filter transitions to Busy -> blocks!
        metrics.now_epoch_secs = 1007;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond7_spike_filter.is_passing);
        assert!(!d.all_conditions_pass);

        // Once quiet over rolling window down to <= quiet_count (2), hysteresis clears cleanly
        metrics.whole_pc_cpu = 5.0;
        let mut cleared = false;
        for i in 0..15 {
            metrics.now_epoch_secs = 1008 + i;
            let d = eval_app(&cfg, &metrics, &mut state);
            if i == 14 {
                cleared = d.cond7_spike_filter.is_passing;
            }
        }
        assert!(
            cleared,
            "Hysteresis should clear after quiet samples drain busy window"
        );
    }

    #[test]
    fn test_cond9_display_power_request() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        metrics.display_request_active = true;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond9_power_requests.is_passing);
        assert!(!d.all_conditions_pass);
    }

    #[test]
    fn test_cond11_mic_cam_active() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        metrics.mic_active = true;
        metrics.mic_cam_app = "zoom.exe".to_string();
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond11_mic_cam.is_passing);
        assert!(!d.all_conditions_pass);

        metrics.mic_active = false;
        metrics.cam_active = true;
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.cond11_mic_cam.is_passing);
        assert!(!d.all_conditions_pass);
    }

    #[test]
    fn test_disabled_conditions() {
        let mut cfg = make_test_config();
        cfg.cond1_idle_enabled = false;
        cfg.cond2_agent_cpu_enabled = false;
        cfg.cond11_mic_cam_enabled = false;

        let mut metrics = make_passing_metrics();
        metrics.idle_secs = 10;
        metrics.max_agent_cpu = 20.0;
        metrics.mic_active = true;

        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(d.all_conditions_pass);
    }

    #[test]
    fn test_active_lease_and_postpone() {
        let cfg = make_test_config();
        let metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            agent_lease_until_epoch_secs: Some(1500),
            agent_lease_reason: "Heavy compilation".to_string(),
            ..Default::default()
        };

        // Active lease blocks
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.all_conditions_pass);
        assert!(d.blockers.iter().any(|b| b.contains("Heavy compilation")));

        // Expired lease clears and allows
        state.agent_lease_until_epoch_secs = Some(900);
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(d.all_conditions_pass);
        assert!(state.agent_lease_until_epoch_secs.is_none());

        // Postpone blocks
        state.postponed_until_epoch_secs = Some(1500);
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.all_conditions_pass);
        assert!(d.blockers.iter().any(|b| b.contains("You paused sleep")));
    }

    #[test]
    fn test_master_guard_disabled() {
        let mut cfg = make_test_config();
        cfg.set_operational_mode(OperationalMode::GuardOff);
        let metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 50,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.all_conditions_pass);
        assert_eq!(d.operational_mode, OperationalMode::GuardOff);
        assert_eq!(d.intent.code(), "GuardOff");
        assert_eq!(state.countdown_secs, cfg.idle_threshold_secs);
        assert!(!d.trigger_sleep && !d.hold_os_wake_lock && !d.stage1_display_off_allowed);
    }

    #[test]
    fn test_resume_from_sleep_reset() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        metrics.idle_secs = 2; // User input wake
        let mut state = EvaluationState {
            countdown_secs: 10,
            last_wall_clock_secs: 950, // Jumped by 50 seconds
            pc_spike_sustained_counter: 12,
            ..Default::default()
        };

        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(d.woke_from_sleep_reset);
        // The time since the last input already counts.
        assert!(state.countdown_secs >= cfg.idle_threshold_secs - 1);
        assert_eq!(state.pc_spike_sustained_counter, 0);
    }

    #[test]
    fn test_grace_period_trigger() {
        let cfg = make_test_config();
        let metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 31,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        let d = eval_app(&cfg, &metrics, &mut state);
        assert_eq!(d.countdown_secs, 30);
        assert!(d.trigger_grace_banner);
    }

    #[test]
    fn test_sensor_error_blocks_sleep() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        metrics.sensor_error = true;
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.all_conditions_pass);
        assert!(d.blockers.iter().any(|b| b.contains("Sensor Failure")));
    }

    #[test]
    fn test_constant_time_eq() {
        let token = "a1b2c3d4e5f67890123456789012345678901234567890123456789012345678";
        assert!(constant_time_eq(token, token));
        assert!(!constant_time_eq(token, "wrong"));
        assert!(!constant_time_eq(
            token,
            "a1b2c3d4e5f67890123456789012345678901234567890123456789012345679"
        ));
    }

    #[test]
    fn test_rate_limiter() {
        let limiter = RateLimiter::new();
        let ip = "127.0.0.1".parse().unwrap();

        for _ in 0..9 {
            assert!(limiter.check_allowed(ip));
            limiter.record_failure(ip);
        }
        limiter.record_failure(ip);
        assert!(!limiter.check_allowed(ip));

        limiter.record_success(ip);
        assert!(limiter.check_allowed(ip));
    }

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("1.2.0", "1.1.0"));
        assert!(is_newer_version("v1.1.1", "1.1.0"));
        assert!(is_newer_version("2.0.0", "1.9.9"));
        assert!(!is_newer_version("1.1.0", "1.1.0"));
        assert!(!is_newer_version("v1.1.0", "1.1.0"));
        assert!(!is_newer_version("1.0.9", "1.1.0"));
        assert!(!is_newer_version("0.9.0", "1.0.0"));
        assert!(is_newer_version("v1.2.4-rc1", "1.2.3"));
    }

    #[test]
    fn test_parse_releases_json_picks_highest_version_and_asset() {
        let json = br#"[
            {"tag_name": "v1.2.2", "name": "v1.2.2", "draft": false, "prerelease": false, "published_at": "2026-11-11T10:00:00Z", "body": "old", "assets": []},
            {"tag_name": "v1.2.5-rc1", "name": "rc", "draft": true, "prerelease": true, "published_at": "2026-11-12T12:00:00Z", "body": "draft", "assets": []},
            {"tag_name": "v1.2.4", "name": "Release v1.2.4", "draft": false, "prerelease": false, "published_at": "2026-11-12T15:00:00Z", "body": "latest", "assets": [
                {"name": "AgentPowerGuard-windows-x64.msi", "browser_download_url": "https://example.com/app.msi", "size": 5000000},
                {"name": "agent-power-guard-windows-x64.exe", "browser_download_url": "https://example.com/app.exe", "size": 4500000},
                {"name": "agent-power-guard-linux-x86_64.tar.gz", "browser_download_url": "https://example.com/linux.tar.gz", "size": 4000000},
                {"name": "agent-power-guard-macos-aarch64.tar.gz", "browser_download_url": "https://example.com/mac-arm.tar.gz", "size": 4000000},
                {"name": "agent-power-guard-macos-x86_64.tar.gz", "browser_download_url": "https://example.com/mac-x64.tar.gz", "size": 4000000}
            ]}
        ]"#;
        let list = parse_releases_json(json).expect("releases json");
        assert_eq!(list.len(), 2);
        let latest = pick_latest_release(&list).expect("latest release");
        assert_eq!(latest.tag, "v1.2.4");
        #[cfg(windows)]
        {
            assert_eq!(
                select_platform_asset(latest, false).unwrap().name,
                "agent-power-guard-windows-x64.exe"
            );
            assert_eq!(
                select_platform_asset(latest, true).unwrap().name,
                "AgentPowerGuard-windows-x64.msi"
            );
        }
    }

    #[test]
    fn test_notification_event_formatting() {
        let e1 = NotificationEvent::SleepImminent { countdown_secs: 30 };
        assert_eq!(e1.event_name(), "sleep_imminent");
        let (title1, msg1) = e1.title_and_message();
        assert!(title1.contains("Sleep Imminent"));
        assert!(msg1.contains("30 seconds"));

        let e2 = NotificationEvent::BlockedLong {
            hours: 2,
            blocker: "Agent CPU".to_string(),
        };
        assert_eq!(e2.event_name(), "blocked_long");
        let (title2, msg2) = e2.title_and_message();
        assert!(title2.contains("Machine Blocked"));
        assert!(msg2.contains("Agent CPU"));

        let e3 = NotificationEvent::TestMessage;
        assert_eq!(e3.event_name(), "test");
    }

    #[test]
    fn test_power_modes_apply() {
        let mut cfg = AppConfig::default();

        PowerMode::Work.apply_to_config(&mut cfg);
        assert_eq!(cfg.active_mode, PowerMode::Work);
        assert_eq!(cfg.idle_threshold_secs, 600);
        assert_eq!(cfg.monitor_timeout_mins, 5);
        assert_eq!(cfg.agent_cpu_threshold, 1.0);

        PowerMode::Night.apply_to_config(&mut cfg);
        assert_eq!(cfg.active_mode, PowerMode::Night);
        assert_eq!(cfg.idle_threshold_secs, 60);
        assert_eq!(cfg.monitor_timeout_mins, 1);

        PowerMode::Away.apply_to_config(&mut cfg);
        assert_eq!(cfg.active_mode, PowerMode::Away);
        assert_eq!(cfg.idle_threshold_secs, 30);

        PowerMode::Balanced.apply_to_config(&mut cfg);
        assert_eq!(cfg.active_mode, PowerMode::Balanced);
        assert_eq!(cfg.idle_threshold_secs, 180);
    }

    #[test]
    fn choosing_a_profile_turns_the_guard_on_again() {
        let mut s = SharedState::new(AppConfig::default());
        s.set_operational_mode(OperationalMode::BestPerformance, None);
        s.apply_profile(PowerMode::Balanced);
        assert_eq!(s.operational_mode, OperationalMode::SmartGuard);
        assert_eq!(s.config.active_mode, PowerMode::Balanced);
        assert_eq!(s.config.idle_threshold_secs, 180);
        assert_eq!(s.config.monitor_timeout_mins, 2);
    }

    #[test]
    fn time_zones_are_read() {
        assert_eq!(parse_zone("+0530\n"), Some(19_800));
        assert_eq!(parse_zone("-0330"), Some(-12_600));
        assert_eq!(parse_zone("UTC"), None);
        assert_eq!(local_offset_secs() % 900, 0);
    }

    #[test]
    fn test_quiet_hours_calculation() {
        // Overnight range: 23:00 to 07:00
        assert!(is_in_quiet_hours(23, 0, "23:00", "07:00"));
        assert!(is_in_quiet_hours(23, 45, "23:00", "07:00"));
        assert!(is_in_quiet_hours(2, 30, "23:00", "07:00"));
        assert!(is_in_quiet_hours(6, 59, "23:00", "07:00"));
        assert!(!is_in_quiet_hours(7, 0, "23:00", "07:00"));
        assert!(!is_in_quiet_hours(14, 0, "23:00", "07:00"));
        assert!(!is_in_quiet_hours(22, 59, "23:00", "07:00"));

        // Daytime range: 09:00 to 17:00
        assert!(is_in_quiet_hours(9, 0, "09:00", "17:00"));
        assert!(is_in_quiet_hours(12, 30, "09:00", "17:00"));
        assert!(!is_in_quiet_hours(8, 59, "09:00", "17:00"));
        assert!(!is_in_quiet_hours(17, 0, "09:00", "17:00"));
        assert!(!is_in_quiet_hours(22, 0, "09:00", "17:00"));
    }

    #[test]
    fn test_carbon_factor_calculation() {
        let mut cfg = AppConfig::default();

        cfg.carbon_region = "Global Average".to_string();
        assert!((get_carbon_factor_kg(&cfg) - 0.436).abs() < 0.001);

        cfg.carbon_region = "United States (Avg)".to_string();
        assert!((get_carbon_factor_kg(&cfg) - 0.368).abs() < 0.001);

        cfg.carbon_region = "France".to_string();
        assert!((get_carbon_factor_kg(&cfg) - 0.052).abs() < 0.001);

        cfg.carbon_region = "Custom".to_string();
        cfg.custom_carbon_g_kwh = 250.0;
        assert!((get_carbon_factor_kg(&cfg) - 0.250).abs() < 0.001);
    }

    #[test]
    fn test_old_battery_time_is_replaced_once() {
        let mut old: AppConfig =
            serde_json::from_str(r#"{"battery_idle_threshold_secs": 60}"#).unwrap();
        assert!(old.bring_up_to_date());
        assert_eq!(old.battery_idle_threshold_secs, 180);
        // Chosen in this version, so it stays
        old.battery_idle_threshold_secs = 60;
        let mut again: AppConfig =
            serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        assert!(!again.bring_up_to_date());
        assert_eq!(again.battery_idle_threshold_secs, 60);
        let mut own: AppConfig =
            serde_json::from_str(r#"{"battery_idle_threshold_secs": 90}"#).unwrap();
        own.bring_up_to_date();
        assert_eq!(own.battery_idle_threshold_secs, 90);
    }

    #[test]
    fn test_reset_keeps_what_is_personal() {
        let mut c = AppConfig {
            idle_threshold_secs: 15,
            detect_known_jobs: false,
            ignored_apps: vec!["wallpaper64".to_string()],
            notify_ntfy_url: "https://ntfy.sh/x".to_string(),
            ..Default::default()
        };
        assert!(!c.timing_is_normal() && !c.rules_are_normal());
        c.reset_timing();
        c.reset_rules();
        assert!(c.timing_is_normal() && c.rules_are_normal());
        assert_eq!(c.ignored_apps.len(), 1);
        assert!(!c.notify_ntfy_url.is_empty());
    }

    #[test]
    fn test_shown_times_are_the_real_ones() {
        let mut s = SharedState::new(AppConfig::default());
        assert_eq!(
            s.timing_now(),
            "screen off after 2 minutes, sleep after 3 minutes"
        );
        s.countdown_max = 60;
        s.limit_from = LimitFrom::Battery;
        assert_eq!(s.timing_now(), "sleep after 1 minute (shorter on battery)");
    }

    #[test]
    fn test_battery_override_and_critical_sleep() {
        let mut cfg = make_test_config();
        cfg.battery_profile_enabled = true;
        cfg.battery_idle_threshold_secs = 60;
        cfg.low_battery_auto_sleep_enabled = true;
        cfg.low_battery_percent_threshold = 15;

        let mut metrics = make_passing_metrics();
        metrics.idle_secs = 70; // 70s idle: < 180s on AC, but >= 60s on battery!

        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        // On AC power -> not idle enough (needs 180s)
        metrics.on_battery = false;
        let d_ac = eval_app(&cfg, &metrics, &mut state);
        assert!(!d_ac.cond1_idle.is_passing);
        assert_eq!(d_ac.countdown_max, 180);

        // On Battery -> 70s passes the 60s battery threshold!
        metrics.on_battery = true;
        metrics.battery_pct = Some(80);
        let d_batt = eval_app(&cfg, &metrics, &mut state);
        assert!(d_batt.cond1_idle.is_passing);
        assert_eq!(d_batt.countdown_max, 60);

        // Critical low battery: 10% <= 15% -> forces emergency sleep
        metrics.battery_pct = Some(10);
        let d_crit = eval_app(&cfg, &metrics, &mut state);
        assert!(d_crit.trigger_sleep);
        assert!(d_crit
            .blocker_banner_text
            .contains("Battery is almost empty"));
    }

    #[test]
    fn test_stay_awake_until_in_evaluator() {
        let cfg = make_test_config();
        let mut metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            ..Default::default()
        };

        // Stay awake active (future timestamp: 1500 > now: 1000)
        metrics.stay_awake_until = Some(1500);
        let d = eval_app(&cfg, &metrics, &mut state);
        assert!(!d.all_conditions_pass);
        assert!(d
            .blockers
            .iter()
            .any(|b| b.contains("You asked to keep the PC awake")));

        // Stay awake expired (past timestamp: 900 <= now: 1000)
        metrics.stay_awake_until = Some(900);
        let d2 = eval_app(&cfg, &metrics, &mut state);
        assert!(d2.all_conditions_pass);
    }

    #[test]
    fn test_sleep_after_lease() {
        let mut cfg = make_test_config();
        cfg.sleep_after_lease = true;

        let metrics = make_passing_metrics();
        let mut state = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            agent_lease_until_epoch_secs: Some(999), // Lease just expired at 999 <= now 1000
            agent_lease_reason: "Training run".to_string(),
            ..Default::default()
        };

        let d = eval_app(&cfg, &metrics, &mut state);
        // With sleep_after_lease = true, expiration sets countdown to 0 and triggers sleep immediately!
        assert!(d.trigger_sleep);
        assert_eq!(state.countdown_secs, cfg.idle_threshold_secs);
    }

    #[test]
    fn test_apply_ignore_item_and_mode_mapping() {
        let mut s = SharedState::new(AppConfig::default());
        s.apply_ignore_item("disk_noise", "custombackup.exe");
        assert!(s.config.disk_noise_processes.contains("custombackup.exe"));
        s.apply_ignore_item("power_owner", "chrome.exe");
        assert!(s.config.ignored_power_owners.contains("chrome.exe"));

        s.set_operational_mode(OperationalMode::BestPerformance, Some(2));
        assert_eq!(s.operational_mode, OperationalMode::BestPerformance);
        assert!(s.eval_state.best_perf_until_epoch_secs.is_some());
        s.set_operational_mode(OperationalMode::SmartGuard, None);
        assert!(s.eval_state.best_perf_until_epoch_secs.is_none());
        assert!(s.config.guard_enabled);
    }

    #[test]
    fn test_wol_mac_validation() {
        // Valid MAC formats
        assert!(send_wol_packet("00:11:22:33:44:55", Some("127.0.0.1")).is_ok());
        assert!(send_wol_packet("aa-bb-cc-dd-ee-ff", Some("127.0.0.1")).is_ok());
        assert!(send_wol_packet("001122334455", Some("127.0.0.1")).is_ok());

        // Invalid MAC formats
        assert!(send_wol_packet("00:11:22:33:44", Some("127.0.0.1")).is_err());
        assert!(send_wol_packet("00:11:22:33:44:55:66", Some("127.0.0.1")).is_err());
        assert!(send_wol_packet("00:11:22:33:44:GG", Some("127.0.0.1")).is_err());
        assert!(send_wol_packet("not-a-mac-addr", Some("127.0.0.1")).is_err());
    }

    #[test]
    fn test_ignore_list_filtering() {
        let ignored_str = "system, registry, smss, myagent";
        let ignored_keywords: Vec<String> = ignored_str
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let proc1 = "myagent.exe".to_lowercase();
        let proc2 = "cargo.exe".to_lowercase();
        let proc3 = "system".to_lowercase();

        assert!(ignored_keywords.iter().any(|k| proc1.contains(k)));
        assert!(!ignored_keywords.iter().any(|k| proc2.contains(k)));
        assert!(ignored_keywords.iter().any(|k| proc3.contains(k)));
    }

    #[test]
    fn test_peer_machine_serialization() {
        let mut cfg = make_test_config();
        assert!(cfg.peers.is_empty());
        cfg.peers.push(PeerMachine {
            id: "server-1".to_string(),
            name: "Home Server".to_string(),
            url: "http://192.168.1.100:49281".to_string(),
            token: "0123456789abcdef".to_string(),
            permission: "control".to_string(),
            mac: Some("00:11:22:33:44:55".to_string()),
        });

        let json = serde_json::to_string(&cfg).expect("Config with peers should serialize");
        let deserialized: AppConfig =
            serde_json::from_str(&json).expect("Config should deserialize");
        assert_eq!(deserialized.peers.len(), 1);
        assert_eq!(deserialized.peers[0].name, "Home Server");
        assert_eq!(deserialized.peers[0].permission, "control");
        assert_eq!(
            deserialized.peers[0].mac.as_deref(),
            Some("00:11:22:33:44:55")
        );
    }

    #[test]
    fn test_wayland_dbus_idle_parsing() {
        let sample_dbus_reply = "method return time=1700000000.123 sender=:1.45 -> destination=:1.99\n   uint32 185000\n";
        let mut parsed_idle_secs = 0u32;
        for line in sample_dbus_reply.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("uint32") {
                if let Some(val_str) = trimmed.strip_prefix("uint32") {
                    if let Ok(ms) = val_str.trim().parse::<u64>() {
                        parsed_idle_secs = (ms / 1000) as u32;
                    }
                }
            }
        }
        assert_eq!(parsed_idle_secs, 185);
    }
}
