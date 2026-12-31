//! What kept the PC awake while nobody was there.

use super::parts::*;
use super::theme::pal;
use super::Local;
use crate::*;

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    let t = pal(ui);
    title_row(
        ui,
        "History",
        "What kept the PC awake while you were away.",
        |ui| {
            if button(ui, "Copy as JSON", Kind::Normal).clicked() {
                copy_text_reliable(ui.ctx(), &export_block_history_json(&s.block_history));
                s.set_toast("Copied.");
            }
            if button(ui, "Copy as table", Kind::Normal).clicked() {
                copy_text_reliable(ui.ctx(), &export_block_history_csv(&s.block_history));
                s.set_toast("Copied.");
            }
        },
    );
    ui.horizontal(|ui| {
        for (days, name) in [(1, "Last 24 hours"), (7, "7 days"), (30, "30 days")] {
            if chip(ui, name, local.history_days == days).clicked() {
                local.history_days = days;
            }
        }
    });
    ui.add_space(4.0);

    let from = now_epoch().saturating_sub(local.history_days * 86_400);
    let list: Vec<BlockRecord> = s
        .block_history
        .iter()
        .filter(|r| r.end_epoch_secs >= from)
        .cloned()
        .collect();
    let top = calculate_top_blockers(&list);
    let total: u64 = list.iter().map(|r| r.duration_secs).sum();

    if list.is_empty() {
        card(ui, |ui| {
            card_title(ui, "Nothing kept the PC awake");
            hint(
                ui,
                "When a job, a download or a video delays sleep while you are away, it appears here.",
            );
        });
    } else {
        let longest = list.iter().map(|r| r.duration_secs).max().unwrap_or(0);
        ui.columns(3, |c| {
            stat(
                &mut c[0],
                "Kept awake",
                &format_human_duration(total),
                &format!("{} times", list.len()),
            );
            stat(
                &mut c[1],
                "Most often",
                &top[0].name,
                &format_human_duration(top[0].total_secs),
            );
            stat(
                &mut c[2],
                "Longest stretch",
                &format_human_duration(longest),
                "without a break",
            );
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            card_title(ui, "Reasons");
            let rows: Vec<(String, f64, String)> = top
                .iter()
                .take(8)
                .map(|b| {
                    (
                        b.name.clone(),
                        b.total_secs as f64,
                        format_human_duration(b.total_secs),
                    )
                })
                .collect();
            bars(ui, &rows);
        });
        card(ui, |ui| {
            card_title(ui, "Latest");
            for r in list.iter().rev().take(60) {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [130.0, 20.0],
                        egui::Label::new(
                            egui::RichText::new(format_epoch_local(r.start_epoch_secs))
                                .size(12.5)
                                .color(t.mute),
                        )
                        .halign(egui::Align::LEFT),
                    );
                    ui.add_sized(
                        [70.0, 20.0],
                        egui::Label::new(
                            egui::RichText::new(format_human_duration(r.duration_secs))
                                .size(12.5)
                                .color(t.soft),
                        )
                        .halign(egui::Align::LEFT),
                    );
                    let more = r.all_blockers.len().saturating_sub(1);
                    let label = ui.label(egui::RichText::new(&r.primary_blocker).color(t.text));
                    if more > 0 {
                        label.on_hover_text(r.all_blockers.join("\n"));
                        ui.label(
                            egui::RichText::new(format!("+{} more", more))
                                .size(12.0)
                                .color(t.mute),
                        )
                        .on_hover_text(r.all_blockers.join("\n"));
                    }
                });
            }
        });
    }
    card(ui, |ui| {
        s.config_dirty |= toggle_setting(
            ui,
            "Keep a history",
            "Stored only on this PC.",
            &mut s.config.block_history_enabled,
        );
        setting(ui, "Delete entries after", "", |ui| {
            s.config_dirty |= ui
                .add(
                    egui::DragValue::new(&mut s.config.block_history_retention_days)
                        .range(1..=90)
                        .suffix(" days"),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            if local.confirmed(
                ui,
                "history",
                "Clear the history",
                "Yes, delete all entries",
            ) {
                s.clear_block_history();
                s.set_toast("The history is empty.");
            }
            if button(ui, "Open folder", Kind::Normal).clicked() {
                if let Some(dir) = get_block_history_path().parent() {
                    super::open_folder(dir);
                }
            }
        });
    });
}
