//! What is happening now, the modes and the live graphs.

use super::parts::*;
use super::theme::pal;
use super::{blocker_text, clock, headline, insights, profile_text, Local};
use crate::*;

fn percent(v: f32) -> String {
    format!("{:.0}%", v)
}

fn rate(kbps: f32) -> String {
    if kbps >= 1000.0 {
        format!("{:.1} MB/s", kbps / 1024.0)
    } else {
        format!("{:.0} KB/s", kbps)
    }
}

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    title_row(ui, "Dashboard", "", |ui| {
        if button(ui, "Sleep now", Kind::Normal).clicked() {
            super::sleep_soon();
        }
        if button(ui, "Screen off", Kind::Normal).clicked() {
            super::screen_off_soon();
        }
        ui.add_space(8.0);
        super::checkup_card::power_badge(ui, s, 13.0);
    });
    now(ui, s);
    super::checkup_card::on_dashboard(ui, s);
    modes(ui, s);
    super::usb_card::card_on_dashboard(ui, s, &mut local.usb);
    graphs(ui, s);
    programs(ui, s);
    hold_still(ui, &mut local.insights_place);
    insights::section(ui, s, local);
}

/// Reasons above come and go. Whoever reads further down should not lose the line.
fn hold_still(ui: &mut egui::Ui, place: &mut Option<f32>) {
    let top = ui.cursor().top();
    let now = top - ui.min_rect().top();
    let moved = now - place.replace(now).unwrap_or(now);
    if moved.abs() > 0.5 && top < ui.clip_rect().center().y {
        ui.scroll_with_delta_animation(
            egui::vec2(0.0, -moved),
            egui::style::ScrollAnimation::none(),
        );
    }
}

fn now(ui: &mut egui::Ui, s: &mut SharedState) {
    let t = pal(ui);
    card(ui, |ui| {
        ui.label(heavy(headline(s), 23.0).color(t.text));
        let automatic = s.operational_mode == OperationalMode::SmartGuard;
        let about = match s.operational_mode {
            OperationalMode::GuardOff => {
                "Your system's own power settings apply. Choose Automatic to switch the app on."
                    .to_string()
            }
            OperationalMode::BestPerformance => match s.eval_state.best_perf_until_epoch_secs {
                Some(until) => format!(
                    "The screen and the PC stay on for another {}.",
                    format_human_duration(until.saturating_sub(now_epoch()))
                ),
                None => "The screen and the PC stay on until you choose Automatic.".to_string(),
            },
            _ if s.human_present => format!("When you leave: {}.", s.timing_now()),
            _ if s.all_conditions_pass => "Nothing is running and nobody is here.".to_string(),
            _ if s.screen_kept_on => "The screen and the PC stay on until this ends.".to_string(),
            _ => "The screen may turn off. The PC stays awake until this ends.".to_string(),
        };
        ui.label(egui::RichText::new(about).size(13.5).color(t.soft));
        if automatic && s.all_conditions_pass && !s.human_present {
            ui.add_space(6.0);
            let left = s.countdown_secs as f32 / s.countdown_max.max(1) as f32;
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 4.0, t.raised);
            let mut done = rect;
            done.set_width(rect.width() * left.clamp(0.0, 1.0));
            ui.painter().rect_filled(done, 4.0, t.accent);
            resp.on_hover_text(clock(s.countdown_secs));
        }

        let reasons: Vec<BlockerInfo> = s
            .structured_blockers
            .iter()
            .filter(|b| b.condition != 1)
            .cloned()
            .collect();
        if automatic && !reasons.is_empty() {
            line(ui);
            hint(
                ui,
                if s.human_present {
                    "Running now. This would keep the PC awake if you left:"
                } else {
                    "This keeps the PC awake:"
                },
            );
            for b in reasons {
                ui.horizontal(|ui| {
                    status_dot(ui, t.accent, "");
                    ui.label(egui::RichText::new(blocker_text(&b)).color(t.text));
                    let since = if b.since_secs >= 60 {
                        format!("{}, for {}", b.value, format_human_duration(b.since_secs))
                    } else {
                        b.value.clone()
                    };
                    ui.label(egui::RichText::new(since).size(12.5).color(t.mute));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(target) = &b.ignore_target {
                            if small(ui, "Ignore")
                                .on_hover_text(format!(
                                    "{} will never keep the PC awake again",
                                    jobs::friendly_name(target)
                                ))
                                .clicked()
                            {
                                s.ignore_app(target);
                            }
                        }
                        if b.name == "Agent Lease" && small(ui, "End").clicked() {
                            s.agent_lease_until = None;
                            s.agent_lease_reason.clear();
                            s.agent_lease_pid = None;
                        }
                        if b.name == "Paused" && small(ui, "End").clicked() {
                            s.postponed_until = None;
                        }
                        if b.name == "Keep awake" && small(ui, "End").clicked() {
                            s.config.stay_awake_until_epoch_secs = None;
                            s.config_dirty = true;
                        }
                    });
                });
            }
        }
    });
}

fn modes(ui: &mut egui::Ui, s: &mut SharedState) {
    card(ui, |ui| {
        card_title(ui, "Mode");
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 16.0) / 3.0;
            for (mode, title, about) in [
                (
                    OperationalMode::SmartGuard,
                    "Automatic",
                    "Sleeps when you are away and nothing is running",
                ),
                (
                    OperationalMode::BestPerformance,
                    "Always on",
                    "The screen and the PC never turn off",
                ),
                (OperationalMode::GuardOff, "Off", "The app does nothing"),
            ] {
                if choice(ui, title, about, s.operational_mode == mode, w).clicked() {
                    s.set_operational_mode(mode, None);
                }
            }
        });
        if s.operational_mode == OperationalMode::BestPerformance {
            ui.horizontal(|ui| {
                hint(ui, "Go back to Automatic after");
                let until = s.eval_state.best_perf_until_epoch_secs;
                for hours in [1u64, 2, 4] {
                    if chip(ui, &format!("{} h", hours), false).clicked() {
                        s.set_operational_mode(OperationalMode::BestPerformance, Some(hours));
                    }
                }
                if chip(ui, "Never", until.is_none()).clicked() {
                    s.set_operational_mode(OperationalMode::BestPerformance, None);
                }
            });
        }
        ui.add_space(4.0);
        card_title(ui, "How long to wait");
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 24.0) / 4.0;
            for p in [
                PowerMode::Balanced,
                PowerMode::Work,
                PowerMode::Night,
                PowerMode::Away,
            ] {
                // A profile only does something in Automatic, so it is only shown as active there.
                let active =
                    s.config.active_mode == p && s.operational_mode == OperationalMode::SmartGuard;
                if choice(ui, p.name(), profile_text(p), active, w).clicked() {
                    s.apply_profile(p);
                }
            }
        });
        if s.config.active_mode == PowerMode::Custom {
            hint(ui, format!("Your own times: {}.", s.config.timing_text()));
        }
    });
}

fn graphs(ui: &mut egui::Ui, s: &mut SharedState) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        card_title(ui, "Performance");
        hint(
            ui,
            "The last 5 minutes. From the dashed line on, it counts as busy.",
        );
    });
    let values = |h: &VecDeque<f32>| h.iter().copied().collect::<Vec<f32>>();
    let c = &s.config;
    let limit = |on: bool, v: f32| on.then_some(v);
    let mem = format!(
        "{:.1} of {:.0} GB in use",
        s.live_mem_used_gb, s.live_mem_total_gb
    );
    let gpu = match (&s.gpu_unavailable, s.gpu_power_mw) {
        (Some(_), _) => "No reading from this graphics card".to_string(),
        (None, Some(mw)) => format!("{:.0} W. Never keeps the PC awake", mw as f32 / 1000.0),
        (None, None) => "Never keeps the PC awake".to_string(),
    };
    let disk_note = if s.top_disk_kbps > 1.0 {
        format!("Mostly {}", jobs::friendly_name(&s.top_disk_proc))
    } else {
        "Quiet".to_string()
    };
    let cpu_note = s
        .top_processes
        .iter()
        .find(|p| !p.is_ignored)
        .map(|p| format!("Mostly {}", jobs::friendly_name(&p.name)))
        .unwrap_or_else(|| "Quiet".to_string());
    let list = [
        Graph {
            label: "Processor",
            note: &cpu_note,
            values: values(&s.history_pc_cpu),
            top: Some(100.0),
            limit: limit(c.cond4_pc_cpu_enabled, c.pc_cpu_threshold),
            show: percent,
        },
        Graph {
            label: "Memory",
            note: &mem,
            values: values(&s.history_mem),
            top: Some(100.0),
            limit: None,
            show: percent,
        },
        Graph {
            label: "Graphics card",
            note: &gpu,
            values: values(&s.history_gpu),
            top: Some(100.0),
            limit: None,
            show: percent,
        },
        Graph {
            label: "Disk",
            note: &disk_note,
            values: values(&s.history_pc_disk),
            top: None,
            limit: limit(c.cond5_pc_disk_enabled, c.pc_disk_threshold_kbps),
            show: rate,
        },
        Graph {
            label: "Network",
            note: "All programs together",
            values: values(&s.history_pc_net),
            top: None,
            limit: limit(c.cond6_pc_net_enabled, c.pc_net_threshold_kbps),
            show: rate,
        },
        Graph {
            label: "Agents and jobs",
            note: "The busiest job",
            values: values(&s.history_agent_cpu),
            top: None,
            limit: None,
            show: percent,
        },
    ];
    let cells: Vec<Box<dyn FnOnce(&mut egui::Ui) + '_>> = list
        .into_iter()
        .map(|g| Box::new(move |ui: &mut egui::Ui| graph(ui, g)) as Box<dyn FnOnce(&mut egui::Ui)>)
        .collect();
    grid(ui, 270.0, cells);
}

fn programs(ui: &mut egui::Ui, s: &mut SharedState) {
    let t = pal(ui);
    // One line per program, however many processes it has
    let mut rows: Vec<(String, String, f32, bool)> = Vec::new();
    for p in &s.top_processes {
        let name = jobs::friendly_name(&p.name);
        match rows.iter_mut().find(|r| r.0 == name) {
            Some(r) => r.2 += p.cpu_pct,
            None => rows.push((name, p.name.clone(), p.cpu_pct, p.is_ignored)),
        }
    }
    const SHOWN: usize = 6;
    const ROW: f32 = 30.0;
    card(ui, |ui| {
        card_title(ui, "Busiest right now");
        // Always the same height, otherwise everything below jumps every second
        let missing = SHOWN.saturating_sub(rows.len()) as f32;
        for (name, process, cpu, ignored) in rows.into_iter().take(SHOWN) {
            ui.horizontal(|ui| {
                ui.set_height(ROW);
                ui.label(egui::RichText::new(name).color(t.text));
                ui.label(
                    egui::RichText::new(process.clone())
                        .size(12.0)
                        .color(t.mute),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ignored {
                        ui.label(
                            egui::RichText::new("does not count")
                                .size(12.5)
                                .color(t.mute),
                        );
                    } else if small(ui, "Ignore").clicked() {
                        s.ignore_app(&process);
                    }
                    ui.label(egui::RichText::new(format!("{:.1}%", cpu)).color(t.soft));
                });
            });
        }
        ui.add_space(missing * (ROW + ui.spacing().item_spacing.y));
    });
}
