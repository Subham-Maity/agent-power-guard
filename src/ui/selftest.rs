//! Runs the built-in test and shows its report.

use super::parts::*;
use super::theme::pal;
use crate::diag::{DiagDurationMode, InputShield};
use crate::*;

const STEPS: [DiagnosticPhase; 8] = [
    DiagnosticPhase::Phase1Baseline,
    DiagnosticPhase::Phase2SyntheticPressure,
    DiagnosticPhase::Phase3RevertPressure,
    DiagnosticPhase::Phase4PrimaryMedia,
    DiagnosticPhase::Phase5SecondaryMedia,
    DiagnosticPhase::Phase6AudioMicRelease,
    DiagnosticPhase::Phase7HumanBehavior,
    DiagnosticPhase::Phase8Synthesis,
];

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, state: &Arc<Mutex<SharedState>>) {
    let done = s.diag_session.phase == DiagnosticPhase::Completed;
    title_row(
        ui,
        "Self-test",
        "Checks step by step whether this PC would turn its screen off and sleep. Nothing is really switched off.",
        |ui| {
            if s.diag_session.active {
                if button(ui, "Stop the test", Kind::Danger).clicked() {
                    s.diag_session.cancel("User cancelled test");
                    s.set_toast("Test stopped.");
                }
            } else if done && button(ui, "New test", Kind::Normal).clicked() {
                s.diag_session = DiagnosticSession::default();
            }
        },
    );
    if s.diag_session.active {
        running(ui, s);
    } else if s.diag_session.phase == DiagnosticPhase::Completed {
        report(ui, s);
    } else {
        ready(ui, s, state);
    }
}

fn ready(ui: &mut egui::Ui, s: &mut SharedState, state: &Arc<Mutex<SharedState>>) {
    let t = pal(ui);
    card(ui, |ui| {
        card_title(ui, "Before you start");
        ui.label("Take your hands off the keyboard and mouse until the test ends. Any movement starts the countdown again.");
        if s.live_audio_render_active {
            let app = jobs::friendly_name(&s.live_audio_render_app);
            status_dot(
                ui,
                t.accent,
                &format!(
                    "{} is playing. Pause it first, or the result will not be clear.",
                    app
                ),
            );
        }
        if crate::diag::find_chrome_executable().is_none() {
            status_dot(
                ui,
                t.accent,
                "Chrome was not found. The test video opens in your own browser and stays open.",
            );
        }
        if cfg!(windows) {
            toggle_setting(
                ui,
                "Lock the keyboard and mouse during the test",
                "So that a bump of the table does not spoil it. Press Esc three times to unlock.",
                &mut s.diag_session.input_shield_enabled,
            );
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut start = None;
            if button(ui, "Start, 2 minutes", Kind::Primary).clicked() {
                start = Some((DiagDurationMode::Rapid120s, 120));
            }
            if button(ui, "Start, 5 minutes", Kind::Normal)
                .on_hover_text("Measures longer and is more exact")
                .clicked()
            {
                start = Some((DiagDurationMode::Deep300s, 300));
            }
            if s.watt_calc.spec_fetch_in_progress {
                ui.spinner();
                hint(ui, "Reading the parts of this PC for the report…");
            } else if let Some((mode, secs)) = start {
                if s.detected_specs.fetched {
                    s.diag_session.start(now_epoch(), mode);
                    if s.diag_session.input_shield_enabled {
                        InputShield::engage_shield(secs);
                    }
                } else {
                    trigger_spec_fetch_locked(s, Arc::clone(state));
                    s.set_toast(
                        "Reading the parts of this PC first. Press Start again in a moment.",
                    );
                }
            }
        });
    });
    steps(ui, None);
}

fn steps(ui: &mut egui::Ui, now: Option<DiagnosticPhase>) {
    let t = pal(ui);
    let at = now.and_then(|n| STEPS.iter().position(|p| *p == n));
    card(ui, |ui| {
        card_title(ui, "Steps");
        for (i, step) in STEPS.iter().enumerate() {
            let color = match at {
                Some(a) if i < a => t.good,
                Some(a) if i == a => t.accent,
                _ => t.line,
            };
            ui.horizontal(|ui| {
                status_dot(ui, color, "");
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(heavy(step.label(), 13.5).color(t.text));
                    hint(ui, step.description());
                });
            });
        }
    });
}

fn running(ui: &mut egui::Ui, s: &mut SharedState) {
    let t = pal(ui);
    let (at, total) = (s.diag_session.elapsed_secs, s.diag_session.total_secs);
    card(ui, |ui| {
        ui.label(heavy("Please do not touch the PC", 21.0).color(t.text));
        ui.label(
            egui::RichText::new(format!(
                "{} left",
                format_human_duration(total.saturating_sub(at) as u64)
            ))
            .color(t.soft),
        );
        ui.add(
            egui::ProgressBar::new((at as f32 / total.max(1) as f32).clamp(0.0, 1.0))
                .desired_height(8.0)
                .fill(t.accent),
        );
        if s.diag_session.user_interrupted {
            status_dot(
                ui,
                t.accent,
                "Someone touched the PC, so the countdown started again.",
            );
        }
        ui.horizontal(|ui| {
            if s.diag_session.input_shield_active
                && button(ui, "Unlock keyboard and mouse", Kind::Normal).clicked()
            {
                s.diag_session.input_shield_active = false;
                s.diag_session.input_shield_enabled = false;
                InputShield::release_shield();
            }
            if s.diag_session.media_tabs_open
                && button(ui, "Close the test video", Kind::Normal).clicked()
            {
                s.diag_session.advance_to_phase6();
            }
        });
    });
    if let Some(now) = s.diag_session.samples.last() {
        let (cpu, watts, sound) = (now.cpu_pct, now.est_active_watts, now.audio_render_active);
        let countdown = now
            .countdown_secs
            .map(|c| super::clock(c as u32))
            .unwrap_or_else(|| "stopped".to_string());
        ui.columns(4, |c| {
            stat(&mut c[0], "Processor", &format!("{:.0}%", cpu), "in use");
            stat(&mut c[1], "Power", &format!("{:.0} W", watts), "estimated");
            stat(
                &mut c[2],
                "Sound",
                if sound { "Playing" } else { "None" },
                "from any program",
            );
            stat(&mut c[3], "Countdown", &countdown, "until sleep");
        });
        ui.add_space(6.0);
    }
    steps(ui, Some(s.diag_session.phase));
}

fn report(ui: &mut egui::Ui, s: &mut SharedState) {
    let t = pal(ui);
    card(ui, |ui| {
        card_title(ui, "Result");
        let d = &s.diag_session;
        let unclear = d.external_audio_polluted_baseline;
        let mut line_for = |ok: bool, yes: &str, no: &str| {
            let (color, text) = match (unclear, ok) {
                (true, _) => (
                    t.accent,
                    format!("Not clear, because other sound was playing: {}", yes),
                ),
                (_, true) => (t.good, yes.to_string()),
                (_, false) => (t.danger, no.to_string()),
            };
            status_dot(ui, color, &text);
        };
        line_for(
            d.reverse_sleep_blocked_by_guard,
            "The PC stays awake while a job is running",
            "The PC would have slept while a job was running",
        );
        line_for(
            d.revert_pressure_verified,
            "The countdown starts again after the job",
            "The countdown did not start again after the job",
        );
        line_for(
            d.display_off_simulated_at.is_some(),
            "The screen would have turned off",
            "The screen would not have turned off",
        );
        line_for(
            d.sleep_simulated_at.is_some(),
            "The PC would have gone to sleep",
            "The PC would not have gone to sleep",
        );
    });
    card(ui, |ui| {
        card_title(ui, "What was found");
        for (i, f) in s.diag_session.findings.iter().enumerate() {
            if i > 0 {
                line(ui);
            }
            let color = match f.severity {
                DiagSeverity::Critical => t.danger,
                DiagSeverity::Warning => t.accent,
                DiagSeverity::Info => t.good,
            };
            ui.horizontal(|ui| {
                status_dot(ui, color, "");
                ui.label(heavy(&f.title, 14.0).color(t.text));
            });
            ui.label(egui::RichText::new(&f.description).color(t.soft));
            ui.label(egui::RichText::new(&f.recommendation).color(t.text));
        }
    });
    card(ui, |ui| {
        card_title(ui, "Report");
        hint(
            ui,
            "For a problem report on GitHub. It names the parts of this PC and no personal data.",
        );
        ui.horizontal(|ui| {
            if button(ui, "Copy", Kind::Primary).clicked() {
                copy_text_reliable(ui.ctx(), &s.diag_session.generated_report);
                s.set_toast("Copied.");
            }
            if button(ui, "Report on GitHub", Kind::Normal)
                .on_hover_text("Copies the report and opens GitHub. Paste it there.")
                .clicked()
            {
                copy_text_reliable(ui.ctx(), &s.diag_session.generated_report);
                let specs = &s.detected_specs;
                let or = |v: &str| {
                    if v.is_empty() {
                        "unknown".to_string()
                    } else {
                        v.to_string()
                    }
                };
                let url = s.diag_session.build_safe_github_issue_url(
                    &or(&specs.os_name),
                    &or(&specs.cpu_brand),
                    &or(&specs.gpu_name),
                );
                open_browser_url(&url);
                s.set_toast("The report is copied. Paste it on the GitHub page.");
            }
            if button(ui, "Save as file", Kind::Normal).clicked() {
                if let Some(home) = agents::home_dir() {
                    let path = home.join("agent-power-guard-diagnostic.md");
                    s.set_toast(
                        match std::fs::write(&path, &s.diag_session.generated_report) {
                            Ok(()) => format!("Saved as {}", path.display()),
                            Err(e) => format!("Could not save: {}", e),
                        },
                    );
                }
            }
        });
        ui.collapsing("Show the report", |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&s.diag_session.generated_report)
                        .monospace()
                        .size(12.0)
                        .color(t.soft),
                )
                .wrap(),
            );
        });
    });
}
