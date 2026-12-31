//! Runs the built-in test and shows its report.

use super::parts::*;
use super::theme::pal;
use crate::*;

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, state: &Arc<Mutex<SharedState>>) {
    let t = pal(ui);
    title_row(ui, "Self-test", "Checks step by step whether this PC can turn its screen off and sleep. Nothing is really switched off.", |ui| {
        if s.diag_session.active {
            if button(ui, "Cancel test", Kind::Danger).clicked() {
                s.diag_session.cancel("User cancelled test");
                s.set_toast("Test cancelled.");
            }
        } else if s.diag_session.phase == DiagnosticPhase::Completed && button(ui, "New test", Kind::Normal).clicked() {
            s.diag_session = DiagnosticSession::default();
        }
    });
    let dark = ui.visuals().dark_mode;
    let now_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    // --------------------------------------------------------
    // STATE 1: IDLE / CANCELLED (Pre-Flight Consent & Presets)
    // --------------------------------------------------------
    if !s.diag_session.active && s.diag_session.phase != DiagnosticPhase::Completed {
        app_card_frame(ui).show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(280.0));
            icon_card_title(
                ui,
                UiIcon::Sliders,
                t.accent,
                "Diagnostic Test Configuration & Pre-Flight Verification",
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "The diagnostic engine runs a synchronized test sequence to verify why laptops sleep unexpectedly during video playback, isolate zombie driver locks, and record real-time watt drops:",
                )
                .size(12.0),
            );
            ui.add_space(8.0);

            // Critical Hands-Off Warning Box
            let warn_fill = t.accent_deep;
            let warn_stroke = t.accent;
            egui::Frame::new()
                .fill(warn_fill)
                .stroke(egui::Stroke::new(1.5, warn_stroke))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        draw_icon_inline(ui, 22.0, t.accent, UiIcon::Warning);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("MANDATORY HANDS-OFF REQUIREMENT")
                                    .strong()
                                    .size(13.0)
                                    .color(t.text),
                            );
                            ui.label(
                                egui::RichText::new(
                                    "Please DO NOT touch your keyboard or mouse once the test begins. Moving the mouse or pressing any key will immediately reset the operating system's natural idle timer and disrupt sleep evaluation. (The test logs accidental human input).",
                                )
                                .size(11.5)
                                .color(t.text),
                            );
                            ui.add_space(3.0);
                            ui.label(
                                egui::RichText::new(
                                    "Safety Guarantee: This test will NOT black out your display or suspend your PC; it captures system-level trigger events ('display_off_simulated' and 'sleep_simulated') while keeping your screen active.",
                                )
                                .size(11.0)
                                .color(t.text),
                            );
                        });
                    });
                });

            ui.add_space(8.0);

            // Browser Isolation Check (Chrome Preference & Auto-Tab Closing)
            let chrome_found = crate::diag::find_chrome_executable().is_some();
            if chrome_found {
                egui::Frame::new()
                    .fill(t.raised)
                    .stroke(egui::Stroke::new(1.0, t.good))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            draw_icon_inline(ui, 18.0, t.good, UiIcon::Check);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new("Google Chrome Detected (Single-Tab Isolation & Auto-Closing Enabled)")
                                        .strong()
                                        .size(12.5)
                                        .color(t.text),
                                );
                                ui.label(
                                    egui::RichText::new("Diagnostic media streams will launch in a dedicated isolated Chrome window (--new-window) and automatically close at Phase 6 without touching your personal browser tabs or windows.")
                                        .size(11.0)
                                        .color(t.text),
                                );
                            });
                        });
                    });
            } else {
                egui::Frame::new()
                    .fill(t.accent_deep)
                    .stroke(egui::Stroke::new(1.0, t.accent))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            draw_icon_inline(ui, 18.0, t.accent, UiIcon::Warning);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new("Google Chrome Not Detected (Single-Tab Isolation Recommended)")
                                        .strong()
                                        .size(12.5)
                                        .color(t.text),
                                );
                                ui.label(
                                    egui::RichText::new("Google Chrome is strongly recommended for isolated tab auto-closing. The test will open in your default browser, which cannot be auto-closed.")
                                        .size(11.0)
                                        .color(t.text),
                                );
                                if ui.button(egui::RichText::new("Install Google Chrome").size(11.0)).clicked() {
                                    crate::diag::open_browser_url("https://www.google.com/chrome/");
                                }
                            });
                        });
                    });
            }

            ui.add_space(6.0);

            // Hands-Off Input Shield Checkbox Card
            egui::Frame::new()
                .fill(t.raised)
                .stroke(egui::Stroke::new(1.0, t.line))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        draw_icon_inline(ui, 18.0, t.accent, UiIcon::Shield);
                        ui.vertical(|ui| {
                            ui.checkbox(
                                &mut s.diag_session.input_shield_enabled,
                                egui::RichText::new("Hands-Off Input Shield (Freeze Mouse & Keyboard during test)").strong().size(12.5),
                            );
                            ui.label(
                                egui::RichText::new(
                                    "Temporarily swallows accidental mouse bumps and external keystrokes so table nudges do not reset sleep timers. (Buttons inside Agent Power Guard remain clickable. Emergency unlock: Press ESC 3 times quickly).",
                                )
                                .weak()
                                .size(11.0),
                            );
                        });
                    });
                });

            ui.add_space(10.0);

            // Test Scope Steps
            let phases_info = [
                ("1. Baseline Idle & Calibration", "Validates user input is 0, monitors baseline CPU/GPU/Disk, and checks sleep countdown continuity."),
                ("2. Synthetic Workload Pressure & Reverse Sleep Test", "Ramps controlled synthetic pressure (Autonomous Coding Agent AST compile bursts & scratch disk writes, Premiere Pro render stress). Executes Reverse Sleep Prevention Test to verify SmartGuard blocks sleep and protects active work!"),
                ("3. Revert Pressure & Recovery Check", "Reverts synthetic pressure to 0. Verifies CPU/GPU drops back to baseline (<8%) and confirms sleep countdown resumes without zombie driver locks."),
                ("4. Primary Media Stream Playback", "Automatically triggers a 4K test video in your browser. Verifies whether CoreAudio/WASAPI render hooks and OS DISPLAY requests activate. (Diagnoses why laptops sleep while watching movies!)."),
                ("5. Secondary Background Media Stream", "Launches a secondary background tab (lofi stream) to verify multi-stream audio mixing and background keep-awake behavior."),
                ("6. Audio/Mic Release & Zombie Driver Check", "Evaluates audio stop/close. Verifies whether speakers and microphones release sound pipelines without zombie locks."),
                ("7. Human Behavior vs Autonomous Agent Analysis", "Verifies autonomous coding agent background persistence without artificial mouse jitter."),
                ("8. Synthesis, Watt Profiling & Safe GitHub Issue Generation", "Compiles full Markdown report with hardware specs, auto-copies to clipboard, and builds safe 1-click GitHub issue."),
            ];

            for (title, desc) in phases_info {
                ui.horizontal(|ui| {
                    draw_icon_inline(ui, 12.0, t.good, UiIcon::Check);
                    ui.label(egui::RichText::new(title).strong().size(12.0));
                });
                ui.label(egui::RichText::new(desc).weak().size(11.5));
                ui.add_space(3.0);
            }

            ui.add_space(14.0);

            // Pre-Flight Audio Advisory Banner
            if s.live_audio_render_active {
                egui::Frame::new()
                    .fill(t.accent_deep)
                    .stroke(egui::Stroke::new(1.0, t.accent))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            draw_icon_inline(ui, 18.0, t.accent, UiIcon::Warning);
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new("Pre-Flight Advisory: Active Background Audio Detected")
                                        .strong()
                                        .size(12.5)
                                        .color(t.text),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Audio session active from \"{}\" (Peak: {:.0}%). If running baseline idle tests, pause external media playback first to avoid inconclusive results.",
                                        if s.live_audio_render_app.is_empty() { "Media Player" } else { &s.live_audio_render_app },
                                        s.live_audio_render_peak * 100.0
                                    ))
                                    .size(11.0)
                                    .color(t.text),
                                );
                            });
                        });
                    });
                ui.add_space(8.0);
            }

            // Hardware Spec Scan Lock Banner
            let spec_scan_busy = s.watt_calc.spec_fetch_in_progress;
            if spec_scan_busy {
                egui::Frame::new()
                    .fill(t.raised)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Hardware specification scan is currently in progress... Please wait a few seconds before starting the diagnostic test.")
                                .size(11.5)
                                .color(t.text)
                        );
                    });
                ui.add_space(8.0);
            }

            // Duration Preset Selection & Start Action Buttons
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("Select Diagnostic Test Duration:").strong().size(13.0));
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    // 300s Deep Precision Button (Recommended)
                    let deep_btn = ui.add_enabled(
                        !spec_scan_busy,
                        egui::Button::new(
                            egui::RichText::new("I Agree — Start 300s Deep Diagnostic (Recommended)")
                                .strong()
                                .size(13.5)
                                .color(egui::Color32::WHITE),
                        )
                        .min_size(egui::vec2(330.0, 48.0))
                        .fill(if spec_scan_busy { t.mute } else { t.accent })
                        .corner_radius(10.0),
                    );
                    if deep_btn.clicked() {
                        if !s.detected_specs.fetched {
                            trigger_spec_fetch_locked(s, Arc::clone(state));
                            s.set_toast("Hardware scan initiated. Please wait for completion before starting diagnostic.");
                        } else {
                            s.diag_session.start(now_epoch, crate::diag::DiagDurationMode::Deep300s);
                            if s.diag_session.input_shield_enabled {
                                crate::diag::InputShield::engage_shield(300);
                            }
                            s.set_toast("300s Deep Diagnostic started: Mouse & keyboard frozen!");
                        }
                    }

                    ui.add_space(10.0);

                    // 120s Rapid Button
                    let rapid_btn = ui.add_enabled(
                        !spec_scan_busy,
                        egui::Button::new(
                            egui::RichText::new("Start 120s Rapid Diagnostic")
                                .strong()
                                .size(13.5)
                                .color(egui::Color32::WHITE),
                        )
                        .min_size(egui::vec2(250.0, 48.0))
                        .fill(if spec_scan_busy { t.mute } else { t.danger })
                        .corner_radius(10.0),
                    );
                    if rapid_btn.clicked() {
                        if !s.detected_specs.fetched {
                            trigger_spec_fetch_locked(s, Arc::clone(state));
                            s.set_toast("Hardware scan initiated. Please wait for completion before starting diagnostic.");
                        } else {
                            s.diag_session.start(now_epoch, crate::diag::DiagDurationMode::Rapid120s);
                            if s.diag_session.input_shield_enabled {
                                crate::diag::InputShield::engage_shield(120);
                            }
                            s.set_toast("120s Rapid Diagnostic started: Mouse & keyboard frozen!");
                        }
                    }
                });
            });
            ui.add_space(8.0);
        });
    }
    // --------------------------------------------------------
    // STATE 2: ACTIVE DIAGNOSTIC (Live Telemetry & Sensors)
    // --------------------------------------------------------
    else if s.diag_session.active {
        let sec = s.diag_session.elapsed_secs;
        let total = s.diag_session.total_secs;
        let phase = s.diag_session.phase;
        let pct = (sec as f32 / total.max(1) as f32).clamp(0.0, 1.0);

        // Urgent Hands-Off Banner
        let alert_fill = t.danger_deep;
        let alert_stroke = t.danger;
        egui::Frame::new()
            .fill(alert_fill)
            .stroke(egui::Stroke::new(1.5, alert_stroke))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    draw_icon_inline(ui, 20.0, t.danger, UiIcon::Activity);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!("DIAGNOSTIC IN PROGRESS: {}s / {}s ({:?})", sec, total, s.diag_session.duration_mode))
                                .strong()
                                .size(14.0)
                                .color(t.text),
                        );
                        ui.label(
                            egui::RichText::new("PLEASE DO NOT TOUCH MOUSE OR KEYBOARD: Monitoring sleep countdown, dual media streams, mic capture, and watt drops...")
                                .size(12.0)
                                .color(t.text),
                        );
                    });
                });
            });

        ui.add_space(8.0);

        // Progress Bar
        ui.add(
            egui::ProgressBar::new(pct)
                .text(format!("{}s / {}s — {}", sec, total, phase.label()))
                .animate(true),
        );

        ui.add_space(8.0);

        // Current Phase Description Card
        app_card_frame(ui).show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(280.0));
            ui.horizontal(|ui| {
                draw_icon_inline(ui, 14.0, t.accent, UiIcon::Clock);
                ui.label(egui::RichText::new(phase.label()).strong().size(13.0));
            });
            ui.label(egui::RichText::new(phase.description()).size(12.0));
            if s.diag_session.user_interrupted {
                ui.label(
                    egui::RichText::new(
                        "Notice: Human input detected during test. Idle countdown was reset.",
                    )
                    .color(t.accent)
                    .size(11.5),
                );
            }
        });

        ui.add_space(8.0);

        // Live Background Activity & Tab Inspector Card
        app_card_frame(ui).show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(280.0));
            icon_card_title(
                ui,
                UiIcon::Activity,
                t.accent,
                "Live Background Activity & Tab Inspector",
            );
            ui.add_space(4.0);

            // Background Activity description & remaining seconds in phase
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Background Status:").strong().size(12.0));
                ui.label(
                    egui::RichText::new(&s.diag_session.bg_activity_desc)
                        .size(12.0)
                        .color(t.accent),
                );
            });
            ui.add_space(6.0);

            // Media Tab Status & Manual Force Close Button
            ui.horizontal_wrapped(|ui| {
                if s.diag_session.media_tabs_open {
                    draw_icon_inline(ui, 14.0, t.accent, UiIcon::Activity);
                    ui.label(
                        egui::RichText::new("Test Media Tab: OPEN (Playing in dedicated Chrome window | Holding audio keep-awake)")
                            .strong()
                            .color(t.accent)
                            .size(12.0),
                    );
                    ui.add_space(8.0);
                    if icon_button(
                        ui,
                        UiIcon::Trash,
                        egui::Color32::WHITE,
                        "Close Test Tab Now & Force Next Phase",
                        Some(t.danger),
                    )
                    .clicked()
                    {
                        s.diag_session.advance_to_phase6();
                        s.set_toast("Test media tab closed by user. Entering Phase 6.");
                    }
                } else {
                    draw_icon_inline(ui, 14.0, t.good, UiIcon::Check);
                    ui.label(
                        egui::RichText::new("Test Media Tab: CLOSED (Audio pipelines released, 0 locks)")
                            .strong()
                            .color(t.good)
                            .size(12.0),
                    );
                }
            });
            ui.add_space(6.0);

            // Hands-Off Input Shield Status & Emergency Release Button
            ui.horizontal_wrapped(|ui| {
                if s.diag_session.input_shield_active {
                    draw_icon_inline(ui, 14.0, t.accent, UiIcon::Shield);
                    ui.label(
                        egui::RichText::new(format!(
                            "Input Shield: ACTIVE (Swallowed {} accidental nudges | Emergency: 3x ESC quickly)",
                            s.diag_session.input_shield_nudges_filtered
                        ))
                        .strong()
                        .color(t.accent)
                        .size(12.0),
                    );
                    ui.add_space(8.0);
                    if icon_button(
                        ui,
                        UiIcon::Lock,
                        egui::Color32::WHITE,
                        "Emergency Release Keyboard & Mouse",
                        Some(t.accent),
                    )
                    .clicked()
                    {
                        s.diag_session.input_shield_active = false;
                        s.diag_session.input_shield_enabled = false;
                        crate::diag::InputShield::release_shield();
                        s.set_toast("Input shield released. Keyboard and mouse restored.");
                    }
                } else {
                    draw_icon_inline(ui, 14.0, t.mute, UiIcon::Check);
                    ui.label(
                        egui::RichText::new("Input Shield: RELEASED (Keyboard and mouse active)")
                            .weak()
                            .size(12.0),
                    );
                }
            });
        });

        ui.add_space(8.0);

        // Live Multi-Sensor Readout Cards (5 Cards)
        ui.label(
            egui::RichText::new("Live Telemetry, System Triggers & Watt Meter:")
                .strong()
                .size(12.5),
        );
        ui.add_space(4.0);

        let card_w = ((ui.available_width() - 40.0) / 6.0).max(110.0);

        let last_smp = s.diag_session.samples.last();
        let live_idle = last_smp.map(|sm| sm.idle_secs).unwrap_or(s.live_idle_secs);
        let live_cd = last_smp
            .and_then(|sm| sm.countdown_secs)
            .unwrap_or(s.countdown_secs);
        let live_aud_act = last_smp
            .map(|sm| sm.audio_render_active)
            .unwrap_or(s.media_lock_active);
        let live_peak = last_smp
            .map(|sm| sm.audio_peak)
            .unwrap_or(s.mic_capture_peak);
        let live_mic = last_smp.map(|sm| sm.mic_capture_active).unwrap_or(false);
        let live_mic_peak = last_smp.map(|sm| sm.mic_peak).unwrap_or(0.0);
        let live_disp = last_smp
            .map(|sm| sm.display_power_request)
            .unwrap_or(!s.cond9_power_requests.is_passing);
        let live_watts = last_smp.map(|sm| sm.est_active_watts).unwrap_or(105.0);
        let live_drop_disp = last_smp
            .map(|sm| (sm.est_active_watts - sm.est_display_off_watts).max(0.0))
            .unwrap_or(0.0);
        let live_drop_sleep = last_smp
            .map(|sm| (sm.est_active_watts - sm.est_sleep_watts).max(0.0))
            .unwrap_or(0.0);
        let intent_str = s.intent.display_label();

        ui.horizontal_wrapped(|ui| {
            // Card 1: Input Idle
            egui::Frame::new()
                .fill(t.raised)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(card_w);
                    ui.label(egui::RichText::new("Input Idle").weak().size(11.0));
                    let idle_txt = format!("{}s", live_idle);
                    ui.label(
                        egui::RichText::new(idle_txt)
                            .strong()
                            .size(16.0)
                            .color(t.good),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Threshold: {}s",
                            s.config.idle_threshold_secs
                        ))
                        .weak()
                        .size(10.5),
                    );
                });

            // Card 2: Sleep Countdown & Triggers
            egui::Frame::new()
                .fill(t.raised)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(card_w);
                    ui.label(egui::RichText::new("Sleep Countdown").weak().size(11.0));
                    let cd_txt = if s.all_conditions_pass {
                        format!("{}s", live_cd)
                    } else {
                        "HOLD".to_string()
                    };
                    let cd_col = if s.all_conditions_pass {
                        t.accent
                    } else {
                        t.accent
                    };
                    ui.label(
                        egui::RichText::new(cd_txt)
                            .strong()
                            .size(16.0)
                            .color(cd_col),
                    );
                    ui.label(
                        egui::RichText::new(if live_disp {
                            "OS Lock: Active"
                        } else {
                            &intent_str
                        })
                        .weak()
                        .size(10.5),
                    );
                });

            // Card 3: Live System Wattage
            egui::Frame::new()
                .fill(t.raised)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(card_w);
                    ui.label(egui::RichText::new("Live Power").weak().size(11.0));
                    ui.label(
                        egui::RichText::new(format!("{:.1} W", live_watts))
                            .strong()
                            .size(16.0)
                            .color(t.accent),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Drop: -{:.0}W | -{:.0}W",
                            live_drop_disp, live_drop_sleep
                        ))
                        .weak()
                        .size(10.5),
                    );
                });

            // Card 4: Audio Render Pipeline
            egui::Frame::new()
                .fill(t.raised)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(card_w);
                    ui.label(egui::RichText::new("Audio Render").weak().size(11.0));
                    let aud_txt = if live_aud_act {
                        "Playing"
                    } else {
                        "Idle / Muted"
                    };
                    let aud_col = if live_aud_act { t.good } else { t.mute };
                    ui.label(
                        egui::RichText::new(aud_txt)
                            .strong()
                            .size(16.0)
                            .color(aud_col),
                    );
                    let peak_pct = (live_peak * 100.0).round();
                    ui.label(
                        egui::RichText::new(format!("Peak: {:.0}%", peak_pct))
                            .weak()
                            .size(10.5),
                    );
                });

            // Card 5: Audio Input / Microphone
            egui::Frame::new()
                .fill(t.raised)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(card_w);
                    ui.label(egui::RichText::new("Microphone").weak().size(11.0));
                    let mic_txt = if live_mic {
                        "Active Capture"
                    } else {
                        "Silent / Idle"
                    };
                    let mic_col = if live_mic { t.danger } else { t.good };
                    ui.label(
                        egui::RichText::new(mic_txt)
                            .strong()
                            .size(15.0)
                            .color(mic_col),
                    );
                    let mic_pct = (live_mic_peak * 100.0).round();
                    ui.label(
                        egui::RichText::new(format!("Mic Peak: {:.0}%", mic_pct))
                            .weak()
                            .size(10.5),
                    );
                });

            // Card 6: Synthetic Workload & Reverse Sleep Prevention
            egui::Frame::new()
                .fill(t.raised)
                .corner_radius(8.0)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(card_w);
                    ui.label(egui::RichText::new("Workload & Guard").weak().size(11.0));
                    let (wk_txt, wk_col) = if s.diag_session.workload_active {
                        ("Pressure: ON", t.danger)
                    } else if s.diag_session.revert_pressure_verified {
                        ("Revert: Pass", t.good)
                    } else {
                        ("Idle / Standby", t.mute)
                    };
                    ui.label(
                        egui::RichText::new(wk_txt)
                            .strong()
                            .size(15.0)
                            .color(wk_col),
                    );
                    let rev_txt = if s.diag_session.reverse_sleep_attempted {
                        if s.diag_session.reverse_sleep_blocked_by_guard {
                            "Reverse: Protected"
                        } else {
                            "Reverse: Failed"
                        }
                    } else {
                        "Reverse: Pending"
                    };
                    ui.label(egui::RichText::new(rev_txt).weak().size(10.5));
                });
        });

        ui.add_space(8.0);

        // Simulated System Triggers & Reverse Testing Status Row
        ui.horizontal_wrapped(|ui| {
            let disp_msg = match s.diag_session.display_off_simulated_at {
                Some(at) => format!(
                    "Display-Off: [TRIGGERED at {}s, Saved -{:.1}W]",
                    at, s.diag_session.display_off_watt_drop
                ),
                None => "Display-Off: [Evaluating Countdown...]".to_string(),
            };
            let disp_color = if s.diag_session.display_off_simulated_at.is_some() {
                t.good
            } else {
                t.mute
            };
            ui.label(
                egui::RichText::new(disp_msg)
                    .strong()
                    .color(disp_color)
                    .size(12.0),
            );

            ui.add_space(14.0);

            let sleep_msg = match s.diag_session.sleep_simulated_at {
                Some(at) => format!(
                    "Standby Sleep: [TRIGGERED at {}s, Saved -{:.1}W]",
                    at, s.diag_session.sleep_watt_drop
                ),
                None => "Standby Sleep: [Evaluating Countdown...]".to_string(),
            };
            let sleep_color = if s.diag_session.sleep_simulated_at.is_some() {
                t.accent
            } else {
                t.mute
            };
            ui.label(
                egui::RichText::new(sleep_msg)
                    .strong()
                    .color(sleep_color)
                    .size(12.0),
            );

            ui.add_space(14.0);

            let rev_msg = if s.diag_session.reverse_sleep_attempted {
                if s.diag_session.reverse_sleep_blocked_by_guard {
                    "Reverse Sleep Test: [GUARD BLOCKED SLEEP - PASS]".to_string()
                } else {
                    "Reverse Sleep Test: [FAILED - SLEEP NOT BLOCKED]".to_string()
                }
            } else {
                "Reverse Sleep Test: [Standing By]".to_string()
            };
            let rev_color = if s.diag_session.reverse_sleep_attempted {
                if s.diag_session.reverse_sleep_blocked_by_guard {
                    t.good
                } else {
                    t.danger
                }
            } else {
                t.mute
            };
            ui.label(
                egui::RichText::new(rev_msg)
                    .strong()
                    .color(rev_color)
                    .size(12.0),
            );

            ui.add_space(14.0);

            let rev_rec_msg = if s.diag_session.revert_pressure_triggered {
                if s.diag_session.revert_pressure_verified {
                    "Revert Recovery: [VERIFIED - BASELINE <8%]".to_string()
                } else {
                    "Revert Recovery: [MONITORING RESUME...]".to_string()
                }
            } else {
                "Revert Recovery: [Standing By]".to_string()
            };
            let rev_rec_color = if s.diag_session.revert_pressure_verified {
                t.good
            } else {
                t.mute
            };
            ui.label(
                egui::RichText::new(rev_rec_msg)
                    .strong()
                    .color(rev_rec_color)
                    .size(12.0),
            );
        });

        ui.add_space(10.0);

        // Live Event Timeline Table (Last 10 samples)
        app_card_frame(ui).show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(280.0));
            icon_card_title(
                ui,
                UiIcon::History,
                egui::Color32::from_rgb(168, 85, 247),
                "Live Event Log Stream & Watt Meter",
            );
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .max_height(140.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for smp in s.diag_session.samples.iter().rev().take(10) {
                        let note_display = if smp.note.is_empty() {
                            format!(
                                "{}: Watts={:.1}W, Audio={}, CD={:?}",
                                smp.phase.label(),
                                smp.est_active_watts,
                                smp.audio_render_active,
                                smp.countdown_secs
                            )
                        } else {
                            smp.note.clone()
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("[{:02}s]", smp.second))
                                    .monospace()
                                    .weak(),
                            );
                            ui.label(egui::RichText::new(note_display).size(11.5));
                        });
                    }
                });
        });
    }
    // --------------------------------------------------------
    // STATE 3: COMPLETED (Report & Safe GitHub 1-Click Submission)
    // --------------------------------------------------------
    else if s.diag_session.phase == DiagnosticPhase::Completed {
        // Hero Completion Banner
        let comp_fill = t.raised;
        let comp_stroke = t.raised;
        egui::Frame::new()
            .fill(comp_fill)
            .stroke(egui::Stroke::new(1.0, comp_stroke))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    draw_icon_inline(ui, 20.0, t.good, UiIcon::Check);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{}S AUTOMATED DIAGNOSTIC COMPLETE", s.diag_session.total_secs))
                                .strong()
                                .size(13.5)
                                .color(t.text),
                        );
                        ui.label(
                            egui::RichText::new("Sensor timeline captured, simulated triggers verified, watt profile recorded, and safe GitHub report generated.")
                                .size(11.5)
                                .color(t.text),
                        );
                    });
                });
            });

        ui.add_space(8.0);

        // Quick Verification Summary Ribbon
        ui.horizontal_wrapped(|ui| {
            if s.diag_session.reverse_sleep_attempted {
                let (txt, col) = if s.diag_session.reverse_sleep_inconclusive
                    || s.diag_session.external_audio_polluted_baseline
                {
                    (
                        "Reverse Sleep: INCONCLUSIVE (External Audio Active)",
                        t.accent,
                    )
                } else if s.diag_session.reverse_sleep_blocked_by_guard {
                    (
                        "Reverse Sleep Test: PROTECTED (Guard Blocked Sleep)",
                        t.good,
                    )
                } else {
                    (
                        "Reverse Sleep Test: FAILED (Sleep Allowed During Workload)",
                        t.danger,
                    )
                };
                ui.label(egui::RichText::new(txt).strong().size(11.5).color(col));
                ui.add_space(12.0);
            }

            if s.diag_session.revert_pressure_triggered {
                let (txt, col) = if s.diag_session.revert_pressure_inconclusive
                    || s.diag_session.external_audio_polluted_baseline
                {
                    (
                        "Revert Pressure: INCONCLUSIVE (External Audio Active)",
                        t.accent,
                    )
                } else if s.diag_session.revert_pressure_verified {
                    (
                        "Revert Pressure: VERIFIED (Idle Restored Promptly)",
                        t.accent,
                    )
                } else {
                    (
                        "Revert Pressure: UNVERIFIED (Elevated Load Lingered)",
                        t.accent,
                    )
                };
                ui.label(egui::RichText::new(txt).strong().size(11.5).color(col));
                ui.add_space(12.0);
            }

            if s.diag_session.display_off_simulated_at.is_some()
                || s.diag_session.sleep_simulated_at.is_some()
            {
                ui.label(
                    egui::RichText::new(format!(
                        "Watt Drops: Disp -{:.0}W | Sleep -{:.0}W",
                        s.diag_session.display_off_watt_drop, s.diag_session.sleep_watt_drop
                    ))
                    .strong()
                    .size(11.5)
                    .color(t.accent),
                );
            }
        });

        ui.add_space(6.0);
        app_card_frame(ui).show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(280.0));
            icon_card_title(
                ui,
                UiIcon::Shield,
                t.accent,
                "Diagnostic Findings & Root Cause Analysis",
            );
            ui.add_space(6.0);

            for finding in &s.diag_session.findings {
                let (badge_col, border_col) = match finding.severity {
                    DiagSeverity::Critical => (t.danger, egui::Color32::from_rgb(159, 18, 57)),
                    DiagSeverity::Warning => (t.accent, egui::Color32::from_rgb(180, 83, 9)),
                    DiagSeverity::Info => (t.good, t.good),
                };

                egui::Frame::new()
                    .fill(t.raised)
                    .stroke(egui::Stroke::new(1.0, border_col))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(finding.severity.badge())
                                    .strong()
                                    .color(badge_col),
                            );
                            ui.label(egui::RichText::new(&finding.title).strong().size(12.5));
                        });
                        ui.label(egui::RichText::new(&finding.description).size(11.5));
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Recommendation:")
                                    .strong()
                                    .size(11.5)
                                    .color(t.accent),
                            );
                            ui.label(egui::RichText::new(&finding.recommendation).size(11.5));
                        });
                    });
                ui.add_space(4.0);
            }
        });

        ui.add_space(8.0);

        // Markdown Report Card & Action Buttons
        app_card_frame(ui).show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(280.0));
            icon_card_title(
                ui,
                UiIcon::Copy,
                egui::Color32::from_rgb(168, 85, 247),
                "Generated Diagnostic Report (Markdown)",
            );
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                if icon_button(
                    ui,
                    UiIcon::Copy,
                    egui::Color32::WHITE,
                    "Copy Diagnostic Report",
                    Some(t.accent),
                )
                .clicked()
                {
                    copy_text_reliable(ui.ctx(), &s.diag_session.generated_report);
                    s.set_toast("Full diagnostic report copied to clipboard!");
                }

                if icon_button(
                    ui,
                    UiIcon::Globe,
                    egui::Color32::WHITE,
                    "Report Issue on GitHub",
                    Some(t.good),
                )
                .on_hover_text("Copies full report to clipboard and opens safe GitHub issue creator (no URL length limits)")
                .clicked()
                {
                    // 1. Copy complete unabridged markdown report to clipboard
                    copy_text_reliable(ui.ctx(), &s.diag_session.generated_report);

                    // 2. Save full report locally to file
                    if let Ok(user_profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
                        let report_path = std::path::Path::new(&user_profile).join("agent-power-guard-diagnostic.md");
                        let _ = std::fs::write(&report_path, &s.diag_session.generated_report);
                    }

                    // 3. Inform user via toast
                    s.set_toast("Full report copied to clipboard! Paste (Ctrl+V) into GitHub issue body.");

                    // 4. Generate safe compact prefilled issue URL
                    let safe_url = s.diag_session.build_safe_github_issue_url(
                        if s.detected_specs.os_name.is_empty() { "Windows 11 / Windows 10" } else { &s.detected_specs.os_name },
                        if s.detected_specs.cpu_brand.is_empty() { "Detected CPU" } else { &s.detected_specs.cpu_brand },
                        if s.detected_specs.gpu_name.is_empty() { "Integrated/Dedicated GPU" } else { &s.detected_specs.gpu_name },
                    );
                    open_browser_url(&safe_url);
                }

                if icon_button(
                    ui,
                    UiIcon::Download,
                    t.accent,
                    "Save Report to File",
                    None,
                )
                .clicked()
                {
                    if let Ok(user_profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
                        let report_path = std::path::Path::new(&user_profile).join("agent-power-guard-diagnostic.md");
                        if std::fs::write(&report_path, &s.diag_session.generated_report).is_ok() {
                            s.set_toast(&format!("Report saved to {}", report_path.display()));
                        }
                    }
                }

                if icon_button(
                    ui,
                    UiIcon::Refresh,
                    t.mute,
                    "Run New Test",
                    None,
                )
                .clicked()
                {
                    s.diag_session = DiagnosticSession::default();
                }
            });

            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .max_height(260.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut report_clone = s.diag_session.generated_report.clone();
                    ui.add(
                        egui::TextEdit::multiline(&mut report_clone)
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Monospace)
                            .interactive(true),
                    );
                });
        });
    }
}
