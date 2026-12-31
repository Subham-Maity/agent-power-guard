//! "Restart USB": for lights, a mouse or a headset that hang after sleep.

use super::parts::*;
use super::theme::pal;
use crate::usb::{self, Care, Device, Stage};
use crate::*;
use std::collections::HashSet;

#[derive(Default)]
pub struct View {
    open: bool,
    list: Vec<Device>,
    /// Chosen by hand: the opposite of the default
    changed: HashSet<String>,
}

impl View {
    fn chosen(&self, d: &Device) -> bool {
        d.care != Care::Keep && (d.care == Care::Fine) != self.changed.contains(&d.id)
    }
}

pub fn card_on_dashboard(ui: &mut egui::Ui, s: &mut SharedState, view: &mut View) {
    if !usb::supported() {
        return;
    }
    let stage = usb::stage();
    card(ui, |ui| {
        setting(
            ui,
            "Something stuck after sleep?",
            "Lights, a mouse, a headset or a camera often work again after this, without a restart.",
            |ui| match stage {
                Stage::Running => {
                    hint(ui, "Restarting. This takes a few seconds.");
                    ui.spinner();
                }
                _ if view.open => {}
                _ => {
                    if button(ui, "Restart USB", Kind::Primary).clicked() {
                        usb::forget_result();
                        view.list = usb::list();
                        view.changed.clear();
                        view.open = true;
                    }
                }
            },
        );
        match &stage {
            Stage::Done(back, missing) => result(ui, back, missing),
            Stage::Refused(why) => {
                line(ui);
                hint(ui, format!("Nothing was changed. {}", why));
            }
            Stage::Idle if view.open => choose(ui, s, view),
            _ => {}
        }
        if matches!(stage, Stage::Done(..) | Stage::Refused(_)) && small(ui, "OK").clicked() {
            usb::forget_result();
        }
    });
}

fn choose(ui: &mut egui::Ui, s: &SharedState, view: &mut View) {
    let t = pal(ui);
    line(ui);
    card_title(ui, "Before you start");
    for text in [
        "Use this only when something does not react any more. It is not needed otherwise.",
        "Each device goes off and comes back within a few seconds, one after the other. The mouse and keyboard too.",
        "Finish calls, recordings and prints first. Close your lighting program as well.",
        "Drives and phones are never touched, so no file gets damaged.",
    ] {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 18.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 2.5, t.accent);
            ui.label(egui::RichText::new(text).size(13.0).color(t.soft));
        });
    }
    let in_use = s
        .structured_blockers
        .iter()
        .any(|b| matches!(b.name.as_str(), "Call" | "Recording"));
    if in_use {
        ui.label(
            heavy("The microphone or camera is in use now. Better wait.", 13.5).color(t.danger),
        );
    }
    ui.add_space(4.0);
    if view.list.is_empty() {
        hint(ui, "No USB devices were found.");
    }
    let list = view.list.clone();
    for d in &list {
        let about = match d.care {
            Care::Fine => d.what.to_string(),
            Care::Network => "Your internet would drop for a moment".to_string(),
            Care::Keep => format!("{}, stays connected", d.what),
        };
        let mut on = view.chosen(d);
        setting(ui, &d.name, &about, |ui| {
            if d.care == Care::Keep {
                hint(ui, "Protected");
            } else if toggle(ui, &mut on, &d.name).changed() && !view.changed.remove(&d.id) {
                view.changed.insert(d.id.clone());
            }
        });
    }
    let wanted: Vec<Device> = list.into_iter().filter(|d| view.chosen(d)).collect();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let text = match wanted.len() {
            1 => "Restart 1 device".to_string(),
            n => format!("Restart {} devices", n),
        };
        if !wanted.is_empty() && button(ui, &text, Kind::Primary).clicked() {
            usb::start(wanted);
            view.open = false;
        }
        if button(ui, "Cancel", Kind::Normal).clicked() {
            view.open = false;
        }
        hint(ui, "Your system asks for permission.");
    });
}

fn result(ui: &mut egui::Ui, back: &[String], missing: &[String]) {
    let t = pal(ui);
    line(ui);
    if !back.is_empty() {
        let text = match back.len() {
            1 => "1 device was restarted".to_string(),
            n => format!("{} devices were restarted", n),
        };
        ui.label(heavy(text, 14.0).color(t.text));
        hint(ui, back.join(", "));
        hint(
            ui,
            "Lights still the same? Open your lighting program and click Apply once.",
        );
    }
    if !missing.is_empty() {
        ui.label(heavy("These did not come back", 14.0).color(t.danger));
        hint(ui, missing.join(", "));
        hint(
            ui,
            "Unplug them and plug them in again. If that is not possible, shut down, switch the power off for half a minute and start again.",
        );
    }
}
