//! Looks for settings that will surprise people, and knows how to put them right.

use crate::power::BatteryStatus;
use crate::signal::SuggestedThresholds;
use crate::{AppConfig, PowerMode};

/// Below this, the PC sleeps while someone is still reading.
const SHORT_SECS: u32 = 120;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fix {
    SleepTime,
    BatteryTime,
    ScreenTime,
    WatchInput,
    WatchJobs,
    SaveBattery,
    Limits(SuggestedThresholds),
    /// Needs the system and not only the settings
    Startup,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tip {
    pub id: &'static str,
    /// Also shown on the dashboard
    pub serious: bool,
    pub title: String,
    pub about: &'static str,
    pub button: &'static str,
    pub fix: Fix,
}

pub fn span(secs: u32) -> String {
    match secs {
        s if s < 60 => format!("{} seconds", s),
        60 => "1 minute".to_string(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{} min {} s", s / 60, s % 60),
    }
}

pub fn tips(
    c: &AppConfig,
    power: &BatteryStatus,
    measured: Option<SuggestedThresholds>,
) -> Vec<Tip> {
    let mut list = Vec::new();
    let own = c.active_mode == PowerMode::Custom;
    if !c.cond1_idle_enabled {
        list.push(Tip {
            id: "input",
            serious: true,
            title: "The PC may sleep while you use it".to_string(),
            about: "Your keyboard and mouse are not being watched.",
            button: "Watch them",
            fix: Fix::WatchInput,
        });
    }
    if !c.detect_known_jobs {
        list.push(Tip {
            id: "jobs",
            serious: true,
            title: "Working programs are not noticed".to_string(),
            about: "A render or a build could be cut off by sleep.",
            button: "Notice them",
            fix: Fix::WatchJobs,
        });
    }
    if c.idle_threshold_secs < SHORT_SECS {
        list.push(Tip {
            id: "short",
            // Night and Away are short on purpose
            serious: own,
            title: format!("Sleeps after only {}", span(c.idle_threshold_secs)),
            about: "Reading a page without touching the mouse is enough to send the PC to sleep.",
            button: "Use 3 minutes",
            fix: Fix::SleepTime,
        });
    }
    if power.has_battery
        && c.battery_profile_enabled
        && c.battery_idle_threshold_secs < SHORT_SECS.min(c.idle_threshold_secs)
    {
        list.push(Tip {
            id: "battery-short",
            serious: true,
            title: format!(
                "On battery it sleeps after only {}",
                span(c.battery_idle_threshold_secs)
            ),
            about: "Much sooner than with the charger. Reading a page is enough.",
            button: "Use 3 minutes",
            fix: Fix::BatteryTime,
        });
    }
    if own
        && c.cond8_monitor_timeout_enabled
        && c.idle_threshold_secs >= SHORT_SECS
        && c.monitor_timeout_mins.saturating_mul(60) >= c.idle_threshold_secs
    {
        list.push(Tip {
            id: "screen",
            serious: false,
            title: "The PC sleeps before the screen turns off".to_string(),
            about: "A dark screen first is a friendly warning that sleep comes next.",
            button: "Screen first",
            fix: Fix::ScreenTime,
        });
    }
    if power.has_battery && !c.low_battery_auto_sleep_enabled {
        list.push(Tip {
            id: "empty",
            serious: false,
            title: "An empty battery can cost you unsaved work".to_string(),
            about: "The PC can sleep in time when the battery is almost empty.",
            button: "Switch on",
            fix: Fix::SaveBattery,
        });
    }
    if let Some(q) = measured.filter(|q| {
        c.cond4_pc_cpu_enabled && c.pc_cpu_threshold < q.pc_cpu_pct - 5.0
            || c.cond5_pc_disk_enabled && c.pc_disk_threshold_kbps < q.disk_kbps * 0.8
            || c.cond6_pc_net_enabled && c.pc_net_threshold_kbps < q.net_kbps * 0.8
    }) {
        list.push(Tip {
            id: "limits",
            serious: false,
            title: "This PC may stay awake for nothing".to_string(),
            about: "It counts as busy even when it only idles. Measured while you were away.",
            button: "Use measured limits",
            fix: Fix::Limits(q),
        });
    }
    if !c.run_at_startup {
        list.push(Tip {
            id: "startup",
            serious: false,
            title: "The app does not start with the system".to_string(),
            about: "After a restart nothing looks after your PC until you open it.",
            button: "Start with the system",
            fix: Fix::Startup,
        });
    }
    list.retain(|t| !c.hidden_tips.iter().any(|h| h == t.id));
    list
}

/// `Fix::Startup` only changes the setting here.
pub fn apply(c: &mut AppConfig, fix: Fix) {
    match fix {
        Fix::SleepTime => PowerMode::Balanced.apply_to_config(c),
        Fix::BatteryTime => c.battery_idle_threshold_secs = 180,
        Fix::ScreenTime => {
            c.monitor_timeout_mins = (c.idle_threshold_secs / 60 * 2 / 3).clamp(1, 60)
        }
        Fix::WatchInput => c.cond1_idle_enabled = true,
        Fix::WatchJobs => c.detect_known_jobs = true,
        Fix::SaveBattery => c.low_battery_auto_sleep_enabled = true,
        Fix::Limits(q) => {
            c.pc_cpu_threshold = c.pc_cpu_threshold.max(q.pc_cpu_pct);
            c.pc_disk_threshold_kbps = c.pc_disk_threshold_kbps.max(q.disk_kbps);
            c.pc_net_threshold_kbps = c.pc_net_threshold_kbps.max(q.net_kbps);
        }
        Fix::Startup => c.run_at_startup = true,
    }
}

/// What someone else needs to understand a problem. No keys, no addresses.
pub fn report(c: &AppConfig, power: &str, now: &str, table: &str) -> String {
    let yes = |on: bool| if on { "on" } else { "off" };
    let ignored = if c.ignored_apps.is_empty() {
        "none".to_string()
    } else {
        c.ignored_apps.join(", ")
    };
    let quiet = if c.quiet_hours_enabled {
        format!(
            "{} to {}, {}",
            c.quiet_hours_start,
            c.quiet_hours_end,
            c.quiet_hours_mode.name()
        )
    } else {
        "off".to_string()
    };
    let battery = if c.battery_profile_enabled {
        span(c.battery_idle_threshold_secs)
    } else {
        "as plugged in".to_string()
    };
    format!(
        "Agent Power Guard {} on {} ({})\n\
         Power: {}\n\
         Mode: {}, profile: {}\n\
         Now: {}\n\
         Set to: {}\n\
         On battery: {}. At night: {}\n\
         Notices: programs {}, agent sessions {}, downloads {}, processor {} ({:.0}%), disk {} ({:.0} KB/s), network {} ({:.0} KB/s), calls {}, films {}\n\
         Ignored programs: {}\n\n\
         The last 24 hours\n{}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        power,
        c.resolved_operational_mode().name(),
        c.active_mode.name(),
        now,
        c.timing_text(),
        battery,
        quiet,
        yes(c.detect_known_jobs),
        yes(c.detect_agent_sessions),
        yes(c.cond3_download_enabled),
        yes(c.cond4_pc_cpu_enabled),
        c.pc_cpu_threshold,
        yes(c.cond5_pc_disk_enabled),
        c.pc_disk_threshold_kbps,
        yes(c.cond6_pc_net_enabled),
        c.pc_net_threshold_kbps,
        yes(c.cond11_mic_cam_enabled),
        yes(c.respect_display_requests),
        ignored,
        table,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: BatteryStatus = BatteryStatus {
        has_battery: true,
        on_ac_power: true,
        percent: Some(80),
        is_charging: false,
    };

    fn ids(c: &AppConfig) -> Vec<&'static str> {
        tips(c, &LAPTOP, None).iter().map(|t| t.id).collect()
    }

    #[test]
    fn the_normal_settings_are_fine() {
        let c = AppConfig {
            run_at_startup: true,
            ..Default::default()
        };
        assert!(ids(&c).is_empty(), "{:?}", ids(&c));
    }

    #[test]
    fn every_button_solves_its_problem() {
        let q = SuggestedThresholds {
            pc_cpu_pct: 40.0,
            disk_kbps: 20_000.0,
            net_kbps: 900.0,
        };
        let mut c = AppConfig {
            active_mode: PowerMode::Custom,
            idle_threshold_secs: 90,
            battery_idle_threshold_secs: 15,
            cond1_idle_enabled: false,
            detect_known_jobs: false,
            low_battery_auto_sleep_enabled: false,
            ..Default::default()
        };
        let mut seen = 0;
        while let Some(tip) = tips(&c, &LAPTOP, Some(q)).first().cloned() {
            apply(&mut c, tip.fix);
            assert!(
                tips(&c, &LAPTOP, Some(q)).iter().all(|t| t.id != tip.id),
                "{:?}",
                tip
            );
            seen += 1;
        }
        assert_eq!(seen, 7);

        let mut c = AppConfig {
            active_mode: PowerMode::Custom,
            idle_threshold_secs: 300,
            monitor_timeout_mins: 10,
            run_at_startup: true,
            ..Default::default()
        };
        assert_eq!(ids(&c), ["screen"]);
        apply(&mut c, Fix::ScreenTime);
        assert!(ids(&c).is_empty());
    }

    #[test]
    fn hidden_tips_stay_away() {
        let c = AppConfig {
            hidden_tips: vec!["startup".to_string()],
            ..Default::default()
        };
        assert!(ids(&c).is_empty());
        let mut pc = LAPTOP;
        pc.has_battery = false;
        let c = AppConfig {
            battery_idle_threshold_secs: 30,
            run_at_startup: true,
            ..Default::default()
        };
        assert!(
            tips(&c, &pc, None).is_empty(),
            "no battery, no battery tips"
        );
    }

    #[test]
    fn the_report_has_no_secrets() {
        let c = AppConfig {
            notify_ntfy_url: "https://ntfy.sh/secret-topic".to_string(),
            notify_telegram_token: "secret-token".to_string(),
            notify_webhook_url: "https://example.com/secret".to_string(),
            ..Default::default()
        };
        let text = report(&c, "On battery, 64%", "sleep after 3 minutes", "From\tTo\n");
        assert!(!text.contains("secret"), "{}", text);
        assert!(text.contains("On battery, 64%"));
    }
}
