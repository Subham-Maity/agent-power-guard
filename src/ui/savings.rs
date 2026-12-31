//! Electricity, money and CO₂ that turning things off has saved.

use super::parts::*;
use super::theme::pal;
use super::Local;
use crate::*;

fn since(filter: EnergyFilter, now: u64) -> u64 {
    match filter {
        EnergyFilter::All => 0,
        EnergyFilter::Today => now.saturating_sub(86_400),
        EnergyFilter::Last7Days => now.saturating_sub(7 * 86_400),
        EnergyFilter::ThisMonth => now.saturating_sub(30 * 86_400),
        EnergyFilter::ThisYear => now.saturating_sub(365 * 86_400),
    }
}

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    let t = pal(ui);
    title_row(
        ui,
        "Savings",
        "What the screen and the PC did not use while they were off.",
        |ui| {
            if button(ui, "Work out my PC's watts", Kind::Primary).clicked() {
                s.show_watt_calc_modal = true;
            }
        },
    );
    ui.horizontal(|ui| {
        for (f, name) in [
            (EnergyFilter::Today, "Last 24 hours"),
            (EnergyFilter::Last7Days, "7 days"),
            (EnergyFilter::ThisMonth, "30 days"),
            (EnergyFilter::ThisYear, "Year"),
            (EnergyFilter::All, "All"),
        ] {
            if chip(ui, name, s.energy_filter == f).clicked() {
                s.energy_filter = f;
            }
        }
    });
    ui.add_space(4.0);

    let now = now_epoch();
    let from = since(s.energy_filter, now);
    let list: Vec<EnergyRecord> = s
        .energy_history
        .iter()
        .filter(|r| r.timestamp >= from)
        .cloned()
        .collect();
    let kwh: f64 = list.iter().map(|r| r.kwh_saved).sum::<f64>().max(0.0);
    let cost: f64 = list.iter().map(|r| r.cost_saved).sum::<f64>().max(0.0);
    let co2 = kwh * get_carbon_factor_kg(&s.config);
    let hours = |kind: &str| {
        let secs: u64 = list
            .iter()
            .filter(|r| r.event_type == kind)
            .map(|r| r.duration_secs)
            .sum();
        format_human_duration(secs)
    };
    let money = s.config.currency_symbol.clone();
    ui.columns(4, |c| {
        stat(
            &mut c[0],
            "Money",
            &format!("{}{:.2}", money, cost),
            "saved",
        );
        stat(
            &mut c[1],
            "Electricity",
            &format!("{:.1} kWh", kwh),
            &format!("{:.1} kg CO₂", co2),
        );
        stat(&mut c[2], "Asleep", &hours("sleep"), "in total");
        stat(&mut c[3], "Screen off", &hours("monitor_off"), "in total");
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        card_title(ui, "Electricity saved per day");
        let zone = local_offset_secs();
        let day_of = |epoch: u64| epoch.saturating_add_signed(zone) / 86_400;
        let today = day_of(now);
        let days: Vec<(String, f64)> = (0..14)
            .rev()
            .map(|ago| {
                let day = today.saturating_sub(ago);
                let sum = s
                    .energy_history
                    .iter()
                    .filter(|r| day_of(r.timestamp) == day)
                    .map(|r| r.kwh_saved)
                    .sum::<f64>()
                    .max(0.0);
                // "2026-12-31 …" becomes "31.12."
                let date = format_epoch_local((day * 86_400 + 43_200).saturating_add_signed(-zone));
                let label = match (date.get(8..10), date.get(5..7)) {
                    (Some(d), Some(m)) => format!("{}.{}.", d, m),
                    _ => date,
                };
                (label, sum)
            })
            .collect();
        day_bars(ui, &days, |v| format!("{:.2} kWh", v));
    });

    card(ui, |ui| {
        card_title(ui, "Your PC and your electricity");
        let mut changed = false;
        let mut number =
            |ui: &mut egui::Ui, title: &str, about: &str, v: &mut f32, unit: &str, max: f32| {
                setting(ui, title, about, |ui| {
                    changed |= ui
                        .add(
                            egui::DragValue::new(v)
                                .suffix(unit)
                                .range(0.0..=max)
                                .speed(0.5),
                        )
                        .changed();
                });
            };
        let c = &mut s.config;
        number(
            ui,
            "PC and screen in use",
            "",
            &mut c.active_watts,
            " W",
            2000.0,
        );
        number(
            ui,
            "The screens alone",
            "",
            &mut c.monitor_watts,
            " W",
            500.0,
        );
        number(ui, "Asleep", "", &mut c.sleep_watts, " W", 100.0);
        number(
            ui,
            "Price of one kWh",
            "In the currency below",
            &mut c.electricity_rate_kwh,
            "",
            50_000.0,
        );
        let listed = MAJOR_CURRENCIES
            .iter()
            .any(|x| x.symbol == s.config.currency_symbol);
        setting(ui, "Currency", "", |ui| {
            let current = MAJOR_CURRENCIES
                .iter()
                .find(|x| x.symbol == s.config.currency_symbol)
                .map(|x| x.label.to_string())
                .filter(|_| !local.own_currency)
                .unwrap_or_else(|| "Own sign".to_string());
            egui::ComboBox::from_id_salt("currency")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for x in MAJOR_CURRENCIES {
                        if ui
                            .selectable_label(s.config.currency_symbol == x.symbol, x.label)
                            .clicked()
                        {
                            s.config.currency_symbol = x.symbol.to_string();
                            s.custom_currency_input = x.symbol.to_string();
                            local.own_currency = false;
                            changed = true;
                        }
                    }
                    if ui
                        .selectable_label(local.own_currency || !listed, "Own sign")
                        .clicked()
                    {
                        local.own_currency = true;
                        s.custom_currency_input.clear();
                    }
                });
            if (local.own_currency || !listed)
                && ui
                    .add(
                        egui::TextEdit::singleline(&mut s.custom_currency_input)
                            .desired_width(60.0)
                            .char_limit(6)
                            .hint_text("Sign"),
                    )
                    .lost_focus()
            {
                let own = normalize_currency_input(&s.custom_currency_input);
                if !own.is_empty() && own != s.config.currency_symbol {
                    s.config.currency_symbol = own;
                    changed = true;
                }
                s.custom_currency_input = s.config.currency_symbol.clone();
            }
        });
        setting(
            ui,
            "Where your electricity comes from",
            "For the CO₂ estimate",
            |ui| {
                if s.config.carbon_region == "Custom" {
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut s.config.custom_carbon_g_kwh)
                                .range(10.0..=1200.0)
                                .suffix(" g/kWh"),
                        )
                        .changed();
                }
                egui::ComboBox::from_id_salt("carbon")
                    .selected_text(s.config.carbon_region.clone())
                    .show_ui(ui, |ui| {
                        for r in get_carbon_regions() {
                            let text = format!("{} ({:.0} g/kWh)", r.name, r.g_per_kwh);
                            if ui
                                .selectable_label(s.config.carbon_region == r.name, text)
                                .clicked()
                            {
                                s.config.carbon_region = r.name.to_string();
                                changed = true;
                            }
                        }
                    });
            },
        );
        s.config_dirty |= changed;
        line(ui);
        let p = compute_power_projection(
            s.config.active_watts,
            s.config.monitor_watts,
            s.config.sleep_watts,
            s.config.electricity_rate_kwh,
            get_carbon_factor_kg(&s.config),
            s.watt_calc.daily_active_hours,
            s.watt_calc.daily_idle_sleep_hours,
        );
        hint(
            ui,
            format!(
                "Estimate: with {:.0} hours in use and {:.0} hours asleep a day you save {}{:.0} and {:.0} kWh a year.",
                s.watt_calc.daily_active_hours,
                s.watt_calc.daily_idle_sleep_hours,
                money,
                p.yearly_saved_cost,
                p.yearly_saved_kwh
            ),
        );
    });

    card(ui, |ui| {
        card_title(ui, "Latest");
        if list.is_empty() {
            hint(ui, "Nothing yet for this period.");
        }
        for r in list.iter().rev().take(30) {
            ui.horizontal(|ui| {
                let kind = if r.event_type == "sleep" {
                    "Asleep"
                } else {
                    "Screen off"
                };
                super::history::cell(ui, 130.0, format_epoch_local(r.timestamp), t.mute);
                super::history::cell(ui, 90.0, kind.to_string(), t.text);
                super::history::cell(ui, 90.0, format_human_duration(r.duration_secs), t.soft);
                super::history::cell(ui, 90.0, format!("{:.3} kWh", r.kwh_saved), t.soft);
                super::history::cell(ui, 90.0, format!("{}{:.2}", money, r.cost_saved), t.soft);
            });
        }
        line(ui);
        s.config_dirty |= toggle_setting(
            ui,
            "Record savings",
            "Versions before 1.4 also counted time in which the screen was really on, so older entries can be too high.",
            &mut s.config.record_energy_data,
        );
        ui.horizontal(|ui| {
            if local.confirmed(
                ui,
                "savings",
                "Delete this period",
                "Yes, delete these entries",
            ) {
                s.energy_history.retain(|r| r.timestamp < from);
                s.save_energy_history();
                s.set_toast("Deleted.");
            }
            if button(ui, "Open folder", Kind::Normal).clicked() {
                if let Some(dir) = get_energy_history_path().parent() {
                    super::open_folder(dir);
                }
            }
        });
    });
}
