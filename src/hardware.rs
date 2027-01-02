//! Finds out what is in this PC, for the estimate of its electricity.

use crate::watt_calc::{clean_text, dedupe_clean_list, format_ram_sticks_summary, number_same};
use crate::*;

#[derive(Default)]
pub struct Hardware {
    pub motherboard: String,
    pub ram_details: String,
    pub gpu_name: String,
    /// Zero if it shares the memory of the PC
    pub gpu_vram_gb: f32,
    pub storage_drives: Vec<String>,
    pub monitors: Vec<String>,
    pub network_adapters: Vec<String>,
    pub bluetooth_devices: Vec<String>,
    pub audio_devices: Vec<String>,
    pub usb_peripherals: Vec<String>,
    pub cabinet_cooling: Vec<String>,
    /// `None` if the PC does not say
    pub is_laptop: Option<bool>,
    pub is_modern_standby: bool,
}

/// Everything that can be found, on every system in the same form.
pub fn find(ram_gb: f32) -> Hardware {
    let mut hw = fetch_platform_hw_details(ram_gb);
    hw.motherboard = clean_text(&hw.motherboard).trim().to_string();
    hw.gpu_name = clean_text(&hw.gpu_name).trim().to_string();
    hw.storage_drives = number_same(std::mem::take(&mut hw.storage_drives));
    hw.monitors = number_same(std::mem::take(&mut hw.monitors));
    classify_rgb_and_cooling_peripherals(&mut hw.usb_peripherals, &mut hw.cabinet_cooling);
    hw
}

/// What a screen says about itself (EDID).
#[cfg(any(test, not(target_os = "macos")))]
#[derive(Debug, Default, PartialEq)]
struct Screen {
    name: String,
    /// The type of a built-in panel, which has no name
    panel: String,
    maker: String,
    inches: f32,
    pixels: (u32, u32),
}

#[cfg(any(test, not(target_os = "macos")))]
fn read_edid(raw: &[u8]) -> Option<Screen> {
    if raw.len() < 128 || raw[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let mut screen = Screen::default();
    let maker = u16::from_be_bytes([raw[8], raw[9]]);
    for shift in [10, 5, 0] {
        let letter = (maker >> shift & 31) as u8;
        if (1..=26).contains(&letter) {
            screen.maker.push((b'A' + letter - 1) as char);
        }
    }
    let wide = |low: u8, high: u8| low as u32 | (high as u32 & 0xF0) << 4;
    let tall = |low: u8, high: u8| low as u32 | (high as u32 & 0x0F) << 8;
    let (mut w, mut h) = (raw[21] as f32 * 10.0, raw[22] as f32 * 10.0);
    for part in raw[54..126].chunks_exact(18) {
        if part[0] != 0 || part[1] != 0 {
            if screen.pixels == (0, 0) {
                screen.pixels = (wide(part[2], part[4]), wide(part[5], part[7]));
                let exact = (wide(part[12], part[14]), tall(part[13], part[14]));
                if exact.0 > 50 && exact.1 > 50 {
                    (w, h) = (exact.0 as f32, exact.1 as f32);
                }
            }
            continue;
        }
        let text: String = part[5..]
            .iter()
            .take_while(|b| **b != b'\n')
            .filter(|b| (b' '..=b'~').contains(b))
            .map(|b| *b as char)
            .collect();
        match part[3] {
            0xFC => screen.name = text.trim().to_string(),
            0xFE if !text.trim().is_empty() => screen.panel = text.trim().to_string(),
            _ => {}
        }
    }
    screen.inches = (w * w + h * h).sqrt() / 25.4;
    Some(screen)
}

#[cfg(any(test, not(target_os = "macos")))]
/// "VG240Y M3 (23.8 inch, 1920x1080)". Without a name it still says what is known.
fn screen_text(screen: Option<Screen>, other_name: &str, built_in: bool) -> String {
    let screen = screen.unwrap_or_default();
    // "Generic Monitor (VG240Y M3)" has the real name inside
    let inside = other_name
        .split_once('(')
        .map(|(_, rest)| rest.trim_end_matches(')').trim())
        .unwrap_or(other_name.trim());
    let name = if built_in {
        "Built-in screen".to_string()
    } else if !screen.name.is_empty() {
        screen.name.clone()
    } else if !inside.is_empty() && !inside.to_lowercase().contains("pnp") {
        inside.to_string()
    } else if !screen.maker.is_empty() {
        format!("{} monitor", screen.maker)
    } else {
        "Monitor".to_string()
    };
    let mut known = Vec::new();
    if (5.0..120.0).contains(&screen.inches) {
        known.push(format!("{:.1} inch", screen.inches));
    }
    if screen.pixels.0 > 0 && screen.pixels.1 > 0 {
        known.push(format!("{}x{}", screen.pixels.0, screen.pixels.1));
    }
    if built_in && !screen.panel.is_empty() {
        known.push(format!("panel {}", screen.panel));
    }
    if known.is_empty() {
        name
    } else {
        format!("{} ({})", name, known.join(", "))
    }
}

/// The name of a PC or its board. Many makers leave a placeholder in there.
#[cfg(any(test, not(target_os = "macos")))]
fn model_name(maker: &str, model: &str, family: &str) -> Option<String> {
    let real = |text: &str| {
        let text = clean_text(text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let lower = text.to_lowercase();
        let empty = [
            "",
            "none",
            "n/a",
            "unknown",
            "undefined",
            "invalid",
            "oem",
            "o.e.m.",
        ];
        let placeholder = [
            "system product",
            "system manufacturer",
            "to be filled",
            "default string",
            "not applicable",
            "not specified",
        ];
        (!empty.contains(&lower.as_str()) && !placeholder.iter().any(|p| lower.contains(p)))
            .then_some(text)
    };
    let model = real(model)?;
    let maker = real(maker).unwrap_or_default();
    // Lenovo writes a number as the model and the name next to it
    let model = match real(family) {
        Some(family) if maker.eq_ignore_ascii_case("lenovo") => format!("{} ({})", family, model),
        _ => model,
    };
    let first = maker.split_whitespace().next().unwrap_or("").to_lowercase();
    if first.is_empty() || model.to_lowercase().starts_with(&first) {
        Some(model)
    } else {
        Some(format!("{} {}", maker, model))
    }
}

/// From the type of the case. A desktop with a backup battery is still a desktop.
#[cfg(any(test, not(target_os = "macos")))]
fn laptop_by_case(kinds: &[u64]) -> Option<bool> {
    if kinds.iter().any(|k| matches!(k, 8..=11 | 14 | 30..=32)) {
        Some(true)
    } else if kinds
        .iter()
        .any(|k| matches!(k, 3..=7 | 13 | 15..=17 | 23 | 24 | 35 | 36))
    {
        Some(false)
    } else {
        None
    }
}

/// Graphics inside the processor use the memory of the PC.
#[cfg(any(windows, test))]
fn shares_memory(gpu: &str) -> bool {
    let gpu = gpu.to_lowercase();
    if gpu.contains("intel") {
        // Arc A770 and B580 are cards, Arc Graphics is not
        let card = gpu.split([' ', '-']).any(|word| {
            word.starts_with(['a', 'b'])
                && word.len() >= 4
                && word.as_bytes()[1..4].iter().all(u8::is_ascii_digit)
        });
        return !(gpu.contains("arc") && card);
    }
    let card = [" rx ", " pro ", " r5 ", " r7 ", " r9 ", " hd ", " vii"];
    gpu.contains("adreno")
        || gpu.contains("microsoft")
        || (gpu.contains("radeon") && !card.iter().any(|c| format!("{} ", gpu).contains(c)))
}

/// The output of a program, or nothing if it takes too long.
#[cfg(any(windows, target_os = "macos"))]
fn output_within(command: &mut Command, limit: Duration) -> Option<Vec<u8>> {
    use std::process::Stdio;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = pipe.read_to_end(&mut all);
        let _ = send.send(all);
    });
    let answer = receive.recv_timeout(limit).ok();
    if answer.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    answer
}

/// Finds the JSON in an answer, also with something in front of it.
#[cfg(any(windows, test))]
fn read_answer(raw: &[u8]) -> Option<serde_json::Value> {
    let text = String::from_utf8_lossy(raw);
    let (from, to) = (text.find('{')?, text.rfind('}')?);
    serde_json::from_str(text.get(from..=to)?).ok()
}

#[cfg(any(windows, test))]
fn from_hex(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks_exact(2)
        .filter_map(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok())
        .collect()
}

/// Windows is asked in three parts at the same time. One that fails does not take the others along.
#[cfg(windows)]
const PARTS: [(&str, &str); 3] = [
    ("pc", include_str!("hardware/pc.ps1")),
    ("screens", include_str!("hardware/screens.ps1")),
    ("devices", include_str!("hardware/devices.ps1")),
];

#[cfg(windows)]
fn ask_windows() -> Vec<serde_json::Value> {
    let began = Instant::now();
    let mut log = String::new();
    let answers = std::thread::scope(|scope| {
        let asked: Vec<_> = PARTS
            .iter()
            .map(|(_, script)| {
                scope.spawn(move || {
                    // Right after starting, Windows is sometimes not ready the first time
                    [25, 50].into_iter().find_map(|secs| {
                        let mut ask = Command::new("powershell");
                        ask.args(["-NoProfile", "-NonInteractive", "-Command", *script])
                            .creation_flags(CREATE_NO_WINDOW);
                        read_answer(&output_within(&mut ask, Duration::from_secs(secs))?)
                    })
                })
            })
            .collect();
        asked
            .into_iter()
            .map(|part| part.join().ok().flatten())
            .collect::<Vec<_>>()
    });
    for ((name, _), answer) in PARTS.iter().zip(&answers) {
        let found: Vec<String> = answer
            .as_ref()
            .and_then(|a| a.as_object())
            .map(|all| {
                all.iter()
                    .map(|(key, v)| format!("{} {}", key, v.as_array().map_or(1, Vec::len)))
                    .collect()
            })
            .unwrap_or_default();
        log += &format!(
            "{}: {}\n",
            name,
            if answer.is_some() {
                found.join(", ")
            } else {
                "no answer".to_string()
            }
        );
    }
    log += &format!("{:.1} s\n", began.elapsed().as_secs_f32());
    if let Some(folder) = get_config_path().parent().map(|p| p.join("logs")) {
        let _ = std::fs::create_dir_all(&folder);
        let _ = std::fs::write(folder.join("hwscan.log"), log);
    }
    answers.into_iter().map(Option::unwrap_or_default).collect()
}

#[cfg(windows)]
fn fetch_platform_hw_details(ram_gb: f32) -> Hardware {
    let answers = ask_windows();
    let mut hw = from_windows(ram_gb, &answers[0], &answers[1], &answers[2]);
    hw.is_modern_standby = unsafe {
        use windows_sys::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
        let mut can: SYSTEM_POWER_CAPABILITIES = std::mem::zeroed();
        GetPwrCapabilities(&mut can) && can.AoAc
    };
    hw
}

#[cfg(any(windows, test))]
fn from_windows(
    ram_gb: f32,
    pc: &serde_json::Value,
    screens: &serde_json::Value,
    devices: &serde_json::Value,
) -> Hardware {
    let list =
        |part: &serde_json::Value, key: &str| part[key].as_array().cloned().unwrap_or_default();
    let text = |item: &serde_json::Value, key: &str| {
        clean_text(item[key].as_str().unwrap_or(""))
            .trim()
            .to_string()
    };
    let names = |key: &str| {
        dedupe_clean_list(
            list(devices, key)
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
        )
    };
    let mut hw = Hardware {
        network_adapters: names("network"),
        bluetooth_devices: names("bluetooth"),
        audio_devices: names("audio"),
        usb_peripherals: names("peripherals"),
        ..Default::default()
    };

    hw.motherboard = list(pc, "models")
        .iter()
        .find_map(|m| model_name(&text(m, "maker"), &text(m, "model"), &text(m, "family")))
        .unwrap_or_default();
    let kinds: Vec<u64> = list(pc, "chassis")
        .iter()
        .filter_map(|c| c.as_u64())
        .collect();
    hw.is_laptop = if pc["mobile"].as_bool() == Some(true) {
        Some(true)
    } else {
        laptop_by_case(&kinds)
    };

    let sticks: Vec<_> = list(pc, "ram_sticks")
        .iter()
        .map(|stick| {
            let part = [text(stick, "part"), text(stick, "mfg")]
                .into_iter()
                .find(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                .unwrap_or_default();
            let speed = stick["speed"].as_u64().unwrap_or(0) as u32;
            (
                stick["gb"].as_f64().unwrap_or(0.0) as f32,
                text(stick, "gen"),
                speed,
                part,
            )
        })
        .filter(|stick| stick.0 > 0.0)
        .collect();
    hw.ram_details = format_ram_sticks_summary(ram_gb, &sticks);

    let mut drives = list(pc, "drives");
    drives.retain(|d| d["gb"].as_f64().unwrap_or(0.0) >= 1.0);
    // Left out next to real drives. A virtual machine has nothing else.
    let real = |drive: &serde_json::Value| !text(drive, "name").contains("Virtual Disk");
    if drives.iter().any(real) {
        drives.retain(real);
    }
    for drive in drives {
        let (name, kind) = (text(&drive, "name"), text(&drive, "kind"));
        let gb = drive["gb"].as_f64().unwrap_or(0.0);
        let name = if name.is_empty() {
            "Drive".to_string()
        } else {
            name
        };
        let kind = if kind.is_empty() {
            kind
        } else {
            format!("{}, ", kind)
        };
        hw.storage_drives
            .push(format!("{} ({}{:.0} GB)", name, kind, gb));
    }

    let mut gpus = list(screens, "gpus");
    let real = |gpu: &serde_json::Value| {
        let id = text(gpu, "id").to_uppercase();
        !text(gpu, "name").is_empty() && !id.starts_with("ROOT\\") && !id.starts_with("SWD\\")
    };
    // Remote desktop tools add graphics cards that do not exist
    if gpus.iter().any(real) {
        gpus.retain(real);
    }
    hw.gpu_name = dedupe_clean_list(gpus.iter().map(|g| text(g, "name")).collect()).join(" + ");
    hw.gpu_vram_gb = gpus
        .iter()
        .filter(|g| !shares_memory(&text(g, "name")))
        .filter_map(|g| g["vram"].as_f64())
        .map(|gb| gb as f32)
        .fold(0.0, f32::max);

    for found in list(screens, "screens") {
        let screen = read_edid(&from_hex(&text(&found, "edid")));
        // Inside the case: LVDS, embedded DisplayPort, embedded UDI or just "internal"
        let built_in = match found["way"].as_i64() {
            Some(way) => matches!(way, 6 | 11 | 13 | 0x8000_0000),
            None => {
                hw.is_laptop == Some(true) && screen.as_ref().is_some_and(|s| s.name.is_empty())
            }
        };
        hw.monitors
            .push(screen_text(screen, &text(&found, "name"), built_in));
    }
    if hw.monitors.is_empty() && hw.is_laptop == Some(true) {
        hw.monitors.push("Built-in screen".to_string());
    }
    hw
}

/// Move detected USB ARGB/RGB/fan controllers (e.g. Gigabyte ITE Device, Corsair, NZXT, Lian Li)
/// out of generic USB peripherals into `cabinet_cooling` with readable labels.
fn classify_rgb_and_cooling_peripherals(
    usb_peripherals: &mut Vec<String>,
    cabinet_cooling: &mut Vec<String>,
) {
    let mut kept_usb = Vec::with_capacity(usb_peripherals.len());
    for item in usb_peripherals.drain(..) {
        let lower = item.to_ascii_lowercase();
        if lower == "ite device" || lower.contains("ite829") || lower.contains("ite570") {
            cabinet_cooling.push("Motherboard ARGB Controller (ITE Device)".to_string());
        } else if lower.contains("icue")
            || lower.contains("commander")
            || lower.contains("lighting node")
            || lower.contains("kraken")
            || lower.contains("nzxt")
            || lower.contains("lian li")
            || lower.contains("uni fan")
            || lower.contains("aura led")
            || lower.contains("mystic light")
            || lower.contains("rgb controller")
            || lower.contains("argb")
        {
            cabinet_cooling.push(item);
        } else {
            kept_usb.push(item);
        }
    }
    *usb_peripherals = dedupe_clean_list(kept_usb);
    *cabinet_cooling = dedupe_clean_list(std::mem::take(cabinet_cooling));
}

#[cfg(target_os = "linux")]
fn fetch_platform_hw_details(ram_gb: f32) -> Hardware {
    let mut hw = Hardware::default();
    let read_trim = |p: &str| -> String {
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .trim()
            .to_string()
    };

    // The name of the PC, or of its board if that is only a placeholder
    let dmi = |name: &str| read_trim(&format!("/sys/class/dmi/id/{}", name));
    hw.motherboard = model_name(
        &dmi("sys_vendor"),
        &dmi("product_name"),
        &dmi("product_version"),
    )
    .or_else(|| model_name(&dmi("board_vendor"), &dmi("board_name"), ""))
    .unwrap_or_default();
    hw.is_laptop = dmi("chassis_type")
        .parse()
        .ok()
        .and_then(|kind| laptop_by_case(&[kind]));

    // RAM summary (checks optional non-root lshw if installed, otherwise clear total)
    let mut ram_sticks: Vec<(f32, String, u32, String)> = Vec::new();
    if let Ok(out) = Command::new("lshw")
        .args(["-C", "memory", "-json", "-quiet"])
        .output()
    {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                fn collect_lshw_dimms(
                    v: &serde_json::Value,
                    out: &mut Vec<(f32, String, u32, String)>,
                ) {
                    if let Some(arr) = v.as_array() {
                        for item in arr {
                            collect_lshw_dimms(item, out);
                        }
                        return;
                    }
                    let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
                    if id.starts_with("bank") {
                        let size_bytes = v.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
                        if size_bytes > 0 {
                            let gb = (size_bytes as f64 / (1024.0 * 1024.0 * 1024.0)) as f32;
                            let desc = v.get("description").and_then(|x| x.as_str()).unwrap_or("");
                            let gen = ["DDR5", "DDR4", "DDR3", "LPDDR5", "LPDDR4"]
                                .iter()
                                .find(|g| desc.to_ascii_uppercase().contains(*g))
                                .unwrap_or(&"")
                                .to_string();
                            let clock_hz = v.get("clock").and_then(|x| x.as_u64()).unwrap_or(0);
                            let mhz = if clock_hz > 1_000_000 {
                                (clock_hz / 1_000_000) as u32
                            } else {
                                0
                            };
                            let part = v
                                .get("product")
                                .or_else(|| v.get("vendor"))
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string();
                            out.push((gb, gen, mhz, part));
                        }
                    }
                    if let Some(children) = v.get("children") {
                        collect_lshw_dimms(children, out);
                    }
                }
                collect_lshw_dimms(&val, &mut ram_sticks);
            }
        }
    }
    hw.ram_details = format_ram_sticks_summary(ram_gb, &ram_sticks);

    // Physical Storage Drives via lsblk -J (never mounted partitions)
    let mut drives = Vec::new();
    if let Ok(out) = Command::new("lsblk")
        .args(["-J", "-b", "-o", "NAME,MODEL,SIZE,ROTA,TYPE,TRAN"])
        .output()
    {
        if out.status.success() {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) {
                if let Some(arr) = v.get("blockdevices").and_then(|b| b.as_array()) {
                    for dev in arr {
                        let dtype = dev.get("type").and_then(|x| x.as_str()).unwrap_or("");
                        if dtype != "disk" {
                            continue;
                        }
                        let name = dev.get("name").and_then(|x| x.as_str()).unwrap_or("");
                        let size_b = dev
                            .get("size")
                            .and_then(|x| x.as_u64().or_else(|| x.as_str()?.parse().ok()))
                            .unwrap_or(0);
                        if size_b < 1_000_000_000 {
                            continue;
                        }
                        let gb = (size_b as f64 / 1_000_000_000.0).round() as u64;
                        let model = dev
                            .get("model")
                            .and_then(|x| x.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(name);
                        let tran = dev
                            .get("tran")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_ascii_uppercase();
                        let rota = dev.get("rota").and_then(|x| x.as_bool());
                        let media = match rota {
                            Some(false) => "SSD",
                            Some(true) => "HDD",
                            None => "",
                        };
                        let kind = [tran.as_str(), media]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if kind.is_empty() {
                            drives.push(format!("{} ({} GB)", model, gb));
                        } else {
                            drives.push(format!("{} ({}, {} GB)", model, kind, gb));
                        }
                    }
                }
            }
        }
    }
    if drives.is_empty() {
        if let Ok(entries) = std::fs::read_dir("/sys/block") {
            for entry in entries.flatten() {
                let bname = entry.file_name().to_string_lossy().to_string();
                if bname.starts_with("loop")
                    || bname.starts_with("ram")
                    || bname.starts_with("zram")
                {
                    continue;
                }
                let base = entry.path();
                let sectors: u64 = std::fs::read_to_string(base.join("size"))
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                let gb = (sectors * 512) / 1_000_000_000;
                if gb == 0 {
                    continue;
                }
                let model = std::fs::read_to_string(base.join("device/model"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let rota = std::fs::read_to_string(base.join("queue/rotational"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let media = if bname.starts_with("nvme") {
                    "NVMe SSD"
                } else if rota == "0" {
                    "SSD"
                } else if rota == "1" {
                    "HDD"
                } else {
                    "Disk"
                };
                let label = if model.is_empty() { &bname } else { &model };
                drives.push(format!("{} ({}, {} GB)", label, media, gb));
            }
        }
    }
    hw.storage_drives = drives;

    // GPU + optional VRAM via nvidia-smi / AMD sysfs
    let mut gpus = Vec::new();
    if let Ok(out) = Command::new("lspci").arg("-mm").output() {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines() {
                if line.contains("VGA compatible controller")
                    || line.contains("3D controller")
                    || line.contains("Display controller")
                {
                    let fields: Vec<&str> = line.split('"').collect();
                    if fields.len() >= 6 {
                        gpus.push(format!("{} {}", fields[3], fields[5]).trim().to_string());
                    } else {
                        gpus.push(line.to_string());
                    }
                }
            }
        }
    }
    hw.gpu_name = dedupe_clean_list(gpus).join(" + ");
    if let Ok(out) = Command::new("nvidia-smi")
        .args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"])
        .output()
    {
        if out.status.success() {
            if let Some(mb) = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .and_then(|l| l.trim().parse::<f32>().ok())
            {
                hw.gpu_vram_gb = (mb / 1024.0 * 10.0).round() / 10.0;
            }
        }
    }
    if hw.gpu_vram_gb <= 0.0 {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for e in entries.flatten() {
                let p = e.path().join("device/mem_info_vram_total");
                if let Ok(bytes_str) = std::fs::read_to_string(p) {
                    if let Ok(b) = bytes_str.trim().parse::<f64>() {
                        hw.gpu_vram_gb = hw.gpu_vram_gb.max((b / 1073741824.0) as f32);
                    }
                }
            }
        }
    }

    // Every connected screen tells its own name and size
    let mut mons = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        let mut outputs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        outputs.sort();
        for output in outputs {
            if read_trim(&output.join("status").to_string_lossy()) != "connected" {
                continue;
            }
            let way = output
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let built_in = ["-eDP", "-LVDS", "-DSI"].iter().any(|w| way.contains(w));
            let screen = read_edid(&std::fs::read(output.join("edid")).unwrap_or_default());
            mons.push(screen_text(screen, "", built_in));
        }
    }
    if mons.is_empty() {
        if let Ok(out) = Command::new("xrandr").arg("--listmonitors").output() {
            // " 0: +*DP-1 1920/527x1080/296+0+0  DP-1"
            for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
                if let Some(name) = line.split_whitespace().last() {
                    mons.push(format!("Monitor on {}", name));
                }
            }
        }
    }
    hw.monitors = mons;

    // Network (Wi-Fi / LAN)
    let mut nets = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        for e in entries.flatten() {
            let ifname = e.file_name().to_string_lossy().to_string();
            if ifname == "lo"
                || ifname.starts_with("docker")
                || ifname.starts_with("veth")
                || ifname.starts_with("br-")
                || ifname.starts_with("virbr")
                || ifname.starts_with("tun")
                || ifname.starts_with("tap")
                || ifname.starts_with("wg")
            {
                continue;
            }
            let base = e.path();
            let is_wifi = base.join("wireless").exists();
            let dev_type = read_trim(&base.join("type").to_string_lossy());
            if !is_wifi && dev_type != "1" {
                continue;
            }
            let kind = if is_wifi { "Wi-Fi" } else { "LAN" };
            let state = if read_trim(&base.join("operstate").to_string_lossy()) == "up" {
                "Connected"
            } else {
                "Idle"
            };
            let driver = std::fs::read_to_string(base.join("device/uevent"))
                .ok()
                .and_then(|u| {
                    u.lines()
                        .find_map(|l| l.strip_prefix("DRIVER="))
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            if driver.is_empty() {
                nets.push(format!("{}: {} [{}]", kind, ifname, state));
            } else {
                nets.push(format!("{}: {} ({}) [{}]", kind, ifname, driver, state));
            }
        }
    }
    hw.network_adapters = dedupe_clean_list(nets);

    // Bluetooth
    let mut bt = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/bluetooth") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.contains(':') {
                bt.push(format!("Bluetooth Adapter ({})", name));
            }
        }
    }
    if let Ok(out) = Command::new("bluetoothctl")
        .args(["devices", "Connected"])
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some(rest) = line.strip_prefix("Device ") {
                    if let Some((_, dev_name)) = rest.split_once(' ') {
                        bt.push(dev_name.trim().to_string());
                    }
                }
            }
        }
    }
    hw.bluetooth_devices = dedupe_clean_list(bt);

    // Audio / Mic
    let mut aud = Vec::new();
    if let Ok(cards) = std::fs::read_to_string("/proc/asound/cards") {
        for line in cards.lines() {
            let t = line.trim();
            if t.starts_with(|c: char| c.is_ascii_digit()) {
                if let Some((_, desc)) = t.split_once("]: ") {
                    aud.push(desc.trim().to_string());
                }
            }
        }
    }
    hw.audio_devices = dedupe_clean_list(aud);

    // USB Peripherals, Mice & Keyboards
    let mut periph = Vec::new();
    if let Ok(out) = Command::new("lsusb").output() {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let lower = line.to_ascii_lowercase();
                if lower.contains("root hub") || lower.contains("linux foundation") {
                    continue;
                }
                if let Some(idx) = line.find("ID ") {
                    let after = &line[idx + 3..];
                    if let Some((_, name)) = after.split_once(' ') {
                        periph.push(name.trim().to_string());
                    }
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/sys/class/input") {
        for e in entries.flatten() {
            let name_path = e.path().join("device/name");
            if let Ok(n) = std::fs::read_to_string(name_path) {
                let t = n.trim();
                let tl = t.to_ascii_lowercase();
                if t.is_empty()
                    || tl.contains("power button")
                    || tl.contains("sleep button")
                    || tl.contains("video bus")
                    || tl.contains("pc speaker")
                    || tl.contains("hda ")
                {
                    continue;
                }
                if tl.contains("mouse")
                    || tl.contains("keyboard")
                    || tl.contains("trackpad")
                    || tl.contains("touchpad")
                {
                    periph.push(t.to_string());
                }
            }
        }
    }
    hw.usb_peripherals = dedupe_clean_list(periph);
    hw
}

#[cfg(target_os = "macos")]
fn fetch_platform_hw_details(ram_gb: f32) -> Hardware {
    let mut hw = Hardware::default();
    let mut ask = Command::new("system_profiler");
    ask.args([
        "SPHardwareDataType",
        "SPMemoryDataType",
        "SPNVMeDataType",
        "SPSerialATADataType",
        "SPDisplaysDataType",
        "SPAudioDataType",
        "SPAirPortDataType",
        "SPEthernetDataType",
        "SPBluetoothDataType",
        "SPUSBDataType",
        "-json",
    ]);
    let Some(v) = output_within(&mut ask, Duration::from_secs(60))
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
    else {
        return hw;
    };

    if let Some(first) = v
        .get("SPHardwareDataType")
        .and_then(|x| x.as_array())
        .and_then(|a| a.first())
    {
        let mname = first
            .get("machine_name")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        let mmodel = first
            .get("machine_model")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        hw.motherboard = format!("{} ({})", mname, mmodel)
            .trim()
            .trim_end_matches("()")
            .trim()
            .to_string();
        if mname.to_ascii_lowercase().contains("book")
            || mmodel.to_ascii_lowercase().contains("book")
        {
            hw.is_laptop = Some(true);
        } else if !mname.is_empty() {
            hw.is_laptop = Some(false);
        }
    }

    // RAM / Unified Memory
    let mut ram_sticks = Vec::new();
    let mut unified_desc = String::new();
    if let Some(arr) = v.get("SPMemoryDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(dimms) = item.get("_items").and_then(|x| x.as_array()) {
                for d in dimms {
                    let size_s = d.get("dimm_size").and_then(|x| x.as_str()).unwrap_or("");
                    let gb: f32 = size_s
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0.0);
                    if gb <= 0.0 {
                        continue;
                    }
                    let gen = d
                        .get("dimm_type")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let spd_s = d.get("dimm_speed").and_then(|x| x.as_str()).unwrap_or("");
                    let mhz: u32 = spd_s
                        .split_whitespace()
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    let mfg = d
                        .get("dimm_manufacturer")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    ram_sticks.push((gb, gen, mhz, mfg));
                }
            } else if let Some(d_type) = item.get("dimm_type").and_then(|x| x.as_str()) {
                let mfg = item
                    .get("dimm_manufacturer")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                unified_desc = format!("{:.1} GB ({} {})", ram_gb, mfg, d_type)
                    .trim()
                    .to_string();
            }
        }
    }
    hw.ram_details = if !ram_sticks.is_empty() {
        format_ram_sticks_summary(ram_gb, &ram_sticks)
    } else if !unified_desc.is_empty() {
        unified_desc
    } else {
        format!("{:.1} GB", ram_gb)
    };

    // Physical Storage Drives (NVMe + SATA)
    let mut drives = Vec::new();
    for (section_key, bus_lbl) in [("SPNVMeDataType", "NVMe"), ("SPSerialATADataType", "SATA")] {
        if let Some(controllers) = v.get(section_key).and_then(|x| x.as_array()) {
            for ctrl in controllers {
                if let Some(items) = ctrl.get("_items").and_then(|x| x.as_array()) {
                    for d in items {
                        let name = d
                            .get("device_model")
                            .or_else(|| d.get("_name"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .trim();
                        if name.is_empty() {
                            continue;
                        }
                        let size = d.get("size").and_then(|x| x.as_str()).unwrap_or("");
                        if size.is_empty() {
                            drives.push(format!("{} ({})", name, bus_lbl));
                        } else {
                            drives.push(format!("{} ({}, {})", name, bus_lbl, size));
                        }
                    }
                }
            }
        }
    }
    hw.storage_drives = drives;

    // GPUs & Monitors
    if let Some(arr) = v.get("SPDisplaysDataType").and_then(|d| d.as_array()) {
        let mut gpus = Vec::new();
        let mut mons = Vec::new();
        for card in arr {
            if let Some(m) = card.get("sppci_model").and_then(|x| x.as_str()) {
                gpus.push(m.to_string());
            }
            if let Some(vram_s) = card
                .get("_spdisplays_vram")
                .or_else(|| card.get("spdisplays_vram"))
                .and_then(|x| x.as_str())
            {
                if let Some(num) = vram_s
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<f32>().ok())
                {
                    let gb = if vram_s.contains("MB") {
                        num / 1024.0
                    } else {
                        num
                    };
                    hw.gpu_vram_gb = hw.gpu_vram_gb.max(gb);
                }
            }
            if let Some(ndrvs) = card.get("spdisplays_ndrvs").and_then(|d| d.as_array()) {
                for d in ndrvs {
                    let text = |key: &str| d.get(key).and_then(|x| x.as_str()).unwrap_or("");
                    let pixels = [text("_spdisplays_pixels"), text("spdisplays_pixels")]
                        .into_iter()
                        .find(|p| !p.is_empty())
                        .map(|p| p.replace(' ', ""));
                    let name = if text("spdisplays_connection_type") == "spdisplays_internal" {
                        "Built-in screen"
                    } else if text("_name").is_empty() {
                        "Monitor"
                    } else {
                        text("_name")
                    };
                    mons.push(match pixels {
                        Some(pixels) => format!("{} ({})", name, pixels),
                        None => name.to_string(),
                    });
                }
            }
        }
        hw.gpu_name = dedupe_clean_list(gpus).join(" + ");
        hw.monitors = mons;
    }

    // Network (Wi-Fi & Ethernet LAN)
    let mut nets = Vec::new();
    if let Some(arr) = v.get("SPAirPortDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(ifaces) = item
                .get("spairport_airport_interfaces")
                .and_then(|x| x.as_array())
            {
                for iface in ifaces {
                    let name = iface.get("_name").and_then(|x| x.as_str()).unwrap_or("en0");
                    let card_t = iface
                        .get("spairport_wireless_card_type")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Wi-Fi");
                    nets.push(format!("Wi-Fi: {} ({})", card_t, name));
                }
            }
        }
    }
    if let Some(arr) = v.get("SPEthernetDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(cards) = item.get("ethernet_cards").and_then(|x| x.as_array()) {
                for c in cards {
                    let name = c
                        .get("spethernet_device-name")
                        .or_else(|| c.get("_name"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("Ethernet");
                    nets.push(format!("LAN: {}", name));
                }
            } else if let Some(name) = item.get("_name").and_then(|x| x.as_str()) {
                nets.push(format!("LAN: {}", name));
            }
        }
    }
    hw.network_adapters = dedupe_clean_list(nets);

    // Bluetooth
    let mut bt = Vec::new();
    if let Some(arr) = v.get("SPBluetoothDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(chip) = item
                .get("controller_properties")
                .and_then(|c| c.get("controller_chipset"))
                .and_then(|x| x.as_str())
            {
                bt.push(chip.to_string());
            }
            if let Some(devs) = item.get("device_connected").and_then(|x| x.as_array()) {
                for dev in devs {
                    if let Some(obj) = dev.as_object() {
                        for k in obj.keys() {
                            bt.push(k.clone());
                        }
                    }
                }
            }
        }
    }
    hw.bluetooth_devices = dedupe_clean_list(bt);

    // Audio / Mic
    let mut aud = Vec::new();
    if let Some(arr) = v.get("SPAudioDataType").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(devs) = item.get("_items").and_then(|x| x.as_array()) {
                for d in devs {
                    if let Some(n) = d.get("_name").and_then(|x| x.as_str()) {
                        aud.push(n.to_string());
                    }
                }
            }
        }
    }
    hw.audio_devices = dedupe_clean_list(aud);

    // USB Peripherals (recursive walk through nested hubs)
    let mut usb = Vec::new();
    fn walk_mac_usb(val: &serde_json::Value, out: &mut Vec<String>) {
        if let Some(arr) = val.as_array() {
            for item in arr {
                walk_mac_usb(item, out);
            }
            return;
        }
        if let Some(name) = val.get("_name").and_then(|x| x.as_str()) {
            let nl = name.to_ascii_lowercase();
            if !nl.contains("bus") && !nl.contains("root hub") && nl != "hub" {
                out.push(name.to_string());
            }
        }
        if let Some(children) = val.get("_items") {
            walk_mac_usb(children, out);
        }
    }
    if let Some(arr) = v.get("SPUSBDataType") {
        walk_mac_usb(arr, &mut usb);
    }
    hw.usb_peripherals = dedupe_clean_list(usb);
    hw
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn fetch_platform_hw_details(ram_gb: f32) -> Hardware {
    Hardware {
        ram_details: format!("{:.1} GB", ram_gb),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A real 23.8 inch screen
    const VG240Y: &str = "00ffffffffffff000472e10d010101011a220104b5351e783bd565a85443ad260e5054bfef80714f8140818081c081009500b300d1c0023a801871382d40582c45000f282100001e000000fd0030b4cdcd2a010a202020202020000000fc00564732343059204d330a202020000000ff00303030303030303030303030300200";

    /// The same as the screen of a laptop: no name, only the type of the panel
    fn panel() -> String {
        let name = "000000fc00564732343059204d330a202020";
        let text = "000000fe004231353648414e30322e310a20";
        assert!(VG240Y.contains(name));
        VG240Y.replace(name, text)
    }

    #[test]
    fn screens_tell_their_name_and_size() {
        let screen = read_edid(&from_hex(VG240Y)).unwrap();
        assert_eq!(screen.maker, "ACR");
        assert_eq!(
            screen_text(Some(screen), "", false),
            "VG240Y M3 (23.8 inch, 1920x1080)"
        );
        assert_eq!(
            screen_text(read_edid(&from_hex(&panel())), "", true),
            "Built-in screen (23.8 inch, 1920x1080, panel B156HAN02.1)"
        );
        assert_eq!(
            screen_text(read_edid(&from_hex(&panel())), "Generic PnP Monitor", false),
            "ACR monitor (23.8 inch, 1920x1080)"
        );
        assert_eq!(screen_text(None, "Generic Monitor (LG TV)", false), "LG TV");
        assert_eq!(screen_text(None, "\0", true), "Built-in screen");
        assert_eq!(read_edid(&[0; 128]), None);
        assert_eq!(read_edid(&[]), None);
    }

    #[test]
    fn a_laptop_is_read_completely() {
        let pc = json!({
            "models": [{"maker": "HP", "model": "HP Laptop 15s-fq5xxx", "family": "HP Notebook"}],
            "mobile": true, "chassis": [10],
            "ram_sticks": [
                {"gb": 8, "gen": "DDR4", "speed": 3200, "mfg": "SK Hynix", "part": "HMAG68EXNSA051N "},
                {"gb": 8, "gen": "DDR4", "speed": 3200, "mfg": "SK Hynix", "part": "HMAG68EXNSA051N "},
            ],
            "drives": [{"name": "KIOXIA", "gb": 477, "kind": "NVMe SSD"}, {"name": "Msft Virtual Disk", "gb": 4, "kind": " "}],
        });
        let screens = json!({
            "gpus": [
                {"name": "Intel(R) Iris(R) Xe Graphics", "id": "PCI\\VEN_8086", "vram": 2.0},
                {"name": "Parsec Virtual Display Adapter", "id": "ROOT\\DISPLAY\\0000", "vram": 0},
            ],
            "screens": [{"name": "Generic PnP Monitor", "edid": panel(), "way": 2147483648u32}],
        });
        let hw = from_windows(
            15.7,
            &pc,
            &screens,
            &json!({"audio": ["Realtek\u{0}", "\u{0}"]}),
        );
        assert_eq!(hw.motherboard, "HP Laptop 15s-fq5xxx");
        assert_eq!(hw.is_laptop, Some(true));
        assert!(hw
            .ram_details
            .contains("2x 8 GB DDR4-3200 (HMAG68EXNSA051N)"));
        assert_eq!(hw.storage_drives, ["KIOXIA (NVMe SSD, 477 GB)"]);
        assert_eq!(hw.gpu_name, "Intel(R) Iris(R) Xe Graphics");
        assert_eq!(hw.gpu_vram_gb, 0.0);
        assert!(hw.monitors[0].starts_with("Built-in screen"));
        assert_eq!(hw.audio_devices, ["Realtek"]);
    }

    #[test]
    fn one_part_without_an_answer_keeps_the_others() {
        let none = serde_json::Value::Null;
        let hw = from_windows(
            8.0,
            &none,
            &json!({"screens": [{"name": "", "edid": VG240Y}]}),
            &none,
        );
        assert_eq!(hw.monitors, ["VG240Y M3 (23.8 inch, 1920x1080)"]);
        assert_eq!(hw.ram_details, "8.0 GB");
        assert_eq!(hw.is_laptop, None);
    }

    #[test]
    fn a_virtual_machine_has_a_drive_too() {
        let none = serde_json::Value::Null;
        let pc = json!({"drives": [{"name": "Msft Virtual Disk", "gb": 150, "kind": "SAS "}, {"name": "Card reader", "gb": 0}]});
        let hw = from_windows(8.0, &pc, &none, &none);
        assert_eq!(hw.storage_drives, ["Msft Virtual Disk (SAS, 150 GB)"]);
    }

    #[test]
    fn names_without_placeholders() {
        let name = |maker, model, family| model_name(maker, model, family);
        assert_eq!(name("System manufacturer", "System Product Name", ""), None);
        assert_eq!(
            name("To be filled by O.E.M.", "To be filled by O.E.M.", ""),
            None
        );
        assert_eq!(name("ASUSTeK", "TUF B550", "").unwrap(), "ASUSTeK TUF B550");
        assert_eq!(
            name("LENOVO", "82K2", "IdeaPad Gaming 3").unwrap(),
            "LENOVO IdeaPad Gaming 3 (82K2)"
        );
        // A desktop with a backup battery is no laptop
        assert_eq!(laptop_by_case(&[3]), Some(false));
        assert_eq!(laptop_by_case(&[2]), None);
    }

    #[test]
    fn which_graphics_have_their_own_memory() {
        for gpu in [
            "Intel(R) UHD Graphics 630",
            "Intel(R) Arc(TM) Graphics",
            "AMD Radeon(TM) Graphics",
            "AMD Radeon 780M Graphics",
            "a®",
        ] {
            assert_eq!(shares_memory(gpu), gpu != "a®", "{}", gpu);
        }
        for gpu in [
            "NVIDIA GeForce GTX 1060 3GB",
            "Intel(R) Arc(TM) A770 Graphics",
            "AMD Radeon RX 6600",
            "AMD Radeon Pro W5500",
        ] {
            assert!(!shares_memory(gpu), "{}", gpu);
        }
    }

    #[test]
    fn answers_with_something_in_front() {
        let answer = read_answer("\u{FEFF}note\r\n{\"a\": [\"\\u0000\"]}\r\n".as_bytes());
        assert_eq!(answer.unwrap()["a"][0], "\0");
        assert!(read_answer(b"").is_none());
        assert!(read_answer(b"} {").is_none());
    }

    /// The real scan, on whatever PC the tests run.
    #[test]
    fn this_pc_answers() {
        let hw = find(8.0);
        for text in [&hw.motherboard, &hw.gpu_name, &hw.ram_details] {
            assert!(!text.contains('\0'));
        }
        #[cfg(windows)]
        {
            assert!(!hw.motherboard.is_empty());
            assert!(!hw.storage_drives.is_empty(), "{:?}", ask_windows());
            for (part, answer) in PARTS.iter().zip(ask_windows()) {
                assert!(answer.is_object(), "no answer from {}", part.0);
            }
        }
    }
}
