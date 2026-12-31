//! Programs that never keep the PC awake, and suggestions for that list.

use super::parts::*;
use super::theme::pal;
use super::Local;
use crate::advisor::{self, Advisor};
use crate::*;

pub fn page(
    ui: &mut egui::Ui,
    s: &mut SharedState,
    local: &mut Local,
    state: &Arc<Mutex<SharedState>>,
) {
    title_row(
        ui,
        "Ignored programs",
        "These never keep the PC awake, whatever they do. A live wallpaper is a good example.",
        |_| {},
    );
    list(ui, s, local);
    suggestions(ui, s, state);
    model(ui, s);
}

fn list(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    let t = pal(ui);
    card(ui, |ui| {
        card_title(ui, "Your list");
        if s.config.ignored_apps.is_empty() {
            hint(
                ui,
                "Empty. Add a program below or choose Ignore on the dashboard.",
            );
        }
        let mut remove = None;
        for app in &s.config.ignored_apps {
            ui.horizontal(|ui| {
                ui.label(heavy(jobs::friendly_name(app), 14.0).color(t.text));
                ui.label(egui::RichText::new(app).size(12.0).color(t.mute));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small(ui, "Remove").clicked() {
                        remove = Some(app.clone());
                    }
                });
            });
        }
        if let Some(app) = remove {
            s.unignore_app(&app);
        }
        line(ui);
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut local.new_ignored)
                    .desired_width(260.0)
                    .hint_text("Program name, for example wallpaper64.exe"),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (button(ui, "Add", Kind::Primary).clicked() || enter)
                && !local.new_ignored.trim().is_empty()
            {
                s.ignore_app(&local.new_ignored);
                local.new_ignored.clear();
            }
        });
        // Running programs to choose from
        let mut running: Vec<String> = Vec::new();
        for p in s.top_processes.iter().filter(|p| !p.is_ignored) {
            // Parts of the system itself cannot be ignored in a useful way.
            let own = p.name.starts_with("agent-power-gua");
            if own || p.name.starts_with("kworker") {
                continue;
            }
            if !running.contains(&p.name) {
                running.push(p.name.clone());
            }
        }
        if !running.is_empty() {
            hint(ui, "Busy right now:");
            let mut add = None;
            ui.horizontal_wrapped(|ui| {
                for name in running.iter().take(8) {
                    if chip(ui, &format!("+ {}", jobs::friendly_name(name)), false)
                        .on_hover_text(name)
                        .clicked()
                    {
                        add = Some(name.clone());
                    }
                }
            });
            if let Some(name) = add {
                s.ignore_app(&name);
            }
        }
    });
}

fn suggestions(ui: &mut egui::Ui, s: &mut SharedState, state: &Arc<Mutex<SharedState>>) {
    let t = pal(ui);
    let evidence = advisor::collect(&s.block_history, &s.config.ignored_apps, now_epoch());
    card(ui, |ui| {
        ui.horizontal(|ui| {
            card_title(ui, "Suggestions from your history");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if s.advisor_busy {
                    ui.spinner();
                    hint(ui, "Checking. This can take a minute.");
                } else if s.config.advisor != Advisor::Off
                    && !evidence.is_empty()
                    && button(ui, "Check now", Kind::Primary).clicked()
                {
                    advisor::start(s, Arc::clone(state), evidence.clone());
                }
            });
        });
        hint(
            ui,
            "Programs that kept the PC awake in the last 14 days while you were away.",
        );
        if let Some(e) = &s.advisor_error {
            ui.label(egui::RichText::new(e).color(t.danger));
        }
        if evidence.is_empty() {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Nothing yet.").color(t.soft));
        }
        let mut ignore = None;
        let mut keep = None;
        for e in evidence.iter().take(12) {
            line(ui);
            let verdict = s
                .config
                .suggestions
                .iter()
                .find(|x| jobs::program_stem(&x.process) == jobs::program_stem(&e.process));
            let facts = format!(
                "Kept the PC awake {} in total, {} times. {}",
                format_human_duration(e.total_secs),
                e.times,
                e.how.join(", ")
            );
            setting(ui, &e.label, &facts, |ui| {
                if button(
                    ui,
                    "Ignore",
                    if verdict.is_some_and(|v| v.ignore) {
                        Kind::Primary
                    } else {
                        Kind::Normal
                    },
                )
                .clicked()
                {
                    ignore = Some(e.process.clone());
                }
                if verdict.is_some_and(|v| v.ignore) && button(ui, "Keep", Kind::Normal).clicked() {
                    keep = Some(e.process.clone());
                }
            });
            if let Some(v) = verdict {
                let (color, word) = if v.ignore {
                    (t.accent, "Can be ignored")
                } else {
                    (t.good, "Better keep it")
                };
                status_dot(
                    ui,
                    color,
                    &format!(
                        "{}. {} ({}, {} confidence)",
                        word, v.reason, v.by, v.confidence
                    ),
                );
            }
        }
        if let Some(p) = ignore {
            s.ignore_app(&p);
        }
        if let Some(p) = keep {
            if let Some(v) = s.config.suggestions.iter_mut().find(|x| x.process == p) {
                v.ignore = false;
                v.reason = "You chose to keep it.".to_string();
                v.by = "you".to_string();
                v.confidence = "high".to_string();
                s.config_dirty = true;
            }
        }
    });
}

fn model(ui: &mut egui::Ui, s: &mut SharedState) {
    card(ui, |ui| {
        card_title(ui, "Let a model judge them");
        hint(
            ui,
            "It gets the measurements from your history, looks unknown programs up on the web and says which ones you can ignore. You always decide.",
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 16.0) / 3.0;
            for (kind, title, about) in [
                (Advisor::Off, "No model", "Only shows the measurements"),
                (
                    Advisor::ClaudeCode,
                    "Claude Code",
                    "Best answers. Uses a little of your plan",
                ),
                (
                    Advisor::Local,
                    "Model on this PC",
                    "Ollama or LM Studio. Costs nothing",
                ),
            ] {
                if choice(ui, title, about, s.config.advisor == kind, w).clicked() {
                    s.config.advisor = kind;
                    s.config_dirty = true;
                    s.advisor_error = None;
                }
            }
        });
        if s.config.advisor == Advisor::Off {
            return;
        }
        ui.add_space(4.0);
        let mut changed = toggle_setting(
            ui,
            "Check by itself",
            "When a new program has kept the PC awake for more than 10 minutes. At most once an hour, and only while you are here.",
            &mut s.config.advisor_auto,
        );
        if s.config.advisor == Advisor::Local {
            setting(ui, "Address", "Empty finds Ollama and LM Studio", |ui| {
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut s.config.advisor_url)
                            .desired_width(230.0)
                            .hint_text("http://127.0.0.1:11434"),
                    )
                    .changed();
            });
            setting(ui, "Model", "Empty takes the first one", |ui| {
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut s.config.advisor_model)
                            .desired_width(230.0)
                            .hint_text("qwen3:4b"),
                    )
                    .changed();
            });
        }
        s.config_dirty |= changed;
        hint(
            ui,
            if s.config.advisor == Advisor::Local {
                "Sent to the web: only the names of the programs, to DuckDuckGo and Wikipedia."
            } else {
                "Sent to Claude: program names, their maker and the measurements. No files and no window titles."
            },
        );
    });
}
