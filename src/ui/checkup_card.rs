//! Plug or battery, and settings that are worth a second look.

use super::parts::*;
use super::theme::pal;
use super::Local;
use crate::checkup::{self, Fix, Tip};
use crate::*;

fn look(s: &SharedState) -> Vec<Tip> {
    checkup::tips(&s.config, &s.live_battery_status, s.suggested_thresholds)
}

pub fn power_icon(s: &SharedState) -> UiIcon {
    let b = &s.live_battery_status;
    if b.on_battery() {
        UiIcon::Battery(b.percent.unwrap_or(50))
    } else {
        UiIcon::Plug
    }
}

fn power_color(ui: &egui::Ui, s: &SharedState) -> egui::Color32 {
    let t = pal(ui);
    let b = &s.live_battery_status;
    let low = s.config.low_battery_percent_threshold;
    match b.percent {
        _ if !b.on_battery() => t.good,
        Some(p) if p <= low => t.danger,
        _ => t.accent,
    }
}

/// A plug or a battery with its charge, and the same in words.
pub fn power_badge(ui: &mut egui::Ui, s: &SharedState, size: f32) -> egui::Response {
    let t = pal(ui);
    let color = power_color(ui, s);
    let b = &s.live_battery_status;
    let about = if b.on_battery() {
        "Your charger is not connected, or it gives no power. If it is plugged in, check the cable and the socket."
    } else if b.has_battery {
        "The charger is connected."
    } else {
        "This PC has no battery."
    };
    // Drawn in one piece, so that it looks the same in rows that fill from the right
    let words = ui
        .painter()
        .layout_no_wrap(b.text(), egui::FontId::proportional(size), t.soft);
    let side = size + 4.0;
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(side + 7.0 + words.size().x, words.size().y.max(side) + 2.0),
        egui::Sense::hover(),
    );
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + side / 2.0, rect.center().y),
        egui::vec2(side, side),
    );
    paint_icon(ui.painter(), icon, color, power_icon(s));
    let at = egui::pos2(
        rect.left() + side + 7.0,
        rect.center().y - words.size().y / 2.0,
    );
    ui.painter().galley(at, words, t.soft);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, b.text()));
    resp.on_hover_text(about)
}

fn rows(ui: &mut egui::Ui, s: &mut SharedState, list: &[Tip]) {
    for tip in list {
        setting(ui, &tip.title, tip.about, |ui| {
            let kind = if tip.serious {
                Kind::Primary
            } else {
                Kind::Normal
            };
            if button(ui, tip.button, kind).clicked() {
                checkup::apply(&mut s.config, tip.fix);
                if tip.fix == Fix::Startup {
                    set_startup_task(true);
                }
                s.config_dirty = true;
                s.set_toast("Done.");
            }
            if icon_only(ui, UiIcon::Close, "Do not show this again").clicked() {
                s.config.hidden_tips.push(tip.id.to_string());
                s.config_dirty = true;
            }
        });
    }
}

/// Only what can really go wrong. The rest is one line.
pub fn on_dashboard(ui: &mut egui::Ui, s: &mut SharedState) {
    let (serious, others): (Vec<Tip>, Vec<Tip>) = look(s).into_iter().partition(|t| t.serious);
    if serious.is_empty() && others.is_empty() {
        return;
    }
    card(ui, |ui| {
        if !serious.is_empty() {
            let color = pal(ui).accent;
            icon_card_title(ui, UiIcon::Info, color, "Worth checking");
            rows(ui, s, &serious);
        }
        if !others.is_empty() {
            ui.horizontal(|ui| {
                let text = match others.len() {
                    1 => "1 suggestion for your settings".to_string(),
                    n => format!("{} suggestions for your settings", n),
                };
                hint(ui, text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small(ui, "Show").clicked() {
                        s.page = Page::Timing;
                    }
                });
            });
        }
    });
}

/// What applies right now and why, with all suggestions.
pub fn on_timing(ui: &mut egui::Ui, s: &mut SharedState) {
    card(ui, |ui| {
        card_title(ui, "Right now");
        power_badge(ui, s, 14.0);
        let text = match s.operational_mode {
            OperationalMode::SmartGuard => {
                let times = s.timing_now();
                format!("When you leave: {}.", times)
            }
            OperationalMode::BestPerformance => {
                "Always on is active, so the times below wait until you choose Automatic."
                    .to_string()
            }
            OperationalMode::GuardOff => {
                "The app is off, so the times below wait until you choose Automatic.".to_string()
            }
        };
        hint(ui, text);
        let list = look(s);
        if !list.is_empty() {
            line(ui);
            rows(ui, s, &list);
        }
    });
}

/// Two clicks, and it says so when there is nothing to do.
pub fn reset_button(
    ui: &mut egui::Ui,
    s: &mut SharedState,
    local: &mut Local,
    key: &'static str,
    normal: bool,
    reset: impl FnOnce(&mut SharedState),
) {
    if normal {
        if button(ui, "Reset to default", Kind::Normal).clicked() {
            s.set_toast("Everything here is already at its default.");
        }
    } else if local.confirmed(ui, key, "Reset to default", "Yes, reset this page") {
        reset(s);
        s.config_dirty = true;
        s.set_toast("The defaults are back.");
    }
}
