//! Start with the system, updates and removal.

use super::parts::*;
use super::theme::pal;
use super::{checkup_card, Local};
use crate::*;

pub fn page(
    ui: &mut egui::Ui,
    s: &mut SharedState,
    local: &mut Local,
    state: &Arc<Mutex<SharedState>>,
) {
    let t = pal(ui);
    let version = env!("CARGO_PKG_VERSION");
    title_row(
        ui,
        "App and updates",
        &format!("Version {}", version),
        |_| {},
    );

    card(ui, |ui| {
        if toggle_setting(
            ui,
            "Start with the system",
            "Runs quietly in the tray.",
            &mut s.config.run_at_startup,
        ) {
            s.config_dirty = true;
            set_startup_task(s.config.run_at_startup);
        }
        s.config_dirty |= toggle_setting(ui, "Dark colours", "", &mut s.config.dark_mode);
        setting(ui, "Settings and data", "", |ui| {
            if button(ui, "Open folder", Kind::Normal).clicked() {
                if let Some(dir) = get_config_path().parent() {
                    super::open_folder(dir);
                }
            }
        });
    });

    card(ui, |ui| {
        card_title(ui, "If something is not right");
        setting(
            ui,
            "Start fresh",
            "All times and rules go back to their default. Your ignored programs, connected tools, notifications and history stay.",
            |ui| {
                let normal = s.config.timing_is_normal() && s.config.rules_are_normal();
                checkup_card::reset_button(ui, s, local, "all", normal, |s| {
                    s.config.reset_timing();
                    s.config.reset_rules();
                    s.config.hidden_tips.clear();
                    s.apply_profile(PowerMode::Balanced);
                });
            },
        );
        setting(
            ui,
            "Report for someone who helps you",
            "Your settings and what happened in the last 24 hours, with the names of programs. No keys and no addresses. Nothing is sent, it is only copied.",
            |ui| {
                if button(ui, "Copy a report", Kind::Normal).clicked() {
                    let now = now_epoch();
                    let parts = s.story.between(now.saturating_sub(86_400), now + 1);
                    let text = checkup::report(
                        &s.config,
                        &s.live_battery_status.text(),
                        &s.timing_now(),
                        &story::to_table(&parts, local_offset_secs()),
                    );
                    copy_text_reliable(ui.ctx(), &text);
                    s.set_toast("Copied. Paste it into a chat or an issue.");
                }
            },
        );
    });

    card(ui, |ui| {
        card_title(ui, "Updates");
        let text = match (&s.update_available, &s.update_latest_tag) {
            (Some(new), _) => format!("Version {} is available.", new),
            (None, Some(tag)) if !is_newer_version(tag, version) => {
                "You have the newest version.".to_string()
            }
            _ => "Not checked yet.".to_string(),
        };
        let new = s.update_available.clone();
        let ready = s.update_downloaded_path.clone();
        setting(
            ui,
            &text,
            s.update_check_status_msg.clone().as_deref().unwrap_or(""),
            |ui| {
                if s.update_download_in_progress || s.update_check_in_progress {
                    ui.spinner();
                } else if let Some(path) = &ready {
                    if button(ui, "Install and restart", Kind::Primary).clicked() {
                        if let Err(e) = install_downloaded_update(path) {
                            s.set_toast(e);
                        }
                    }
                } else if let Some(tag) = &new {
                    if button(ui, "Download", Kind::Primary).clicked() {
                        trigger_update_download_locked(s, Arc::clone(state), Some(tag.clone()));
                    }
                } else if button(ui, "Check now", Kind::Normal).clicked() {
                    trigger_update_check_locked(s, Arc::clone(state));
                }
            },
        );
        s.config_dirty |= toggle_setting(
            ui,
            "Look for updates every day",
            "Asks GitHub. Nothing about you is sent.",
            &mut s.config.check_for_updates,
        );
        if !s.available_releases.is_empty() {
            ui.collapsing("All versions", |ui| {
                let mut wanted = None;
                for r in &s.available_releases {
                    ui.horizontal(|ui| {
                        ui.label(heavy(&r.tag, 13.0));
                        ui.label(
                            egui::RichText::new(&r.published_at)
                                .size(12.0)
                                .color(t.mute),
                        );
                        if r.tag.trim_start_matches('v') == version {
                            ui.label(egui::RichText::new("installed").size(12.0).color(t.good));
                        } else if !s.update_download_in_progress && small(ui, "Download").clicked()
                        {
                            wanted = Some(r.tag.clone());
                        }
                    });
                }
                if let Some(tag) = wanted {
                    trigger_update_download_locked(s, Arc::clone(state), Some(tag));
                }
            });
        }
    });

    card(ui, |ui| {
        #[cfg(windows)]
        setting(
            ui,
            "Sound drivers that block sleep",
            "Some drivers stop Windows from sleeping by themselves. Tells Windows to ignore the known ones. Needs administrator rights.",
            |ui| {
                if button(ui, "Ignore them", Kind::Normal).clicked() {
                    match override_audio_browser_power_requests() {
                        Ok(n) => s.set_toast(format!("Windows now ignores {} of them.", n)),
                        Err(e) => s.set_toast(e),
                    }
                }
            },
        );
        setting(
            ui,
            "Remove the app",
            "Asks first, and puts your system settings back.",
            |ui| {
                if button(ui, "Uninstall", Kind::Danger).clicked() {
                    s.uninstall_status_msg = None;
                    s.show_uninstall_modal = true;
                }
            },
        );
    });
}
