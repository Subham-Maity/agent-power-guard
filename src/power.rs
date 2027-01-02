//! Plugged in or on battery.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryStatus {
    pub has_battery: bool,
    pub on_ac_power: bool,
    pub percent: Option<u8>,
    pub is_charging: bool,
}

const NO_BATTERY: BatteryStatus = BatteryStatus {
    has_battery: false,
    on_ac_power: true,
    percent: None,
    is_charging: false,
};

impl BatteryStatus {
    pub fn on_battery(&self) -> bool {
        self.has_battery && !self.on_ac_power
    }

    /// "On battery, 64%"
    pub fn text(&self) -> String {
        let percent = match self.percent {
            Some(p) if self.has_battery => format!(", {}%", p),
            _ => String::new(),
        };
        if self.on_battery() {
            format!("On battery{}", percent)
        } else if self.has_battery && self.is_charging {
            format!("Charging{}", percent)
        } else {
            format!("Plugged in{}", percent)
        }
    }

    /// The numbers of `GetSystemPowerStatus`. Some drivers answer "unknown" (255), for example
    /// right after waking up. Only a clear "not plugged in" counts as battery.
    #[cfg(any(windows, test))]
    fn from_windows(line: u8, flag: u8, percent: u8) -> Self {
        if flag == 255 || flag & 128 != 0 {
            return NO_BATTERY;
        }
        let charging = flag & 8 != 0;
        Self {
            has_battery: true,
            on_ac_power: line != 0 || charging,
            percent: (percent <= 100).then_some(percent),
            is_charging: charging,
        }
    }

    /// `/sys/class/power_supply` on Linux
    #[cfg(any(target_os = "linux", test))]
    fn from_folder(folder: &std::path::Path) -> Self {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return NO_BATTERY;
        };
        let mut found: Option<Self> = None;
        let mut plugged = false;
        for entry in entries.flatten() {
            let read = |name: &str| {
                std::fs::read_to_string(entry.path().join(name))
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase()
            };
            if read("type") != "battery" {
                plugged |= read("online") == "1";
                continue;
            }
            // The battery of a wireless mouse or headset
            if read("scope") == "device" {
                continue;
            }
            let status = read("status");
            let this = Self {
                has_battery: true,
                on_ac_power: status != "discharging",
                percent: read("capacity").parse().ok(),
                is_charging: status == "charging",
            };
            found = Some(match found {
                // Two batteries are used one after the other
                Some(other) => Self {
                    has_battery: true,
                    on_ac_power: other.on_ac_power && this.on_ac_power,
                    percent: other.percent.max(this.percent),
                    is_charging: other.is_charging || this.is_charging,
                },
                None => this,
            });
        }
        match found {
            Some(mut b) => {
                b.on_ac_power |= plugged;
                b
            }
            None => NO_BATTERY,
        }
    }

    /// The answer of `pmset -g batt` on macOS
    #[cfg(any(target_os = "macos", test))]
    fn from_pmset(text: &str) -> Self {
        if !text.contains("InternalBattery") {
            return NO_BATTERY;
        }
        Self {
            has_battery: true,
            on_ac_power: !text.contains("'Battery Power'"),
            percent: text
                .split('%')
                .next()
                .and_then(|s| s.split_whitespace().last())
                .and_then(|p| p.parse().ok()),
            is_charging: text.contains("; charging"),
        }
    }
}

pub fn get_battery_status() -> BatteryStatus {
    // The pictures for the guides are taken on a PC without a battery: "battery 64", "plug 82".
    #[cfg(debug_assertions)]
    if let Ok(text) = std::env::var("APG_POWER") {
        let (kind, percent) = text.split_once(' ').unwrap_or((text.as_str(), ""));
        return BatteryStatus {
            has_battery: true,
            on_ac_power: kind != "battery",
            percent: percent.parse().ok(),
            is_charging: false,
        };
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut s) != 0 {
            return BatteryStatus::from_windows(
                s.ACLineStatus,
                s.BatteryFlag,
                s.BatteryLifePercent,
            );
        }
    }
    #[cfg(target_os = "linux")]
    return BatteryStatus::from_folder(std::path::Path::new("/sys/class/power_supply"));
    #[cfg(target_os = "macos")]
    if let Ok(output) = std::process::Command::new("pmset")
        .args(["-g", "batt"])
        .output()
    {
        return BatteryStatus::from_pmset(&String::from_utf8_lossy(&output.stdout));
    }
    #[cfg(not(target_os = "linux"))]
    NO_BATTERY
}

/// A plug that wobbles, or a driver that is still waking up, must not change the sleep time.
#[derive(Default)]
pub struct Steady {
    seconds: u32,
    on_battery: bool,
}

impl Steady {
    const SECONDS: u32 = 10;

    /// Called once a second. Says whether the times for battery apply.
    pub fn see(&mut self, on_battery: bool, just_woke: bool) -> bool {
        if !on_battery {
            *self = Self::default();
        } else if just_woke {
            self.seconds = 0;
        } else {
            self.seconds = (self.seconds + 1).min(Self::SECONDS);
            self.on_battery |= self.seconds == Self::SECONDS;
        }
        self.on_battery
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_answer_is_battery() {
        let b = BatteryStatus::from_windows;
        assert!(b(0, 1, 64).on_battery());
        assert_eq!(b(0, 1, 64).text(), "On battery, 64%");
        assert!(!b(1, 1, 64).on_battery());
        assert!(!b(255, 1, 64).on_battery(), "unknown is not battery");
        assert!(!b(0, 8, 64).on_battery(), "it is charging");
        assert_eq!(b(1, 9, 64).text(), "Charging, 64%");
        assert!(!b(0, 128, 255).has_battery);
        assert!(!b(0, 255, 255).has_battery);
        assert_eq!(b(1, 128, 255).text(), "Plugged in");
    }

    #[test]
    fn a_mouse_is_not_the_pc() {
        let root = std::env::temp_dir().join(format!("apg-power-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let add = |name: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(root.join(name)).unwrap();
            for (file, text) in files {
                std::fs::write(root.join(name).join(file), format!("{}\n", text)).unwrap();
            }
        };
        add(
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
            ],
        );
        assert!(!BatteryStatus::from_folder(&root).has_battery);
        add(
            "BAT0",
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("capacity", "41"),
            ],
        );
        assert_eq!(BatteryStatus::from_folder(&root).text(), "On battery, 41%");
        add("AC", &[("type", "Mains"), ("online", "1")]);
        assert!(!BatteryStatus::from_folder(&root).on_battery());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn discharging_is_not_charging() {
        let text = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t85%; discharging; 4:02 remaining";
        let b = BatteryStatus::from_pmset(text);
        assert!(b.on_battery() && !b.is_charging);
        assert_eq!(b.percent, Some(85));
        let text = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t85%; charging; 1:02 remaining";
        assert_eq!(BatteryStatus::from_pmset(text).text(), "Charging, 85%");
    }

    #[test]
    fn a_short_loss_of_power_changes_nothing() {
        let mut s = Steady::default();
        for _ in 0..9 {
            assert!(!s.see(true, false));
        }
        assert!(!s.see(false, false));
        for _ in 0..9 {
            assert!(!s.see(true, false));
        }
        assert!(s.see(true, false));
        // Still on battery after waking up, and plugged in at once
        assert!(s.see(true, true));
        assert!(!s.see(false, false));
        // Woke up and the driver does not know yet
        assert!(!s.see(true, true));
        assert!(!s.see(true, false));
    }
}
