//! Works out what the PC uses, from its parts or with the help of an AI.

use super::parts::*;
use super::theme::pal;
use crate::*;

pub fn window(ctx: &egui::Context, s: &mut SharedState, state: &Arc<Mutex<SharedState>>) {
    let t = super::theme::of(ctx);
    let mut calc_open = s.show_watt_calc_modal;
    if calc_open {
        let state_arc = Arc::clone(state);
        let content_rect = ctx.content_rect();
        let modal_w = (content_rect.width() - 36.0).clamp(300.0, 820.0);
        let modal_h = (content_rect.height() - 40.0).clamp(340.0, 720.0);
        egui::Window::new("Hardware Watt Calculator & AI Estimator")
            .open(&mut calc_open)
            .collapsible(false)
            .constrain_to(content_rect)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size([modal_w, modal_h])
            .show(ctx, |ui| {
                let inner_w = (modal_w - 30.0).max(240.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);
                    let dark = ui.visuals().dark_mode;
                    let mut any_spec_edited = false;

                    if !s.detected_specs.fetched && !s.watt_calc.manual_wizard_unlocked {
                        app_card_frame(ui).show(ui, |ui| {
                            ui.set_width((inner_w - 34.0).max(220.0));
                            ui.add_space(48.0);
                            ui.vertical_centered(|ui| {
                                draw_icon_inline(ui, 34.0, t.accent, UiIcon::Cpu);
                                ui.add_space(10.0);
                                ui.label(
                                    egui::RichText::new("Fetch Your Device Hardware Specs")
                                        .strong()
                                        .size(18.0),
                                );
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(
                                            "Click below to scan motherboard, CPU, RAM sticks, physical storage drives, GPU, displays, Wi-Fi/LAN, Bluetooth, audio/mic, USB peripherals & RGB controllers.",
                                        )
                                        .weak()
                                        .size(12.5),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(18.0);
                                if s.watt_calc.spec_fetch_in_progress {
                                    ui.spinner();
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new("Scanning device hardware... Please wait.")
                                            .strong()
                                            .color(t.accent),
                                    );
                                } else {
                                    let fetch_btn = ui.add_sized(
                                        [240.0, 42.0],
                                        egui::Button::new(
                                            egui::RichText::new("Fetch Device Details")
                                                .strong()
                                                .size(15.0)
                                                .color(egui::Color32::WHITE),
                                        )
                                        .fill(t.accent)
                                        .corner_radius(10.0),
                                    );
                                    if fetch_btn.clicked() {
                                        trigger_spec_fetch_locked(s, state_arc.clone());
                                    }
                                    ui.add_space(12.0);
                                    if ui
                                        .button(
                                            egui::RichText::new("Skip scan & enter specs manually")
                                                .weak()
                                                .size(12.0),
                                        )
                                        .clicked()
                                    {
                                        s.watt_calc.manual_wizard_unlocked = true;
                                    }
                                }
                            });
                            ui.add_space(48.0);
                        });
                        return;
                    }

                    // STEP 1: Auto-Fetch & Color-Coded Editable Hardware Bubbles
                    app_card_frame(ui).show(ui, |ui| {
                        ui.set_width((inner_w - 34.0).max(220.0));
                        ui.horizontal_wrapped(|ui| {
                            icon_card_title(
                                ui,
                                UiIcon::Cpu,
                                t.accent,
                                "Step 1: System Specs & Editable Hardware Bubbles",
                            );
                            ui.add_space(8.0);
                            if s.watt_calc.spec_fetch_in_progress {
                                ui.label("Detecting hardware...");
                            } else if icon_button(
                                ui,
                                UiIcon::Search,
                                egui::Color32::WHITE,
                                "Re-Fetch Device Specs",
                                Some(t.accent),
                            )
                            .clicked()
                            {
                                trigger_spec_fetch_locked(s, state_arc.clone());
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(
                                "Click any colored bubble to edit, 'x' to remove unused items (e.g. paired phones/virtual audio), or '+ Add' to append fans, ARGB strips, speakers, or custom parts.",
                            )
                            .weak()
                            .size(11.0),
                        );
                        ui.add_space(6.0);

                        {
                            let guard = &mut *s;
                            let specs = &mut guard.detected_specs;
                            let calc = &mut guard.watt_calc;
                            let edit_target = &mut calc.spec_edit_target;
                            let edit_buf = &mut calc.spec_edit_buf;

                            if specs.fetched {
                                let max_core_w = (ui.available_width() - 6.0).max(220.0);
                                let os_text = format!(
                                    "{} ({})",
                                    specs.os_name,
                                    if specs.is_laptop { "Laptop" } else { "Desktop" }
                                );
                                if specs.ram_details.is_empty() && specs.ram_gb > 0.0 {
                                    specs.ram_details = format!("{:.1} GB", specs.ram_gb);
                                }
                                let core_pill_w = |cat: &str, prefix: &str, val: &str| -> f32 {
                                    if edit_target.as_ref().is_some_and(|(k, _)| k == cat) {
                                        340.0f32.min(max_core_w)
                                    } else {
                                        let shown = if val.trim().is_empty() {
                                            "Unknown (click to edit)"
                                        } else {
                                            val
                                        };
                                        (measure_text_px(ui, &format!("{}: {}", prefix, shown), 11.5) + 30.0)
                                            .min(max_core_w)
                                    }
                                };
                                let core_widths = [
                                    (measure_text_px(ui, &os_text, 11.5) + 22.0).min(max_core_w),
                                    core_pill_w("core:board", "Board", &specs.motherboard),
                                    core_pill_w("core:cpu", "CPU", &specs.cpu_brand),
                                    core_pill_w("core:ram", "RAM", &specs.ram_details),
                                    core_pill_w("core:gpu", "GPU", &specs.gpu_name),
                                ];
                                let core_rows = pack_pill_rows(&core_widths, max_core_w, 6.0);
                                for row in core_rows {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        for tok in row {
                                            match tok {
                                                0 => {
                                                    let (os_fill, os_stroke, os_txt) = spec_bubble_colors(
                                                        dark,
                                                        t.mute,
                                                    );
                                                    egui::Frame::new()
                                                        .fill(os_fill)
                                                        .stroke(egui::Stroke::new(1.0, os_stroke))
                                                        .corner_radius(11.0)
                                                        .inner_margin(egui::Margin::symmetric(9, 4))
                                                        .show(ui, |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(&os_text)
                                                                        .size(11.5)
                                                                        .color(os_txt),
                                                                )
                                                                .extend(),
                                                            );
                                                        });
                                                }
                                                1 => {
                                                    any_spec_edited |= render_core_spec_pill(
                                                        ui,
                                                        dark,
                                                        max_core_w,
                                                        "core:board",
                                                        "Board",
                                                        egui::Color32::from_rgb(34, 211, 238),
                                                        &mut specs.motherboard,
                                                        edit_target,
                                                        edit_buf,
                                                    );
                                                }
                                                2 => {
                                                    any_spec_edited |= render_core_spec_pill(
                                                        ui,
                                                        dark,
                                                        max_core_w,
                                                        "core:cpu",
                                                        "CPU",
                                                        t.accent,
                                                        &mut specs.cpu_brand,
                                                        edit_target,
                                                        edit_buf,
                                                    );
                                                }
                                                3 => {
                                                    any_spec_edited |= render_core_spec_pill(
                                                        ui,
                                                        dark,
                                                        max_core_w,
                                                        "core:ram",
                                                        "RAM",
                                                        egui::Color32::from_rgb(139, 92, 246),
                                                        &mut specs.ram_details,
                                                        edit_target,
                                                        edit_buf,
                                                    );
                                                }
                                                _ => {
                                                    any_spec_edited |= render_core_spec_pill(
                                                        ui,
                                                        dark,
                                                        max_core_w,
                                                        "core:gpu",
                                                        "GPU",
                                                        egui::Color32::from_rgb(236, 72, 153),
                                                        &mut specs.gpu_name,
                                                        edit_target,
                                                        edit_buf,
                                                    );
                                                }
                                            }
                                        }
                                    });
                                    ui.add_space(4.0);
                                }
                                ui.add_space(4.0);
                            }

                            any_spec_edited |= render_spec_bubble_category(
                                ui,
                                dark,
                                "storage",
                                "Storage Drives",
                                t.accent,
                                &mut specs.storage_drives,
                                edit_target,
                                edit_buf,
                                "No physical drives listed yet",
                                "e.g. Samsung 980 PRO 1TB NVMe",
                            );
                            ui.add_space(4.0);

                            let mons_changed = render_spec_bubble_category(
                                ui,
                                dark,
                                "monitors",
                                "Displays",
                                t.good,
                                &mut specs.monitors,
                                edit_target,
                                edit_buf,
                                "None auto-detected",
                                "e.g. LG 27GP850 1440p",
                            );
                            if mons_changed {
                                any_spec_edited = true;
                                if !specs.monitors.is_empty() {
                                    calc.monitor_count = specs.monitors.len() as u32;
                                    calc.monitor_models_note = specs.monitors.join(", ");
                                } else {
                                    calc.monitor_models_note = "None".to_string();
                                }
                            }
                            ui.add_space(4.0);

                            any_spec_edited |= render_spec_bubble_category(
                                ui,
                                dark,
                                "network",
                                "Wi-Fi / LAN",
                                t.accent,
                                &mut specs.network_adapters,
                                edit_target,
                                edit_buf,
                                "None detected",
                                "e.g. Intel AX210 Wi-Fi 6E",
                            );
                            ui.add_space(4.0);

                            any_spec_edited |= render_spec_bubble_category(
                                ui,
                                dark,
                                "bluetooth",
                                "Bluetooth",
                                egui::Color32::from_rgb(99, 102, 241),
                                &mut specs.bluetooth_devices,
                                edit_target,
                                edit_buf,
                                "None detected",
                                "e.g. Bluetooth Adapter",
                            );
                            ui.add_space(4.0);

                            any_spec_edited |= render_spec_bubble_category(
                                ui,
                                dark,
                                "audio",
                                "Audio / Mic / DAC",
                                egui::Color32::from_rgb(168, 85, 247),
                                &mut specs.audio_devices,
                                edit_target,
                                edit_buf,
                                "None detected",
                                "e.g. Fifine Mic / Edifier Speakers",
                            );
                            ui.add_space(4.0);

                            any_spec_edited |= render_spec_bubble_category(
                                ui,
                                dark,
                                "usb",
                                "USB & Peripherals",
                                egui::Color32::from_rgb(20, 184, 166),
                                &mut specs.usb_peripherals,
                                edit_target,
                                edit_buf,
                                "Standard mouse/keyboard",
                                "e.g. Mechanical Keyboard / UPS",
                            );
                            ui.add_space(4.0);

                            any_spec_edited |= render_spec_bubble_category(
                                ui,
                                dark,
                                "cabinet",
                                "Cabinet Cooling, Fans & ARGB",
                                t.danger,
                                &mut specs.cabinet_cooling,
                                edit_target,
                                edit_buf,
                                "Use Step 2 or + Add for case fans / ARGB / AIO",
                                "e.g. 3x 120mm ARGB Fans",
                            );
                        }
                    });

                    ui.add_space(8.0);

                    // STEP 2: Missing Hardware Inputs (SMPS, Fans/ARGB), Custom Watt Distribution & Tariff
                    app_card_frame(ui).show(ui, |ui| {
                        ui.set_width((inner_w - 34.0).max(220.0));
                        icon_card_title(
                            ui,
                            UiIcon::Sliders,
                            t.good,
                            "Step 2: Missing Details (SMPS, Case Fans / ARGB), Watt Distribution & Price",
                        );
                        ui.add_space(6.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("SMPS / PSU:").strong().size(12.0));
                            ui.add(egui::TextEdit::singleline(&mut s.watt_calc.smps_model_note).desired_width(210.0));
                            ui.horizontal(|ui| {
                                ui.label("Rated:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.psu_wattage).range(45..=2000).suffix(" W"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Efficiency:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.psu_efficiency_pct).range(60.0..=96.0).suffix("%"));
                            });
                        });
                        ui.add_space(5.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Monitors:").strong().size(12.0));
                            ui.horizontal(|ui| {
                                ui.label("Count:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.monitor_count).range(1..=6));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Models:");
                                ui.add(egui::TextEdit::singleline(&mut s.watt_calc.monitor_models_note).desired_width(220.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Each:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.monitor_each_w).range(5.0..=200.0).suffix(" W"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Wall Meter (0 = calc):");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.wall_meter_override_w).range(0.0..=1500.0).suffix(" W"));
                            });
                        });
                        ui.add_space(5.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Cabinet Cooling & ARGB:").strong().size(12.0).color(t.danger));
                            ui.horizontal(|ui| {
                                ui.label("Case Fans:");
                                if ui.add(egui::DragValue::new(&mut s.watt_calc.case_fan_count).range(0..=20)).changed() {
                                    any_spec_edited = true;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("ARGB Fans:");
                                if ui.add(egui::DragValue::new(&mut s.watt_calc.argb_fan_count).range(0..=20)).changed() {
                                    any_spec_edited = true;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Cooler:");
                                let cooler_selected = s.watt_calc.cooler_type.clone();
                                egui::ComboBox::from_id_salt("calc_cooler_combo")
                                    .selected_text(cooler_selected)
                                    .width(175.0)
                                    .show_ui(ui, |ui| {
                                        for opt in [
                                            "Stock / Tower Air Cooler",
                                            "Dual-Tower Air Cooler",
                                            "120mm AIO Liquid Cooler",
                                            "240mm AIO Liquid Cooler",
                                            "360mm AIO Liquid Cooler",
                                            "Custom Water Loop",
                                            "Laptop Internal Cooling",
                                        ] {
                                            if ui.selectable_label(s.watt_calc.cooler_type == opt, opt).clicked() {
                                                s.watt_calc.cooler_type = opt.to_string();
                                                any_spec_edited = true;
                                            }
                                        }
                                    });
                            });
                            if ui.checkbox(&mut s.watt_calc.has_rgb_strips_or_hub, "ARGB Hub / LED Strips").changed() {
                                any_spec_edited = true;
                            }
                        });
                        ui.add_space(4.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Quick Add:").weak().size(11.5));
                            for (btn_lbl, target_cat, entry) in [
                                ("+ 3x 120mm ARGB Fans", "cabinet", "3x 120mm ARGB Case Fans"),
                                ("+ 240mm AIO", "cabinet", "240mm AIO Liquid Cooler"),
                                ("+ LED Strip / Hub", "cabinet", "ARGB Controller Hub & LED Strips"),
                                ("+ 2.1 Speakers", "audio", "2.1 Desktop Speakers"),
                                ("+ UPS Backup", "usb", "Desktop UPS Battery Backup"),
                            ] {
                                if ui.small_button(btn_lbl).clicked() {
                                    let dest = match target_cat {
                                        "cabinet" => &mut s.detected_specs.cabinet_cooling,
                                        "audio" => &mut s.detected_specs.audio_devices,
                                        _ => &mut s.detected_specs.usb_peripherals,
                                    };
                                    if !dest.iter().any(|x| x.eq_ignore_ascii_case(entry)) {
                                        dest.push(entry.to_string());
                                        any_spec_edited = true;
                                    }
                                }
                            }
                        });
                        ui.add_space(5.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Extra Notes:").strong().size(12.0));
                            let note_w = (ui.available_width() - 95.0).clamp(180.0, 560.0);
                            if ui.add(egui::TextEdit::singleline(&mut s.watt_calc.extra_gear_note).desired_width(note_w)).changed() {
                                any_spec_edited = true;
                            }
                        });
                        ui.add_space(5.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Component Idle (W):").strong().size(12.0));
                            ui.horizontal(|ui| {
                                ui.label("CPU:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.cpu_idle_w).range(1.0..=300.0).suffix("W"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("GPU:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.gpu_idle_w).range(0.0..=300.0).suffix("W"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Board/RAM/Fans:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.mobo_ram_ssd_fans_w).range(2.0..=150.0).suffix("W"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Extras:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.peripherals_w).range(0.0..=100.0).suffix("W"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Sleep:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.sleep_watts).range(0.5..=50.0).suffix("W"));
                            });
                        });
                        ui.add_space(5.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Usage & Electricity Rate:").strong().size(12.0));
                            ui.horizontal(|ui| {
                                ui.label("Active/day:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.daily_active_hours).range(0.0..=24.0).speed(0.5).suffix("h"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Sleep/day:");
                                ui.add(egui::DragValue::new(&mut s.watt_calc.daily_idle_sleep_hours).range(0.0..=24.0).speed(0.5).suffix("h"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Currency:");
                                let selected_lbl = MAJOR_CURRENCIES
                                    .iter()
                                    .find(|c| c.symbol == s.config.currency_symbol)
                                    .map(|c| c.code.to_string())
                                    .unwrap_or_else(|| s.config.currency_symbol.clone());
                                egui::ComboBox::from_id_salt("calc_currency_combo")
                                    .selected_text(selected_lbl)
                                    .width(86.0)
                                    .show_ui(ui, |ui| {
                                        for c in MAJOR_CURRENCIES {
                                            if ui.selectable_label(s.config.currency_symbol == c.symbol, c.label).clicked() {
                                                s.config.currency_symbol = c.symbol.to_string();
                                                s.custom_currency_input = c.symbol.to_string();
                                                s.config_dirty = true;
                                            }
                                        }
                                    });
                            });
                            ui.horizontal(|ui| {
                                ui.label("Rate/kWh:");
                                let csym = s.config.currency_symbol.clone();
                                if ui.add(egui::DragValue::new(&mut s.config.electricity_rate_kwh).prefix(&csym).suffix("/kWh").range(0.01..=50000.0).speed(0.1)).changed() {
                                    s.config_dirty = true;
                                    any_spec_edited = true;
                                }
                            });
                        });

                        if any_spec_edited && !s.watt_calc.generated_prompt.is_empty() {
                            s.watt_calc.generated_prompt = build_ai_watt_prompt(
                                &s.detected_specs,
                                &s.watt_calc,
                                &s.config.currency_symbol,
                                s.config.electricity_rate_kwh,
                            );
                        }

                        ui.add_space(6.0);
                        let bd = s.watt_calc.compute_breakdown();
                        let cur = s.config.currency_symbol.clone();
                        let co2_kg = get_carbon_factor_kg(&s.config);
                        let proj = compute_power_projection(
                            bd.total_active_watts,
                            bd.total_monitor_watts,
                            bd.sleep_watts,
                            s.config.electricity_rate_kwh,
                            co2_kg,
                            s.watt_calc.daily_active_hours,
                            s.watt_calc.daily_idle_sleep_hours,
                        );
                        app_subcard_frame(ui).show(ui, |ui| {
                            ui.set_width((inner_w - 64.0).max(180.0));
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "Active Total: {:.0} W (PC Wall {:.0} W + Monitors {:.0} W)  |  Display Off: {:.0} W  |  Sleep: {:.1} W",
                                        bd.total_active_watts, bd.wall_pc_watts, bd.total_monitor_watts, proj.display_off_watts, bd.sleep_watts
                                    ))
                                    .strong()
                                    .color(t.good),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "Daily Protected Cost: {}{:.2}/day ({:.2} kWh)  |  Est. Savings: {}{:.2}/day  |  {}{:.1}/month  |  {}{:.0}/year",
                                        cur, proj.daily_guard_cost, proj.daily_with_guard_kwh, cur, proj.daily_saved_cost, cur, proj.monthly_saved_cost, cur, proj.yearly_saved_cost
                                    ))
                                    .size(12.0)
                                    .color(t.soft),
                                )
                                .wrap(),
                            );
                        });
                        ui.add_space(6.0);
                        if icon_button(
                            ui,
                            UiIcon::Check,
                            egui::Color32::WHITE,
                            "Apply Calculated Watts to Dashboard",
                            Some(t.good),
                        )
                        .clicked()
                        {
                            s.config.active_watts = bd.total_active_watts.max(20.0);
                            s.config.monitor_watts = bd.total_monitor_watts.max(0.0);
                            s.config.sleep_watts = bd.sleep_watts.max(0.5);
                            s.config_dirty = true;
                            s.set_toast("Applied custom wattage distribution to Energy Dashboard.");
                        }
                    });

                    ui.add_space(8.0);

                    // STEP 3: Generate Prompt & Reliable Clipboard Copy
                    app_card_frame(ui).show(ui, |ui| {
                        ui.set_width((inner_w - 34.0).max(220.0));
                        ui.horizontal_wrapped(|ui| {
                            icon_card_title(
                                ui,
                                UiIcon::Bolt,
                                t.accent,
                                "Step 3: Generate AI Prompt (Use Any AI Chat)",
                            );
                            ui.add_space(8.0);
                            if icon_button(
                                ui,
                                UiIcon::Refresh,
                                t.accent,
                                "Generate Prompt",
                                None,
                            )
                            .clicked()
                            {
                                let prompt = build_ai_watt_prompt(
                                    &s.detected_specs,
                                    &s.watt_calc,
                                    &s.config.currency_symbol,
                                    s.config.electricity_rate_kwh,
                                );
                                s.watt_calc.generated_prompt = prompt;
                                s.set_toast("AI prompt updated with current specs & rates.");
                            }
                            if icon_button(
                                ui,
                                UiIcon::Copy,
                                egui::Color32::WHITE,
                                "Copy Prompt",
                                Some(t.accent),
                            )
                            .clicked()
                            {
                                if s.watt_calc.generated_prompt.is_empty() {
                                    s.watt_calc.generated_prompt = build_ai_watt_prompt(
                                        &s.detected_specs,
                                        &s.watt_calc,
                                        &s.config.currency_symbol,
                                        s.config.electricity_rate_kwh,
                                    );
                                }
                                copy_text_reliable(ui.ctx(), &s.watt_calc.generated_prompt);
                                s.set_toast("Prompt copied to system clipboard. Paste into ChatGPT, Claude, or Gemini.");
                            }
                        });
                        ui.add_space(4.0);
                        if s.watt_calc.generated_prompt.is_empty() {
                            s.watt_calc.generated_prompt = build_ai_watt_prompt(
                                &s.detected_specs,
                                &s.watt_calc,
                                &s.config.currency_symbol,
                                s.config.electricity_rate_kwh,
                            );
                        }
                        let box_w = (inner_w - 42.0).max(200.0);
                        egui::ScrollArea::vertical()
                            .id_salt("ai_prompt_scroll")
                            .max_height(130.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut s.watt_calc.generated_prompt)
                                        .code_editor()
                                        .desired_rows(6)
                                        .desired_width(box_w),
                                );
                            });
                    });

                    ui.add_space(8.0);

                    // STEP 4: Paste AI JSON Response & Auto-Apply
                    app_card_frame(ui).show(ui, |ui| {
                        ui.set_width((inner_w - 34.0).max(220.0));
                        ui.horizontal_wrapped(|ui| {
                            icon_card_title(
                                ui,
                                UiIcon::Download,
                                egui::Color32::from_rgb(168, 85, 247),
                                "Step 4: Paste AI Response & Calculate All Savings",
                            );
                            ui.add_space(8.0);
                            if icon_button(
                                ui,
                                UiIcon::Copy,
                                egui::Color32::from_rgb(168, 85, 247),
                                "Paste Clipboard",
                                None,
                            )
                            .clicked()
                            {
                                if let Some(clip_txt) = read_os_clipboard() {
                                    s.watt_calc.ai_response_input = clip_txt;
                                    s.set_toast("Pasted clipboard into AI response box.");
                                } else {
                                    s.set_toast("Clipboard is empty.");
                                }
                            }
                            if icon_button(
                                ui,
                                UiIcon::Check,
                                egui::Color32::WHITE,
                                "Apply AI Response",
                                Some(egui::Color32::from_rgb(124, 58, 237)),
                            )
                            .clicked()
                            {
                                let raw = s.watt_calc.ai_response_input.clone();
                                match parse_ai_watt_response(&raw) {
                                    Ok(parsed) => {
                                        if let Some(v) = parsed.cpu_idle_w {
                                            s.watt_calc.cpu_idle_w = v;
                                        }
                                        if let Some(v) = parsed.gpu_idle_w {
                                            s.watt_calc.gpu_idle_w = v;
                                        }
                                        if let Some(v) = parsed.mobo_ram_ssd_fans_w {
                                            s.watt_calc.mobo_ram_ssd_fans_w = v;
                                        }
                                        if let Some(v) = parsed.peripherals_w {
                                            s.watt_calc.peripherals_w = v;
                                        }
                                        if let Some(v) = parsed.psu_efficiency_pct {
                                            s.watt_calc.psu_efficiency_pct = v;
                                        }
                                        if let Some(v) = parsed.active_watts {
                                            s.config.active_watts = v;
                                        }
                                        if let Some(v) = parsed.monitor_watts {
                                            s.config.monitor_watts = v;
                                            let cnt = s.watt_calc.monitor_count.max(1) as f32;
                                            s.watt_calc.monitor_each_w = v / cnt;
                                        }
                                        if let Some(v) = parsed.sleep_watts {
                                            s.config.sleep_watts = v;
                                            s.watt_calc.sleep_watts = v;
                                        }
                                        if let Some(sym) = parsed.currency_symbol {
                                            s.config.currency_symbol = normalize_currency_input(&sym);
                                            s.custom_currency_input = s.config.currency_symbol.clone();
                                        }
                                        if let Some(rate) = parsed.electricity_rate_kwh {
                                            s.config.electricity_rate_kwh = rate;
                                        }
                                        if let Some(notes) = parsed.notes {
                                            s.watt_calc.ai_notes = notes;
                                        }
                                        s.config_dirty = true;
                                        s.watt_calc.ai_parse_status = Some(format!(
                                            "Applied: Active {:.0}W, Monitor {:.0}W, Sleep {:.1}W, Rate {}{:.2}/kWh",
                                            s.config.active_watts,
                                            s.config.monitor_watts,
                                            s.config.sleep_watts,
                                            s.config.currency_symbol,
                                            s.config.electricity_rate_kwh
                                        ));
                                        s.set_toast("AI estimate parsed and applied to Energy Dashboard.");
                                    }
                                    Err(err) => {
                                        s.watt_calc.ai_parse_status = Some(format!("Error: {}", err));
                                    }
                                }
                            }
                        });
                        ui.add_space(4.0);
                        let box_w = (inner_w - 42.0).max(200.0);
                        egui::ScrollArea::vertical()
                            .id_salt("ai_resp_scroll")
                            .max_height(110.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut s.watt_calc.ai_response_input)
                                        .code_editor()
                                        .desired_rows(5)
                                        .desired_width(box_w)
                                        .hint_text("Paste AI JSON response here, e.g. {\"active_watts\": 115, \"monitor_watts\": 25, \"sleep_watts\": 3, \"currency_symbol\": \"₹\", \"electricity_rate_kwh\": 9.0}"),
                                );
                            });
                        if let Some(ref st) = s.watt_calc.ai_parse_status {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(st).strong().color(t.good));
                        }
                        if !s.watt_calc.ai_notes.is_empty() {
                            ui.label(egui::RichText::new(&s.watt_calc.ai_notes).weak().size(11.5));
                        }
                    });
                });
            });
        s.show_watt_calc_modal = calc_open;
    }
}

fn spec_bubble_colors(
    dark: bool,
    accent: egui::Color32,
) -> (egui::Color32, egui::Color32, egui::Color32) {
    if dark {
        let mix_dark =
            |c: u8, base: u8| -> u8 { ((base as f32) * 0.80 + (c as f32) * 0.20).round() as u8 };
        let fill = egui::Color32::from_rgb(
            mix_dark(accent.r(), 16),
            mix_dark(accent.g(), 22),
            mix_dark(accent.b(), 34),
        );
        let stroke = egui::Color32::from_rgb(
            ((accent.r() as u16 * 3) / 4) as u8,
            ((accent.g() as u16 * 3) / 4) as u8,
            ((accent.b() as u16 * 3) / 4) as u8,
        );
        let text = egui::Color32::from_rgb(235, 242, 250);
        (fill, stroke, text)
    } else {
        let mix_light = |c: u8| -> u8 { (255.0 * 0.84 + (c as f32) * 0.16).round() as u8 };
        let fill = egui::Color32::from_rgb(
            mix_light(accent.r()),
            mix_light(accent.g()),
            mix_light(accent.b()),
        );
        let stroke = egui::Color32::from_rgb(
            ((accent.r() as u16 * 4) / 5) as u8,
            ((accent.g() as u16 * 4) / 5) as u8,
            ((accent.b() as u16 * 4) / 5) as u8,
        );
        let text = egui::Color32::from_rgb(20, 30, 45);
        (fill, stroke, text)
    }
}

fn measure_text_px(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(
            text.to_string(),
            egui::FontId::proportional(size),
            egui::Color32::WHITE,
        )
        .size()
        .x
}

fn pack_pill_rows(widths: &[f32], max_row_w: f32, gap: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut cur_row: Vec<usize> = Vec::new();
    let mut cur_w = 0.0f32;
    for (idx, &w) in widths.iter().enumerate() {
        let needed = if cur_row.is_empty() { w } else { gap + w };
        if !cur_row.is_empty() && cur_w + needed > max_row_w {
            rows.push(cur_row);
            cur_row = vec![idx];
            cur_w = w;
        } else {
            cur_w += needed;
            cur_row.push(idx);
        }
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }
    rows
}

#[allow(clippy::too_many_arguments)]
fn render_core_spec_pill(
    ui: &mut egui::Ui,
    dark: bool,
    max_row_w: f32,
    cat_key: &str,
    prefix: &str,
    accent: egui::Color32,
    value: &mut String,
    edit_target: &mut Option<(String, usize)>,
    edit_buf: &mut String,
) -> bool {
    let mut changed = false;
    let (fill, stroke, text_col) = spec_bubble_colors(dark, accent);
    let is_editing = edit_target
        .as_ref()
        .is_some_and(|(k, i)| k == cat_key && *i == 0);
    let shown = if value.trim().is_empty() {
        "Unknown (click to edit)".to_string()
    } else {
        value.clone()
    };
    let display_txt = if shown.chars().count() > 52 {
        let truncated: String = shown.chars().take(49).collect();
        format!("{}...", truncated)
    } else {
        shown.clone()
    };

    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(11.0)
        .inner_margin(egui::Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(
                    egui::RichText::new(format!("{}:", prefix))
                        .strong()
                        .size(11.5)
                        .color(accent),
                );
                if is_editing {
                    let te = ui.add(
                        egui::TextEdit::singleline(edit_buf)
                            .desired_width((max_row_w - 170.0).clamp(140.0, 260.0))
                            .hint_text("Enter value..."),
                    );
                    let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.small_button("Save").clicked() || enter {
                        let cleaned = edit_buf.trim().to_string();
                        if !cleaned.is_empty() && *value != cleaned {
                            *value = cleaned;
                            changed = true;
                        }
                        *edit_target = None;
                    }
                    if ui.small_button("Cancel").clicked() {
                        *edit_target = None;
                    }
                } else {
                    let lbl = egui::Label::new(
                        egui::RichText::new(display_txt).size(11.5).color(text_col),
                    )
                    .sense(egui::Sense::click());
                    let resp = ui.add(lbl.extend());
                    if resp.on_hover_text(&shown).clicked() {
                        *edit_target = Some((cat_key.to_string(), 0));
                        *edit_buf = value.clone();
                    }
                }
            });
        });
    changed
}

#[allow(clippy::too_many_arguments)]
fn render_spec_bubble_category(
    ui: &mut egui::Ui,
    dark: bool,
    cat_key: &str,
    title: &str,
    accent: egui::Color32,
    items: &mut Vec<String>,
    edit_target: &mut Option<(String, usize)>,
    edit_buf: &mut String,
    empty_hint: &str,
    add_hint: &str,
) -> bool {
    let mut changed = false;
    let (fill, stroke, text_col) = spec_bubble_colors(dark, accent);
    let remove_col = pal(ui).text;
    let max_row_w = (ui.available_width() - 6.0).max(220.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new(format!("{} ({})", title, items.len()))
                .strong()
                .size(12.0)
                .color(accent),
        );
        if items.is_empty() && !edit_target.as_ref().is_some_and(|(k, _)| k == cat_key) {
            ui.label(egui::RichText::new(empty_hint).weak().size(11.5));
        }
    });

    // Token indices: 0..items.len() for existing bubbles, items.len() for the "+ Add" chip
    let add_token = items.len();
    let is_adding = edit_target
        .as_ref()
        .is_some_and(|(k, i)| k == cat_key && *i == usize::MAX);
    let mut widths: Vec<f32> = Vec::with_capacity(items.len() + 1);
    for (idx, item) in items.iter().enumerate() {
        let is_editing = edit_target
            .as_ref()
            .is_some_and(|(k, i)| k == cat_key && *i == idx);
        let w = if is_editing {
            285.0
        } else {
            (measure_text_px(ui, item, 11.5) + 42.0).min(max_row_w)
        };
        widths.push(w);
    }
    widths.push(if is_adding { 285.0 } else { 64.0 });

    let rows = pack_pill_rows(&widths, max_row_w, 6.0);
    let mut remove_idx: Option<usize> = None;

    for row in rows {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for tok in row {
                if tok == add_token {
                    if is_adding {
                        egui::Frame::new()
                            .fill(fill)
                            .stroke(egui::Stroke::new(1.0, stroke))
                            .corner_radius(11.0)
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let te = ui.add(
                                        egui::TextEdit::singleline(edit_buf)
                                            .desired_width(165.0)
                                            .hint_text(add_hint),
                                    );
                                    let enter = te.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if ui.small_button("Add").clicked() || enter {
                                        let cleaned = edit_buf.trim().to_string();
                                        if !cleaned.is_empty()
                                            && !items
                                                .iter()
                                                .any(|x| x.eq_ignore_ascii_case(&cleaned))
                                        {
                                            items.push(cleaned);
                                            changed = true;
                                        }
                                        edit_buf.clear();
                                        *edit_target = None;
                                    }
                                    if ui.small_button("Cancel").clicked() {
                                        edit_buf.clear();
                                        *edit_target = None;
                                    }
                                });
                            });
                    } else if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("+ Add")
                                    .size(11.0)
                                    .strong()
                                    .color(accent),
                            )
                            .fill(fill)
                            .stroke(egui::Stroke::new(1.0, stroke))
                            .corner_radius(11.0),
                        )
                        .on_hover_text(format!("Add custom item to {}", title))
                        .clicked()
                    {
                        *edit_target = Some((cat_key.to_string(), usize::MAX));
                        edit_buf.clear();
                    }
                    continue;
                }

                let idx = tok;
                let is_editing = edit_target
                    .as_ref()
                    .is_some_and(|(k, i)| k == cat_key && *i == idx);
                let raw_item = items[idx].clone();
                let display_item = if raw_item.chars().count() > 52 {
                    let truncated: String = raw_item.chars().take(49).collect();
                    format!("{}...", truncated)
                } else {
                    raw_item.clone()
                };

                egui::Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(1.0, stroke))
                    .corner_radius(11.0)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if is_editing {
                                let te = ui.add(
                                    egui::TextEdit::singleline(edit_buf)
                                        .desired_width(170.0)
                                        .hint_text("Edit item..."),
                                );
                                let enter = te.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.small_button("OK").clicked() || enter {
                                    let cleaned = edit_buf.trim().to_string();
                                    if cleaned.is_empty() {
                                        remove_idx = Some(idx);
                                    } else if items[idx] != cleaned {
                                        items[idx] = cleaned;
                                        changed = true;
                                    }
                                    *edit_target = None;
                                }
                                if ui.small_button("Cancel").clicked() {
                                    *edit_target = None;
                                }
                            } else {
                                let lbl = egui::Label::new(
                                    egui::RichText::new(display_item).size(11.5).color(text_col),
                                )
                                .sense(egui::Sense::click());
                                let resp = ui.add(lbl.extend());
                                if resp.on_hover_text(&raw_item).clicked() {
                                    *edit_target = Some((cat_key.to_string(), idx));
                                    *edit_buf = items[idx].clone();
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("x")
                                                .strong()
                                                .size(11.0)
                                                .color(remove_col),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Remove from list")
                                    .clicked()
                                {
                                    remove_idx = Some(idx);
                                }
                            }
                        });
                    });
            }
        });
        ui.add_space(3.0);
    }

    if let Some(idx) = remove_idx {
        if idx < items.len() {
            items.remove(idx);
            changed = true;
        }
    }

    if changed {
        *items = dedupe_clean_list(std::mem::take(items));
    }
    changed
}
