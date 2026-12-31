//! Connects coding tools, so that they say when they start and finish.

use super::parts::*;
use super::theme::pal;
use super::Local;
use crate::agents::{Link, TOOLS};
use crate::*;

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    let t = pal(ui);
    title_row(
        ui,
        "Coding tools",
        "Connected tools tell this app when a task starts and when it is done. Without this it still works, but has to guess.",
        |_| {},
    );
    if local
        .links_read
        .is_none_or(|at| at.elapsed() > Duration::from_secs(10))
    {
        local.links = TOOLS.iter().map(|x| x.link()).collect();
        local.links_read = Some(Instant::now());
    }

    let working = s.agent_reports.lines();
    if !working.is_empty() {
        card(ui, |ui| {
            card_title(ui, "Working now");
            for name in &working {
                status_dot(ui, t.good, name);
            }
        });
    }

    card(ui, |ui| {
        card_title(ui, "Found on this PC");
        let mut any = false;
        for (i, tool) in TOOLS.iter().enumerate() {
            let link = local.links.get(i).copied().unwrap_or(Link::NotInstalled);
            if link == Link::NotInstalled {
                continue;
            }
            if any {
                line(ui);
            }
            any = true;
            let about = if tool.uses_hooks() {
                "Reports by itself. Costs no tokens."
            } else {
                "The agent is asked to report through MCP. This depends on the model."
            };
            let mut act: Option<bool> = None;
            setting(ui, tool.name, about, |ui| match link {
                Link::Connected => {
                    if button(ui, "Disconnect", Kind::Normal).clicked() {
                        act = Some(false);
                    }
                    status_dot(ui, t.good, "Connected");
                }
                Link::OtherCopy => {
                    if button(ui, "Connect again", Kind::Primary).clicked() {
                        act = Some(true);
                    }
                    status_dot(ui, t.accent, "New version, connect once more");
                }
                _ => {
                    if button(ui, "Connect", Kind::Primary).clicked() {
                        act = Some(true);
                    }
                }
            });
            if let Some(connect) = act {
                let result = if connect {
                    tool.connect().map(|_| format!("Connected. {}", tool.after))
                } else {
                    tool.disconnect().map(|_| "Disconnected.".to_string())
                };
                local.tool_message = Some((i, result));
                local.links_read = None;
            }
            if let Some((_, result)) = local.tool_message.as_ref().filter(|(n, _)| *n == i) {
                match result {
                    Ok(m) => ui.label(egui::RichText::new(m).size(12.5).color(t.good)),
                    Err(m) => ui.label(egui::RichText::new(m).size(12.5).color(t.danger)),
                };
            }
        }
        if !any {
            hint(ui, "No known coding tool was found.");
        }
        line(ui);
        hint(
            ui,
            "Connect adds one entry to the tool's own settings file and keeps a copy of the old file next to it. Disconnect takes only that entry out.",
        );
    });

    card(ui, |ui| {
        card_title(ui, "When an agent asks you something");
        setting(
            ui,
            "Stay awake for",
            "Then the PC may sleep. Choose the last one if you answer from your phone.",
            |ui| {
                s.config_dirty |= choose_minutes(
                    ui,
                    "Stay awake for",
                    &mut s.config.agent_wait_mins,
                    &[5, 15, 30, 60, 120],
                    "Until I answer",
                );
            },
        );
    });

    card(ui, |ui| {
        card_title(ui, "Any other tool");
        hint(ui, "Tools with MCP: add this server.");
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let entry = serde_json::json!({
            "mcpServers": { "agent-power-guard": { "command": exe, "args": ["mcp"] } }
        });
        code(
            ui,
            s,
            &serde_json::to_string_pretty(&entry).unwrap_or_default(),
        );
        hint(
            ui,
            "A command in the terminal: the PC stays awake until it ends.",
        );
        code(ui, s, "agent-power-guard run -- npm run build");
        hint(ui, "A script: say when it starts and when it is done.");
        code(
            ui,
            s,
            "agent-power-guard lease 60 \"Nightly backup\"\nagent-power-guard release",
        );
    });
}

fn code(ui: &mut egui::Ui, s: &mut SharedState, text: &str) {
    let t = pal(ui);
    app_subcard_frame(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if icon_only(ui, UiIcon::Copy, "Copy").clicked() {
                    copy_text_reliable(ui.ctx(), text);
                    s.set_toast("Copied.");
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).monospace().color(t.soft))
                            .wrap(),
                    );
                });
            });
        });
    });
    ui.add_space(6.0);
}
