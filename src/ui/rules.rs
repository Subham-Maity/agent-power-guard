//! What counts as "something is running".

use super::parts::*;
use super::{checkup_card, Local};
use crate::*;

fn percent(ui: &mut egui::Ui, title: &str, v: &mut f32, max: f32, normal: f32) -> bool {
    let mut changed = false;
    setting(ui, title, "", |ui| {
        changed = ui
            .add(
                egui::Slider::new(v, 1.0..=max)
                    .suffix("%")
                    .fixed_decimals(0),
            )
            .changed();
        changed |= back_to(ui, v, normal, &format!("{:.0}%", normal));
    });
    changed
}

fn rate_text(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1} MB/s", v / 1024.0)
    } else {
        format!("{:.0} KB/s", v)
    }
}

fn rate(ui: &mut egui::Ui, title: &str, v: &mut f32, max: f32, normal: f32) -> bool {
    let mut changed = false;
    setting(ui, title, "", |ui| {
        changed = ui
            .add(
                egui::Slider::new(v, 50.0..=max)
                    .logarithmic(true)
                    .custom_formatter(|v, _| rate_text(v))
                    .custom_parser(|t| {
                        let number: f64 = t
                            .trim_end_matches(|c: char| !c.is_ascii_digit())
                            .trim()
                            .parse()
                            .ok()?;
                        Some(if t.to_lowercase().contains('m') {
                            number * 1024.0
                        } else {
                            number
                        })
                    }),
            )
            .changed();
        changed |= back_to(ui, v, normal, &rate_text(normal as f64));
    });
    changed
}

fn words(ui: &mut egui::Ui, title: &str, about: &str, v: &mut String) -> bool {
    ui.label(egui::RichText::new(title).size(14.0));
    if !about.is_empty() {
        hint(ui, about);
    }
    let changed = ui
        .add(
            egui::TextEdit::multiline(v)
                .desired_rows(1)
                .desired_width(f32::INFINITY)
                .hint_text("Names, separated by commas"),
        )
        .changed();
    ui.add_space(6.0);
    changed
}

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    title_row(
        ui,
        "What keeps it awake",
        "Each of these delays sleep while you are away. Short bursts are ignored.",
        |ui| {
            let normal = s.config.rules_are_normal();
            checkup_card::reset_button(ui, s, local, "rules", normal, |s| s.config.reset_rules());
        },
    );
    let normal = AppConfig::default();
    let mut changed = false;
    let c = &mut s.config;

    card(ui, |ui| {
        card_title(ui, "Jobs and agents");
        changed |= toggle_setting(
            ui,
            "Programs that are working",
            "Known tools such as Claude, Node, Cargo, FFmpeg, Ollama or Blender. A program that is only open does not count.",
            &mut c.detect_known_jobs,
        );
        changed |= toggle_setting(
            ui,
            "Agent sessions",
            "Notices when Claude Code, Codex, Gemini CLI or OpenCode write to their session. Only the time is read, never the text.",
            &mut c.detect_agent_sessions,
        );
        changed |= toggle_setting(ui, "My own programs", "", &mut c.cond2_agent_cpu_enabled);
        if c.cond2_agent_cpu_enabled {
            changed |= words(
                ui,
                "Also watch these",
                "Part of the program name is enough.",
                &mut c.agent_keywords,
            );
            changed |= percent(
                ui,
                "Working from",
                &mut c.agent_cpu_threshold,
                50.0,
                normal.agent_cpu_threshold,
            );
        }
    });

    card(ui, |ui| {
        card_title(ui, "Downloads");
        changed |= toggle_setting(ui, "Download programs", "", &mut c.cond3_download_enabled);
        if c.cond3_download_enabled {
            changed |= rate(
                ui,
                "Downloading from",
                &mut c.download_threshold_kbps,
                10_000.0,
                normal.download_threshold_kbps,
            );
            changed |= words(ui, "Which programs", "", &mut c.download_keywords);
        }
    });

    card(ui, |ui| {
        card_title(ui, "The whole PC");
        hint(
            ui,
            "Catches work that no other rule knows. Ignored programs are left out.",
        );
        changed |= toggle_setting(ui, "Busy processor", "", &mut c.cond4_pc_cpu_enabled);
        if c.cond4_pc_cpu_enabled {
            changed |= percent(
                ui,
                "Busy from",
                &mut c.pc_cpu_threshold,
                90.0,
                normal.pc_cpu_threshold,
            );
        }
        changed |= toggle_setting(ui, "Busy disk", "", &mut c.cond5_pc_disk_enabled);
        if c.cond5_pc_disk_enabled {
            changed |= rate(
                ui,
                "Busy from",
                &mut c.pc_disk_threshold_kbps,
                100_000.0,
                normal.pc_disk_threshold_kbps,
            );
        }
        changed |= toggle_setting(
            ui,
            "Busy network",
            "Cannot be told apart by program, so an ignored program still counts here.",
            &mut c.cond6_pc_net_enabled,
        );
        if c.cond6_pc_net_enabled {
            changed |= rate(
                ui,
                "Busy from",
                &mut c.pc_net_threshold_kbps,
                10_000.0,
                normal.pc_net_threshold_kbps,
            );
        }
        if let Some(q) = s.suggested_thresholds {
            line(ui);
            setting(
                ui,
                "Limits that fit this PC",
                &format!(
                    "Measured while it was idle: {:.0}%, {:.1} MB/s and {:.0} KB/s",
                    q.pc_cpu_pct,
                    q.disk_kbps / 1024.0,
                    q.net_kbps
                ),
                |ui| {
                    if button(ui, "Use these", Kind::Normal).clicked() {
                        c.pc_cpu_threshold = q.pc_cpu_pct;
                        c.pc_disk_threshold_kbps = q.disk_kbps;
                        c.pc_net_threshold_kbps = q.net_kbps;
                        changed = true;
                    }
                },
            );
        }
    });

    card(ui, |ui| {
        card_title(ui, "Calls, films and music");
        changed |= toggle_setting(
            ui,
            "Calls and recordings",
            "The microphone or the camera is in use.",
            &mut c.cond11_mic_cam_enabled,
        );
        let mut video = c.cond9_power_requests_enabled && c.respect_display_requests;
        if toggle_setting(
            ui,
            "Films and presentations",
            "A program asks to keep the screen on. Without a sound this counts for half an hour, in full screen longer.",
            &mut video,
        ) {
            c.cond9_power_requests_enabled = video;
            c.respect_display_requests = video;
            changed = true;
        }
        changed |= toggle_setting(
            ui,
            "Sound through the screen",
            "Keeps the screen on while music plays through its speakers.",
            &mut c.protect_monitor_audio,
        );
        let mut limit = |ui: &mut egui::Ui, title: &str, about: &str, mins: &mut u32| {
            setting(ui, title, about, |ui| {
                changed |= choose_minutes(
                    ui,
                    title,
                    mins,
                    &[30, 60, 120, 240, 360, 480],
                    "As long as it plays",
                );
            });
        };
        limit(
            ui,
            "Music without a touch",
            "Then it asks, turns the sound down slowly and lets the PC sleep. Any touch brings the sound back.",
            &mut c.music_limit_mins,
        );
        limit(
            ui,
            "Films without a touch",
            "The same for everything that keeps the screen on.",
            &mut c.video_limit_mins,
        );
    });

    card(ui, |ui| {
        egui::CollapsingHeader::new(heavy("For experts", 15.0))
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(6.0);
                changed |= toggle_setting(
                    ui,
                    "Ignore short bursts",
                    "Counts as busy when enough of the last seconds were busy.",
                    &mut c.cond7_spike_filter_enabled,
                );
                let mut whole =
                    |ui: &mut egui::Ui, title: &str, v: &mut u32, lo: u32, hi: u32, unit: &str| {
                        setting(ui, title, "", |ui| {
                            changed |= ui
                                .add(egui::DragValue::new(v).range(lo..=hi).suffix(unit))
                                .changed();
                        });
                    };
                whole(
                    ui,
                    "Look at the last",
                    &mut c.spike_filter_secs,
                    3,
                    60,
                    " s",
                );
                whole(
                    ui,
                    "Busy when at least",
                    &mut c.filter_busy_count,
                    2,
                    30,
                    " of them are busy",
                );
                whole(
                    ui,
                    "Quiet when at most",
                    &mut c.filter_quiet_count,
                    1,
                    10,
                    " of them are busy",
                );
                whole(
                    ui,
                    "Report a silent task after",
                    &mut c.lease_idle_mins,
                    5,
                    60,
                    " min",
                );
                changed |= toggle_setting(
                    ui,
                    "End silent tasks",
                    "A task started with a process that does nothing any more.",
                    &mut c.lease_auto_expire_enabled,
                );
                line(ui);
                changed |= words(
                    ui,
                    "Call programs",
                    "Count even when you are muted.",
                    &mut c.mic_meeting_apps,
                );
                changed |= words(
                    ui,
                    "Recording programs",
                    "Count while there is sound. Screen recorders also count while they write their file.",
                    &mut c.mic_creative_apps,
                );
                changed |= words(
                    ui,
                    "Disk use that never counts",
                    "",
                    &mut c.disk_noise_processes,
                );
                changed |= words(
                    ui,
                    "Network adapters",
                    "Empty means the one with internet.",
                    &mut c.nic_allowlist_override,
                );
                changed |= words(
                    ui,
                    "System programs",
                    "Never count, part of the name is enough.",
                    &mut c.ignored_processes,
                );
            });
    });
    s.config_dirty |= changed;
}
