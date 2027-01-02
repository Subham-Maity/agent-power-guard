//! After how long the screen turns off and the PC sleeps.

use super::parts::*;
use super::theme::pal;
use super::{checkup_card, profile_text, Local};
use crate::*;

fn seconds(
    ui: &mut egui::Ui,
    v: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    normal: u32,
) -> bool {
    let moved = ui
        .add(
            egui::Slider::new(v, range)
                .logarithmic(true)
                .custom_formatter(|v, _| match v as u32 {
                    s if s < 60 => format!("{} s", s),
                    s if s < 3600 && s % 60 == 0 => format!("{} min", s / 60),
                    s if s < 3600 => format!("{} min {} s", s / 60, s % 60),
                    s => format!("{} h {} min", s / 3600, s % 3600 / 60),
                })
                // Typing a plain number means minutes.
                .custom_parser(|t| {
                    let t = t.trim();
                    let number: f64 = t
                        .trim_end_matches(|c: char| c.is_alphabetic() || c == ' ')
                        .parse()
                        .ok()?;
                    Some(if t.ends_with('s') {
                        number
                    } else {
                        number * 60.0
                    })
                }),
        )
        .changed();
    back_to(ui, v, normal, &checkup::span(normal)) || moved
}

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    let t = pal(ui);
    title_row(
        ui,
        "When to sleep",
        "The time is counted from your last key press or mouse move.",
        |ui| {
            if button(ui, "Try it: 15 seconds", Kind::Normal)
                .on_hover_text(
                    "Sleeps after 15 seconds, one time. Your own times come back by themselves.",
                )
                .clicked()
            {
                s.try_it();
            }
            let normal = s.config.timing_is_normal();
            checkup_card::reset_button(ui, s, local, "timing", normal, |s| {
                s.config.reset_timing();
                s.trial_until = None;
            });
        },
    );
    checkup_card::on_timing(ui, s);
    card(ui, |ui| {
        card_title(ui, "Profile");
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 24.0) / 4.0;
            for p in [
                PowerMode::Balanced,
                PowerMode::Work,
                PowerMode::Night,
                PowerMode::Away,
            ] {
                if choice(ui, p.name(), profile_text(p), s.config.active_mode == p, w).clicked() {
                    s.apply_profile(p);
                }
            }
        });
        ui.add_space(4.0);
        let c = &mut s.config;
        let mut own = false;
        s.config_dirty |= toggle_setting(
            ui,
            "Turn the screen off first",
            "Also sets the screen timer of the system. Your old value comes back when the app is off.",
            &mut c.cond8_monitor_timeout_enabled,
        );
        if c.cond8_monitor_timeout_enabled {
            setting(ui, "Screen off after", "", |ui| {
                own |= ui
                    .add(
                        egui::Slider::new(&mut c.monitor_timeout_mins, 1..=60)
                            .logarithmic(true)
                            .suffix(" min"),
                    )
                    .changed();
                if c.active_mode == PowerMode::Custom {
                    own |= back_to(ui, &mut c.monitor_timeout_mins, 2, "2 minutes");
                }
            });
        }
        setting(ui, "Sleep after", "", |ui| {
            let normal = match c.active_mode {
                PowerMode::Custom => 180,
                _ => c.idle_threshold_secs,
            };
            own |= seconds(ui, &mut c.idle_threshold_secs, 10..=10_800, normal);
        });
        setting(
            ui,
            "Warning before sleep",
            "Time to press \"Stay awake\"",
            |ui| {
                own |= seconds(ui, &mut c.grace_period_secs, 5..=60, 30);
            },
        );
        if own {
            c.active_mode = PowerMode::Custom;
            s.config_dirty = true;
        }
    });

    card(ui, |ui| {
        card_title(ui, "After a job");
        s.config_dirty |= toggle_setting(
            ui,
            "Sleep as soon as an agent is done",
            "Without waiting the full time again, if you are away.",
            &mut s.config.sleep_after_lease,
        );
        setting(
            ui,
            "After waking up by itself",
            "Sleep again if nobody comes",
            |ui| {
                s.config_dirty |= seconds(ui, &mut s.config.unattended_wake_secs, 30..=300, 120);
            },
        );
    });

    card(ui, |ui| {
        card_title(ui, "At night");
        let c = &mut s.config;
        let mut changed = toggle_setting(
            ui,
            "Sleep sooner at night",
            "Uses a shorter time between these hours.",
            &mut c.quiet_hours_enabled,
        );
        if c.quiet_hours_enabled {
            setting(ui, "From, until", "For example 23:00 and 07:00", |ui| {
                for v in [&mut c.quiet_hours_end, &mut c.quiet_hours_start] {
                    changed |= ui
                        .add(egui::TextEdit::singleline(v).desired_width(58.0))
                        .changed();
                }
            });
            setting(ui, "Profile at night", "", |ui| {
                for p in [PowerMode::Away, PowerMode::Night] {
                    if chip(ui, p.name(), c.quiet_hours_mode == p).clicked() {
                        c.quiet_hours_mode = p;
                        changed = true;
                    }
                }
            });
        }
        s.config_dirty |= changed;
    });

    if s.live_battery_status.has_battery {
        card(ui, |ui| {
            card_title(ui, "On battery");
            let c = &mut s.config;
            let mut changed = toggle_setting(
                ui,
                "Sleep sooner on battery",
                "While the charger is not connected.",
                &mut c.battery_profile_enabled,
            );
            if c.battery_profile_enabled {
                let about = if c.battery_idle_threshold_secs >= c.idle_threshold_secs {
                    "Not shorter than your normal time, so nothing changes on battery."
                } else {
                    ""
                };
                setting(ui, "Sleep after", about, |ui| {
                    changed |= seconds(ui, &mut c.battery_idle_threshold_secs, 10..=1800, 180);
                });
            }
            changed |= toggle_setting(
                ui,
                "Sleep when the battery is almost empty",
                "Even while something is running, so that nothing is lost. Not while you use the PC.",
                &mut c.low_battery_auto_sleep_enabled,
            );
            if c.low_battery_auto_sleep_enabled {
                setting(ui, "Almost empty means", "", |ui| {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut c.low_battery_percent_threshold, 5..=30)
                                .suffix("%"),
                        )
                        .changed();
                    changed |= back_to(ui, &mut c.low_battery_percent_threshold, 15, "15%");
                });
            }
            s.config_dirty |= changed;
        });
    }

    card(ui, |ui| {
        card_title(ui, "Wake the PC at a set time");
        hint(
            ui,
            "For a backup or a nightly build. It sleeps again when that is done.",
        );
        let mut remove = None;
        for w in &s.config.wake_timers {
            ui.horizontal(|ui| {
                ui.label(heavy(&w.time_str, 14.0).color(t.text));
                ui.label(egui::RichText::new("every day").color(t.mute));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small(ui, "Remove").clicked() {
                        remove = Some(w.id.clone());
                    }
                });
            });
        }
        if let Some(id) = remove {
            remove_os_wake(&id);
            s.config.wake_timers.retain(|w| w.id != id);
            s.config_dirty = true;
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut local.new_wake)
                    .desired_width(70.0)
                    .hint_text("02:00"),
            );
            if button(ui, "Add", Kind::Normal).clicked() {
                match tidy_time(&local.new_wake) {
                    Some(time) => {
                        let timer = WakeTimer {
                            id: now_epoch().to_string(),
                            label: format!("Wake at {}", time),
                            time_str: time,
                            enabled: true,
                        };
                        schedule_os_wake(&timer);
                        s.config.wake_timers.push(timer);
                        s.config_dirty = true;
                        local.new_wake.clear();
                    }
                    None => s.set_toast("Write the time like 02:00."),
                }
            }
        });
    });
}

fn tidy_time(text: &str) -> Option<String> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{:02}:{:02}", h, m))
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_are_checked() {
        assert_eq!(super::tidy_time(" 2:05 ").as_deref(), Some("02:05"));
        assert_eq!(super::tidy_time("24:00"), None);
        assert_eq!(super::tidy_time("2; calc"), None);
    }
}
