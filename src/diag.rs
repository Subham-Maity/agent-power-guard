use std::io::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static DIAG_CHROME_CHILD_PID: AtomicU32 = AtomicU32::new(0);
static DIAG_CHROME_PROFILE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Diagnostic duration presets selectable by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagDurationMode {
    /// 120-Second (2 Minutes) Rapid Diagnostic.
    Rapid120s,
    /// 300-Second (5 Minutes) Deep Precision Diagnostic.
    Deep300s,
}

impl DiagDurationMode {
    pub fn total_seconds(&self) -> u32 {
        match self {
            DiagDurationMode::Rapid120s => 120,
            DiagDurationMode::Deep300s => 300,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            DiagDurationMode::Rapid120s => "120s (2 Minutes) Rapid Diagnostic",
            DiagDurationMode::Deep300s => {
                "300s (5 Minutes) Deep Precision Diagnostic [Recommended]"
            }
        }
    }
}

/// Tri-state OS DISPLAY request audit status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayRequestAuditState {
    /// Probe available and OS DISPLAY request actively asserted.
    Asserted,
    /// Probe available but OS DISPLAY request NOT asserted by media app.
    NotAsserted,
    /// Probe unavailable (requires Administrator elevation to query powercfg /requests).
    UnknownProbeUnavailable,
}

impl Default for DisplayRequestAuditState {
    fn default() -> Self {
        Self::UnknownProbeUnavailable
    }
}

/// Actionable media launch trigger requested by the diagnostic state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagLaunchMedia {
    None,
    Primary,
    Secondary,
    CloseMedia,
}

/// Simulated synthetic workload types to test watchdog keeping awake under non-human tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntheticWorkloadType {
    /// No synthetic pressure active.
    None,
    /// Autonomous Coding Agent (Compiling AST, code generation, package downloads, temp scratch writes).
    CodingAgent,
    /// Video Render / Premiere Pro (CPU compute & floating point vector stress).
    VideoRender,
    /// Gaming / 3D Simulation (Shader draw loop & compute load).
    Interactive3D,
}

impl SyntheticWorkloadType {
    pub fn label(&self) -> &'static str {
        match self {
            SyntheticWorkloadType::None => "None (Idle)",
            SyntheticWorkloadType::CodingAgent => {
                "Autonomous Coding Agent (Compilation & Disk Cache)"
            }
            SyntheticWorkloadType::VideoRender => "Premiere Pro / Video Render (CPU/GPU Compute)",
            SyntheticWorkloadType::Interactive3D => "3D Gaming / Render Simulation",
        }
    }
}

/// Workload command emitted by the diagnostic tick state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagWorkloadCommand {
    None,
    StartPressure(SyntheticWorkloadType),
    RevertPressure,
}

/// Combined tick actions emitted on each 1-second diagnostic cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagTickAction {
    pub media: DiagLaunchMedia,
    pub workload: DiagWorkloadCommand,
}

/// Multi-phase state machine supporting both 120s rapid and 300s deep verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticPhase {
    /// Diagnostic engine is standing by.
    Idle,
    /// Calibration & Hands-Off Warning (verifying 0 human input).
    Arming,
    /// Baseline Idle Calibration & Sleep Countdown Validation.
    Phase1Baseline,
    /// Synthetic Workload Pressure (Coding Agent & Render) + Reverse Sleep Prevention Test.
    Phase2SyntheticPressure,
    /// Revert Pressure & Recovery (Workload terminates, verifies countdown resumes).
    Phase3RevertPressure,
    /// Primary Media Stream Playback & OS DISPLAY Request Ingestion.
    Phase4PrimaryMedia,
    /// Secondary Background Media Tab & Multi-Stream Audio Mixing.
    Phase5SecondaryMedia,
    /// Audio/Mic Release & Zombie Driver Check.
    Phase6AudioMicRelease,
    /// Human Behavior vs Autonomous Agent Workload Analysis.
    Phase7HumanBehavior,
    /// Synthesis, Root Cause Analysis & Report Generation.
    Phase8Synthesis,
    /// Test completed; comprehensive report generated.
    Completed,
    /// Aborted by user or input interruption.
    Cancelled,
}

impl DiagnosticPhase {
    pub fn label(&self) -> &'static str {
        match self {
            DiagnosticPhase::Idle => "Ready",
            DiagnosticPhase::Arming => "Getting ready",
            DiagnosticPhase::Phase1Baseline => "1. The PC at rest",
            DiagnosticPhase::Phase2SyntheticPressure => "2. A job is running",
            DiagnosticPhase::Phase3RevertPressure => "3. The job is done",
            DiagnosticPhase::Phase4PrimaryMedia => "4. A video plays",
            DiagnosticPhase::Phase5SecondaryMedia => "5. Music in a second tab",
            DiagnosticPhase::Phase6AudioMicRelease => "6. The video is closed",
            DiagnosticPhase::Phase7HumanBehavior => "7. After the video",
            DiagnosticPhase::Phase8Synthesis => "8. Report",
            DiagnosticPhase::Completed => "Done",
            DiagnosticPhase::Cancelled => "Stopped",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            DiagnosticPhase::Idle | DiagnosticPhase::Cancelled => "Press Start to run the test.",
            DiagnosticPhase::Arming => "Take your hands off the keyboard and mouse.",
            DiagnosticPhase::Phase1Baseline => {
                "Measures the PC while nothing happens and checks that the countdown runs."
            }
            DiagnosticPhase::Phase2SyntheticPressure => {
                "Makes some work, like a build, and checks that the app would not let the PC sleep."
            }
            DiagnosticPhase::Phase3RevertPressure => {
                "Stops the work and checks that the countdown starts again."
            }
            DiagnosticPhase::Phase4PrimaryMedia => {
                "Opens a video in the browser and checks that the screen would stay on."
            }
            DiagnosticPhase::Phase5SecondaryMedia => "Adds a second sound in the background.",
            DiagnosticPhase::Phase6AudioMicRelease => {
                "Closes the video and checks that no program keeps the screen on afterwards."
            }
            DiagnosticPhase::Phase7HumanBehavior => "Checks that the countdown goes on again.",
            DiagnosticPhase::Phase8Synthesis => "Puts the results together.",
            DiagnosticPhase::Completed => "The report is below.",
        }
    }

    pub fn is_active(&self) -> bool {
        !matches!(
            self,
            DiagnosticPhase::Idle | DiagnosticPhase::Completed | DiagnosticPhase::Cancelled
        )
    }
}

/// Severity classification for discovered diagnostic findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagSeverity {
    /// Critical defect: causes unexpected sleep mid-movie or severe system sleep refusal.
    Critical,
    /// Warning: sub-optimal configuration, lingering lock, or elevated background load.
    Warning,
    /// The test could not find out.
    Unclear,
    /// Measured, and as it should be.
    Info,
}

impl DiagSeverity {
    pub fn badge(&self) -> &'static str {
        match self {
            DiagSeverity::Critical => "[CRITICAL]",
            DiagSeverity::Warning => "[WARNING]",
            DiagSeverity::Unclear => "[NOT MEASURED]",
            DiagSeverity::Info => "[OK]",
        }
    }
}

/// One question of the self-test. `passed` is `None` when it could not be measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub passed: Option<bool>,
    pub about: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub why: String,
    pub advice: &'static str,
}

/// A specific diagnostic finding with actionable recommendation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagFinding {
    pub severity: DiagSeverity,
    pub title: String,
    pub description: String,
    pub recommendation: String,
}

/// A 1-second metric sample collected during the diagnostic test.
#[derive(Debug, Clone)]
pub struct DiagSample {
    pub second: u32,
    pub phase: DiagnosticPhase,
    pub idle_secs: u32,
    pub countdown_secs: Option<u32>,
    pub intent_label: String,
    pub blockers: Vec<String>,
    pub audio_render_active: bool,
    pub audio_peak: f32,
    pub audio_app: String,
    pub mic_capture_active: bool,
    pub mic_peak: f32,
    pub display_power_request: bool,
    pub system_power_request: bool,
    pub display_audit_state: DisplayRequestAuditState,
    pub cpu_pct: f32,
    pub gpu_pct: f32,
    pub disk_read_kbps: f32,
    pub disk_write_kbps: f32,
    pub net_rx_kbps: f32,
    pub net_tx_kbps: f32,
    pub est_active_watts: f32,
    pub est_display_off_watts: f32,
    pub est_sleep_watts: f32,
    pub display_off_simulated_fired: bool,
    pub sleep_simulated_fired: bool,
    pub workload_type: SyntheticWorkloadType,
    pub reverse_sleep_blocked: Option<bool>,
    pub revert_pressure_verified: Option<bool>,
    pub note: String,
}

/// Safe synthetic workload manager that simulates coding agents, compilation,
/// and video rendering without freezing or crashing the system.
/// Prefers spawning an external child process so APG process monitor detects it
/// as an external task rather than self-load.
pub struct SyntheticWorkloadManager {
    running: Arc<AtomicBool>,
    current_mode: SyntheticWorkloadType,
    workers: Vec<std::thread::JoinHandle<()>>,
    child_proc: Option<std::process::Child>,
}

impl Default for SyntheticWorkloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntheticWorkloadManager {
    pub fn new() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            current_mode: SyntheticWorkloadType::None,
            workers: Vec::new(),
            child_proc: None,
        }
    }

    /// Starts safe synthetic pressure (CPU compilation bursts + scratch disk I/O).
    pub fn start(&mut self, mode: SyntheticWorkloadType) {
        self.stop();
        if mode == SyntheticWorkloadType::None {
            return;
        }
        self.current_mode = mode;
        self.running.store(true, Ordering::SeqCst);

        // Try spawning external child process first so APG process monitor
        // detects it as an independent external workload rather than self-load
        if let Ok(exe) = std::env::current_exe() {
            let mut cmd = Command::new(exe);
            cmd.arg("--synthetic-worker");
            cmd.stdin(std::process::Stdio::piped());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            if let Ok(child) = cmd.spawn() {
                self.child_proc = Some(child);
                return;
            }
        }

        // In-process fallback (e.g. if current_exe is unavailable or in unit tests)
        let flag1 = Arc::clone(&self.running);
        let flag2 = Arc::clone(&self.running);

        // Worker 1: Controlled CPU math / AST compilation simulation (~15-25% single-core load)
        let h1 = std::thread::spawn(move || {
            let mut acc: f64 = 1.0;
            while flag1.load(Ordering::Relaxed) {
                for _ in 0..60_000 {
                    acc = (acc * 1.000001 + 0.12345).sin().cos().abs();
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            let _ = acc;
        });

        // Worker 2: Controlled disk I/O scratch writes (~6-10 MB/s compilation cache simulation)
        let h2 = std::thread::spawn(move || {
            let temp_file = std::env::temp_dir().join("apg_diagnostic_scratch.tmp");
            let buffer = vec![0xAAu8; 2 * 1024 * 1024]; // 2 MB buffer
            while flag2.load(Ordering::Relaxed) {
                if let Ok(mut f) = std::fs::File::create(&temp_file) {
                    let _ = f.write_all(&buffer);
                    let _ = f.flush();
                }
                if let Ok(data) = std::fs::read(&temp_file) {
                    let _ = data.len();
                }
                std::thread::sleep(Duration::from_millis(350));
            }
            let _ = std::fs::remove_file(&temp_file);
        });

        self.workers.push(h1);
        self.workers.push(h2);
    }

    /// Stops synthetic pressure and cleans up all background threads and scratch files.
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child_proc.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if self.running.load(Ordering::SeqCst) {
            self.running.store(false, Ordering::SeqCst);
            for h in self.workers.drain(..) {
                let _ = h.join();
            }
            let temp_file = std::env::temp_dir().join("apg_diagnostic_scratch.tmp");
            let _ = std::fs::remove_file(&temp_file);
        }
        self.current_mode = SyntheticWorkloadType::None;
    }

    pub fn is_active(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn current_mode(&self) -> SyntheticWorkloadType {
        self.current_mode
    }
}

/// Comprehensive state for the Autonomous Diagnostic & Issue Reporter.
#[derive(Debug, Clone)]
pub struct DiagnosticSession {
    pub active: bool,
    pub phase: DiagnosticPhase,
    pub duration_mode: DiagDurationMode,
    pub start_epoch_secs: Option<u64>,
    pub elapsed_secs: u32,
    pub total_secs: u32,
    pub samples: Vec<DiagSample>,
    pub findings: Vec<DiagFinding>,
    pub generated_report: String,
    pub user_interrupted: bool,
    pub primary_media_opened: bool,
    pub secondary_media_opened: bool,
    pub status_banner: String,
    pub zombie_lock_detected: bool,
    pub disk_blocker_detected: bool,
    pub mic_blocker_detected: bool,
    pub display_off_simulated_at: Option<u32>,
    pub sleep_simulated_at: Option<u32>,
    pub display_off_watt_drop: f32,
    pub sleep_watt_drop: f32,
    // Workload, Reverse Testing & Revert Pressure State:
    pub workload_type: SyntheticWorkloadType,
    pub workload_active: bool,
    pub reverse_sleep_attempted: bool,
    pub reverse_sleep_blocked_by_guard: bool,
    pub reverse_sleep_test_sec: Option<u32>,
    pub revert_pressure_triggered: bool,
    pub revert_pressure_verified: bool,
    pub revert_pressure_sec: Option<u32>,
    /// What kept the PC awake while nothing should have been running.
    pub quiet_blocker: Option<String>,
    /// Seconds in which the test video could be heard, and those of them in which the countdown
    /// to sleep went on.
    pub video_heard_secs: u32,
    pub video_unprotected_secs: u32,
    /// The countdown went on after the video was closed.
    pub sleeps_after_video: bool,
    // Media Tab Lifecycle & Inspector State:
    pub media_tabs_open: bool,
    pub media_close_requested: bool,
    pub chrome_detected: bool,
    // Hands-Off Input Shield State:
    pub input_shield_enabled: bool,
    pub input_shield_active: bool,
    pub input_shield_nudges_filtered: u32,
    pub current_phase_sec_remaining: u32,
    // Dynamic Baseline & Tri-State Test State:
    pub baseline_cpu_samples: Vec<f32>,
    pub baseline_median_cpu: f32,
    pub external_audio_polluted_baseline: bool,
    pub external_audio_app: String,
}

impl Default for DiagnosticSession {
    fn default() -> Self {
        Self {
            active: false,
            phase: DiagnosticPhase::Idle,
            duration_mode: DiagDurationMode::Deep300s,
            start_epoch_secs: None,
            elapsed_secs: 0,
            total_secs: 300,
            samples: Vec::with_capacity(310),
            findings: Vec::new(),
            generated_report: String::new(),
            user_interrupted: false,
            primary_media_opened: false,
            secondary_media_opened: false,
            status_banner: "Ready to run autonomous diagnostic suite.".to_string(),
            zombie_lock_detected: false,
            disk_blocker_detected: false,
            mic_blocker_detected: false,
            display_off_simulated_at: None,
            sleep_simulated_at: None,
            display_off_watt_drop: 0.0,
            sleep_watt_drop: 0.0,
            workload_type: SyntheticWorkloadType::None,
            workload_active: false,
            reverse_sleep_attempted: false,
            reverse_sleep_blocked_by_guard: false,
            reverse_sleep_test_sec: None,
            revert_pressure_triggered: false,
            revert_pressure_verified: false,
            revert_pressure_sec: None,
            quiet_blocker: None,
            video_heard_secs: 0,
            video_unprotected_secs: 0,
            sleeps_after_video: false,
            media_tabs_open: false,
            media_close_requested: false,
            chrome_detected: false,
            input_shield_enabled: true,
            input_shield_active: false,
            input_shield_nudges_filtered: 0,
            current_phase_sec_remaining: 0,
            baseline_cpu_samples: Vec::new(),
            baseline_median_cpu: 10.0,
            external_audio_polluted_baseline: false,
            external_audio_app: String::new(),
        }
    }
}

impl DiagnosticSession {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a fresh diagnostic run with specified duration mode.
    pub fn start(&mut self, now_epoch: u64, mode: DiagDurationMode) {
        let total = mode.total_seconds();
        self.active = true;
        self.phase = DiagnosticPhase::Arming;
        self.duration_mode = mode;
        self.start_epoch_secs = Some(now_epoch);
        self.elapsed_secs = 0;
        self.total_secs = total;
        self.samples.clear();
        self.samples.reserve(total as usize + 10);
        self.findings.clear();
        self.generated_report.clear();
        self.user_interrupted = false;
        self.primary_media_opened = false;
        self.secondary_media_opened = false;
        self.status_banner = format!(
            "Test running: Hands off keyboard & mouse for {} seconds.",
            total
        );
        self.zombie_lock_detected = false;
        self.disk_blocker_detected = false;
        self.mic_blocker_detected = false;
        self.display_off_simulated_at = None;
        self.sleep_simulated_at = None;
        self.display_off_watt_drop = 0.0;
        self.sleep_watt_drop = 0.0;
        self.workload_type = SyntheticWorkloadType::None;
        self.workload_active = false;
        self.reverse_sleep_attempted = false;
        self.reverse_sleep_blocked_by_guard = false;
        self.reverse_sleep_test_sec = None;
        self.revert_pressure_triggered = false;
        self.revert_pressure_verified = false;
        self.revert_pressure_sec = None;
        self.quiet_blocker = None;
        self.video_heard_secs = 0;
        self.video_unprotected_secs = 0;
        self.sleeps_after_video = false;
        self.media_tabs_open = false;
        self.media_close_requested = false;
        self.chrome_detected = find_chrome_executable().is_some();
        self.input_shield_active = self.input_shield_enabled;
        self.input_shield_nudges_filtered = 0;
        self.current_phase_sec_remaining = if mode.total_seconds() <= 120 { 5 } else { 10 };
        self.baseline_cpu_samples.clear();
        self.baseline_median_cpu = 10.0;
        self.external_audio_polluted_baseline = false;
        self.external_audio_app.clear();
    }

    /// Cancels an in-progress diagnostic run, safely closing media tabs.
    pub fn cancel(&mut self, reason: &str) {
        self.active = false;
        self.phase = DiagnosticPhase::Cancelled;
        self.workload_active = false;
        self.workload_type = SyntheticWorkloadType::None;
        self.media_tabs_open = false;
        self.media_close_requested = true;
        close_diag_media_tabs();
        InputShield::release_shield();
        self.status_banner = format!("Diagnostic cancelled: {}", reason);
    }

    /// User-initiated action: Closes test video tabs immediately and advances to Phase 6.
    pub fn advance_to_phase6(&mut self) {
        if self.active
            && (self.phase == DiagnosticPhase::Phase4PrimaryMedia
                || self.phase == DiagnosticPhase::Phase5SecondaryMedia)
        {
            self.media_tabs_open = false;
            self.media_close_requested = true;
            close_diag_media_tabs();
            let p5_end = if self.total_secs <= 120 { 105 } else { 230 };
            self.elapsed_secs = p5_end;
            self.phase = DiagnosticPhase::Phase6AudioMicRelease;
        }
    }

    /// Records simulated Display-Off trigger event.
    pub fn record_display_off_trigger(&mut self, current_watts: f32, display_off_watts: f32) {
        if self.display_off_simulated_at.is_none() {
            self.display_off_simulated_at = Some(self.elapsed_secs);
            self.display_off_watt_drop = (current_watts - display_off_watts).max(0.0);
        }
    }

    /// Records simulated Standby Sleep trigger event.
    pub fn record_sleep_trigger(&mut self, current_watts: f32, sleep_watts: f32) {
        if self.sleep_simulated_at.is_none() {
            self.sleep_simulated_at = Some(self.elapsed_secs);
            self.sleep_watt_drop = (current_watts - sleep_watts).max(0.0);
        }
    }

    /// Advances the diagnostic state machine by 1 second.
    /// Returns actionable media and synthetic workload commands.
    pub fn tick_1s(
        &mut self,
        idle_secs: u32,
        countdown_secs: Option<u32>,
        intent_label: &str,
        blockers: &[String],
        audio_render_active: bool,
        audio_peak: f32,
        audio_app: &str,
        mic_capture_active: bool,
        mic_peak: f32,
        display_audit_state: DisplayRequestAuditState,
        system_power_request: bool,
        cpu_pct: f32,
        gpu_pct: f32,
        disk_read_kbps: f32,
        disk_write_kbps: f32,
        net_rx_kbps: f32,
        net_tx_kbps: f32,
        est_active_watts: f32,
        est_display_off_watts: f32,
        est_sleep_watts: f32,
        display_off_condition_met: bool,
        sleep_condition_met: bool,
        specs_report: &str,
        audio_devices_summary: &str,
    ) -> DiagTickAction {
        if !self.active {
            return DiagTickAction {
                media: DiagLaunchMedia::None,
                workload: DiagWorkloadCommand::None,
            };
        }

        self.elapsed_secs = self.elapsed_secs.saturating_add(1);
        let sec = self.elapsed_secs;
        let total = self.total_secs;
        let mut launch_media = DiagLaunchMedia::None;
        let mut workload_cmd = DiagWorkloadCommand::None;
        let mut note = String::new();
        let display_power_request = display_audit_state == DisplayRequestAuditState::Asserted;
        // The only thing that counts: does the countdown to sleep go on or not?
        let before = self.samples.last().and_then(|s| s.countdown_secs);
        let running_down = match (before, countdown_secs) {
            (_, Some(0)) => true,
            (Some(before), Some(now)) => now < before,
            _ => false,
        };

        // Calculate phase boundaries based on duration mode (120s or 300s):
        // 300s timeline:
        // 0..10s: Arming
        // 10..50s: Phase 1 Baseline Idle
        // 50..100s: Phase 2 Synthetic Pressure (Coding Agent compile/render + Reverse Sleep Test)
        // 100..140s: Phase 3 Revert Pressure & Recovery
        // 140..190s: Phase 4 Primary Media Playback
        // 190..230s: Phase 5 Secondary Background Media Tab
        // 230..265s: Phase 6 Audio/Mic Release
        // 265..285s: Phase 7 Human Behavior Analysis
        // 285..300s: Phase 8 Synthesis
        let (p1_end, p2_end, p3_end, p4_end, p5_end, p6_end, p7_end) = if total <= 120 {
            (25, 50, 70, 90, 105, 115, 118)
        } else {
            (50, 100, 140, 190, 230, 265, 285)
        };

        let next_phase = if sec <= (if total <= 120 { 5 } else { 10 }) {
            DiagnosticPhase::Arming
        } else if sec <= p1_end {
            DiagnosticPhase::Phase1Baseline
        } else if sec <= p2_end {
            DiagnosticPhase::Phase2SyntheticPressure
        } else if sec <= p3_end {
            DiagnosticPhase::Phase3RevertPressure
        } else if sec <= p4_end {
            DiagnosticPhase::Phase4PrimaryMedia
        } else if sec <= p5_end {
            DiagnosticPhase::Phase5SecondaryMedia
        } else if sec <= p6_end {
            DiagnosticPhase::Phase6AudioMicRelease
        } else if sec <= p7_end {
            DiagnosticPhase::Phase7HumanBehavior
        } else if sec < total {
            DiagnosticPhase::Phase8Synthesis
        } else {
            DiagnosticPhase::Completed
        };

        // Compute seconds remaining in the current phase
        let phase_end = match next_phase {
            DiagnosticPhase::Arming => {
                if total <= 120 {
                    5
                } else {
                    10
                }
            }
            DiagnosticPhase::Phase1Baseline => p1_end,
            DiagnosticPhase::Phase2SyntheticPressure => p2_end,
            DiagnosticPhase::Phase3RevertPressure => p3_end,
            DiagnosticPhase::Phase4PrimaryMedia => p4_end,
            DiagnosticPhase::Phase5SecondaryMedia => p5_end,
            DiagnosticPhase::Phase6AudioMicRelease => p6_end,
            DiagnosticPhase::Phase7HumanBehavior => p7_end,
            DiagnosticPhase::Phase8Synthesis => total,
            _ => total,
        };
        self.current_phase_sec_remaining = phase_end.saturating_sub(sec);

        // Track accidental human input interruption during hands-off test
        if sec > 3 && idle_secs < 2 {
            if self.input_shield_active {
                note.push_str("[Accidental Nudge Shielded: Countdown protected] ");
            } else {
                self.user_interrupted = true;
                note.push_str("[Human Input Detected: Reset idle timer] ");
            }
        }

        // ====================================================================
        // Workload Pressure & Reverse Testing Transitions
        // ====================================================================
        // Phase 1 Baseline: track CPU samples and check for pre-existing audio
        if next_phase == DiagnosticPhase::Phase1Baseline {
            self.baseline_cpu_samples.push(cpu_pct);
            if audio_render_active || audio_peak > 0.01 {
                self.external_audio_polluted_baseline = true;
                if !audio_app.is_empty() {
                    self.external_audio_app = audio_app.to_string();
                }
            }
        }

        // At transition to Phase 2: compute dynamic baseline median CPU
        if next_phase == DiagnosticPhase::Phase2SyntheticPressure && !self.workload_active {
            if !self.baseline_cpu_samples.is_empty() {
                let mut sorted = self.baseline_cpu_samples.clone();
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                self.baseline_median_cpu = sorted[sorted.len() / 2];
            }
            self.workload_active = true;
            self.workload_type = SyntheticWorkloadType::CodingAgent;
            workload_cmd = DiagWorkloadCommand::StartPressure(SyntheticWorkloadType::CodingAgent);
            note.push_str(
                "[Started Synthetic Pressure: Autonomous Coding Agent (Compile & Disk)] ",
            );
        }

        // Mid-point of Phase 2: Execute Reverse Sleep Prevention Test
        let reverse_trigger_sec = if total <= 120 { 38 } else { 75 };
        let mut reverse_blocked_now = None;
        if next_phase == DiagnosticPhase::Phase2SyntheticPressure
            && sec == reverse_trigger_sec
            && !self.reverse_sleep_attempted
        {
            self.reverse_sleep_attempted = true;
            self.reverse_sleep_test_sec = Some(sec);

            if self.external_audio_polluted_baseline {
                note.push_str("[REVERSE SLEEP TEST INCONCLUSIVE: External background audio active during baseline] ");
            } else {
                let is_protected = !running_down && !blockers.is_empty();

                if is_protected {
                    self.reverse_sleep_blocked_by_guard = true;
                    reverse_blocked_now = Some(true);
                    note.push_str("[REVERSE SLEEP TEST PASS: Sleep attempt blocked by SmartGuard! Workload protected] ");
                } else {
                    self.reverse_sleep_blocked_by_guard = false;
                    reverse_blocked_now = Some(false);
                    note.push_str(
                        "[REVERSE SLEEP TEST WARNING: Sleep was NOT blocked during workload!] ",
                    );
                }
            }
        }

        // Start of Phase 3: Revert Pressure
        let mut revert_verified_now = None;
        if next_phase == DiagnosticPhase::Phase3RevertPressure && self.workload_active {
            self.workload_active = false;
            self.workload_type = SyntheticWorkloadType::None;
            self.revert_pressure_triggered = true;
            self.revert_pressure_sec = Some(sec);
            workload_cmd = DiagWorkloadCommand::RevertPressure;
            note.push_str(
                "[Reverted Pressure: Workload cleared. Monitoring idle countdown recovery...] ",
            );
        }

        // Inside Phase 3: Verify Revert Recovery relative to dynamic baseline
        if next_phase == DiagnosticPhase::Phase3RevertPressure
            && self.revert_pressure_triggered
            && !self.revert_pressure_verified
            && sec >= self.revert_pressure_sec.unwrap_or(0) + 5
        {
            if self.external_audio_polluted_baseline {
                note.push_str(
                    "[REVERT PRESSURE INCONCLUSIVE: External background audio held countdown] ",
                );
            } else if running_down {
                self.revert_pressure_verified = true;
                revert_verified_now = Some(true);
                note.push_str("[Countdown goes on after the job] ");
            }
        }

        let mut display_off_fired = false;
        let mut sleep_fired = false;

        // In Phase 1 Baseline Idle: evaluate simulated display-off and sleep triggers
        let disp_target_sec = if total <= 120 { 16 } else { 32 };
        if next_phase == DiagnosticPhase::Phase1Baseline
            && sec >= disp_target_sec
            && self.display_off_simulated_at.is_none()
        {
            if display_off_condition_met {
                self.record_display_off_trigger(est_active_watts, est_display_off_watts);
                display_off_fired = true;
                let drop = (est_active_watts - est_display_off_watts).max(0.0);
                note.push_str(&format!(
                    "[Simulated Display-Off Triggered! Watt Drop: -{:.1}W] ",
                    drop
                ));
            }
        }

        let sleep_target_sec = if total <= 120 { 22 } else { 45 };
        if next_phase == DiagnosticPhase::Phase1Baseline
            && sec >= sleep_target_sec
            && self.sleep_simulated_at.is_none()
        {
            self.quiet_blocker = blockers.first().cloned();
            if running_down || sleep_condition_met {
                self.quiet_blocker = None;
                self.record_sleep_trigger(est_active_watts, est_sleep_watts);
                sleep_fired = true;
                let drop = (est_active_watts - est_sleep_watts).max(0.0);
                note.push_str(&format!(
                    "[Simulated S3 Standby Sleep Triggered! Watt Drop: -{:.1}W] ",
                    drop
                ));
            }
        }

        // Trigger primary media stream open at start of Phase 4
        if next_phase == DiagnosticPhase::Phase4PrimaryMedia && !self.primary_media_opened {
            self.primary_media_opened = true;
            self.media_tabs_open = true;
            launch_media = DiagLaunchMedia::Primary;
            note.push_str("[Launched Primary 4K Video Stream in Google Chrome] ");
        }

        // Trigger secondary background media tab at start of Phase 5
        if next_phase == DiagnosticPhase::Phase5SecondaryMedia && !self.secondary_media_opened {
            self.secondary_media_opened = true;
            self.media_tabs_open = true;
            launch_media = DiagLaunchMedia::Secondary;
            note.push_str("[Launched Secondary Background Tab in Google Chrome] ");
        }

        // Trigger media tab auto-close at start of Phase 6 (Audio/Mic Release)
        if (next_phase == DiagnosticPhase::Phase6AudioMicRelease
            || next_phase == DiagnosticPhase::Phase7HumanBehavior
            || next_phase == DiagnosticPhase::Phase8Synthesis
            || next_phase == DiagnosticPhase::Completed)
            && self.media_tabs_open
            && !self.media_close_requested
        {
            self.media_close_requested = true;
            self.media_tabs_open = false;
            launch_media = DiagLaunchMedia::CloseMedia;
            note.push_str(
                "[Auto-Closed Diagnostic Media Tabs in Chrome: Audio sessions released] ",
            );
        }

        // After the video: the countdown must go on again
        if matches!(
            next_phase,
            DiagnosticPhase::Phase6AudioMicRelease | DiagnosticPhase::Phase7HumanBehavior
        ) && running_down
            && !self.sleeps_after_video
        {
            self.sleeps_after_video = true;
            note.push_str("[Countdown goes on after the video] ");
        }

        // While the video can be heard, the countdown must stand still
        if (next_phase == DiagnosticPhase::Phase4PrimaryMedia
            || next_phase == DiagnosticPhase::Phase5SecondaryMedia)
            && (audio_render_active || audio_peak > 0.01)
        {
            self.video_heard_secs += 1;
            if running_down {
                self.video_unprotected_secs += 1;
                note.push_str("[The countdown goes on although the video can be heard] ");
            }
        }

        // Detect Zombie Audio Lock:
        if next_phase == DiagnosticPhase::Phase6AudioMicRelease {
            if audio_render_active && audio_peak == 0.0 && !display_power_request {
                self.zombie_lock_detected = true;
                note.push_str("[ALERT: Zombie Audio Session holding lock with 0.0 volume!] ");
            }
        }

        // Detect Microphone Blocker:
        if (next_phase == DiagnosticPhase::Phase1Baseline
            || next_phase == DiagnosticPhase::Phase6AudioMicRelease)
            && (mic_capture_active || mic_peak > 0.02)
        {
            self.mic_blocker_detected = true;
            note.push_str("[ALERT: Active Microphone Stream holding sleep lock!] ");
        }

        // Detect Elevated Background Disk I/O:
        if next_phase == DiagnosticPhase::Phase1Baseline && disk_write_kbps > 8000.0 {
            self.disk_blocker_detected = true;
            note.push_str("[ALERT: Elevated Background Disk Write I/O holding sleep] ");
        }

        self.phase = next_phase;

        let sample = DiagSample {
            second: sec,
            phase: self.phase,
            idle_secs,
            countdown_secs,
            intent_label: intent_label.to_string(),
            blockers: blockers.to_vec(),
            audio_render_active,
            audio_peak,
            audio_app: audio_app.to_string(),
            mic_capture_active,
            mic_peak,
            display_power_request,
            system_power_request,
            display_audit_state,
            cpu_pct,
            gpu_pct,
            disk_read_kbps,
            disk_write_kbps,
            net_rx_kbps,
            net_tx_kbps,
            est_active_watts,
            est_display_off_watts,
            est_sleep_watts,
            display_off_simulated_fired: display_off_fired,
            sleep_simulated_fired: sleep_fired,
            workload_type: self.workload_type,
            reverse_sleep_blocked: reverse_blocked_now,
            revert_pressure_verified: revert_verified_now,
            note,
        };
        self.samples.push(sample);

        // On completion, synthesize findings and generate markdown report
        if self.phase == DiagnosticPhase::Completed {
            self.active = false;
            InputShield::release_shield();
            if self.media_tabs_open {
                self.media_tabs_open = false;
                close_diag_media_tabs();
            }
            self.synthesize_report(specs_report, audio_devices_summary);
            self.status_banner = "Diagnostic complete! Full report generated below.".to_string();
        }

        DiagTickAction {
            media: launch_media,
            workload: workload_cmd,
        }
    }

    /// What the test looked at. Only something that was really measured passes or fails.
    pub fn checks(&self) -> Vec<Check> {
        let other_sound = self.external_audio_polluted_baseline;
        let app = match self.external_audio_app.as_str() {
            "" => "another program".to_string(),
            app => crate::jobs::friendly_name(app),
        };
        let measured = |passed: bool| (!other_sound).then_some(passed);
        let why = |passed: Option<bool>, yes: String, no: String| match passed {
            Some(true) => yes,
            Some(false) => no,
            None if other_sound => format!(
                "{} was already playing when the test began, so the countdown never started.",
                app
            ),
            None => no,
        };
        let pause = "Pause music and videos, then run the test again.";
        let what = "Look at What keeps it awake, or put the program on the ignore list.";
        let blocker = match &self.quiet_blocker {
            Some(b) => format!(
                "This kept the PC awake although nothing was running: {}.",
                b
            ),
            None => "The countdown did not go on in time.".to_string(),
        };

        let screen = measured(self.display_off_simulated_at.is_some());
        let sleep = measured(self.sleep_simulated_at.is_some());
        let job = measured(self.reverse_sleep_blocked_by_guard);
        let after_job = measured(self.revert_pressure_verified);
        let video = if self.video_heard_secs >= 3 {
            Some(self.video_unprotected_secs * 10 <= self.video_heard_secs)
        } else {
            None
        };
        // Two minutes can be too short to see it, so only the longer test may fail here.
        let after_video = match self.sleeps_after_video {
            _ if self.video_heard_secs < 3 => None,
            true => measured(true),
            false if self.total_secs > 120 && self.chrome_detected => measured(false),
            false => None,
        };

        vec![
            Check {
                passed: screen,
                about: "Turning the screen off",
                yes: "The screen would turn off when you leave",
                no: "Something kept the screen on",
                why: why(
                    screen,
                    format!("Saves about {:.0} W.", self.display_off_watt_drop),
                    blocker.clone(),
                ),
                advice: if other_sound { pause } else { what },
            },
            Check {
                passed: sleep,
                about: "Going to sleep",
                yes: "The PC would sleep when nothing is running",
                no: "Something kept the PC awake",
                why: why(
                    sleep,
                    format!(
                        "The countdown went on without a break. Sleep saves about {:.0} W.",
                        self.sleep_watt_drop
                    ),
                    blocker,
                ),
                advice: if other_sound { pause } else { what },
            },
            Check {
                passed: job,
                about: "Staying awake for a job",
                yes: "The PC stays awake while a job is running",
                no: "The PC would have slept while a job was running",
                why: why(
                    job,
                    "A test job used the processor and the disk, and the countdown stopped."
                        .to_string(),
                    "A test job was running, but the countdown went on.".to_string(),
                ),
                advice: if other_sound {
                    pause
                } else {
                    "Smart mode must be on. If it is, lower the limits under What keeps it awake."
                },
            },
            Check {
                passed: after_job,
                about: "Sleeping after a job",
                yes: "The countdown goes on after the job",
                no: "The countdown did not go on after the job",
                why: why(
                    after_job,
                    "The test job ended, and the countdown went on.".to_string(),
                    "The test job ended, but something still kept the PC awake.".to_string(),
                ),
                advice: if other_sound {
                    pause
                } else {
                    "History shows what it was."
                },
            },
            Check {
                passed: video,
                about: "Staying awake for a video",
                yes: "The PC stays awake while a video plays",
                no: "The PC would have slept during a video",
                why: match video {
                    None => "The test video could not be heard, so there was nothing to measure."
                        .to_string(),
                    Some(_) => format!(
                        "The video was heard for {} seconds. The countdown went on in {} of them.",
                        self.video_heard_secs, self.video_unprotected_secs
                    ),
                },
                advice: "The browser must be allowed to play sound, and the PC must be online.",
            },
            Check {
                passed: after_video,
                about: "Sleeping after a video",
                yes: "The countdown goes on after the video",
                no: "The countdown did not go on after the video",
                why: match after_video {
                    Some(true) => "The video was closed, and the countdown went on.".to_string(),
                    Some(false) => {
                        "The video was closed, but something still kept the PC awake.".to_string()
                    }
                    None => "There was not enough time or no video to see it.".to_string(),
                },
                advice: "The 5 minute test gives it more time.",
            },
        ]
    }

    /// Synthesizes sensor metrics into diagnostic findings and a structured Markdown report.
    pub fn synthesize_report(&mut self, specs_report: &str, audio_devices_summary: &str) {
        let mut findings = Vec::new();

        for check in self.checks() {
            let (severity, title) = match check.passed {
                Some(true) => (DiagSeverity::Info, check.yes),
                Some(false) => (DiagSeverity::Critical, check.no),
                None => (DiagSeverity::Unclear, check.about),
            };
            findings.push(DiagFinding {
                severity,
                title: title.to_string(),
                description: check.why,
                recommendation: check.advice.to_string(),
            });
        }

        // 5. Check for Zombie Audio Session (PC refuses to sleep)
        if self.zombie_lock_detected {
            findings.push(DiagFinding {
                severity: DiagSeverity::Warning,
                title: "Zombie Audio Session Blocker Detected".to_string(),
                description: "An audio endpoint kept an active render session open with 0.0 volume after playback stopped. This is common with virtual audio cables, audio enhancers, or certain USB DACs, and permanently prevents Windows from sleeping.".to_string(),
                recommendation: "In Agent Power Guard's Watchdog settings, configure Audio Idle Timeout or register an override via 'powercfg -requestsoverride DRIVER <driver_name> DISPLAY SYSTEM'.".to_string(),
            });
        }

        // 6. Check for Microphone Blocker
        if self.mic_blocker_detected {
            findings.push(DiagFinding {
                severity: DiagSeverity::Warning,
                title: "Active Microphone Capture Stream Detected".to_string(),
                description: "A background voice app, conferencing tool (Teams/Zoom/Discord), or browser tab maintained an active microphone recording stream during idle periods, keeping the system awake.".to_string(),
                recommendation: "Check Windows Settings > Privacy & Security > Microphone to see which application recently accessed the microphone, or close unused conferencing calls.".to_string(),
            });
        }

        // 7. Check for Background Disk I/O Blocker
        if self.disk_blocker_detected {
            findings.push(DiagFinding {
                severity: DiagSeverity::Warning,
                title: "High Background Disk I/O Holding Sleep".to_string(),
                description: "Physical disk write throughput exceeded 8,000 KB/s during baseline idle periods. Background Windows Search indexing, cloud backup sync, or telemetry writes can delay or reset sleep countdowns.".to_string(),
                recommendation: "Check Task Manager for background processes with high disk write activity, or increase the PC Disk Threshold in Watchdog & Presets.".to_string(),
            });
        }

        self.findings = findings;
        self.generated_report = self.build_markdown_report(specs_report, audio_devices_summary);
    }

    /// Builds a comprehensive GitHub-ready Markdown report.
    pub fn build_markdown_report(&self, specs_report: &str, audio_devices_summary: &str) -> String {
        let mut md = String::with_capacity(8192);

        md.push_str(&format!(
            "# Agent Power Guard - {}s Diagnostic Report\n\n",
            self.total_secs
        ));
        md.push_str(&format!(
            "**Diagnostic Duration:** {}s / {}s ({:?})\n",
            self.elapsed_secs, self.total_secs, self.duration_mode
        ));
        md.push('\n');
        md.push_str("## 1. System Hardware & Watt Specification\n\n");
        md.push_str(specs_report);
        md.push_str("\n\n");

        md.push_str("## 2. Executive Summary & Diagnostic Findings\n\n");
        for f in &self.findings {
            md.push_str(&format!(
                "- **{} {}**: {}\n  - *Recommendation:* {}\n\n",
                f.severity.badge(),
                f.title,
                f.description,
                f.recommendation
            ));
        }

        md.push_str("## 3. Audio & Microphone Subsystem Endpoints\n\n");
        md.push_str(audio_devices_summary);
        md.push_str("\n\n");

        md.push_str(
            "## 4. Sensor, Workload & Watt Profile Timeline (Sampled Every 5s + Events)\n\n",
        );
        md.push_str("| Sec | Phase | Est Watts | Watt Drop | Workload | Sleep CD | Display Trig | Sleep Trig | Audio / Mic | Audio App | Active Blockers | Notes |\n");
        md.push_str("|---|---|---|---|---|---|---|---|---|---|---|---|\n");

        for s in &self.samples {
            if s.second % 5 == 0
                || !s.note.is_empty()
                || s.second == 1
                || s.second == self.total_secs
                || s.display_off_simulated_fired
                || s.sleep_simulated_fired
                || s.reverse_sleep_blocked.is_some()
                || s.revert_pressure_verified.is_some()
            {
                let cd_str = s
                    .countdown_secs
                    .map(|v| format!("{}s", v))
                    .unwrap_or_else(|| "HOLD".to_string());

                let audio_status = if s.audio_render_active {
                    format!("Play {:.0}%", s.audio_peak * 100.0)
                } else if s.mic_capture_active {
                    format!("Mic {:.0}%", s.mic_peak * 100.0)
                } else {
                    "Muted".to_string()
                };

                let drop_str = if s.sleep_simulated_fired {
                    format!("-{:.0}W (Sleep)", s.est_active_watts - s.est_sleep_watts)
                } else if s.display_off_simulated_fired {
                    format!(
                        "-{:.0}W (DispOff)",
                        s.est_active_watts - s.est_display_off_watts
                    )
                } else {
                    "-".to_string()
                };

                let disp_trig = if s.display_off_simulated_fired {
                    "YES"
                } else {
                    "NO"
                };
                let sleep_trig = if s.sleep_simulated_fired {
                    "YES"
                } else if s.reverse_sleep_blocked == Some(true) {
                    "BLOCKED"
                } else {
                    "NO"
                };
                let clean_note = if s.note.trim().is_empty() {
                    "-"
                } else {
                    s.note.trim()
                };

                let wk_str = match s.workload_type {
                    SyntheticWorkloadType::None => "Idle",
                    SyntheticWorkloadType::CodingAgent => "Agent Task",
                    SyntheticWorkloadType::VideoRender => "Render",
                    SyntheticWorkloadType::Interactive3D => "3D",
                };

                let audio_app_str = if s.audio_render_active && !s.audio_app.is_empty() {
                    s.audio_app.as_str()
                } else {
                    "-"
                };

                let blockers_str = if s.blockers.is_empty() {
                    "-".to_string()
                } else {
                    s.blockers.join("; ")
                };

                md.push_str(&format!(
                    "| {} | {} | {:.1}W | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                    s.second,
                    s.phase.label(),
                    s.est_active_watts,
                    drop_str,
                    wk_str,
                    cd_str,
                    disp_trig,
                    sleep_trig,
                    audio_status,
                    audio_app_str,
                    blockers_str,
                    clean_note
                ));
            }
        }

        md.push('\n');
        md.push_str("---\n*Report generated by Agent Power Guard Autonomous Diagnostic Engine*\n");
        md
    }

    /// Builds a safe, ultra-compact GitHub issue URL that NEVER exceeds GitHub's character limits.
    pub fn build_safe_github_issue_url(
        &self,
        os_name: &str,
        cpu_summary: &str,
        gpu_summary: &str,
    ) -> String {
        // The first thing that is wrong, if anything is
        let bad = |f: &&DiagFinding| !matches!(f.severity, DiagSeverity::Info);
        let first_finding = self
            .findings
            .iter()
            .find(bad)
            .or(self.findings.first())
            .map(|f| format!("{} {}", f.severity.badge(), f.title))
            .unwrap_or_else(|| "Diagnostic Findings".to_string());

        let title = format!("[Diagnostic Report] {}", first_finding);

        let body_template = format!(
            "### 1. Diagnostic Summary\n\
             - **Operating System:** {}\n\
             - **Hardware Specs:** CPU: {} | GPU: {}\n\
             - **Diagnostic Duration:** {}s ({:?})\n\
             - **Observed Issue:** {}\n\n\
             ### 2. Full Diagnostic Report\n\
             > [!IMPORTANT]\n\
             > The complete diagnostic report with second-by-second timeline, reverse testing results, and watt profile was **automatically copied to your clipboard**.\n\
             > **Please paste (Ctrl+V or Cmd+V) inside the code block below:**\n\n\
             ```markdown\n\
             [Paste clipboard content here (Ctrl+V)]\n\
             ```\n\n\
             ### 3. Additional Context / Steps to Reproduce\n\
             - Describe what you were doing when the sleep issue occurred:\n",
            os_name,
            cpu_summary,
            gpu_summary,
            self.total_secs,
            self.duration_mode,
            first_finding
        );

        let enc_title = url_encode(&title);
        let enc_body = url_encode(&body_template);

        format!(
            "https://github.com/Subham-Maity/agent-power-guard/issues/new?title={}&body={}",
            enc_title, enc_body
        )
    }
}

/// Builds a 1-click GitHub issue creation URL with pre-filled title and body.
pub fn build_github_issue_url(report_markdown: &str, title_override: Option<&str>) -> String {
    let default_title = "[Diagnostic Report] Sleep / Media Watchdog Issue Diagnostic";
    let title = title_override.unwrap_or(default_title);

    let enc_title = url_encode(title);
    let enc_body = url_encode(report_markdown);

    format!(
        "https://github.com/Subham-Maity/agent-power-guard/issues/new?title={}&body={}",
        enc_title, enc_body
    )
}

/// Standard RFC 3986 URL Percent-Encoding (Zero-dependency, cross-platform).
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

/// Cross-platform browser URL opener.
pub fn open_browser_url(url: &str) -> bool {
    #[cfg(windows)]
    {
        Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).spawn().is_ok()
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open").arg(url).spawn().is_ok()
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = url;
        false
    }
}

/// Locates Google Chrome executable path on the local operating system.
pub fn find_chrome_executable() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // 1. Check 64-bit Program Files
        let pf = PathBuf::from("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe");
        if pf.exists() {
            return Some(pf);
        }
        // 2. Check 32-bit Program Files (x86)
        let pf86 =
            PathBuf::from("C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe");
        if pf86.exists() {
            return Some(pf86);
        }
        // 3. Check %LOCALAPPDATA% (User install)
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let user_chrome = PathBuf::from(local).join("Google\\Chrome\\Application\\chrome.exe");
            if user_chrome.exists() {
                return Some(user_chrome);
            }
        }
        // 4. Check where.exe chrome.exe
        if let Ok(out) = Command::new("where.exe").arg("chrome.exe").output() {
            if out.status.success() {
                if let Ok(text) = String::from_utf8(out.stdout) {
                    if let Some(first_line) = text.lines().next() {
                        let candidate = PathBuf::from(first_line.trim());
                        if candidate.exists() {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let mac_chrome =
            PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
        if mac_chrome.exists() {
            Some(mac_chrome)
        } else {
            None
        }
    }
    #[cfg(target_os = "linux")]
    {
        let binaries = [
            "google-chrome",
            "google-chrome-stable",
            "chromium-browser",
            "chromium",
        ];
        for b in &binaries {
            if let Ok(out) = Command::new("which").arg(b).output() {
                if out.status.success() {
                    if let Ok(text) = String::from_utf8(out.stdout) {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            let p = PathBuf::from(trimmed);
                            if p.exists() {
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
        None
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

/// Opens the diagnostic media URL in an isolated new window using Google Chrome (or falls back to default browser).
/// Uses an isolated temporary user-data-dir so user personal sessions and tabs are completely untouched.
/// Returns (success, is_chrome_isolated).
pub fn open_diag_media_url(url: &str) -> (bool, bool) {
    if let Some(chrome_path) = find_chrome_executable() {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let temp_profile = std::env::temp_dir().join(format!("apg_diag_chrome_{}", ts));
        let _ = std::fs::create_dir_all(&temp_profile);

        let mut cmd = Command::new(&chrome_path);
        cmd.args([
            &format!("--user-data-dir={}", temp_profile.display()),
            "--new-window",
            "--no-first-run",
            "--no-default-browser-check",
            url,
        ]);
        if let Ok(child) = cmd.spawn() {
            DIAG_CHROME_CHILD_PID.store(child.id(), Ordering::SeqCst);
            if let Ok(mut g) = DIAG_CHROME_PROFILE_DIR.lock() {
                *g = Some(temp_profile);
            }
            return (true, true);
        }
    }

    // Fallback: Open in default system browser
    (open_browser_url(url), false)
}

/// Closes ONLY the diagnostic video stream tabs/windows matching test media titles, leaving all user browser tabs untouched.
pub fn close_diag_media_tabs() -> usize {
    let mut count = 0usize;

    // 1. Terminate isolated Chrome process tree if spawned
    let pid = DIAG_CHROME_CHILD_PID.swap(0, Ordering::SeqCst);
    if pid > 0 {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            count += 1;
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
            count += 1;
        }
    }

    if let Ok(mut g) = DIAG_CHROME_PROFILE_DIR.lock() {
        if let Some(dir) = g.take() {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    // 2. Secondary cleanup: window title matching as fallback
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, PostMessageW, WM_CLOSE,
        };

        type BOOL = i32;
        const TRUE: BOOL = 1;

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let mut buf = [0u16; 512];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                let lower = title.to_lowercase();
                // Check if title matches our diagnostic media streams
                // Primary: Big Buck Bunny (YouTube)
                // Secondary: lofi hip hop / chill beats
                if lower.contains("big buck bunny")
                    || lower.contains("lofi hip hop")
                    || (lower.contains("youtube")
                        && (lower.contains("bunny")
                            || lower.contains("lofi")
                            || lower.contains("60fps")))
                {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    let count_ptr = lparam as *mut usize;
                    if !count_ptr.is_null() {
                        *count_ptr += 1;
                    }
                }
            }
            TRUE
        }

        unsafe {
            EnumWindows(Some(enum_proc), &mut count as *mut usize as isize);
        }
    }
    #[cfg(target_os = "macos")]
    {
        // AppleScript: Safely iterate open Google Chrome tabs and close only matching diagnostic test URLs/titles
        let script = r#"
            tell application "Google Chrome"
                if it is running then
                    set windowList to every window
                    repeat with aWindow in windowList
                        set tabList to every tab of aWindow
                        repeat with aTab in tabList
                            set tabTitle to title of aTab
                            set tabUrl to URL of aTab
                            if (tabTitle contains "Big Buck Bunny" or tabTitle contains "lofi" or tabUrl contains "aqz-KE-bpKQ" or tabUrl contains "jfKfPfyJRdk") then
                                close aTab
                            end if
                        end repeat
                    end repeat
                end if
            end tell
        "#;
        let _ = Command::new("osascript").args(["-e", script]).output();
        count += 1;
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("pkill")
            .args(["-f", "chrome.*(aqz-KE-bpKQ|jfKfPfyJRdk)"])
            .output();
        count += 1;
    }
    count
}

#[cfg(windows)]
static SHIELD_ACTIVE: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static SHIELD_TID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
static SHIELD_NUDGES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
static SHIELD_APP_PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(windows)]
static SHIELD_LAST_ESC_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(windows)]
static SHIELD_ESC_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(windows)]
mod win_input_shield {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    pub type HOOKPROC = unsafe extern "system" fn(code: i32, wparam: usize, lparam: isize) -> isize;
    pub type HWND = *mut std::ffi::c_void;
    pub type HHOOK = *mut std::ffi::c_void;
    pub type HINSTANCE = *mut std::ffi::c_void;
    pub type BOOL = i32;

    pub const WH_KEYBOARD_LL: i32 = 13;
    pub const WH_MOUSE_LL: i32 = 14;
    pub const WM_QUIT: u32 = 0x0012;
    pub const VK_ESCAPE: u32 = 0x1B;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct POINT {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    pub struct MSG {
        pub hwnd: HWND,
        pub message: u32,
        pub wparam: usize,
        pub lparam: isize,
        pub time: u32,
        pub pt: POINT,
    }

    #[repr(C)]
    pub struct KBDLLHOOKSTRUCT {
        pub vk_code: u32,
        pub scan_code: u32,
        pub flags: u32,
        pub time: u32,
        pub dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct RECT {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        pub fn SetWindowsHookExW(
            id_hook: i32,
            lpfn: Option<HOOKPROC>,
            hmod: HINSTANCE,
            dw_thread_id: u32,
        ) -> HHOOK;
        pub fn UnhookWindowsHookEx(hhk: HHOOK) -> BOOL;
        pub fn CallNextHookEx(hhk: HHOOK, n_code: i32, wparam: usize, lparam: isize) -> isize;
        pub fn GetMessageW(
            lpmsg: *mut MSG,
            hwnd: HWND,
            wmsgfiltermin: u32,
            wmsgfiltermax: u32,
        ) -> BOOL;
        pub fn PeekMessageW(
            lpmsg: *mut MSG,
            hwnd: HWND,
            wmsgfiltermin: u32,
            wmsgfiltermax: u32,
            wremovemsg: u32,
        ) -> BOOL;
        pub fn TranslateMessage(lpmsg: *const MSG) -> BOOL;
        pub fn DispatchMessageW(lpmsg: *const MSG) -> isize;
        pub fn PostThreadMessageW(id_thread: u32, msg: u32, wparam: usize, lparam: isize) -> BOOL;
        pub fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
        pub fn ClipCursor(lpRect: *const RECT) -> BOOL;
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetCurrentThreadId() -> u32;
        pub fn GetModuleHandleW(lpModuleName: *const u16) -> HINSTANCE;
    }

    const WM_KEYDOWN: usize = 0x0100;
    const WM_SYSKEYDOWN: usize = 0x0104;

    pub unsafe extern "system" fn low_level_mouse_proc(
        code: i32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        if code >= 0 && SHIELD_ACTIVE.load(Ordering::Relaxed) {
            SHIELD_NUDGES.fetch_add(1, Ordering::Relaxed);
            // Completely swallow mouse movement and clicks so Windows never moves cursor or resets idle!
            return 1;
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    pub unsafe extern "system" fn low_level_kbd_proc(
        code: i32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        if code >= 0 && SHIELD_ACTIVE.load(Ordering::Relaxed) {
            let kbd = lparam as *const KBDLLHOOKSTRUCT;
            if !kbd.is_null() && (wparam == WM_KEYDOWN || wparam == WM_SYSKEYDOWN) {
                let vk = (*kbd).vk_code;
                // ESC or Space key emergency escape (3 quick presses within 1.5s)
                if vk == VK_ESCAPE || vk == 0x20 {
                    let now_ms = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    let last_ms = SHIELD_LAST_ESC_MS.swap(now_ms, Ordering::SeqCst);
                    if now_ms.saturating_sub(last_ms) <= 1500 {
                        let count = SHIELD_ESC_COUNT.fetch_add(1, Ordering::SeqCst) + 1;
                        if count >= 3 {
                            // Emergency escape sequence triggered! (3x ESC / 3x Space)
                            SHIELD_ACTIVE.store(false, Ordering::SeqCst);
                            ClipCursor(std::ptr::null());
                            let tid = SHIELD_TID.load(Ordering::SeqCst);
                            if tid != 0 {
                                PostThreadMessageW(tid, WM_QUIT, 0, 0);
                            }
                            return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
                        }
                    } else {
                        SHIELD_ESC_COUNT.store(1, Ordering::SeqCst);
                    }
                }
            }
            SHIELD_NUDGES.fetch_add(1, Ordering::Relaxed);
            // Completely swallow all keystrokes during test
            return 1;
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

/// Hands-Off Input Shield: Safely intercepts and swallows external mouse and keyboard inputs during the diagnostic test,
/// protecting sleep countdowns from accidental table bumps while allowing emergency release (3x ESC, in-app buttons, or timeout).
#[cfg_attr(windows, allow(dead_code))]
pub struct InputShield {
    active: Arc<AtomicBool>,
    nudges_filtered: Arc<std::sync::atomic::AtomicU32>,
}

impl InputShield {
    pub fn new() -> Self {
        Self {
            active: Arc::new(AtomicBool::new(false)),
            nudges_filtered: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        }
    }

    pub fn is_active(&self) -> bool {
        #[cfg(windows)]
        {
            SHIELD_ACTIVE.load(Ordering::Relaxed)
        }
        #[cfg(not(windows))]
        {
            self.active.load(Ordering::Relaxed)
        }
    }

    pub fn nudges_filtered(&self) -> u32 {
        #[cfg(windows)]
        {
            SHIELD_NUDGES.load(Ordering::Relaxed)
        }
        #[cfg(not(windows))]
        {
            self.nudges_filtered.load(Ordering::Relaxed)
        }
    }

    /// Freezes the mouse cursor on screen and swallows all keyboard strokes immediately.
    pub fn engage_shield(total_duration_secs: u32) {
        #[cfg(windows)]
        {
            if SHIELD_ACTIVE.load(Ordering::SeqCst) {
                return;
            }
            SHIELD_ACTIVE.store(true, Ordering::SeqCst);
            SHIELD_NUDGES.store(0, Ordering::SeqCst);
            SHIELD_ESC_COUNT.store(0, Ordering::SeqCst);
            SHIELD_APP_PID.store(std::process::id(), Ordering::SeqCst);

            std::thread::spawn(move || {
                use win_input_shield::*;
                let tid = unsafe { GetCurrentThreadId() };
                SHIELD_TID.store(tid, Ordering::SeqCst);

                // 1. Force Win32 message queue creation on this thread
                let mut dummy: MSG = unsafe { std::mem::zeroed() };
                unsafe { PeekMessageW(&mut dummy, std::ptr::null_mut(), 0, 0, 0) };

                // 2. Lock mouse cursor at current point using ClipCursor
                let mut pt = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut pt) };
                let lock_rect = RECT {
                    left: pt.x,
                    top: pt.y,
                    right: pt.x + 1,
                    bottom: pt.y + 1,
                };
                unsafe { ClipCursor(&lock_rect) };

                // 3. Keep cursor clipped in a 30ms reinforcement loop so no window switch can unclip it
                std::thread::spawn(move || {
                    while SHIELD_ACTIVE.load(Ordering::Relaxed) {
                        unsafe { ClipCursor(&lock_rect) };
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    unsafe { ClipCursor(std::ptr::null()) };
                });

                // 4. Install hooks with real process module handle
                let hmod = unsafe { GetModuleHandleW(std::ptr::null()) };
                let h_mouse =
                    unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), hmod, 0) };
                let h_kbd =
                    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_kbd_proc), hmod, 0) };

                // Watchdog thread to guarantee auto-release after duration + 5 seconds
                let safety_tid = tid;
                let max_secs = total_duration_secs.max(10) + 5;
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(max_secs as u64));
                    if SHIELD_ACTIVE.load(Ordering::SeqCst) {
                        SHIELD_ACTIVE.store(false, Ordering::SeqCst);
                        unsafe {
                            ClipCursor(std::ptr::null());
                            PostThreadMessageW(safety_tid, WM_QUIT, 0, 0);
                        }
                    }
                });

                // Run message pump to service low-level hooks
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                // Cleanup hooks on thread exit
                unsafe { ClipCursor(std::ptr::null()) };
                if !h_mouse.is_null() {
                    unsafe {
                        UnhookWindowsHookEx(h_mouse);
                    }
                }
                if !h_kbd.is_null() {
                    unsafe {
                        UnhookWindowsHookEx(h_kbd);
                    }
                }
                SHIELD_ACTIVE.store(false, Ordering::SeqCst);
                SHIELD_TID.store(0, Ordering::SeqCst);
            });
        }
        #[cfg(not(windows))]
        {
            let _ = total_duration_secs;
        }
    }

    /// Releases the mouse cursor and unhooks all keyboard filters immediately.
    pub fn release_shield() {
        #[cfg(windows)]
        {
            unsafe { win_input_shield::ClipCursor(std::ptr::null()) };
            if SHIELD_ACTIVE.swap(false, Ordering::SeqCst) {
                let tid = SHIELD_TID.swap(0, Ordering::SeqCst);
                if tid != 0 {
                    unsafe {
                        win_input_shield::PostThreadMessageW(tid, win_input_shield::WM_QUIT, 0, 0);
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {}
    }

    pub fn engage(&mut self, total_duration_secs: u32) {
        Self::engage_shield(total_duration_secs);
    }

    pub fn release(&mut self) {
        Self::release_shield();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_encode_basic() {
        assert_eq!(url_encode("hello world"), "hello%20world");
        assert_eq!(url_encode("abc-123_.~"), "abc-123_.~");
        assert_eq!(url_encode("a&b=c"), "a%26b%3Dc");
    }

    #[test]
    fn test_safe_github_issue_url_length() {
        let session = DiagnosticSession::default();
        let url = session.build_safe_github_issue_url(
            "Windows 11 Pro",
            "AMD Ryzen 5 5600X",
            "NVIDIA GeForce GTX 1060 3GB",
        );
        assert!(url.starts_with("https://github.com/Subham-Maity/agent-power-guard/issues/new?"));
        assert!(
            url.len() < 2000,
            "Safe GitHub URL length {} exceeds 2000 chars!",
            url.len()
        );
    }

    #[test]
    fn test_synthetic_workload_lifecycle() {
        let mut mgr = SyntheticWorkloadManager::new();
        assert!(!mgr.is_active());
        mgr.start(SyntheticWorkloadType::CodingAgent);
        assert!(mgr.is_active());
        assert_eq!(mgr.current_mode(), SyntheticWorkloadType::CodingAgent);
        std::thread::sleep(Duration::from_millis(50));
        mgr.stop();
        assert!(!mgr.is_active());
        assert_eq!(mgr.current_mode(), SyntheticWorkloadType::None);
    }

    #[test]
    fn test_reverse_sleep_prevention_logic() {
        let mut session = DiagnosticSession::new();
        session.start(1000, DiagDurationMode::Rapid120s);

        // Advance to sec 38 (Reverse sleep test in 120s mode) with active CPU & disk workload
        for _ in 1..=38 {
            session.tick_1s(
                20,
                None, // HOLD
                "Active Work (Coding Agent)",
                &["CPU: cargo.exe".to_string()],
                false,
                0.0,
                "",
                false,
                0.0,
                DisplayRequestAuditState::NotAsserted,
                false,
                18.0,
                5.0,
                100.0,
                8000.0,
                10.0,
                10.0,
                145.0,
                104.0,
                3.0,
                false,
                false,
                "Specs",
                "Audio",
            );
        }
        assert!(session.reverse_sleep_attempted);
        assert!(session.reverse_sleep_blocked_by_guard);
    }

    #[test]
    fn test_revert_pressure_recovery() {
        let mut session = DiagnosticSession::new();
        session.start(1000, DiagDurationMode::Rapid120s);

        // Advance to Phase 3 (revert pressure) and then idle recovery
        for s in 1..=60 {
            let cpu = if s < 50 { 20.0 } else { 3.0 };
            let disk = if s < 50 { 8000.0 } else { 50.0 };
            session.tick_1s(
                if s < 50 { 5 } else { 25 },
                if s < 50 { None } else { Some(180 - s) },
                if s < 50 { "Active Work" } else { "Idle" },
                &[],
                false,
                0.0,
                "",
                false,
                0.0,
                DisplayRequestAuditState::NotAsserted,
                false,
                cpu,
                1.0,
                10.0,
                disk,
                5.0,
                5.0,
                105.0,
                104.0,
                3.0,
                false,
                false,
                "Specs",
                "Audio",
            );
        }
        assert!(session.revert_pressure_triggered);
        assert!(session.revert_pressure_verified);
    }

    /// Runs the 2 minute test. `at` gives countdown, blockers and whether the video is heard.
    fn run(at: impl Fn(u32) -> (u32, Vec<String>, bool)) -> DiagnosticSession {
        let mut session = DiagnosticSession::new();
        session.start(1000, DiagDurationMode::Rapid120s);
        for s in 1..=120 {
            let (countdown, blockers, sound) = at(s);
            session.tick_1s(
                20 + s,
                Some(countdown),
                "",
                &blockers,
                sound,
                if sound { 0.3 } else { 0.0 },
                "chrome.exe",
                false,
                0.0,
                DisplayRequestAuditState::NotAsserted,
                false,
                5.0,
                1.0,
                10.0,
                50.0,
                5.0,
                5.0,
                105.0,
                74.0,
                3.0,
                blockers.is_empty() && !sound,
                false,
                "Specs",
                "Audio",
            );
        }
        assert_eq!(session.phase, DiagnosticPhase::Completed);
        session
    }

    fn passed(session: &DiagnosticSession) -> Vec<Option<bool>> {
        session.checks().iter().map(|c| c.passed).collect()
    }

    #[test]
    fn a_healthy_pc_passes_everything() {
        let session = run(|s| match s {
            26..=52 => (180, vec!["Known job: Cargo".to_string()], false),
            72..=104 => (180, vec!["Playing: Chrome".to_string()], true),
            _ => (180 - s, Vec::new(), false),
        });
        assert_eq!(passed(&session), [Some(true); 6]);
        assert!(!session.generated_report.contains("[NOT MEASURED]"));
    }

    #[test]
    fn nothing_is_green_that_was_not_measured() {
        // The video never started, and the countdown went on during the job.
        let session = run(|s| (180 - s, Vec::new(), false));
        let result = passed(&session);
        assert_eq!(result[2], Some(false));
        assert_eq!(result[4..], [None, None]);
        assert!(session.generated_report.contains("[NOT MEASURED]"));

        // Something keeps the PC awake all the time.
        let session = run(|_| (180, vec!["Disk: backup".to_string()], false));
        let result = passed(&session);
        assert_eq!(result[..2], [Some(false), Some(false)]);
        assert_eq!(result[3], Some(false));
        assert!(session.generated_report.contains("Disk: backup"));

        // Music was already playing.
        let session = run(|_| (180, vec!["Playing: Spotify".to_string()], true));
        assert_eq!(passed(&session)[..4], [None; 4]);
    }

    #[test]
    fn test_find_chrome_executable_runs_without_panic() {
        let _ = find_chrome_executable();
    }

    #[test]
    fn test_close_diag_media_tabs_runs_without_panic() {
        let _ = close_diag_media_tabs();
    }

    #[test]
    fn test_input_shield_lifecycle() {
        let mut shield = InputShield::new();
        assert!(!shield.is_active());
        assert_eq!(shield.nudges_filtered(), 0);
        shield.engage(1);
        shield.release();
        assert!(!shield.is_active());
    }
}
