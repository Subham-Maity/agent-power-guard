// ============================================================================
// Pure Decision Evaluator & Intent-Aware Sleep Engine
// ============================================================================
//
// The question asked every second is "is someone here, or is a job running?", not "is the
// hardware quiet?". The rules:
//   * The countdown starts at the last key press or mouse move, so "sleep after 3 minutes"
//     means 3 minutes.
//   * A running job pauses the countdown. After a short burst it carries on where it was; only
//     a job that ran for a while restarts it.
//   * Keeping the PC awake and keeping the screen on are separate. A build needs the PC, not
//     the screen. A film or a call needs both.
//   * GPU load is never used. The desktop itself keeps the GPU busy, so it says nothing about
//     whether anyone needs the PC.
//   * Playback cannot tell whether someone is listening. After a time limit it asks, turns the
//     sound down slowly, and only then stops counting. Any touch starts the time again.
//   * One-second spikes are filtered (`SignalFilter`) before they count as work.

use std::collections::HashMap;

use crate::intent::{
    classify_mic_app, is_browser_process, is_presentation_app, is_video_app, BlockerInfo,
    MediaPromptAction, MediaSessionSnapshot, MicAppCategory, MicCamSnapshot, OperationalMode,
    PowerRequestOwner, PowerRequestSnapshot, UserIntent, WakeClassification,
};
use crate::jobs::{friendly_name, is_recorder, RunningJob};
use crate::signal::{
    AdaptiveBaselineSuggester, MicSignalState, SignalFilter, SignalFilterConfig, SignalState,
    SuggestedThresholds,
};

/// Plain subset of `AppConfig` needed for pure decision evaluation.
#[derive(Debug, Clone)]
pub struct EvalConfig {
    pub operational_mode: OperationalMode,
    pub guard_enabled: bool,

    // Thresholds
    pub idle_threshold_secs: u32,
    pub agent_cpu_threshold: f32,
    pub download_threshold_kbps: f32,
    pub pc_cpu_threshold: f32,
    pub pc_disk_threshold_kbps: f32,
    pub pc_net_threshold_kbps: f32,
    pub spike_filter_secs: u32,
    pub monitor_timeout_mins: u32,
    pub respect_display_requests: bool,
    pub grace_period_secs: u32,

    // Signal filter tuning
    pub filter_busy_count: u32,
    pub filter_quiet_count: u32,
    pub fast_filter_window_secs: u32,
    pub fast_filter_busy_count: u32,
    pub fast_filter_quiet_count: u32,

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
    pub cond11_mic_cam_enabled: bool,

    // Quiet hours, scheduling, battery
    pub in_quiet_hours: bool,
    pub quiet_hours_mode_id: u8, // 0=Other, 1=Night, 2=Away
    pub sleep_after_lease: bool,
    pub battery_profile_enabled: bool,
    pub battery_idle_threshold_secs: u32,
    pub battery_agent_cpu_threshold: f32,
    pub low_battery_auto_sleep_enabled: bool,
    pub low_battery_percent_threshold: u8,

    // Playback without a touch. 0 means as long as it plays.
    pub music_limit_mins: u32,
    pub video_limit_mins: u32,

    // Scenario 5.4 Mic/Cam app categories
    pub mic_meeting_apps: String,
    pub mic_creative_apps: String,

    // Scenario 5.6 Zombie Leases
    pub lease_idle_mins: u32,
    pub lease_auto_expire_enabled: bool,
    pub lease_auto_expire_mins: u32,

    // Scenario 5.7 & 5.8 & 5.9
    pub ignored_power_owners: String,
    pub protect_monitor_audio: bool,
    pub unattended_wake_secs: u32,
}

impl Default for EvalConfig {
    fn default() -> Self {
        Self {
            operational_mode: OperationalMode::SmartGuard,
            guard_enabled: true,
            idle_threshold_secs: 180,
            agent_cpu_threshold: 2.0,
            download_threshold_kbps: 100.0,
            pc_cpu_threshold: 30.0,
            pc_disk_threshold_kbps: 10000.0,
            pc_net_threshold_kbps: 200.0,
            spike_filter_secs: 15,
            monitor_timeout_mins: 2,
            respect_display_requests: true,
            grace_period_secs: 30,

            filter_busy_count: 8,
            filter_quiet_count: 2,
            fast_filter_window_secs: 10,
            fast_filter_busy_count: 4,
            fast_filter_quiet_count: 1,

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

            in_quiet_hours: false,
            quiet_hours_mode_id: 1,
            sleep_after_lease: false,
            battery_profile_enabled: true,
            battery_idle_threshold_secs: 180,
            battery_agent_cpu_threshold: 1.0,
            low_battery_auto_sleep_enabled: true,
            low_battery_percent_threshold: 15,

            music_limit_mins: 120,
            video_limit_mins: 240,

            mic_meeting_apps: "zoom, teams, ms-teams, webex, discord, slack, meet, whatsapp, skype, facetime".to_string(),
            mic_creative_apps: "premiere, resolve, davinci, audacity, ableton, fl64, reaper, cubase, obs, vegas, audition, protools".to_string(),

            lease_idle_mins: 15,
            lease_auto_expire_enabled: false,
            lease_auto_expire_mins: 30,

            ignored_power_owners: String::new(),
            protect_monitor_audio: true,
            unattended_wake_secs: 120,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ConditionStatus {
    pub enabled: bool,
    pub is_passing: bool,
    pub value_text: String,
    pub threshold_text: String,
    pub blocker_detail: Option<String>,
    pub probe_unavailable: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Metrics {
    pub idle_secs: u32,
    pub max_agent_cpu: f32,
    pub max_agent_proc: String,
    pub max_dl_kbps: f32,
    pub max_dl_proc: String,
    pub whole_pc_cpu: f32,
    pub whole_pc_disk_kbps: f32,
    pub whole_pc_net_kbps: f32,
    pub mic_active: bool,
    pub cam_active: bool,
    pub mic_cam_app: String,
    pub display_request_active: bool,
    pub sensor_error: bool,
    pub now_epoch_secs: u64,

    // Phase 3: Battery & Scheduling
    pub on_battery: bool,
    pub battery_pct: Option<u8>,
    pub stay_awake_until: Option<u64>,
    pub local_hour: u32,
    pub local_min: u32,
    pub is_laptop: bool,

    // Intent-aware enriched probe inputs
    /// A known program that is doing work right now (see `jobs.rs`).
    pub running_job: Option<RunningJob>,
    /// Name of an agent that reported "started" and has not reported "finished".
    pub reporting_agent: Option<String>,
    /// Name of an agent that asked the person something and waits for the answer.
    pub waiting_agent: Option<String>,
    /// Name of an agent whose session file was written a moment ago.
    pub agent_session: Option<String>,
    /// Busiest program, only used to explain a high processor load.
    pub top_cpu_proc: String,
    /// The screen is really off (from Windows), or was switched off by us where the system
    /// cannot tell.
    pub display_off: bool,
    pub raw_physical_disk_available: bool,
    pub attributed_disk_kbps: Option<f32>,
    pub top_disk_proc: String,
    pub top_disk_kbps: f32,
    pub default_route_net_kbps: Option<f32>,
    pub media: MediaSessionSnapshot,
    pub mic_cam: MicCamSnapshot,
    pub power_requests: PowerRequestSnapshot,
    /// Some program asks for the screen. Only known where the list in `power_requests` is not
    /// available; it does not say which program.
    pub screen_requested: Option<bool>,
    /// A program fills the whole screen (a game, slides, a film).
    pub full_screen: bool,
    /// `idle_secs` comes from a game controller, which the system itself does not notice.
    pub pad_in_use: bool,
    /// A recorder that is writing its file.
    pub recording: Option<String>,
    pub lease_tree_cpu_pct: f32,
    pub lease_tree_disk_kbps: f32,
    pub wake_classification: Option<WakeClassification>,
}

impl Metrics {
    pub fn effective_disk_kbps(&self) -> f32 {
        match self.attributed_disk_kbps {
            Some(attr) if self.raw_physical_disk_available => attr.min(self.whole_pc_disk_kbps),
            Some(attr) => attr,
            None => self.whole_pc_disk_kbps,
        }
    }

    pub fn effective_net_kbps(&self) -> f32 {
        self.default_route_net_kbps
            .unwrap_or(self.whole_pc_net_kbps)
    }
}

#[derive(Debug, Clone, Default)]
pub struct EvaluationState {
    pub countdown_secs: u32,
    pub pc_spike_sustained_counter: u32,
    pub postponed_until_epoch_secs: Option<u64>,
    pub agent_lease_until_epoch_secs: Option<u64>,
    pub agent_lease_reason: String,
    pub agent_lease_pid: Option<u32>,
    pub last_wall_clock_secs: u64,
    pub monitor_standby_start_epoch_secs: Option<u64>,

    // Per-signal conditioning filters (§2)
    pub agent_filter: SignalFilter,
    pub download_filter: SignalFilter,
    pub pc_cpu_filter: SignalFilter,
    pub disk_filter: SignalFilter,
    pub net_filter: SignalFilter,

    /// Last value that counted as busy, so the reason shown is the load that caused it and not
    /// whatever the load happens to be a few seconds later.
    pub agent_seen: Seen,
    pub download_seen: Seen,
    pub cpu_seen: Seen,
    pub disk_seen: Seen,
    pub net_seen: Seen,

    // Countdown
    pub last_idle_secs: u32,
    pub last_countdown_max: u32,
    pub job_since_epoch: Option<u64>,
    /// A lease ended and the user asked for sleep right after it.
    pub sleep_when_free: bool,
    pub had_lease: bool,

    // Adaptive baseline threshold suggestions (§8)
    pub baseline_suggester: AdaptiveBaselineSuggester,

    // Playback
    pub playback_since: Option<u64>,
    pub playback_paused_since: Option<u64>,
    pub playback_app: String,
    /// Someone said "keep it on" without touching the PC, for example from the phone.
    pub playback_renewed: u64,
    /// The time is up: the question is shown and the sound goes down.
    pub fade_since: Option<u64>,
    pub fade_answered: Option<u64>,
    /// Nobody answered. Playback does not count again until someone is here.
    pub playback_over: bool,

    /// Per program: since when it has asked for the screen without making a sound.
    pub silent_display_since: HashMap<String, u64>,
    /// Since when a media session has claimed to play without making a sound.
    pub media_silent_since: Option<u64>,
    pub last_video_epoch: Option<u64>,

    // Mic/Cam quiet or unknown observation tracking (§5.4)
    pub mic_held_since_epoch: Option<u64>,
    pub unknown_mic_active_since_epoch: Option<u64>,

    // Zombie lease idle detection (§5.6)
    pub lease_idle_since_epoch: Option<u64>,
    pub lease_hung_alert_sent: bool,

    // Unattended wake quick sleep timer (§5.9)
    pub unattended_wake_active: bool,
    pub last_wake_classification: Option<WakeClassification>,

    // Best Performance expiry (§6)
    pub best_perf_until_epoch_secs: Option<u64>,

    // Blocker first-seen map for "since when" transparency (§6)
    pub blocker_first_seen: HashMap<String, u64>,
}

/// Which setting decides how long to wait before sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LimitFrom {
    #[default]
    Profile,
    QuietHours,
    Battery,
    FullScreen,
    Unattended,
    Trial,
}

impl LimitFrom {
    /// Empty for the normal case.
    pub fn text(self) -> &'static str {
        match self {
            LimitFrom::Profile => "",
            LimitFrom::QuietHours => "shorter at night",
            LimitFrom::Battery => "shorter on battery",
            LimitFrom::FullScreen => "longer in full screen",
            LimitFrom::Unattended => "after waking up by itself",
            LimitFrom::Trial => "trying it out",
        }
    }
}

/// The system counts the time asleep as time without a touch. For someone who has just woken the
/// PC up, for example with the power button, that time begins when it woke up.
pub fn idle_since_wake(idle_secs: u32, woken_by_someone_at: Option<u64>, now: u64) -> u32 {
    match woken_by_someone_at {
        Some(at) => idle_secs.min(now.saturating_sub(at).min(u32::MAX as u64) as u32),
        None => idle_secs,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub who: String,
    pub value: f32,
}

/// A "playing" media session with no sound for this long is a leftover. Also the length of a
/// quiet scene, or of a pause between two songs.
const SILENT_SECS: u64 = 60;
/// How long a program may keep the screen on without a sound. Silent videos exist, but some
/// programs also forget to take the request back.
const SILENT_SCREEN_SECS: u64 = 30 * 60;
/// Reading or playing in a full-screen window: nobody has to touch the PC for this long.
const FULL_SCREEN_SECS: u32 = 15 * 60;
/// From the question until the sound is off.
pub const FADE_SECS: u64 = 120;
/// How long the question stays open after someone touched the PC, to choose "Sleep now".
const ANSWERED_SECS: u64 = 10;
/// The name for a screen request where the system does not say who made it.
pub const SOME_PROGRAM: &str = "A program";
/// A job shorter than this only pauses the countdown.
const SHORT_JOB_SECS: u64 = 60;

fn format_rate(kbps: f32) -> String {
    if kbps >= 1024.0 {
        format!("{:.1} MB/s", kbps / 1024.0)
    } else {
        format!("{:.0} KB/s", kbps)
    }
}

pub fn format_wait(secs: u64) -> String {
    match secs {
        0..=59 => format!("{}s", secs),
        60..=3599 => format!("{}m", secs.div_ceil(60)),
        _ => format!("{}h {}m", secs / 3600, (secs % 3600) / 60),
    }
}

impl EvaluationState {
    /// True when the PC should sleep now.
    pub fn apply_media_prompt_action(&mut self, action: MediaPromptAction, now_epoch: u64) -> bool {
        self.fade_since = None;
        self.fade_answered = None;
        self.playback_over = action == MediaPromptAction::SleepNow;
        if action == MediaPromptAction::KeepAwake {
            self.playback_renewed = now_epoch;
        }
        self.playback_over
    }
}

#[derive(Debug, Clone)]
pub struct Decision {
    pub operational_mode: OperationalMode,
    pub intent: UserIntent,
    pub all_conditions_pass: bool,
    pub blockers: Vec<String>,
    pub structured_blockers: Vec<BlockerInfo>,
    pub blocker_banner_text: String,
    pub countdown_secs: u32,
    pub countdown_max: u32,
    pub limit_from: LimitFrom,
    pub trigger_sleep: bool,
    /// For the timeline: why it sleeps now
    pub sleep_because: &'static str,
    pub trigger_grace_banner: bool,
    pub stage1_display_off_allowed: bool,
    pub defer_display_off_for_monitor_audio: bool,
    /// Ask the system not to sleep on its own.
    pub hold_os_wake_lock: bool,
    /// Ask the system to keep the screen on as well.
    pub hold_display_on: bool,
    /// Someone used the keyboard or mouse moments ago.
    pub human_present: bool,
    /// The countdown would have ended by now if nothing was running.
    pub would_have_slept: bool,
    pub best_performance_expired: bool,
    pub log_monitor_off_duration: Option<u64>,
    pub woke_from_sleep_reset: bool,
    pub detected_wake_classification: Option<WakeClassification>,

    // Playback
    /// Ask whether someone is still listening.
    pub media_prompt_active: bool,
    /// Someone just answered by touching the PC.
    pub media_prompt_answered: bool,
    pub media_prompt_app: String,
    pub media_prompt_title: String,
    /// 0 is normal sound, 1 is silence.
    pub sound_fade: f32,
    /// How much longer playback counts without a touch.
    pub media_left_secs: Option<u64>,

    // Zombie lease alert (§5.6)
    pub trigger_zombie_lease_alert: Option<(String, u64)>,

    // Display requests
    pub active_power_owners: Vec<PowerRequestOwner>,
    pub suppressed_browser_request: Option<String>,

    // Adaptive suggestion (§8)
    pub suggested_thresholds: Option<SuggestedThresholds>,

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
}

pub fn evaluate(config: &EvalConfig, metrics: &Metrics, state: &mut EvaluationState) -> Decision {
    let mut woke_from_sleep_reset = false;
    let mut detected_wake_classification = None;
    let mut log_monitor_off_duration = None;

    // Resolve operational mode (supports legacy `guard_enabled == false` callers too)
    let mut best_performance_expired = false;
    let mode = if !config.guard_enabled && config.operational_mode == OperationalMode::SmartGuard {
        OperationalMode::GuardOff
    } else if config.operational_mode == OperationalMode::BestPerformance {
        if let Some(exp) = state.best_perf_until_epoch_secs {
            if metrics.now_epoch_secs >= exp {
                state.best_perf_until_epoch_secs = None;
                best_performance_expired = true;
                OperationalMode::SmartGuard
            } else {
                OperationalMode::BestPerformance
            }
        } else {
            OperationalMode::BestPerformance
        }
    } else {
        config.operational_mode
    };

    // Dynamic effective thresholds (Quiet Hours + Laptop Battery)
    let mut effective_idle_threshold = config.idle_threshold_secs;
    let mut limit_from = LimitFrom::Profile;
    let mut effective_agent_cpu_threshold = config.agent_cpu_threshold;

    if config.in_quiet_hours {
        match config.quiet_hours_mode_id {
            1 => {
                effective_idle_threshold = effective_idle_threshold.min(60);
                effective_agent_cpu_threshold = effective_agent_cpu_threshold.min(1.0);
            }
            2 => {
                effective_idle_threshold = effective_idle_threshold.min(30);
                effective_agent_cpu_threshold = effective_agent_cpu_threshold.min(1.0);
            }
            _ => {}
        }
    }

    if effective_idle_threshold < config.idle_threshold_secs {
        limit_from = LimitFrom::QuietHours;
    }

    if metrics.on_battery && config.battery_profile_enabled {
        if config.battery_idle_threshold_secs < effective_idle_threshold {
            limit_from = LimitFrom::Battery;
        }
        effective_idle_threshold = effective_idle_threshold.min(config.battery_idle_threshold_secs);
        effective_agent_cpu_threshold =
            effective_agent_cpu_threshold.min(config.battery_agent_cpu_threshold);
    }

    // "Away" and quiet hours are a clear wish to sleep soon, so they win.
    let full_screen_in_use = metrics.full_screen
        && metrics.idle_secs < FULL_SCREEN_SECS
        && config.idle_threshold_secs >= 60
        && !config.in_quiet_hours;
    if full_screen_in_use {
        if effective_idle_threshold < FULL_SCREEN_SECS {
            limit_from = LimitFrom::FullScreen;
        }
        effective_idle_threshold = effective_idle_threshold.max(FULL_SCREEN_SECS);
    }

    // 1. Check Wall-Clock Wakeup & Classify Wake Source (§5.9)
    let prev_wall = state.last_wall_clock_secs;
    if prev_wall > 0 && metrics.now_epoch_secs > prev_wall + 10 {
        // The screen was off until the PC slept. Sleep itself is recorded separately.
        if let Some(start) = state.monitor_standby_start_epoch_secs.take() {
            log_monitor_off_duration = Some(prev_wall.saturating_sub(start)).filter(|d| *d > 10);
        }
        woke_from_sleep_reset = true;
        state.agent_filter.reset();
        state.download_filter.reset();
        state.pc_cpu_filter.reset();
        state.disk_filter.reset();
        state.net_filter.reset();
        state.pc_spike_sustained_counter = 0;

        let cls = metrics.wake_classification.unwrap_or_else(|| {
            if metrics.idle_secs < 10 {
                WakeClassification::UserInput
            } else {
                WakeClassification::UnattendedUnknown
            }
        });
        detected_wake_classification = Some(cls);
        state.last_wake_classification = Some(cls);

        match cls {
            WakeClassification::UnattendedUnknown => {
                state.unattended_wake_active = true;
                state.countdown_secs = config
                    .unattended_wake_secs
                    .max(15)
                    .min(effective_idle_threshold);
            }
            WakeClassification::UserInput | WakeClassification::ScheduledTimer => {
                state.unattended_wake_active = false;
                state.countdown_secs = effective_idle_threshold;
                state.playback_over = false;
                state.playback_renewed = metrics.now_epoch_secs;
            }
        }
        // The time asleep was no time to answer.
        state.fade_since = None;
        state.job_since_epoch = None;
        // It counts from the beginning, even if another time applies now than before the sleep.
        state.last_countdown_max = 0;
    }
    let elapsed = if woke_from_sleep_reset || prev_wall == 0 {
        1
    } else {
        metrics
            .now_epoch_secs
            .saturating_sub(prev_wall)
            .clamp(1, 10) as u32
    };
    state.last_wall_clock_secs = metrics.now_epoch_secs;

    // If user subsequently touches keyboard/mouse after an unattended wake, switch back to normal countdown
    if state.unattended_wake_active && metrics.idle_secs < 5 {
        state.unattended_wake_active = false;
        state.countdown_secs = effective_idle_threshold;
    }

    let countdown_max = if state.unattended_wake_active {
        limit_from = LimitFrom::Unattended;
        config
            .unattended_wake_secs
            .max(15)
            .min(effective_idle_threshold)
    } else {
        effective_idle_threshold
    };

    // Any input since the last tick starts the countdown again.
    let fresh_input = metrics.idle_secs < state.last_idle_secs || metrics.idle_secs < 2;
    state.last_idle_secs = metrics.idle_secs;
    if state.last_countdown_max > 0 && countdown_max != state.last_countdown_max {
        // The profile changed: keep the time that already passed. But pulling the plug must not
        // send the PC to sleep without a warning.
        let passed = state
            .last_countdown_max
            .saturating_sub(state.countdown_secs);
        state.countdown_secs = countdown_max
            .saturating_sub(passed)
            .max(config.grace_period_secs.min(countdown_max));
    }
    if fresh_input && config.cond1_idle_enabled && !state.unattended_wake_active {
        state.countdown_secs = countdown_max;
        state.sleep_when_free = false;
    }
    state.last_countdown_max = countdown_max;
    state.countdown_secs = state.countdown_secs.min(countdown_max);

    let effective_disk_kbps = metrics.effective_disk_kbps();
    let effective_net_kbps = metrics.effective_net_kbps();
    state.baseline_suggester.observe_idle(
        metrics.whole_pc_cpu,
        effective_disk_kbps,
        effective_net_kbps,
        metrics.idle_secs,
    );
    let suggested_thresholds = state.baseline_suggester.suggested_thresholds();

    // Signal Conditioning Filters (§2)
    let (fast_cfg, std_cfg) = if config.cond7_spike_filter_enabled {
        (
            SignalFilterConfig::new(
                config.fast_filter_window_secs,
                config.fast_filter_busy_count,
                config.fast_filter_quiet_count,
            ),
            SignalFilterConfig::scaled(
                15,
                config.filter_busy_count,
                config.filter_quiet_count,
                config.spike_filter_secs,
            ),
        )
    } else {
        // With filter disabled, 1/1 raw sample passes straight through
        (
            SignalFilterConfig::new(1, 1, 0),
            SignalFilterConfig::new(1, 1, 0),
        )
    };

    let mut raw_blockers: Vec<PendingBlocker> = Vec::new();
    let mut is_meeting_live = false;
    let mut meeting_app_name = String::new();
    let mut is_active_work = false;
    let mut active_work_labels: Vec<String> = Vec::new();
    let mut is_explicit_hold = false;
    let mut explicit_hold_reason = String::new();

    // Safety hold on hard sensor failure
    if metrics.sensor_error {
        raw_blockers.push(PendingBlocker::new(
            0,
            "Sensor Failure",
            "System Telemetry",
            "Error",
            None,
            None,
            "Sensor Failure (Safety hold active)".to_string(),
        ));
    }

    // Scheduled Stay-Awake Until
    if let Some(until) = metrics.stay_awake_until {
        if metrics.now_epoch_secs < until {
            let rem = until - metrics.now_epoch_secs;
            is_explicit_hold = true;
            explicit_hold_reason = format!("kept awake for {}", format_wait(rem));
            raw_blockers.push(PendingBlocker::new(
                0,
                "Keep awake",
                "You",
                &format!("{} left", format_wait(rem)),
                None,
                None,
                "You asked to keep the PC awake".to_string(),
            ));
        }
    }

    // Condition 1: Human Input Idle (Digital)
    let cond1_pass = if state.unattended_wake_active {
        // Keep unattended return path alive while user hasn't interacted since wake
        metrics.idle_secs >= 10
    } else {
        metrics.idle_secs >= effective_idle_threshold
    };
    let cond1_idle = ConditionStatus {
        enabled: config.cond1_idle_enabled,
        is_passing: cond1_pass,
        value_text: if state.unattended_wake_active {
            format!("{}s (Unattended wake)", metrics.idle_secs)
        } else {
            format!("{}s", metrics.idle_secs)
        },
        threshold_text: format!(">= {}s", effective_idle_threshold),
        blocker_detail: if !cond1_pass && config.cond1_idle_enabled {
            Some(format!(
                "Human Activity (idle {}s < {}s)",
                metrics.idle_secs, effective_idle_threshold
            ))
        } else {
            None
        },
        probe_unavailable: None,
    };
    // "Using the PC" is a much shorter time than "sleep after": the screen may go off and the
    // countdown may show long before the PC sleeps.
    let presence_secs = (effective_idle_threshold / 3).clamp(5, 60);
    let is_human_active = config.cond1_idle_enabled
        && if state.unattended_wake_active {
            !cond1_pass
        } else {
            metrics.idle_secs < presence_secs
        };
    if is_human_active {
        raw_blockers.push(PendingBlocker::new(
            1,
            "In use",
            "You",
            &format!("last input {}s ago", metrics.idle_secs),
            None,
            None,
            "You're using the PC".to_string(),
        ));
    }

    // Condition 2: a known job is running
    let cpu_busy = metrics.max_agent_cpu >= effective_agent_cpu_threshold;
    if let Some(job) = &metrics.running_job {
        state.agent_seen = Seen {
            who: job.process.clone(),
            value: job.cpu_pct,
        };
    } else if cpu_busy {
        state.agent_seen = Seen {
            who: metrics.max_agent_proc.clone(),
            value: metrics.max_agent_cpu,
        };
    }
    let cond2_state = state
        .agent_filter
        .update(cpu_busy || metrics.running_job.is_some(), fast_cfg);
    let agent_label = metrics
        .reporting_agent
        .clone()
        .or_else(|| metrics.waiting_agent.clone())
        .or_else(|| metrics.agent_session.clone());
    let only_waiting = metrics.reporting_agent.is_none() && metrics.waiting_agent.is_some();
    let cond2_pass = !cond2_state.is_blocking() && agent_label.is_none();
    let job_label = friendly_name(&state.agent_seen.who);
    let cond2_text = match (&agent_label, cond2_state.is_blocking()) {
        (Some(agent), _) if only_waiting => format!("{} waits for your answer", agent),
        (Some(agent), _) => format!("{} is working", agent),
        (None, true) => format!(
            "{} is working ({:.1}% CPU)",
            job_label, state.agent_seen.value
        ),
        (None, false) => "No job running".to_string(),
    };
    let cond2_agent_cpu = ConditionStatus {
        enabled: config.cond2_agent_cpu_enabled,
        is_passing: cond2_pass,
        value_text: cond2_text.clone(),
        threshold_text: format!("{:.1}% CPU", effective_agent_cpu_threshold),
        blocker_detail: if !cond2_pass && config.cond2_agent_cpu_enabled {
            Some(cond2_text.clone())
        } else {
            None
        },
        probe_unavailable: None,
    };
    if config.cond2_agent_cpu_enabled && !cond2_pass {
        is_active_work = true;
        let (who, value, ignore) = match agent_label {
            Some(agent) if only_waiting => (agent, "waits for you".to_string(), None),
            Some(agent) => (agent, "session active".to_string(), None),
            None => (
                job_label,
                format!("{:.1}% CPU", state.agent_seen.value),
                Some(state.agent_seen.who.clone()),
            ),
        };
        active_work_labels.push(who.clone());
        raw_blockers.push(PendingBlocker::new(
            2,
            "Job running",
            &who,
            &value,
            ignore.clone(),
            ignore.map(|_| "process".to_string()),
            cond2_text,
        ));
    }

    // Condition 3: Active Downloads (Analog -> fast_cfg)
    let cond3_raw_exceeded = metrics.max_dl_kbps >= config.download_threshold_kbps;
    if cond3_raw_exceeded {
        state.download_seen = Seen {
            who: metrics.max_dl_proc.clone(),
            value: metrics.max_dl_kbps,
        };
    }
    let cond3_state = state.download_filter.update(cond3_raw_exceeded, fast_cfg);
    let cond3_pass = !cond3_state.is_blocking();
    let cond3_download = ConditionStatus {
        enabled: config.cond3_download_enabled,
        is_passing: cond3_pass,
        value_text: format!(
            "{:.0} KB/s ({}) [{}/{}]",
            metrics.max_dl_kbps,
            metrics.max_dl_proc,
            state.download_filter.above_count(),
            state.download_filter.window_len()
        ),
        threshold_text: format!("< {:.0} KB/s", config.download_threshold_kbps),
        blocker_detail: if !cond3_pass && config.cond3_download_enabled {
            Some(format!(
                "Active Download ({} at {:.0} KB/s)",
                metrics.max_dl_proc, metrics.max_dl_kbps
            ))
        } else {
            None
        },
        probe_unavailable: None,
    };
    if config.cond3_download_enabled && !cond3_pass {
        is_active_work = true;
        let who = friendly_name(&state.download_seen.who);
        let rate = format_rate(state.download_seen.value);
        active_work_labels.push(who.clone());
        raw_blockers.push(PendingBlocker::new(
            3,
            "Download",
            &who,
            &rate,
            Some(state.download_seen.who.clone()),
            Some("process".to_string()),
            format!("{} is downloading ({})", who, rate),
        ));
    }

    // Condition 4: Whole-PC CPU (Analog -> std_cfg)
    let cond4_raw = metrics.whole_pc_cpu >= config.pc_cpu_threshold;
    if cond4_raw {
        state.cpu_seen = Seen {
            who: metrics.top_cpu_proc.clone(),
            value: metrics.whole_pc_cpu,
        };
    }
    let cond4_state = state.pc_cpu_filter.update(cond4_raw, std_cfg);
    let cond4_pass = !cond4_state.is_blocking();
    let cond4_pc_cpu = ConditionStatus {
        enabled: config.cond4_pc_cpu_enabled,
        is_passing: cond4_pass,
        value_text: format!(
            "{:.1}% [{}/{} {}]",
            metrics.whole_pc_cpu,
            state.pc_cpu_filter.above_count(),
            state.pc_cpu_filter.window_len(),
            cond4_state.label()
        ),
        threshold_text: format!("< {:.1}%", config.pc_cpu_threshold),
        blocker_detail: if !cond4_pass && config.cond4_pc_cpu_enabled {
            Some(format!("Whole-PC CPU ({:.1}%)", metrics.whole_pc_cpu))
        } else {
            None
        },
        probe_unavailable: None,
    };
    if config.cond4_pc_cpu_enabled && !cond4_pass {
        is_active_work = true;
        let named = !state.cpu_seen.who.is_empty() && state.cpu_seen.who != "None";
        let who = if named {
            friendly_name(&state.cpu_seen.who)
        } else {
            "Processor".to_string()
        };
        active_work_labels.push(who.clone());
        raw_blockers.push(PendingBlocker::new(
            4,
            "Processor busy",
            &who,
            &format!("{:.0}% CPU", state.cpu_seen.value),
            named.then(|| state.cpu_seen.who.clone()),
            named.then(|| "process".to_string()),
            if named {
                format!("The processor is busy, mostly {}", who)
            } else {
                "The processor is busy".to_string()
            },
        ));
    }

    // Condition 5: Attributed Disk I/O (Physical-Disk-Bounded + Signal Filter, §5.2)
    let cond5_raw = effective_disk_kbps >= config.pc_disk_threshold_kbps;
    if cond5_raw {
        state.disk_seen = Seen {
            who: metrics.top_disk_proc.clone(),
            value: effective_disk_kbps,
        };
    }
    let cond5_state = state.disk_filter.update(cond5_raw, std_cfg);
    let cond5_pass = !cond5_state.is_blocking();
    let has_top_disk_proc = !metrics.top_disk_proc.is_empty() && metrics.top_disk_proc != "None";
    let disk_who = if has_top_disk_proc {
        metrics.top_disk_proc.clone()
    } else {
        "Physical Disk".to_string()
    };
    let disk_rate_str = format_rate(effective_disk_kbps);
    let top_proc_rate_str = format_rate(metrics.top_disk_kbps);
    let blocker_value_str = if has_top_disk_proc && metrics.top_disk_kbps > 0.0 {
        format!("{} (Disk {})", top_proc_rate_str, disk_rate_str)
    } else {
        disk_rate_str.clone()
    };
    let cond5_pc_disk = ConditionStatus {
        enabled: config.cond5_pc_disk_enabled,
        is_passing: cond5_pass,
        value_text: if metrics.attributed_disk_kbps.is_some() && has_top_disk_proc {
            format!(
                "{} | Top: {} {} | Raw SSD: {:.0} KB/s [{}/{}]",
                disk_rate_str,
                disk_who,
                top_proc_rate_str,
                metrics.whole_pc_disk_kbps,
                state.disk_filter.above_count(),
                state.disk_filter.window_len()
            )
        } else {
            format!(
                "{} | Raw SSD: {:.0} KB/s [{}/{}]",
                disk_rate_str,
                metrics.whole_pc_disk_kbps,
                state.disk_filter.above_count(),
                state.disk_filter.window_len()
            )
        },
        threshold_text: format!("< {:.0} KB/s", config.pc_disk_threshold_kbps),
        blocker_detail: if !cond5_pass && config.cond5_pc_disk_enabled {
            Some(format!("Disk I/O: {} {}", disk_who, blocker_value_str))
        } else {
            None
        },
        probe_unavailable: None,
    };
    if config.cond5_pc_disk_enabled && !cond5_pass {
        is_active_work = true;
        let named = !state.disk_seen.who.is_empty() && state.disk_seen.who != "None";
        let who = if named {
            friendly_name(&state.disk_seen.who)
        } else {
            "A program".to_string()
        };
        let rate = format_rate(state.disk_seen.value);
        active_work_labels.push(who.clone());
        raw_blockers.push(PendingBlocker::new(
            5,
            "Disk busy",
            &who,
            &rate,
            named.then(|| state.disk_seen.who.clone()),
            named.then(|| "disk_noise".to_string()),
            format!("{} is reading or writing files ({})", who, rate),
        ));
    }

    // Condition 6: Default-Route Network I/O (Analog -> std_cfg, §5.2)
    let cond6_raw = effective_net_kbps >= config.pc_net_threshold_kbps;
    if cond6_raw {
        state.net_seen.value = effective_net_kbps;
    }
    let cond6_state = state.net_filter.update(cond6_raw, std_cfg);
    let cond6_pass = !cond6_state.is_blocking();
    let cond6_pc_net = ConditionStatus {
        enabled: config.cond6_pc_net_enabled,
        is_passing: cond6_pass,
        value_text: format!(
            "{:.0} KB/s [{}/{}]",
            effective_net_kbps,
            state.net_filter.above_count(),
            state.net_filter.window_len()
        ),
        threshold_text: format!("< {:.0} KB/s", config.pc_net_threshold_kbps),
        blocker_detail: if !cond6_pass && config.cond6_pc_net_enabled {
            Some(format!("Network I/O ({:.0} KB/s)", effective_net_kbps))
        } else {
            None
        },
        probe_unavailable: None,
    };
    if config.cond6_pc_net_enabled && !cond6_pass {
        is_active_work = true;
        active_work_labels.push("Network".to_string());
        raw_blockers.push(PendingBlocker::new(
            6,
            "Network busy",
            "Network",
            &format_rate(state.net_seen.value),
            None,
            None,
            format!(
                "Something is using the network ({})",
                format_rate(state.net_seen.value)
            ),
        ));
    }

    // Condition 7: Signal Conditioning Layer Summary (§2)
    let filter_summary_items = [
        (
            "Agent",
            state.agent_filter.state(),
            state.agent_filter.above_count(),
            state.agent_filter.window_len(),
            config.cond2_agent_cpu_enabled,
        ),
        (
            "DL",
            state.download_filter.state(),
            state.download_filter.above_count(),
            state.download_filter.window_len(),
            config.cond3_download_enabled,
        ),
        (
            "CPU",
            state.pc_cpu_filter.state(),
            state.pc_cpu_filter.above_count(),
            state.pc_cpu_filter.window_len(),
            config.cond4_pc_cpu_enabled,
        ),
        (
            "Disk",
            state.disk_filter.state(),
            state.disk_filter.above_count(),
            state.disk_filter.window_len(),
            config.cond5_pc_disk_enabled,
        ),
        (
            "Net",
            state.net_filter.state(),
            state.net_filter.above_count(),
            state.net_filter.window_len(),
            config.cond6_pc_net_enabled,
        ),
    ];
    let any_filtered_busy = filter_summary_items
        .iter()
        .any(|&(_, st, _, _, en)| en && st == SignalState::Busy);
    let max_pending = filter_summary_items
        .iter()
        .filter(|&&(_, st, _, _, en)| en && st == SignalState::Pending)
        .max_by_key(|x| x.2)
        .copied();
    let max_any = filter_summary_items
        .iter()
        .filter(|x| x.4)
        .max_by_key(|x| x.2)
        .copied();

    state.pc_spike_sustained_counter = max_any.map(|x| x.2).unwrap_or(0);

    let cond7_value_text = if !config.cond7_spike_filter_enabled {
        "Bypassed (raw 1s)".to_string()
    } else if any_filtered_busy {
        let busy_names: Vec<String> = filter_summary_items
            .iter()
            .filter(|x| x.4 && x.1 == SignalState::Busy)
            .map(|x| format!("{} {}/{}", x.0, x.2, x.3))
            .collect();
        format!("Busy ({})", busy_names.join(", "))
    } else if let Some((name, _, cnt, win, _)) = max_pending {
        format!("Spike filter {}/{} ({}) — Pending", cnt, win, name)
    } else {
        format!("Quiet (0/{})", config.spike_filter_secs)
    };

    let cond7_spike_filter = ConditionStatus {
        enabled: config.cond7_spike_filter_enabled,
        is_passing: !any_filtered_busy,
        value_text: cond7_value_text,
        threshold_text: format!(
            "Busy >={}/{} (Off <={})",
            std_cfg.busy_on, std_cfg.window_secs, std_cfg.quiet_off
        ),
        blocker_detail: if any_filtered_busy && config.cond7_spike_filter_enabled {
            Some("Signal Conditioning Layer Busy".to_string())
        } else {
            None
        },
        probe_unavailable: None,
    };

    // Condition 8: Monitor Timeout Tracking
    let cond8_monitor_timeout = ConditionStatus {
        enabled: config.cond8_monitor_timeout_enabled,
        is_passing: true,
        value_text: format!("{}m", config.monitor_timeout_mins),
        threshold_text: "Standby sync".to_string(),
        blocker_detail: None,
        probe_unavailable: None,
    };
    if metrics.display_off {
        if state.monitor_standby_start_epoch_secs.is_none() {
            state.monitor_standby_start_epoch_secs = Some(metrics.now_epoch_secs);
        }
    } else if let Some(start) = state.monitor_standby_start_epoch_secs.take() {
        let dur = metrics.now_epoch_secs.saturating_sub(start);
        if dur > 10 {
            log_monitor_off_duration = Some(dur);
        }
    }

    // Condition 9: OS Power Requests (Probe availability + owner visibility + stale browser suppression, §5.7)
    let ignored_owners: Vec<String> = config
        .ignored_power_owners
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut active_power_owners: Vec<PowerRequestOwner> = metrics
        .power_requests
        .owners
        .iter()
        .filter(|o| o.category.eq_ignore_ascii_case("DISPLAY"))
        .filter(|o| {
            let nl = o.name.to_lowercase();
            // Our own request must never be a reason to stay awake.
            !nl.contains("agent-power-guard") && !ignored_owners.iter().any(|ig| nl.contains(ig))
        })
        .cloned()
        .collect();

    // Legacy boolean fallback if caller only set `metrics.display_request_active` in simple tests
    if active_power_owners.is_empty()
        && metrics.display_request_active
        && metrics.power_requests.health.is_available()
        && metrics.power_requests.owners.is_empty()
    {
        active_power_owners.push(PowerRequestOwner {
            category: "DISPLAY".to_string(),
            caller_type: "PROCESS".to_string(),
            name: "Media/Display Lock".to_string(),
        });
    }

    // Without administrator rights Windows only says that someone asks for the screen. What can
    // be heard is the best guess for who it is.
    let asked_by_someone =
        metrics.screen_requested == Some(true) && !metrics.power_requests.health.is_available();
    if asked_by_someone {
        let source = metrics.media.effective_app_name();
        let name = match &metrics.recording {
            Some(recorder) => recorder.clone(),
            None if metrics.media.is_playing_or_audible() && is_video_app(source) => {
                source.to_string()
            }
            None => SOME_PROGRAM.to_string(),
        };
        active_power_owners.push(PowerRequestOwner {
            category: "DISPLAY".to_string(),
            caller_type: "PROCESS".to_string(),
            name,
        });
    }

    // Programs often keep their display request after a video or call has ended. It only counts
    // while the program can be heard, or if it is a player or a slide show (which drop it
    // themselves on pause).
    let media_snap = &metrics.media;
    let can_hear = |owner: &str| -> bool {
        let stem = crate::jobs::program_stem(owner);
        media_snap
            .audible_apps
            .iter()
            .any(|a| crate::jobs::program_stem(a) == stem)
            || ((is_browser_process(owner) || owner == SOME_PROGRAM)
                && media_snap.browser_audio_active)
            // No per-program sound information on this system.
            || (media_snap.render_active
                && media_snap.audible_apps.is_empty()
                && !media_snap.browser_audio_active)
    };
    let mut suppressed: Vec<String> = Vec::new();
    let mut still_silent: HashMap<String, u64> = HashMap::new();
    active_power_owners.retain(|o| {
        // Without any sound information the request itself is all there is to go by.
        let trusted = !media_snap.health.is_available()
            || is_presentation_app(&o.name)
            || is_recorder(&o.name)
            || metrics.full_screen
            || (is_video_app(&o.name) && !is_browser_process(&o.name))
            || o.name == "Media/Display Lock";
        if trusted || can_hear(&o.name) {
            return true;
        }
        let since = state
            .silent_display_since
            .get(&o.name)
            .copied()
            .unwrap_or(metrics.now_epoch_secs);
        still_silent.insert(o.name.clone(), since);
        if metrics.now_epoch_secs.saturating_sub(since) >= SILENT_SCREEN_SECS {
            suppressed.push(friendly_name(&o.name));
            false
        } else {
            true
        }
    });
    state.silent_display_since = still_silent;
    suppressed.dedup();
    let suppressed_browser_request = (!suppressed.is_empty()).then(|| suppressed.join(", "));

    let power_req_unavail = match metrics.screen_requested {
        Some(_) => None,
        None => metrics.power_requests.health.reason().map(str::to_string),
    };
    let cond9_effective_active = config.cond9_power_requests_enabled
        && config.respect_display_requests
        && power_req_unavail.is_none()
        && !active_power_owners.is_empty();
    let cond9_pass = !cond9_effective_active;

    let cond9_power_requests = ConditionStatus {
        enabled: config.cond9_power_requests_enabled && config.respect_display_requests,
        is_passing: cond9_pass,
        value_text: if let Some(ref reason) = power_req_unavail {
            format!("Unavailable ({})", reason)
        } else if let Some(ref sup) = suppressed_browser_request {
            format!("Ignored: {} (no sound)", sup)
        } else if !active_power_owners.is_empty() {
            let names: Vec<&str> = active_power_owners
                .iter()
                .map(|o| o.name.as_str())
                .collect();
            format!("Active ({})", names.join(", "))
        } else {
            "None".to_string()
        },
        threshold_text: "Respect DISPLAY".to_string(),
        blocker_detail: if cond9_effective_active {
            let owner = active_power_owners
                .first()
                .map(|o| o.name.as_str())
                .unwrap_or("Display Request");
            Some(format!("Power Request ({})", owner))
        } else {
            None
        },
        probe_unavailable: power_req_unavail,
    };

    if cond9_effective_active {
        let owner = active_power_owners
            .first()
            .map(|o| o.name.clone())
            .unwrap_or_default();
        let who = friendly_name(&owner);
        let known = owner != SOME_PROGRAM;
        let text = if is_recorder(&owner) {
            format!("{} is recording", who)
        } else if known {
            format!("{} is showing a video", who)
        } else {
            "A program keeps the screen on".to_string()
        };
        raw_blockers.push(PendingBlocker::new(
            9,
            "Video",
            &who,
            "keeps the screen on",
            known.then_some(owner),
            known.then(|| "power_owner".to_string()),
            text,
        ));
    }

    // Condition 11: Microphone & Camera with Signal-Presence & App Categories (§5.4)
    let mic_held = metrics.mic_cam.mic_held || metrics.mic_active;
    let cam_held = metrics.mic_cam.cam_held || metrics.cam_active;
    let holder_name = if !metrics.mic_cam.holder_app.is_empty() {
        metrics.mic_cam.holder_app.clone()
    } else {
        metrics.mic_cam_app.clone()
    };
    let mic_unavail = metrics.mic_cam.health.reason().map(str::to_string);

    let (cond11_blocks, cond11_value_text, cond11_is_meeting) =
        if mic_unavail.is_some() && !metrics.mic_active && !metrics.cam_active {
            state.mic_held_since_epoch = None;
            state.unknown_mic_active_since_epoch = None;
            (
                false,
                format!(
                    "Unavailable ({})",
                    mic_unavail.as_deref().unwrap_or("Probe error")
                ),
                false,
            )
        } else if !mic_held && !cam_held {
            state.mic_held_since_epoch = None;
            state.unknown_mic_active_since_epoch = None;
            (false, "Quiet".to_string(), false)
        } else {
            let held_since = *state
                .mic_held_since_epoch
                .get_or_insert(metrics.now_epoch_secs);
            let held_mins = metrics.now_epoch_secs.saturating_sub(held_since) / 60;
            let category = classify_mic_app(
                &holder_name,
                &config.mic_meeting_apps,
                &config.mic_creative_apps,
            );
            let display_holder = if holder_name.is_empty() {
                "Call/App".to_string()
            } else {
                holder_name.clone()
            };
            let sig = metrics.mic_cam.capture_signal;

            match category {
                MicAppCategory::Meeting => {
                    // Strict rule (§5.4): Meeting apps ALWAYS block if mic/cam held OR render audio flows
                    (
                        true,
                        format!(
                            "In Call ({} — {}, {})",
                            display_holder,
                            if cam_held { "Cam/Mic" } else { "Mic/Audio" },
                            sig.label()
                        ),
                        true,
                    )
                }
                MicAppCategory::Creative => {
                    // Premiere / DAW / OBS blocks ONLY when acoustic capture signal is Active (or cam active)
                    if cam_held || sig == MicSignalState::Active {
                        (
                            true,
                            format!("Recording ({} — Signal {})", display_holder, sig.label()),
                            false,
                        )
                    } else {
                        (
                            false,
                            format!(
                                "Mic held by {} — no signal {}m ({}, not blocking)",
                                display_holder,
                                held_mins,
                                sig.label()
                            ),
                            false,
                        )
                    }
                }
                MicAppCategory::Unknown => {
                    // Unknown app blocks ONLY when real acoustic signal is Active for >= 10s
                    if sig == MicSignalState::Active {
                        let active_since = *state
                            .unknown_mic_active_since_epoch
                            .get_or_insert(metrics.now_epoch_secs);
                        if metrics.now_epoch_secs.saturating_sub(active_since) >= 5 {
                            (
                                true,
                                format!("Active ({} — Signal Active)", display_holder),
                                false,
                            )
                        } else {
                            (
                                false,
                                format!("Observing ({} — Signal Active)", display_holder),
                                false,
                            )
                        }
                    } else {
                        state.unknown_mic_active_since_epoch = None;
                        (
                            false,
                            format!(
                                "Mic held by {} — no signal {}m ({}, not blocking)",
                                display_holder,
                                held_mins,
                                sig.label()
                            ),
                            false,
                        )
                    }
                }
            }
        };

    let cond11_pass = !config.cond11_mic_cam_enabled || !cond11_blocks;
    let cond11_mic_cam = ConditionStatus {
        enabled: config.cond11_mic_cam_enabled,
        is_passing: cond11_pass,
        value_text: cond11_value_text.clone(),
        threshold_text: "Category + Signal".to_string(),
        blocker_detail: if !cond11_pass && config.cond11_mic_cam_enabled {
            Some(cond11_value_text.clone())
        } else {
            None
        },
        probe_unavailable: mic_unavail,
    };
    if config.cond11_mic_cam_enabled && !cond11_pass {
        let display_holder = if holder_name.is_empty() {
            "Call/Meeting".to_string()
        } else {
            holder_name.clone()
        };
        if cond11_is_meeting {
            is_meeting_live = true;
            meeting_app_name = display_holder.clone();
        }
        raw_blockers.push(PendingBlocker::new(
            11,
            if cond11_is_meeting {
                "Call"
            } else {
                "Recording"
            },
            &display_holder,
            metrics.mic_cam.capture_signal.label(),
            if !holder_name.is_empty() {
                Some(holder_name.clone())
            } else {
                None
            },
            Some("process".to_string()),
            if cond11_is_meeting {
                format!("You're in a call ({})", friendly_name(&display_holder))
            } else {
                format!("{} is recording", friendly_name(&display_holder))
            },
        ));
    }

    // Also handle meeting app with render audio active even if mic/cam registry handle wasn't held (§5.4 / T7)
    if config.cond11_mic_cam_enabled && cond11_pass && metrics.mic_cam.holder_render_audio_active {
        let holder = if holder_name.is_empty() {
            "Meeting Call".to_string()
        } else {
            holder_name.clone()
        };
        is_meeting_live = true;
        meeting_app_name = holder.clone();
        raw_blockers.push(PendingBlocker::new(
            11,
            "Call",
            &holder,
            "sound playing",
            None,
            None,
            format!("You're in a call ({})", friendly_name(&holder)),
        ));
    }

    // A recorder that is writing its file needs the screen, also when nothing moves on it.
    let mut is_recording = active_power_owners.iter().any(|o| is_recorder(&o.name));
    if let (true, Some(recorder)) = (config.cond11_mic_cam_enabled, &metrics.recording) {
        is_recording = true;
        let who = friendly_name(recorder);
        raw_blockers.push(PendingBlocker::new(
            11,
            "Recording",
            &who,
            "writing its file",
            Some(recorder.clone()),
            Some("process".to_string()),
            format!("{} is recording", who),
        ));
    }

    // Check Agent Lease & Zombie Lease Detector (§5.6)
    let mut trigger_zombie_lease_alert = None;
    if let Some(until) = state.agent_lease_until_epoch_secs {
        if metrics.now_epoch_secs < until {
            state.had_lease = true;
            let rem = until - metrics.now_epoch_secs;
            let reason = if state.agent_lease_reason.is_empty() {
                "Agent Task".to_string()
            } else {
                state.agent_lease_reason.clone()
            };

            // Zombie lease monitoring for PID-bound leases
            let mut hung_tag = String::new();
            let mut auto_expired = false;
            if state.agent_lease_pid.is_some() {
                let is_idle_tree =
                    metrics.lease_tree_cpu_pct < 0.2 && metrics.lease_tree_disk_kbps < 5.0;
                if is_idle_tree {
                    let start = *state
                        .lease_idle_since_epoch
                        .get_or_insert(metrics.now_epoch_secs);
                    let idle_secs = metrics.now_epoch_secs.saturating_sub(start);
                    let alert_secs = (config.lease_idle_mins.max(1) as u64) * 60;
                    if idle_secs >= alert_secs && !state.lease_hung_alert_sent {
                        state.lease_hung_alert_sent = true;
                        trigger_zombie_lease_alert = Some((reason.clone(), idle_secs));
                    }
                    if config.lease_auto_expire_enabled
                        && idle_secs >= (config.lease_auto_expire_mins.max(1) as u64) * 60
                    {
                        auto_expired = true;
                    } else if idle_secs >= alert_secs {
                        hung_tag = format!(" [IDLE {}m — may be hung]", idle_secs / 60);
                    }
                } else {
                    state.lease_idle_since_epoch = None;
                    state.lease_hung_alert_sent = false;
                }
            }

            if auto_expired {
                state.agent_lease_until_epoch_secs = None;
                state.agent_lease_reason.clear();
                state.agent_lease_pid = None;
                state.lease_idle_since_epoch = None;
                state.lease_hung_alert_sent = false;
            } else {
                is_explicit_hold = true;
                explicit_hold_reason = reason.clone();
                let pid_info = state
                    .agent_lease_pid
                    .map(|p| format!(" [PID {}]", p))
                    .unwrap_or_default();
                raw_blockers.push(PendingBlocker::new(
                    0,
                    "Agent Lease",
                    &format!("{}{}", reason, pid_info),
                    &format!("up to {}{}", format_wait(rem), hung_tag),
                    None,
                    None,
                    format!("Working: {}", reason),
                ));
            }
        } else {
            state.agent_lease_until_epoch_secs = None;
            state.agent_lease_reason.clear();
            state.agent_lease_pid = None;
            state.lease_idle_since_epoch = None;
            state.lease_hung_alert_sent = false;
            state.had_lease = false;
            if config.sleep_after_lease {
                state.sleep_when_free = true;
                state.countdown_secs = 0;
            }
        }
    } else {
        state.lease_idle_since_epoch = None;
        state.lease_hung_alert_sent = false;
        // The task was released, or its process ended, before the time limit.
        if std::mem::take(&mut state.had_lease) && config.sleep_after_lease {
            state.sleep_when_free = true;
            state.countdown_secs = 0;
        }
    }

    // Check Postpone
    if let Some(until) = state.postponed_until_epoch_secs {
        if metrics.now_epoch_secs < until {
            let rem = until - metrics.now_epoch_secs;
            is_explicit_hold = true;
            explicit_hold_reason = format!("sleep paused for {}", format_wait(rem));
            raw_blockers.push(PendingBlocker::new(
                0,
                "Paused",
                "You",
                &format!("{} left", format_wait(rem)),
                None,
                None,
                "You paused sleep".to_string(),
            ));
        } else {
            state.postponed_until_epoch_secs = None;
        }
    }

    // Playback. What is on the screen comes first, because a film may run longer than music.
    let now = metrics.now_epoch_secs;

    // A player can stay "playing" for hours after the sound stopped.
    let claims_without_sound = metrics.media.smtc_playing && !metrics.media.render_active;
    let media_stale = if claims_without_sound {
        let since = *state.media_silent_since.get_or_insert(now);
        now.saturating_sub(since) >= SILENT_SECS
    } else {
        state.media_silent_since = None;
        false
    };
    let media_playing = metrics.media.is_playing_or_audible() && !media_stale;

    // Where the system says that the screen is asked for, that decides what is a video on screen
    // (music in a background tab does not ask). Elsewhere, fall back to what the player is.
    let requests_known = config.cond9_power_requests_enabled
        && config.respect_display_requests
        && (metrics.power_requests.health.is_available() || metrics.screen_requested.is_some());
    let source = metrics.media.effective_app_name();
    let looks_like_video = !requests_known
        && media_playing
        && (metrics.media.browser_audio_active
            || is_video_app(source)
            || source == "PulseAudio Stream");
    if looks_like_video {
        state.last_video_epoch = Some(now);
    }
    // A quiet scene must not switch the screen off.
    let mut video_on_screen = cond9_effective_active
        || state
            .last_video_epoch
            .is_some_and(|t| now.saturating_sub(t) < SILENT_SECS);

    let playing = media_playing || cond9_effective_active;
    if playing {
        state.playback_paused_since = None;
        state.playback_since.get_or_insert(now);
        state.playback_app = if media_playing {
            source.to_string()
        } else {
            active_power_owners[0].name.clone()
        };
    } else if state.playback_since.is_some() {
        // The pause between two songs does not start the time again.
        let paused = *state.playback_paused_since.get_or_insert(now);
        if now.saturating_sub(paused) >= SILENT_SECS {
            state.playback_since = None;
            state.playback_paused_since = None;
        }
    }

    if fresh_input && state.fade_since.is_some() {
        state.fade_answered = Some(now);
    }
    if fresh_input || is_meeting_live || is_recording || mode != OperationalMode::SmartGuard {
        state.fade_since = None;
        state.playback_over = false;
    }

    let limit_mins = if video_on_screen {
        config.video_limit_mins
    } else {
        config.music_limit_mins
    };
    let mut media_left_secs = None;
    if playing && limit_mins > 0 && !state.playback_over && !is_meeting_live && !is_recording {
        let counted_from = now
            .saturating_sub(metrics.idle_secs as u64)
            .max(state.playback_since.unwrap_or(now))
            .max(state.playback_renewed);
        let left = (limit_mins as u64 * 60).saturating_sub(now.saturating_sub(counted_from));
        media_left_secs = Some(left);
        if left == 0 && mode == OperationalMode::SmartGuard {
            state.fade_since.get_or_insert(now);
        }
    }
    // From here on it no longer matters what can be heard: the sound is going down on purpose.
    if state
        .fade_since
        .is_some_and(|t| now.saturating_sub(t) >= FADE_SECS)
    {
        state.fade_since = None;
        state.playback_over = true;
        state.sleep_when_free = true;
        state.countdown_secs = 0;
    }
    let sound_fade = match state.fade_since {
        _ if state.playback_over => 1.0,
        Some(t) => now.saturating_sub(t) as f32 / FADE_SECS as f32,
        None => 0.0,
    };

    let mut playback_app = String::new();
    if state.playback_over {
        raw_blockers.retain(|b| b.condition != 9);
        video_on_screen = false;
        state.last_video_epoch = None;
    } else if media_playing || state.fade_since.is_some() {
        playback_app = state.playback_app.clone();
        let who = friendly_name(&playback_app);
        let asking = state.fade_since.is_some();
        raw_blockers.push(PendingBlocker::new(
            0,
            "Playing",
            &who,
            &match media_left_secs {
                _ if asking => "asking you".to_string(),
                Some(left) => format!("up to {} without a touch", format_wait(left)),
                None => "until it stops".to_string(),
            },
            None,
            None,
            if asking {
                format!("{} is still playing. Touch the PC to keep it on", who)
            } else {
                format!("{} is playing", who)
            },
        ));
    }

    // Update blocker_first_seen timestamps for exact "since when" reporting (§6)
    let job_blocked = raw_blockers.iter().any(|b| b.condition != 1);
    let active_keys: Vec<String> = raw_blockers.iter().map(|b| b.tracking_key()).collect();
    state
        .blocker_first_seen
        .retain(|k, _| active_keys.contains(k));
    let mut structured_blockers = Vec::with_capacity(raw_blockers.len());
    let mut blockers = Vec::with_capacity(raw_blockers.len());

    for b in raw_blockers {
        let key = b.tracking_key();
        let first_seen = *state
            .blocker_first_seen
            .entry(key)
            .or_insert(metrics.now_epoch_secs);
        let since_secs = metrics.now_epoch_secs.saturating_sub(first_seen);
        blockers.push(b.legacy_text);
        structured_blockers.push(BlockerInfo {
            condition: b.condition,
            name: b.name,
            who: b.who,
            value: b.value,
            since_secs,
            ignore_target: b.ignore_target,
            ignore_kind: b.ignore_kind,
        });
    }

    // Intent Classification Precedence (§3 Table 1..8)
    let intent = if mode == OperationalMode::BestPerformance {
        UserIntent::BestPerformance
    } else if mode == OperationalMode::GuardOff {
        UserIntent::GuardOff
    } else if is_explicit_hold {
        UserIntent::ExplicitHold {
            reason: explicit_hold_reason,
        }
    } else if is_meeting_live {
        UserIntent::MeetingLive {
            app: meeting_app_name,
        }
    } else if !playback_app.is_empty() {
        UserIntent::PassiveMedia { app: playback_app }
    } else if is_active_work {
        UserIntent::ActiveWork {
            summary: active_work_labels.join(", "),
        }
    } else if is_human_active {
        UserIntent::HumanActive
    } else if !blockers.is_empty() {
        UserIntent::ActiveWork {
            summary: blockers[0].clone(),
        }
    } else {
        UserIntent::IdleReady
    };

    // Sound that comes out of the monitor stops when the monitor turns off.
    let defer_display_off_for_monitor_audio = video_on_screen
        || (config.protect_monitor_audio
            && metrics.media.monitor_speaker_active
            && media_playing
            && !state.playback_over);
    let someone_watches =
        is_meeting_live || is_recording || full_screen_in_use || metrics.pad_in_use;

    let stage1_display_off_allowed = mode == OperationalMode::SmartGuard
        && !is_human_active
        && !someone_watches
        && !defer_display_off_for_monitor_audio;
    let hold_os_wake_lock = mode == OperationalMode::BestPerformance
        || (mode == OperationalMode::SmartGuard && job_blocked);
    let hold_display_on = mode == OperationalMode::BestPerformance
        || (mode == OperationalMode::SmartGuard && (someone_watches || video_on_screen));

    // Critical Low Battery Override. Whoever is at the PC gets the warning of the system, and
    // must be able to wake it up and save something.
    let mut critical_battery_sleep = false;
    if metrics.on_battery && config.low_battery_auto_sleep_enabled && !is_human_active {
        if let Some(pct) = metrics.battery_pct {
            if pct <= config.low_battery_percent_threshold {
                critical_battery_sleep = true;
            }
        }
    }

    // Overall decision and countdown
    if job_blocked {
        state.job_since_epoch.get_or_insert(metrics.now_epoch_secs);
    } else if let Some(since) = state.job_since_epoch.take() {
        if metrics.now_epoch_secs.saturating_sub(since) >= SHORT_JOB_SECS && !state.sleep_when_free
        {
            state.countdown_secs = countdown_max;
        } else {
            // Carry on where it stopped, but always leave time to react.
            state.countdown_secs = state
                .countdown_secs
                .max(config.grace_period_secs.min(countdown_max));
        }
    }
    let would_have_slept = mode == OperationalMode::SmartGuard
        && job_blocked
        && metrics.idle_secs >= effective_idle_threshold;
    let mut trigger_sleep = false;
    let mut sleep_because = "";
    let all_conditions_pass;
    let blocker_banner_text;

    if critical_battery_sleep {
        all_conditions_pass = true;
        trigger_sleep = true;
        sleep_because = "The battery was almost empty";
        state.countdown_secs = 0;
        blocker_banner_text = format!(
            "Battery is almost empty ({}%, limit {}%). Sleeping to protect your work",
            metrics.battery_pct.unwrap_or(0),
            config.low_battery_percent_threshold
        );
    } else if mode == OperationalMode::BestPerformance {
        all_conditions_pass = false;
        state.countdown_secs = countdown_max;
        blocker_banner_text = OperationalMode::BestPerformance.status_note().to_string();
    } else if mode == OperationalMode::GuardOff {
        all_conditions_pass = false;
        state.countdown_secs = countdown_max;
        blocker_banner_text = OperationalMode::GuardOff.status_note().to_string();
    } else if blockers.is_empty() {
        all_conditions_pass = true;
        state.countdown_secs = state.countdown_secs.saturating_sub(elapsed);
        // The countdown and the idle time both start at the last input. If they disagree, the
        // user has been away for less time than they asked for.
        let too_early = config.cond1_idle_enabled
            && !state.unattended_wake_active
            && !state.sleep_when_free
            && metrics.idle_secs + 3 < effective_idle_threshold;
        if too_early {
            state.countdown_secs = state
                .countdown_secs
                .max(effective_idle_threshold - metrics.idle_secs);
        }
        blocker_banner_text = if state.unattended_wake_active {
            format!(
                "Woke up with nobody here. Sleeping again in {}",
                format_wait(state.countdown_secs as u64)
            )
        } else {
            format!(
                "Nothing is running. Sleeping in {}",
                format_wait(state.countdown_secs as u64)
            )
        };

        if state.countdown_secs == 0 {
            trigger_sleep = true;
            sleep_because = if state.unattended_wake_active {
                "The PC had woken up by itself and nobody came"
            } else if state.sleep_when_free {
                "The work was done and nobody was there"
            } else {
                crate::story::QUIET
            };
            state.countdown_secs = countdown_max;
            state.unattended_wake_active = false;
            state.sleep_when_free = false;
        }
    } else {
        all_conditions_pass = false;
        if !job_blocked {
            // Only the user is here, and the time since the last input already counts.
            state.countdown_secs = state.countdown_secs.saturating_sub(elapsed).max(1);
        }
        // Name the job rather than the user: that is the part that is worth knowing.
        let jobs: Vec<&String> = structured_blockers
            .iter()
            .zip(&blockers)
            .filter(|(b, _)| b.condition != 1)
            .map(|(_, text)| text)
            .collect();
        blocker_banner_text = match jobs.len() {
            0 => blockers[0].clone(),
            1 => jobs[0].clone(),
            n => format!("{} (+{} more)", jobs[0], n - 1),
        };
    }

    let prompt_answered = state
        .fade_answered
        .is_some_and(|t| metrics.now_epoch_secs.saturating_sub(t) < ANSWERED_SECS);

    let trigger_grace_banner = mode == OperationalMode::SmartGuard
        && all_conditions_pass
        && state.countdown_secs <= config.grace_period_secs
        && state.countdown_secs > 0;

    Decision {
        operational_mode: mode,
        intent,
        all_conditions_pass,
        blockers,
        structured_blockers,
        blocker_banner_text,
        countdown_secs: state.countdown_secs,
        countdown_max,
        limit_from,
        trigger_sleep,
        sleep_because,
        trigger_grace_banner,
        stage1_display_off_allowed,
        defer_display_off_for_monitor_audio,
        hold_os_wake_lock,
        hold_display_on,
        human_present: is_human_active,
        would_have_slept,
        best_performance_expired,
        log_monitor_off_duration,
        woke_from_sleep_reset,
        detected_wake_classification,
        media_prompt_active: state.fade_since.is_some() || prompt_answered,
        media_prompt_answered: prompt_answered,
        media_prompt_app: state.playback_app.clone(),
        media_prompt_title: metrics.media.smtc_title.clone(),
        sound_fade,
        media_left_secs,
        trigger_zombie_lease_alert,
        active_power_owners,
        suppressed_browser_request,
        suggested_thresholds,
        cond1_idle,
        cond2_agent_cpu,
        cond3_download,
        cond4_pc_cpu,
        cond5_pc_disk,
        cond6_pc_net,
        cond7_spike_filter,
        cond8_monitor_timeout,
        cond9_power_requests,
        cond11_mic_cam,
    }
}

struct PendingBlocker {
    condition: u8,
    name: String,
    who: String,
    value: String,
    ignore_target: Option<String>,
    ignore_kind: Option<String>,
    legacy_text: String,
}

impl PendingBlocker {
    fn new(
        condition: u8,
        name: &str,
        who: &str,
        value: &str,
        ignore_target: Option<String>,
        ignore_kind: Option<String>,
        legacy_text: String,
    ) -> Self {
        Self {
            condition,
            name: name.to_string(),
            who: who.to_string(),
            value: value.to_string(),
            ignore_target,
            ignore_kind,
            legacy_text,
        }
    }

    fn tracking_key(&self) -> String {
        format!("{}:{}:{}", self.condition, self.name, self.who)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::ProbeHealth;

    fn base_config() -> EvalConfig {
        EvalConfig::default()
    }

    fn passing_metrics(now: u64) -> Metrics {
        Metrics {
            idle_secs: 250,
            max_agent_cpu: 0.2,
            max_agent_proc: "None".to_string(),
            max_dl_kbps: 5.0,
            max_dl_proc: "None".to_string(),
            whole_pc_cpu: 4.0,
            whole_pc_disk_kbps: 40.0,
            whole_pc_net_kbps: 15.0,
            now_epoch_secs: now,
            local_hour: 12,
            ..Default::default()
        }
    }

    fn fresh_state(cfg: &EvalConfig, now: u64) -> EvaluationState {
        EvaluationState {
            countdown_secs: cfg.idle_threshold_secs,
            last_wall_clock_secs: now.saturating_sub(1),
            ..Default::default()
        }
    }

    /// T3: 1-second CPU spike to 50 % every 10 s -> no countdown reset.
    #[test]
    fn replay_t3_periodic_cpu_spike_no_countdown_reset() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        let mut prev_cd = st.countdown_secs;

        for t in 0..45 {
            let mut m = passing_metrics(1000 + t);
            m.whole_pc_cpu = if t % 10 == 5 { 55.0 } else { 4.0 };
            let d = evaluate(&cfg, &m, &mut st);
            assert!(
                d.countdown_secs < prev_cd || prev_cd == 0,
                "T3 failed: countdown reset or stalled at t={}, cd={} vs prev={}",
                t,
                d.countdown_secs,
                prev_cd
            );
            prev_cd = d.countdown_secs;
        }
    }

    /// T4: Defender 40 MB/s (filtered out as noise in metrics/attribution) -> no block;
    /// cargo at 14 MB/s sustained -> blocks and names cargo.
    #[test]
    fn replay_t4_disk_attribution_noise_vs_cargo() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);

        // Defender active on raw global disk, but attributed real disk is ~0 KB/s
        for t in 0..20 {
            let mut m = passing_metrics(1000 + t);
            m.whole_pc_disk_kbps = 40_960.0;
            m.attributed_disk_kbps = Some(100.0);
            m.top_disk_proc = "None".to_string();
            let d = evaluate(&cfg, &m, &mut st);
            assert!(d.cond5_pc_disk.is_passing, "T4 noise should not block");
        }

        // Now `cargo.exe` drives 14 MB/s sustained
        let mut blocked_msg = String::new();
        for t in 20..40 {
            let mut m = passing_metrics(1000 + t);
            m.whole_pc_disk_kbps = 15_000.0;
            m.attributed_disk_kbps = Some(14_336.0);
            m.top_disk_proc = "cargo.exe".to_string();
            m.top_disk_kbps = 14_336.0;
            let d = evaluate(&cfg, &m, &mut st);
            if !d.cond5_pc_disk.is_passing {
                blocked_msg = d.blocker_banner_text.clone();
            }
        }
        assert!(
            blocked_msg.contains("Cargo"),
            "T4 should block and name Cargo, got: {}",
            blocked_msg
        );
    }

    /// T5: 2 MB/s on loopback/virtual NIC only (default route network ~0) -> ignored.
    #[test]
    fn replay_t5_loopback_virtual_nic_ignored() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);

        for t in 0..25 {
            let mut m = passing_metrics(1000 + t);
            m.whole_pc_net_kbps = 2048.0; // e.g. localhost/Docker traffic
            m.default_route_net_kbps = Some(5.0); // default route internet NIC quiet
            let d = evaluate(&cfg, &m, &mut st);
            assert!(
                d.cond6_pc_net.is_passing,
                "T5 loopback/virtual traffic should be ignored"
            );
            assert!(d.all_conditions_pass);
        }
    }

    /// T6: Premiere holds mic with flat/ambient signal 4 min -> not blocking.
    #[test]
    fn replay_t6_premiere_ambient_mic_not_blocking() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);

        for t in 0..240 {
            let mut m = passing_metrics(1000 + t);
            m.mic_cam = MicCamSnapshot {
                health: ProbeHealth::Available,
                mic_held: true,
                cam_held: false,
                holder_app: "Adobe Premiere Pro.exe".to_string(),
                capture_peak: 0.004,
                capture_signal: MicSignalState::Ambient,
                ..Default::default()
            };
            let d = evaluate(&cfg, &m, &mut st);
            assert!(
                d.cond11_mic_cam.is_passing,
                "T6 Premiere ambient mic must not block"
            );
            assert!(d.all_conditions_pass);
        }
    }

    /// T7: Teams call, mic muted (Dead signal), render audio active -> blocks.
    #[test]
    fn replay_t7_teams_muted_call_with_render_audio_blocks() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        let mut m = passing_metrics(1000);
        m.mic_cam = MicCamSnapshot {
            health: ProbeHealth::Available,
            mic_held: true,
            cam_held: false,
            holder_app: "ms-teams.exe".to_string(),
            holder_render_audio_active: true,
            capture_peak: 0.0,
            capture_signal: MicSignalState::Dead,
        };
        let d = evaluate(&cfg, &m, &mut st);
        assert!(
            !d.cond11_mic_cam.is_passing,
            "T7 Teams call must block even when muted"
        );
        assert!(!d.all_conditions_pass);
        assert_eq!(d.intent.code(), "MeetingLive");
    }

    /// T11 & T12: Best Performance vs Guard Off.
    #[test]
    fn replay_t11_t12_operational_modes() {
        let mut cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        let m = passing_metrics(1000);

        // T11: Best Performance
        cfg.operational_mode = OperationalMode::BestPerformance;
        let d_bp = evaluate(&cfg, &m, &mut st);
        assert!(!d_bp.stage1_display_off_allowed);
        assert!(!d_bp.all_conditions_pass);
        assert!(d_bp.hold_os_wake_lock);
        assert_eq!(d_bp.intent.code(), "BestPerformance");

        // Turn off -> lock released
        cfg.operational_mode = OperationalMode::SmartGuard;
        let d_sg = evaluate(&cfg, &m, &mut st);
        assert!(!d_sg.hold_os_wake_lock);
        assert!(d_sg.all_conditions_pass);

        // T12: Guard Off
        cfg.operational_mode = OperationalMode::GuardOff;
        let d_off = evaluate(&cfg, &m, &mut st);
        assert_eq!(d_off.intent.code(), "GuardOff");
        assert!(!d_off.hold_os_wake_lock);
        assert!(!d_off.trigger_sleep);
    }

    /// T13: PID lease at zero CPU/IO 20 min -> alert at threshold; no expiry unless enabled.
    #[test]
    fn replay_t13_zombie_lease_alerts_without_unwanted_expiry() {
        let mut cfg = base_config();
        cfg.lease_idle_mins = 15;
        cfg.lease_auto_expire_enabled = false;
        let mut st = EvaluationState {
            countdown_secs: 180,
            last_wall_clock_secs: 999,
            agent_lease_until_epoch_secs: Some(5000),
            agent_lease_reason: "Frozen agent".to_string(),
            agent_lease_pid: Some(4242),
            ..Default::default()
        };

        let mut alerted = false;
        for min in 0..=20 {
            let mut m = passing_metrics(1000 + min * 60);
            m.lease_tree_cpu_pct = 0.0;
            m.lease_tree_disk_kbps = 0.0;
            st.last_wall_clock_secs = m.now_epoch_secs - 1;
            let d = evaluate(&cfg, &m, &mut st);
            if d.trigger_zombie_lease_alert.is_some() {
                alerted = true;
            }
            assert!(
                st.agent_lease_until_epoch_secs.is_some(),
                "Should NOT auto-expire when disabled"
            );
        }
        assert!(alerted, "T13 must trigger zombie lease alert at 15m");
    }

    /// T14: Wake by network at 3 a.m. (unattended, no user input) -> short unattended timer.
    #[test]
    fn replay_t14_unattended_network_wake_short_timer() {
        let mut cfg = base_config();
        cfg.idle_threshold_secs = 600; // 10 min normal
        cfg.unattended_wake_secs = 120; // 2 min unattended
        let mut st = EvaluationState {
            countdown_secs: 10,
            last_wall_clock_secs: 1000,
            ..Default::default()
        };

        // Jump 3 hours forward at 3 AM with UnattendedUnknown wake source
        let mut m = passing_metrics(1000 + 3 * 3600);
        m.idle_secs = 3 * 3600;
        m.wake_classification = Some(WakeClassification::UnattendedUnknown);
        let d = evaluate(&cfg, &m, &mut st);
        assert!(d.woke_from_sleep_reset);
        assert_eq!(
            d.countdown_max, 120,
            "T14 must use short 120s unattended timer"
        );
        assert_eq!(d.countdown_secs, 119);
    }

    /// From a real laptop: put to sleep by hand with 3 minutes set. On waking up 1 minute applied,
    /// the time asleep counted as "not touched", and the PC slept again in the same second.
    #[test]
    fn another_limit_after_waking_up_starts_from_the_beginning() {
        let mut cfg = base_config();
        cfg.idle_threshold_secs = 180;
        cfg.battery_idle_threshold_secs = 60;
        let mut st = fresh_state(&cfg, 1000);
        let mut m = passing_metrics(1000);
        m.idle_secs = 1;
        evaluate(&cfg, &m, &mut st);

        let mut m = passing_metrics(1063);
        m.on_battery = true;
        m.idle_secs = 63;
        m.wake_classification = Some(WakeClassification::UserInput);
        let d = evaluate(&cfg, &m, &mut st);
        assert!(!d.trigger_sleep);
        assert_eq!((d.countdown_max, d.countdown_secs), (60, 59));
        assert_eq!(d.limit_from, LimitFrom::Battery);
    }

    #[test]
    fn pulling_the_plug_leaves_time_to_react() {
        let mut cfg = base_config();
        cfg.idle_threshold_secs = 180;
        cfg.battery_idle_threshold_secs = 60;
        let mut st = fresh_state(&cfg, 1000);
        st.countdown_secs = 60;
        let mut m = passing_metrics(1000);
        m.idle_secs = 120;
        let d = evaluate(&cfg, &m, &mut st);
        assert_eq!(d.limit_from, LimitFrom::Profile);
        let mut m = passing_metrics(1001);
        m.idle_secs = 121;
        m.on_battery = true;
        let d = evaluate(&cfg, &m, &mut st);
        assert!(!d.trigger_sleep && d.trigger_grace_banner);
        assert!(
            d.countdown_secs >= cfg.grace_period_secs - 1,
            "{}",
            d.countdown_secs
        );
    }

    #[test]
    fn an_almost_empty_battery_lets_people_save_their_work() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        let mut m = passing_metrics(1000);
        m.on_battery = true;
        m.battery_pct = Some(9);
        m.idle_secs = 3;
        assert!(!evaluate(&cfg, &m, &mut st).trigger_sleep);
        m.now_epoch_secs += 1;
        m.idle_secs = 100;
        assert!(evaluate(&cfg, &m, &mut st).trigger_sleep);
    }

    #[test]
    fn time_asleep_is_not_time_away() {
        // Slept for 6 minutes, woken up 2 seconds ago with the power button
        assert_eq!(idle_since_wake(403, Some(1000), 1002), 2);
        assert_eq!(idle_since_wake(1, Some(1000), 1100), 1);
        assert_eq!(idle_since_wake(403, None, 1002), 403);
    }

    /// T15: Probe unavailable (NVML missing, no admin for powercfg) -> condition passes cleanly, badge shown.
    #[test]
    fn replay_t15_probe_unavailable_passes_with_badge() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        let mut m = passing_metrics(1000);
        m.power_requests.health = ProbeHealth::Unavailable("Requires Administrator".to_string());
        m.display_request_active = true;

        let d = evaluate(&cfg, &m, &mut st);
        assert!(
            d.cond9_power_requests.is_passing,
            "T15 unavailable powercfg probe must pass"
        );
        assert!(d.cond9_power_requests.probe_unavailable.is_some());
        assert!(d.all_conditions_pass);
    }

    /// T16: Windows GetProcessIoCounters inflated to 10.7 MB/s by non-disk IPC while real physical disk is ~184 KB/s.
    /// Must NOT block Cond 5 or Cond 7, and Stage 1 display-off must stay allowed.
    #[test]
    fn replay_t16_inflated_non_disk_ipc_passes_with_low_physical_disk() {
        let mut cfg = base_config();
        cfg.idle_threshold_secs = 15;
        cfg.pc_disk_threshold_kbps = 5000.0;
        let mut st = fresh_state(&cfg, 1000);

        for t in 0..30u64 {
            let mut m = passing_metrics(1000 + t);
            m.idle_secs = 60 + t as u32;
            m.raw_physical_disk_available = true;
            m.whole_pc_disk_kbps = 184.0; // real SSD physical activity
            m.attributed_disk_kbps = Some(10864.0); // inflated pipe/IPC logical counters
            m.top_disk_proc = "someproc.exe".to_string();
            m.top_disk_kbps = 2966.0;
            let d = evaluate(&cfg, &m, &mut st);
            assert!(d.cond5_pc_disk.is_passing, "T16 failed at t={}", t);
            assert!(d.cond7_spike_filter.is_passing);
            assert!(d.all_conditions_pass);
            assert!(d.stage1_display_off_allowed);
        }
    }

    /// T17: User idle for 2 minutes with silent browser open (no active SMTC/render audio, low physical disk) -> sleeps cleanly.
    #[test]
    fn replay_t17_browser_open_idle_2min_sleeps_cleanly() {
        let mut cfg = base_config();
        cfg.idle_threshold_secs = 15;
        let mut st = fresh_state(&cfg, 2000);
        let mut slept = false;

        for t in 0..20u64 {
            let mut m = passing_metrics(2000 + t);
            m.idle_secs = 120 + t as u32;
            m.raw_physical_disk_available = true;
            m.whole_pc_disk_kbps = 120.0;
            m.attributed_disk_kbps = Some(0.0); // browser IPC excluded
            m.default_route_net_kbps = Some(if t == 5 { 180.0 } else { 2.0 }); // small telemetry blip
            let d = evaluate(&cfg, &m, &mut st);
            assert!(d.stage1_display_off_allowed);
            if d.trigger_sleep {
                slept = true;
            }
        }
        assert!(
            slept,
            "T17 must trigger sleep when idle with silent browser"
        );
    }

    #[test]
    fn test_stage1_blocked_during_live_meeting() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        let mut m = passing_metrics(1000);
        m.mic_cam.mic_held = true;
        m.mic_cam.holder_app = "zoom.exe".to_string();
        m.mic_cam.capture_peak = 0.08;
        let d = evaluate(&cfg, &m, &mut st);
        assert!(matches!(d.intent, UserIntent::MeetingLive { .. }));
        assert!(!d.stage1_display_off_allowed);
    }

    #[test]
    fn test_video_media_blocks_sleep_and_defers_display_off() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        let mut m = passing_metrics(1000);
        m.idle_secs = 120;
        m.media = MediaSessionSnapshot {
            health: ProbeHealth::Available,
            render_active: true,
            render_peak: 0.25,
            browser_audio_active: true,
            render_app: "chrome.exe".to_string(),
            audible_apps: vec!["chrome.exe".to_string()],
            ..Default::default()
        };
        m.power_requests.owners = vec![PowerRequestOwner {
            category: "DISPLAY".to_string(),
            caller_type: "PROCESS".to_string(),
            name: "chrome.exe".to_string(),
        }];

        let d = evaluate(&cfg, &m, &mut st);
        assert!(
            !d.all_conditions_pass,
            "Active video/movie must block sleep"
        );
        assert!(
            !d.stage1_display_off_allowed,
            "Active video/movie must keep display ON"
        );
        assert!(
            d.hold_os_wake_lock,
            "Active video/movie must hold OS wake lock"
        );
        assert!(!d.trigger_sleep);
    }

    /// Runs one tick per second and says after how many seconds the PC would sleep.
    fn sleeps_after(
        cfg: &EvalConfig,
        secs: u64,
        mut change: impl FnMut(u64, &mut Metrics),
    ) -> Option<u64> {
        let mut st = fresh_state(cfg, 1000);
        for t in 0..secs {
            let mut m = passing_metrics(1000 + t);
            m.idle_secs = t as u32;
            change(t, &mut m);
            if evaluate(cfg, &m, &mut st).trigger_sleep {
                return Some(t);
            }
        }
        None
    }

    #[test]
    fn sleeps_at_the_chosen_time_and_not_twice_as_late() {
        let cfg = base_config();
        let at = sleeps_after(&cfg, 400, |_, _| {}).expect("must sleep");
        let wanted = cfg.idle_threshold_secs as u64;
        assert!((wanted..=wanted + 3).contains(&at), "slept after {}s", at);
    }

    #[test]
    fn a_running_job_keeps_the_pc_awake_but_not_the_screen() {
        let cfg = base_config();
        let mut st = fresh_state(&cfg, 1000);
        for t in 0..1200u64 {
            let mut m = passing_metrics(1000 + t);
            m.idle_secs = 300 + t as u32;
            m.reporting_agent = Some("Claude Code".to_string());
            let d = evaluate(&cfg, &m, &mut st);
            assert!(!d.trigger_sleep);
            assert!(d.hold_os_wake_lock && !d.hold_display_on);
            assert!(d.stage1_display_off_allowed);
        }
    }

    #[test]
    fn a_short_burst_only_pauses_the_countdown() {
        let cfg = base_config();
        let at = sleeps_after(&cfg, 600, |t, m| {
            if (60..80).contains(&t) {
                m.whole_pc_cpu = 95.0;
            }
        })
        .expect("must sleep");
        let wanted = cfg.idle_threshold_secs as u64;
        assert!(at < wanted + 60, "a 20 s burst delayed sleep until {}s", at);
    }

    #[test]
    fn a_silent_browser_that_forgot_its_request_does_not_count_forever() {
        let cfg = base_config();
        let at = sleeps_after(&cfg, 2400, |_, m| {
            m.power_requests.owners = vec![PowerRequestOwner {
                category: "DISPLAY".to_string(),
                caller_type: "PROCESS".to_string(),
                name: "msedge.exe".to_string(),
            }];
        })
        .expect("a stuck request must not keep the PC awake");
        assert!(
            at >= SILENT_SCREEN_SECS,
            "a silent video needs more than {}s",
            at
        );
    }
}
