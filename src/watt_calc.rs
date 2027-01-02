//! Custom Watt Distribution, Hardware Spec Prompt Generator, AI Response Parser,
//! Currency Catalog (25+ currencies), and Daily Power/Cost Projections.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrencyOption {
    pub code: &'static str,
    pub symbol: &'static str,
    pub label: &'static str,
}

pub const MAJOR_CURRENCIES: &[CurrencyOption] = &[
    CurrencyOption {
        code: "INR",
        symbol: "₹",
        label: "₹ INR (India)",
    },
    CurrencyOption {
        code: "USD",
        symbol: "$",
        label: "$ USD (United States)",
    },
    CurrencyOption {
        code: "EUR",
        symbol: "€",
        label: "€ EUR (Eurozone)",
    },
    CurrencyOption {
        code: "GBP",
        symbol: "£",
        label: "£ GBP (United Kingdom)",
    },
    CurrencyOption {
        code: "JPY",
        symbol: "¥",
        label: "¥ JPY (Japan)",
    },
    CurrencyOption {
        code: "CAD",
        symbol: "C$",
        label: "C$ CAD (Canada)",
    },
    CurrencyOption {
        code: "AUD",
        symbol: "A$",
        label: "A$ AUD (Australia)",
    },
    CurrencyOption {
        code: "CHF",
        symbol: "CHF ",
        label: "CHF (Switzerland)",
    },
    CurrencyOption {
        code: "CNY",
        symbol: "CN¥",
        label: "CN¥ CNY (China)",
    },
    CurrencyOption {
        code: "KRW",
        symbol: "₩",
        label: "₩ KRW (South Korea)",
    },
    CurrencyOption {
        code: "SGD",
        symbol: "S$",
        label: "S$ SGD (Singapore)",
    },
    CurrencyOption {
        code: "HKD",
        symbol: "HK$",
        label: "HK$ HKD (Hong Kong)",
    },
    CurrencyOption {
        code: "NZD",
        symbol: "NZ$",
        label: "NZ$ NZD (New Zealand)",
    },
    CurrencyOption {
        code: "SEK",
        symbol: "kr ",
        label: "kr SEK (Sweden)",
    },
    CurrencyOption {
        code: "NOK",
        symbol: "NOK ",
        label: "NOK (Norway)",
    },
    CurrencyOption {
        code: "PLN",
        symbol: "zł",
        label: "zł PLN (Poland)",
    },
    CurrencyOption {
        code: "BRL",
        symbol: "R$",
        label: "R$ BRL (Brazil)",
    },
    CurrencyOption {
        code: "MXN",
        symbol: "MX$",
        label: "MX$ MXN (Mexico)",
    },
    CurrencyOption {
        code: "ZAR",
        symbol: "R ",
        label: "R ZAR (South Africa)",
    },
    CurrencyOption {
        code: "AED",
        symbol: "AED ",
        label: "AED (UAE)",
    },
    CurrencyOption {
        code: "SAR",
        symbol: "SAR ",
        label: "SAR (Saudi Arabia)",
    },
    CurrencyOption {
        code: "TRY",
        symbol: "₺",
        label: "₺ TRY (Turkey)",
    },
    CurrencyOption {
        code: "PHP",
        symbol: "₱",
        label: "₱ PHP (Philippines)",
    },
    CurrencyOption {
        code: "THB",
        symbol: "฿",
        label: "฿ THB (Thailand)",
    },
    CurrencyOption {
        code: "VND",
        symbol: "₫",
        label: "₫ VND (Vietnam)",
    },
    CurrencyOption {
        code: "IDR",
        symbol: "Rp ",
        label: "Rp IDR (Indonesia)",
    },
];

#[derive(Debug, Clone, Default)]
pub struct DetectedSystemSpecs {
    pub fetched: bool,
    pub os_name: String,
    pub motherboard: String,
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub cpu_logical_threads: usize,
    pub ram_gb: f32,
    pub ram_details: String,
    pub gpu_name: String,
    pub gpu_vram_gb: f32,
    pub gpu_live_power_w: Option<f32>,
    pub storage_summary: String,
    pub storage_drives: Vec<String>,
    pub monitors: Vec<String>,
    pub network_adapters: Vec<String>,
    pub bluetooth_devices: Vec<String>,
    pub audio_devices: Vec<String>,
    pub usb_peripherals: Vec<String>,
    pub cabinet_cooling: Vec<String>,
    pub is_laptop: bool,
    pub is_modern_standby: bool,
}

impl DetectedSystemSpecs {
    /// Keeps what an earlier scan found and this one did not, and says what is still missing.
    pub fn complete_with(&mut self, before: &Self) -> Vec<&'static str> {
        for (now, old) in [
            (&mut self.motherboard, &before.motherboard),
            (&mut self.gpu_name, &before.gpu_name),
        ] {
            if now.is_empty() {
                now.clone_from(old);
            }
        }
        for (now, old) in [
            (&mut self.storage_drives, &before.storage_drives),
            (&mut self.monitors, &before.monitors),
            (&mut self.network_adapters, &before.network_adapters),
            (&mut self.audio_devices, &before.audio_devices),
            (&mut self.usb_peripherals, &before.usb_peripherals),
        ] {
            if now.is_empty() {
                now.clone_from(old);
            }
        }
        [
            ("the model", self.motherboard.is_empty()),
            ("the graphics card", self.gpu_name.is_empty()),
            ("the drives", self.storage_drives.is_empty()),
            ("the screens", self.monitors.is_empty()),
        ]
        .into_iter()
        .filter_map(|(what, missing)| missing.then_some(what))
        .collect()
    }
}

/// Without characters nobody can see. A zero in the middle of a text makes every other program
/// stop reading there: a screen without a name once cut off everything behind it.
pub fn clean_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .filter(|c| {
            matches!(c, '\n' | '\t')
                || !(c.is_control() || matches!(c, '\u{200B}' | '\u{FEFF}' | '\u{FFFD}'))
        })
        .collect()
}

/// Two of the same screen or drive are two, not one.
pub fn number_same(items: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let item = clean_text(&item)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if item.is_empty() {
            continue;
        }
        let mut name = item.clone();
        let mut number = 2;
        while out.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
            name = format!("{} #{}", item, number);
            number += 1;
        }
        out.push(name);
    }
    out
}

/// Trim entries, remove blanks, and deduplicate case-insensitively while preserving order.
pub fn dedupe_clean_list(items: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for item in items {
        let trimmed = clean_text(&item)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if !seen.iter().any(|s| s == &lower) {
            seen.push(lower);
            out.push(trimmed);
        }
    }
    out
}

/// Group identical RAM modules (e.g. `16.0 GB DDR4-3200 (MOD16G) + 2x 8.0 GB DDR4-3200 (MOD8G)`).
pub fn format_ram_sticks_summary(total_gb: f32, sticks: &[(f32, String, u32, String)]) -> String {
    if sticks.is_empty() {
        return if total_gb > 0.0 {
            format!("{:.1} GB", total_gb)
        } else {
            "Unknown".to_string()
        };
    }

    let mut groups: Vec<(String, usize)> = Vec::new();
    for (gb, gen, speed, part) in sticks {
        let cap_str = if (*gb - gb.round()).abs() < 0.15 {
            format!("{:.0} GB", gb.round())
        } else {
            format!("{:.1} GB", gb)
        };
        let mut desc = cap_str;
        match (gen.trim().is_empty(), *speed > 0) {
            (false, true) => desc.push_str(&format!(" {}-{}", gen.trim(), speed)),
            (false, false) => desc.push_str(&format!(" {}", gen.trim())),
            (true, true) => desc.push_str(&format!(" {} MHz", speed)),
            (true, false) => {}
        }
        let clean_part = part.trim();
        if !clean_part.is_empty()
            && !clean_part.eq_ignore_ascii_case("unknown")
            && !clean_part.eq_ignore_ascii_case("0000")
        {
            desc.push_str(&format!(" ({})", clean_part));
        }

        if let Some(existing) = groups.iter_mut().find(|(d, _)| d == &desc) {
            existing.1 += 1;
        } else {
            groups.push((desc, 1));
        }
    }

    let modules_str = groups
        .into_iter()
        .map(|(desc, count)| {
            if count > 1 {
                format!("{}x {}", count, desc)
            } else {
                desc
            }
        })
        .collect::<Vec<_>>()
        .join(" + ");

    if total_gb > 0.0 {
        format!("{:.1} GB total [{}]", total_gb, modules_str)
    } else {
        modules_str
    }
}

#[derive(Debug, Clone)]
pub struct WattCalculatorState {
    pub cpu_idle_w: f32,
    pub gpu_idle_w: f32,
    pub mobo_ram_ssd_fans_w: f32,
    pub peripherals_w: f32,
    pub monitor_each_w: f32,
    pub monitor_count: u32,
    pub psu_wattage: u32,
    pub psu_efficiency_pct: f32,
    pub sleep_watts: f32,
    pub wall_meter_override_w: f32,

    pub smps_model_note: String,
    pub monitor_models_note: String,
    pub extra_gear_note: String,

    pub case_fan_count: u32,
    pub argb_fan_count: u32,
    pub cooler_type: String,
    pub has_rgb_strips_or_hub: bool,

    pub daily_active_hours: f32,
    pub daily_idle_sleep_hours: f32,

    pub generated_prompt: String,
    /// The prompt as the app wrote it, to notice when a detail has changed
    pub written_prompt: String,
    pub ai_response_input: String,
    pub ai_notes: String,
    pub ai_parse_status: Option<String>,
    pub spec_fetch_in_progress: bool,
    pub manual_wizard_unlocked: bool,
    pub spec_edit_target: Option<(String, usize)>,
    pub spec_edit_buf: String,
    pub spec_add_cat: String,
    pub spec_add_buf: String,
}

impl Default for WattCalculatorState {
    fn default() -> Self {
        Self {
            cpu_idle_w: 22.0,
            gpu_idle_w: 18.0,
            mobo_ram_ssd_fans_w: 28.0,
            peripherals_w: 10.0,
            monitor_each_w: 25.0,
            monitor_count: 1,
            psu_wattage: 550,
            psu_efficiency_pct: 85.0,
            sleep_watts: 3.0,
            wall_meter_override_w: 0.0,

            smps_model_note: "550W 80+ Bronze ATX SMPS".to_string(),
            monitor_models_note: "1x 24\" 1080p IPS monitor (~25W)".to_string(),
            extra_gear_note: "Keyboard, mouse, speakers / USB DAC".to_string(),

            case_fan_count: 2,
            argb_fan_count: 0,
            cooler_type: "Stock / Tower Air Cooler".to_string(),
            has_rgb_strips_or_hub: false,

            daily_active_hours: 8.0,
            daily_idle_sleep_hours: 10.0,

            generated_prompt: String::new(),
            written_prompt: String::new(),
            ai_response_input: String::new(),
            ai_notes: String::new(),
            ai_parse_status: None,
            spec_fetch_in_progress: false,
            manual_wizard_unlocked: false,
            spec_edit_target: None,
            spec_edit_buf: String::new(),
            spec_add_cat: "Cabinet / ARGB & Fans".to_string(),
            spec_add_buf: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComputedWattBreakdown {
    pub dc_pc_watts: f32,
    pub wall_pc_watts: f32,
    pub total_monitor_watts: f32,
    pub total_active_watts: f32,
    pub sleep_watts: f32,
}

impl WattCalculatorState {
    /// Starting values for a laptop. What was already changed by hand stays.
    pub fn use_laptop_values(&mut self, own_graphics_card: bool, only_built_in_screen: bool) {
        let normal = Self::default();
        let set = |value: &mut f32, old: f32, new: f32| {
            if *value == old {
                *value = new;
            }
        };
        set(&mut self.cpu_idle_w, normal.cpu_idle_w, 6.0);
        let gpu = if own_graphics_card { 8.0 } else { 1.0 };
        set(&mut self.gpu_idle_w, normal.gpu_idle_w, gpu);
        set(
            &mut self.mobo_ram_ssd_fans_w,
            normal.mobo_ram_ssd_fans_w,
            5.0,
        );
        set(&mut self.peripherals_w, normal.peripherals_w, 2.0);
        if only_built_in_screen {
            // 50 is what the app starts with, for a desktop
            set(&mut self.monitor_each_w, 50.0, 5.0);
        }
        if self.psu_wattage == normal.psu_wattage {
            self.psu_wattage = if own_graphics_card { 180 } else { 65 };
        }
    }

    pub fn compute_breakdown(&self) -> ComputedWattBreakdown {
        let total_monitor_watts =
            (self.monitor_each_w.max(0.0)) * (self.monitor_count.max(1) as f32);
        let sleep_watts = self.sleep_watts.max(0.5);

        if self.wall_meter_override_w > 5.0 {
            let wall_pc = self.wall_meter_override_w;
            return ComputedWattBreakdown {
                dc_pc_watts: wall_pc * (self.psu_efficiency_pct.clamp(50.0, 98.0) / 100.0),
                wall_pc_watts: wall_pc,
                total_monitor_watts,
                total_active_watts: (wall_pc + total_monitor_watts).round(),
                sleep_watts,
            };
        }

        let dc_pc = self.cpu_idle_w.max(0.0)
            + self.gpu_idle_w.max(0.0)
            + self.mobo_ram_ssd_fans_w.max(0.0)
            + self.peripherals_w.max(0.0);
        let eff = self.psu_efficiency_pct.clamp(50.0, 98.0) / 100.0;
        let wall_pc = dc_pc / eff;

        ComputedWattBreakdown {
            dc_pc_watts: dc_pc,
            wall_pc_watts: wall_pc,
            total_monitor_watts,
            total_active_watts: (wall_pc + total_monitor_watts).round(),
            sleep_watts,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerProjection {
    pub active_watts: f64,
    pub display_off_watts: f64,
    pub sleep_watts: f64,
    pub watts_saved_in_sleep: f64,
    pub daily_baseline_kwh: f64,
    pub daily_with_guard_kwh: f64,
    pub daily_saved_kwh: f64,
    pub daily_saved_cost: f64,
    pub daily_guard_cost: f64,
    pub monthly_saved_cost: f64,
    pub yearly_saved_cost: f64,
    pub yearly_saved_kwh: f64,
    pub yearly_co2_kg: f64,
}

pub fn compute_power_projection(
    active_watts: f32,
    monitor_watts: f32,
    sleep_watts: f32,
    rate_per_kwh: f32,
    co2_kg_per_kwh: f64,
    daily_active_hours: f32,
    daily_idle_sleep_hours: f32,
) -> PowerProjection {
    let active_w = (active_watts as f64).max(1.0);
    let mon_w = (monitor_watts as f64).max(0.0);
    let sleep_w = (sleep_watts as f64).max(0.0).min(active_w);
    let display_off_w = (active_w - mon_w).max(sleep_w);
    let rate = (rate_per_kwh as f64).max(0.0);

    let active_h = (daily_active_hours as f64).clamp(0.0, 24.0);
    let sleep_h = (daily_idle_sleep_hours as f64).clamp(0.0, 24.0 - active_h);

    let watts_saved = (active_w - sleep_w).max(0.0);
    let daily_baseline_kwh = active_w * (active_h + sleep_h) / 1000.0;
    let daily_with_guard_kwh = (active_w * active_h + sleep_w * sleep_h) / 1000.0;
    let daily_saved_kwh = (watts_saved * sleep_h) / 1000.0;

    let daily_saved_cost = daily_saved_kwh * rate;
    let daily_guard_cost = daily_with_guard_kwh * rate;
    let monthly_saved_cost = daily_saved_cost * 30.0;
    let yearly_saved_kwh = daily_saved_kwh * 365.0;
    let yearly_saved_cost = daily_saved_cost * 365.0;
    let yearly_co2_kg = yearly_saved_kwh * co2_kg_per_kwh.max(0.0);

    PowerProjection {
        active_watts: active_w,
        display_off_watts: display_off_w,
        sleep_watts: sleep_w,
        watts_saved_in_sleep: watts_saved,
        daily_baseline_kwh,
        daily_with_guard_kwh,
        daily_saved_kwh,
        daily_saved_cost,
        daily_guard_cost,
        monthly_saved_cost,
        yearly_saved_cost,
        yearly_saved_kwh,
        yearly_co2_kg,
    }
}

pub fn build_ai_watt_prompt(
    specs: &DetectedSystemSpecs,
    calc: &WattCalculatorState,
    currency_symbol: &str,
    rate_per_kwh: f32,
) -> String {
    let monitors_detected = if specs.monitors.is_empty() {
        "Not auto-detected".to_string()
    } else {
        specs.monitors.join(", ")
    };
    let mut gpu_line = if specs.gpu_name.is_empty() {
        "Integrated / Unknown".to_string()
    } else if specs.gpu_vram_gb > 0.0 {
        format!("{} ({:.1} GB VRAM)", specs.gpu_name, specs.gpu_vram_gb)
    } else {
        format!("{} (shares the system memory)", specs.gpu_name)
    };
    if let Some(w) = specs.gpu_live_power_w {
        gpu_line += &format!(", {:.1} W right now", w);
    }
    // The example must not pull the answer towards a desktop
    let example: [u32; 8] = if specs.is_laptop {
        [22, 5, 1, 6, 1, 5, 2, 88]
    } else {
        [115, 25, 3, 20, 18, 28, 8, 85]
    };
    let ram_line = if !specs.ram_details.is_empty() {
        specs.ram_details.clone()
    } else if specs.ram_gb > 0.0 {
        format!("{:.1} GB", specs.ram_gb)
    } else {
        "Unknown".to_string()
    };
    let storage_line = if !specs.storage_drives.is_empty() {
        specs.storage_drives.join(" | ")
    } else if !specs.storage_summary.is_empty() {
        specs.storage_summary.clone()
    } else {
        "Unknown".to_string()
    };
    let network_line = if specs.network_adapters.is_empty() {
        "Not detected".to_string()
    } else {
        specs.network_adapters.join(" | ")
    };
    let bt_line = if specs.bluetooth_devices.is_empty() {
        "None detected".to_string()
    } else {
        specs.bluetooth_devices.join(", ")
    };
    let audio_line = if specs.audio_devices.is_empty() {
        "Default / None detected".to_string()
    } else {
        specs.audio_devices.join(", ")
    };
    let periph_line = if specs.usb_peripherals.is_empty() {
        "Standard keyboard/mouse".to_string()
    } else {
        specs.usb_peripherals.join(", ")
    };
    let cabinet_line = {
        let mut parts = vec![
            format!("CPU Cooler: {}", calc.cooler_type),
            format!("Case Fans: {}", calc.case_fan_count),
            format!("ARGB/RGB Fans: {}", calc.argb_fan_count),
        ];
        if calc.has_rgb_strips_or_hub {
            parts.push("ARGB Controller Hub / LED Light Strips: Yes".to_string());
        }
        if !specs.cabinet_cooling.is_empty() {
            parts.push(format!(
                "Detected/Added: {}",
                specs.cabinet_cooling.join(", ")
            ));
        }
        parts.join(" | ")
    };
    let cpu_threads = specs.cpu_logical_threads.max(specs.cpu_cores);

    let prompt = format!(
        "Estimate accurate wall-plug power consumption (watts) for my computer so I can configure Agent Power Guard.\n\n\
Detected System Specs:\n\
- OS: {}\n\
- Form Factor: {}\n\
- Motherboard / System: {}\n\
- CPU: {} ({} cores / {} threads)\n\
- RAM: {}\n\
- GPU: {}\n\
- Physical Storage Drives: {}\n\
- Detected Displays: {}\n\
- Network (Wi-Fi / LAN): {}\n\
- Bluetooth: {}\n\
- Audio / Mic / DAC: {}\n\
- Mouse / Keyboard / USB Peripherals: {}\n\
- Cabinet Cooling, Fans & ARGB Lighting: {}\n\n\
Manual Hardware & Usage Inputs:\n\
- SMPS / PSU: {} ({}W, ~{:.0}% efficiency)\n\
- Monitor count & models: {} ({} monitor(s))\n\
- Additional gear / notes: {}\n\
- Electricity rate: {}{:.2}/kWh\n\
- Typical usage: {:.1}h active/day, {:.1}h idle that should sleep/day\n\n\
Reply ONLY with a single JSON object using these exact keys, with your own numbers in place of the examples (watts / tariff, no extra markdown):\n\
{{\n\
  \"active_watts\": {},\n\
  \"monitor_watts\": {},\n\
  \"sleep_watts\": {},\n\
  \"cpu_idle_w\": {},\n\
  \"gpu_idle_w\": {},\n\
  \"mobo_ram_ssd_fans_w\": {},\n\
  \"peripherals_w\": {},\n\
  \"psu_efficiency_pct\": {},\n\
  \"currency_symbol\": \"{}\",\n\
  \"electricity_rate_kwh\": {:.2},\n\
  \"notes\": \"Brief component-by-component idle wattage summary\"\n\
}}",
        if specs.os_name.is_empty() { "Unknown" } else { &specs.os_name },
        if specs.is_laptop { "Laptop" } else { "Desktop" },
        if specs.motherboard.is_empty() { "Unknown" } else { &specs.motherboard },
        if specs.cpu_brand.is_empty() { "Unknown CPU" } else { &specs.cpu_brand },
        specs.cpu_cores,
        cpu_threads,
        ram_line,
        gpu_line,
        storage_line,
        monitors_detected,
        network_line,
        bt_line,
        audio_line,
        periph_line,
        cabinet_line,
        calc.smps_model_note,
        calc.psu_wattage,
        calc.psu_efficiency_pct,
        calc.monitor_models_note,
        calc.monitor_count.max(1),
        calc.extra_gear_note,
        currency_symbol,
        rate_per_kwh,
        calc.daily_active_hours,
        calc.daily_idle_sleep_hours,
        example[0],
        example[1],
        example[2],
        example[3],
        example[4],
        example[5],
        example[6],
        example[7],
        currency_symbol,
        rate_per_kwh,
    );
    clean_text(&prompt)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedAiWattResponse {
    pub active_watts: Option<f32>,
    pub monitor_watts: Option<f32>,
    pub sleep_watts: Option<f32>,
    pub cpu_idle_w: Option<f32>,
    pub gpu_idle_w: Option<f32>,
    pub mobo_ram_ssd_fans_w: Option<f32>,
    pub peripherals_w: Option<f32>,
    pub psu_efficiency_pct: Option<f32>,
    pub currency_symbol: Option<String>,
    pub electricity_rate_kwh: Option<f32>,
    pub notes: Option<String>,
}

/// Extract the first `{ ... }` JSON object from raw text or Markdown fenced response.
pub fn extract_json_object(raw: &str) -> Option<&str> {
    let start = raw.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in raw[start..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_string {
            match ch {
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&raw[start..=start + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_json_number(json: &str, keys: &[&str]) -> Option<f32> {
    for key in keys {
        let needle = format!("\"{}\"", key);
        if let Some(pos) = json.find(&needle) {
            let after = &json[pos + needle.len()..];
            if let Some(colon) = after.find(':') {
                let mut val_slice = after[colon + 1..].trim_start();
                if let Some(stripped) = val_slice.strip_prefix('"') {
                    val_slice = stripped;
                }
                let num_end = val_slice
                    .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
                    .unwrap_or(val_slice.len());
                if num_end > 0 {
                    if let Ok(v) = val_slice[..num_end].parse::<f32>() {
                        if v.is_finite() {
                            return Some(v);
                        }
                    }
                }
            }
        }
    }
    None
}

fn find_json_string(json: &str, keys: &[&str]) -> Option<String> {
    for key in keys {
        let needle = format!("\"{}\"", key);
        if let Some(pos) = json.find(&needle) {
            let after = &json[pos + needle.len()..];
            if let Some(colon) = after.find(':') {
                let val_slice = after[colon + 1..].trim_start();
                if let Some(rest) = val_slice.strip_prefix('"') {
                    let mut out = String::new();
                    let mut esc = false;
                    for ch in rest.chars() {
                        if esc {
                            match ch {
                                'n' => out.push('\n'),
                                't' => out.push(' '),
                                _ => out.push(ch),
                            }
                            esc = false;
                        } else if ch == '\\' {
                            esc = true;
                        } else if ch == '"' {
                            return Some(out);
                        } else {
                            out.push(ch);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Normalize AI currency code/symbol (e.g. `"INR"` -> `"₹"`, `"USD"` -> `"$"`).
pub fn normalize_currency_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(found) = MAJOR_CURRENCIES
        .iter()
        .find(|c| c.code.eq_ignore_ascii_case(trimmed) || c.symbol.trim() == trimmed)
    {
        return found.symbol.to_string();
    }
    // A number behind the sign would stand in front of every amount: "₹9" shows 0.00 as ₹90.00.
    if trimmed.chars().any(char::is_numeric) {
        let sign: String = trimmed.chars().filter(|c| !c.is_numeric()).collect();
        return normalize_currency_input(sign.trim_matches([' ', '.', ',', '-', '+']));
    }
    trimmed.to_string()
}

/// Parse an AI-generated JSON reply (even when wrapped in ```json fences or explanatory text).
pub fn parse_ai_watt_response(raw: &str) -> Result<ParsedAiWattResponse, String> {
    let json = extract_json_object(raw.trim()).ok_or_else(|| {
        "No JSON object `{ ... }` found. Paste the AI's JSON response block.".to_string()
    })?;

    let mut out = ParsedAiWattResponse {
        active_watts: find_json_number(
            json,
            &[
                "active_watts",
                "total_active_watts",
                "pc_watts",
                "idle_watts",
            ],
        ),
        monitor_watts: find_json_number(
            json,
            &["monitor_watts", "display_watts", "monitors_watts"],
        ),
        sleep_watts: find_json_number(json, &["sleep_watts", "standby_watts", "s3_watts"]),
        cpu_idle_w: find_json_number(json, &["cpu_idle_w", "cpu_watts"]),
        gpu_idle_w: find_json_number(json, &["gpu_idle_w", "gpu_watts"]),
        mobo_ram_ssd_fans_w: find_json_number(
            json,
            &["mobo_ram_ssd_fans_w", "system_board_w", "motherboard_w"],
        ),
        peripherals_w: find_json_number(json, &["peripherals_w", "extras_w"]),
        psu_efficiency_pct: find_json_number(json, &["psu_efficiency_pct", "efficiency_pct"]),
        currency_symbol: find_json_string(json, &["currency_symbol", "currency"])
            .map(|s| normalize_currency_input(&s))
            .filter(|s| !s.is_empty()),
        electricity_rate_kwh: find_json_number(
            json,
            &[
                "electricity_rate_kwh",
                "unit_price",
                "rate_per_kwh",
                "tariff",
            ],
        ),
        notes: find_json_string(json, &["notes", "summary", "explanation"]),
    };

    if let Some(ref mut w) = out.active_watts {
        *w = w.clamp(10.0, 2000.0);
    }
    if let Some(ref mut w) = out.monitor_watts {
        *w = w.clamp(0.0, 500.0);
    }
    if let Some(ref mut w) = out.sleep_watts {
        *w = w.clamp(0.0, 100.0);
    }
    if let Some(ref mut e) = out.psu_efficiency_pct {
        *e = e.clamp(50.0, 98.0);
    }
    if let Some(ref mut r) = out.electricity_rate_kwh {
        *r = r.clamp(0.01, 50000.0);
    }

    if out.active_watts.is_none()
        && out.monitor_watts.is_none()
        && out.sleep_watts.is_none()
        && out.cpu_idle_w.is_none()
        && out.electricity_rate_kwh.is_none()
    {
        return Err(
            "JSON found, but none of the expected keys (`active_watts`, `monitor_watts`, `sleep_watts`, `electricity_rate_kwh`) were present."
                .to_string(),
        );
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_major_currencies_has_20_plus_and_inr() {
        assert!(MAJOR_CURRENCIES.len() >= 20);
        assert!(MAJOR_CURRENCIES
            .iter()
            .any(|c| c.code == "INR" && c.symbol == "₹"));
        assert_eq!(normalize_currency_input("INR"), "₹");
        assert_eq!(normalize_currency_input("USD"), "$");
        assert_eq!(normalize_currency_input("BDT "), "BDT");
        assert_eq!(normalize_currency_input("₹9"), "₹");
        assert_eq!(normalize_currency_input("₹ 9.50"), "₹");
        assert_eq!(normalize_currency_input("INR 9"), "₹");
        assert_eq!(normalize_currency_input("12"), "");
    }

    #[test]
    fn test_watt_distribution_efficiency_and_monitor_math() {
        let calc = WattCalculatorState {
            cpu_idle_w: 20.0,
            gpu_idle_w: 15.0,
            mobo_ram_ssd_fans_w: 25.0,
            peripherals_w: 8.0, // dc = 68W; at 85% eff = 80W wall PC
            monitor_each_w: 25.0,
            monitor_count: 1,
            psu_efficiency_pct: 85.0,
            sleep_watts: 3.0,
            wall_meter_override_w: 0.0,
            ..Default::default()
        };
        let b = calc.compute_breakdown();
        assert!((b.dc_pc_watts - 68.0).abs() < 0.01);
        assert!((b.wall_pc_watts - 80.0).abs() < 0.01);
        assert!((b.total_monitor_watts - 25.0).abs() < 0.01);
        assert!((b.total_active_watts - 105.0).abs() < 0.01);
    }

    #[test]
    fn test_daily_and_yearly_power_projection_inr_9() {
        let p = compute_power_projection(115.0, 25.0, 3.0, 9.0, 0.713, 8.0, 10.0);
        // Saved watts = 112W; over 10h/day = 1.12 kWh/day; at ₹9 = ₹10.08/day
        assert!((p.watts_saved_in_sleep - 112.0).abs() < 0.01);
        assert!((p.daily_saved_kwh - 1.12).abs() < 0.001);
        assert!((p.daily_saved_cost - 10.08).abs() < 0.01);
        assert!((p.monthly_saved_cost - 302.4).abs() < 0.1);
        assert!((p.display_off_watts - 90.0).abs() < 0.01);
    }

    #[test]
    fn test_ai_prompt_and_markdown_fenced_json_parser() {
        let specs = DetectedSystemSpecs {
            fetched: true,
            os_name: "Generic OS 64-bit".to_string(),
            motherboard: "Standard ATX Motherboard".to_string(),
            cpu_brand: "Generic 8-Core Processor".to_string(),
            cpu_cores: 8,
            cpu_logical_threads: 16,
            ram_gb: 32.0,
            ram_details: "32.0 GB total [2x 16 GB DDR5-5600]".to_string(),
            gpu_name: "Generic Dedicated GPU".to_string(),
            gpu_vram_gb: 8.0,
            gpu_live_power_w: Some(15.0),
            storage_summary: "1x 1TB NVMe SSD".to_string(),
            storage_drives: vec!["Generic NVMe SSD 1TB".to_string()],
            monitors: vec!["Generic 27-inch Display (2560x1440)".to_string()],
            network_adapters: vec!["Gigabit Ethernet Adapter".to_string()],
            bluetooth_devices: vec!["Generic Bluetooth Adapter".to_string()],
            audio_devices: vec!["USB Audio Interface".to_string()],
            usb_peripherals: vec!["Standard USB Keyboard".to_string()],
            cabinet_cooling: vec!["3x 120mm Case Fans".to_string()],
            is_laptop: false,
            is_modern_standby: false,
        };
        let mut calc = WattCalculatorState::default();
        calc.case_fan_count = 3;
        calc.argb_fan_count = 3;
        calc.cooler_type = "Tower Air Cooler".to_string();
        let prompt = build_ai_watt_prompt(&specs, &calc, "$", 0.15);
        assert!(prompt.contains("Generic 8-Core Processor"));
        assert!(prompt.contains("Standard ATX Motherboard"));
        assert!(prompt.contains("Generic NVMe SSD 1TB"));
        assert!(prompt.contains("USB Audio Interface"));
        assert!(prompt.contains("ARGB/RGB Fans: 3"));
        assert!(prompt.contains("Tower Air Cooler"));
        assert!(prompt.contains("$0.15/kWh"));

        let ai_reply = "Here is your estimated breakdown:\n```json\n{\n  \"active_watts\": 120,\n  \"monitor_watts\": 30,\n  \"sleep_watts\": 2,\n  \"currency_symbol\": \"$\",\n  \"electricity_rate_kwh\": 0.15,\n  \"notes\": \"Standard Desktop Estimate\"\n}\n```\nHope this helps!";
        let parsed = parse_ai_watt_response(ai_reply).expect("should parse fenced JSON");
        assert_eq!(parsed.active_watts, Some(120.0));
        assert_eq!(parsed.monitor_watts, Some(30.0));
        assert_eq!(parsed.sleep_watts, Some(2.0));
        assert_eq!(parsed.currency_symbol.as_deref(), Some("$"));
        assert_eq!(parsed.electricity_rate_kwh, Some(0.15));
    }

    #[test]
    fn test_ram_formatter_and_dedupe_clean_list() {
        let sticks = vec![
            (16.0, "DDR4".to_string(), 3200, "MOD16G".to_string()),
            (8.0, "DDR4".to_string(), 3200, "MOD8G".to_string()),
            (8.0, "DDR4".to_string(), 3200, "MOD8G".to_string()),
        ];
        let summary = format_ram_sticks_summary(32.0, &sticks);
        assert!(summary.contains("32.0 GB total"));
        assert!(summary.contains("16 GB DDR4-3200 (MOD16G)"));
        assert!(summary.contains("2x 8 GB DDR4-3200 (MOD8G)"));

        let cleaned = dedupe_clean_list(vec![
            "  USB   Microphone ".to_string(),
            "".to_string(),
            "usb microphone".to_string(),
            "Standard Keyboard".to_string(),
        ]);
        assert_eq!(cleaned, vec!["USB Microphone", "Standard Keyboard"]);
    }

    #[test]
    fn test_hardware_scan_resilient_parsing() {
        // TC-07: Verify JSON parsing resilience against non-ASCII characters (e.g. ®, ™)
        // and ensure partial sections survive even if one section contains non-standard characters
        let raw_json = r#"{
            "motherboard": "Acer® Aspire™ 7 A715-42G",
            "ram_sticks": [
                { "gb": 8.0, "gen": "DDR4", "speed": 3200, "mfg": "SK hynix®", "part": "HMA81GS6DJR8N-XN" }
            ],
            "gpus": [
                { "name": "Intel(R) UHD Graphics 630", "vram": 0.0 },
                { "name": "NVIDIA® GeForce RTX™ 3050 Laptop GPU", "vram": 4.0 }
            ],
            "storage_drives": ["WDC PC SN530 SDBPNPZ-512G (NVMe SSD, 512 GB)"],
            "monitors": ["AUO B156HAN02.1 (1920x1080)"],
            "chassis": [10],
            "is_modern_standby": true
        }"#;

        let parsed: Result<serde_json::Value, _> = serde_json::from_str(raw_json);
        assert!(
            parsed.is_ok(),
            "JSON with registered trademark symbols should parse cleanly"
        );
        let v = parsed.unwrap();
        assert_eq!(v["motherboard"].as_str(), Some("Acer® Aspire™ 7 A715-42G"));
        assert_eq!(v["is_modern_standby"].as_bool(), Some(true));
        let gpus = v["gpus"].as_array().expect("gpus array");
        assert_eq!(gpus.len(), 2);
    }

    #[test]
    fn test_a_screen_without_a_name_does_not_cut_the_prompt() {
        // What a laptop really sent: one zero instead of a name
        let specs = DetectedSystemSpecs {
            is_laptop: true,
            cpu_brand: "12th Gen\0 Intel(R) Core(TM) i5-1235U".to_string(),
            monitors: vec!["\0".to_string()],
            ..Default::default()
        };
        let prompt = build_ai_watt_prompt(&specs, &WattCalculatorState::default(), "₹", 10.0);
        assert!(prompt.chars().all(|c| c == '\n' || !c.is_control()));
        assert!(prompt.contains("12th Gen Intel(R)"));
        assert!(prompt.contains("Reply ONLY with a single JSON object"));
        assert!(prompt.contains("₹10.00/kWh"));
        // The example in it is a valid answer for a laptop
        let example = parse_ai_watt_response(&prompt).unwrap();
        assert_eq!(example.active_watts, Some(22.0));
        assert_eq!(example.psu_efficiency_pct, Some(88.0));
        assert_eq!(clean_text("a\r\nb\0\u{FEFF}c\td"), "a\nbc\td");
        assert!(dedupe_clean_list(vec!["\0".to_string()]).is_empty());
    }

    #[test]
    fn test_two_of_the_same_are_two() {
        let names = ["Dell U2419H", "", "Dell  U2419H", "LG"].map(str::to_string);
        assert_eq!(
            number_same(names.to_vec()),
            ["Dell U2419H", "Dell U2419H #2", "LG"]
        );
    }

    #[test]
    fn test_a_failed_scan_keeps_what_was_found_before() {
        let before = DetectedSystemSpecs {
            gpu_name: "Some GPU".to_string(),
            monitors: vec!["Screen".to_string()],
            ..Default::default()
        };
        let mut now = DetectedSystemSpecs::default();
        assert_eq!(now.complete_with(&before), ["the model", "the drives"]);
        assert_eq!(now.gpu_name, "Some GPU");
        assert_eq!(now.monitors.len(), 1);
    }

    #[test]
    fn test_laptop_values_keep_your_own() {
        let mut calc = WattCalculatorState {
            monitor_each_w: 50.0,
            cpu_idle_w: 9.0,
            ..Default::default()
        };
        calc.use_laptop_values(false, true);
        assert_eq!(calc.cpu_idle_w, 9.0);
        assert_eq!((calc.monitor_each_w, calc.psu_wattage), (5.0, 65));
        assert!(calc.compute_breakdown().total_active_watts < 30.0);
    }
}
