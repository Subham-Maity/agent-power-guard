//! Turns the sound down slowly when nobody has touched the PC for a long time, and puts it back.
//!
//! The volume is only borrowed: what it was before is also kept in a file, so that it comes back
//! even if the app is closed in the middle of it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

/// How loud programs may be right now, in percent of their own volume.
static LOUDNESS: AtomicU32 = AtomicU32::new(100);
/// Someone changed the volume while it was going down, so someone is here.
static TOUCHED: AtomicBool = AtomicBool::new(false);

/// `amount` is 0 for normal sound and 1 for silence.
pub fn set(amount: f32) {
    let percent = ((1.0 - amount.clamp(0.0, 1.0)) * 100.0).round() as u32;
    LOUDNESS.store(percent, Ordering::SeqCst);
}

pub fn someone_changed_the_volume() -> bool {
    TOUCHED.swap(false, Ordering::SeqCst)
}

/// Before the app closes: gives the sound worker the time to put the volume back.
pub fn restore_before_exit() {
    if LOUDNESS.swap(100, Ordering::SeqCst) < 100 {
        std::thread::sleep(Duration::from_millis(2300));
    }
}

/// What one source of sound looks like at this moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    /// Stays the same for a program, also when it is started again.
    pub id: String,
    pub level: f32,
    pub playing: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    at: u64,
    before: BTreeMap<String, f32>,
}

/// Used by the sound worker, which is the only one that talks to the sound system.
#[derive(Debug, Default)]
pub struct Fader {
    file: Option<PathBuf>,
    /// The volume of each program before it was turned down.
    before: BTreeMap<String, f32>,
    last_set: BTreeMap<String, f32>,
}

/// After this time a program that never came back is forgotten.
const KEEP_SECS: u64 = 24 * 3600;
/// Smaller differences come from rounding in the sound system.
const SAME_LEVEL: f32 = 0.03;

impl Fader {
    pub fn new(file: PathBuf) -> Self {
        let before = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Saved>(&t).ok())
            .filter(|s| crate::now_epoch().saturating_sub(s.at) < KEEP_SECS)
            .map(|s| s.before)
            .unwrap_or_default();
        Self {
            file: Some(file),
            before,
            last_set: BTreeMap::new(),
        }
    }

    /// Nothing to do, so the sound system does not have to be asked.
    pub fn is_resting(&self) -> bool {
        self.before.is_empty() && LOUDNESS.load(Ordering::SeqCst) == 100
    }

    /// The new volumes to set for what is there now.
    pub fn tick(&mut self, now: &[Volume]) -> Vec<(String, f32)> {
        let loudness = LOUDNESS.load(Ordering::SeqCst) as f32 / 100.0;
        let (changes, touched) = self.step(loudness, now);
        if touched {
            TOUCHED.store(true, Ordering::SeqCst);
        }
        changes
    }

    fn step(&mut self, loudness: f32, now: &[Volume]) -> (Vec<(String, f32)>, bool) {
        let saved = self.before.len();
        let mut changes = Vec::new();
        let mut touched = false;
        if loudness >= 1.0 {
            for v in now {
                if let Some(level) = self.before.remove(&v.id) {
                    changes.push((v.id.clone(), level));
                }
            }
            self.last_set.clear();
        } else {
            for v in now {
                if let Some(last) = self.last_set.get(&v.id) {
                    if (v.level - last).abs() > SAME_LEVEL {
                        // Their choice stays.
                        self.before.remove(&v.id);
                        self.last_set.remove(&v.id);
                        touched = true;
                        continue;
                    }
                }
                // Once it is quiet, a new sound is not the old music. It could be an alarm.
                let is_new = !self.before.contains_key(&v.id);
                if is_new && (!v.playing || loudness <= 0.0) {
                    continue;
                }
                let before = *self.before.entry(v.id.clone()).or_insert(v.level);
                let level = before * loudness;
                self.last_set.insert(v.id.clone(), level);
                changes.push((v.id.clone(), level));
            }
        }
        if self.before.len() != saved {
            self.save();
        }
        (changes, touched)
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        if self.before.is_empty() {
            let _ = std::fs::remove_file(file);
            return;
        }
        let saved = Saved {
            at: crate::now_epoch(),
            before: self.before.clone(),
        };
        if let Ok(text) = serde_json::to_string(&saved) {
            let _ = std::fs::write(file, text);
        }
    }
}

/// Linux and macOS: the volume of the whole PC.
#[cfg(not(windows))]
pub fn system_volume() -> Option<f32> {
    let mut cmd;
    if cfg!(target_os = "macos") {
        cmd = std::process::Command::new("osascript");
        cmd.args(["-e", "output volume of (get volume settings)"]);
    } else {
        cmd = std::process::Command::new("pactl");
        cmd.args(["get-sink-volume", "@DEFAULT_SINK@"]);
    }
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    read_percent(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(windows))]
pub fn set_system_volume(level: f32) {
    let percent = (level * 100.0).round().max(0.0) as u32;
    let mut cmd;
    if cfg!(target_os = "macos") {
        cmd = std::process::Command::new("osascript");
        cmd.args(["-e", &format!("set volume output volume {}", percent)]);
    } else {
        cmd = std::process::Command::new("pactl");
        cmd.args([
            "set-sink-volume",
            "@DEFAULT_SINK@",
            &format!("{}%", percent),
        ]);
    }
    let _ = cmd.output();
}

/// "Volume: front-left: 48322 /  74% / -7.9 dB" or just "74"
#[cfg(any(not(windows), test))]
fn read_percent(text: &str) -> Option<f32> {
    let number = match text.split_once('%') {
        Some((left, _)) => left.rsplit(|c: char| !c.is_ascii_digit()).next()?,
        None => text.trim(),
    };
    number.parse::<f32>().ok().map(|p| p / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(id: &str, level: f32) -> Volume {
        Volume {
            id: id.to_string(),
            level,
            playing: true,
        }
    }

    #[test]
    fn goes_down_and_comes_back_to_the_old_volume() {
        let mut f = Fader::default();
        let (half, touched) = f.step(0.5, &[volume("chrome", 0.8)]);
        assert_eq!(half, [("chrome".to_string(), 0.4)]);
        assert!(!touched);
        // The old volume counts and not the one that was already turned down.
        let (none, touched) = f.step(0.0, &[volume("chrome", 0.4)]);
        assert_eq!(none, [("chrome".to_string(), 0.0)]);
        assert!(!touched);
        let (back, _) = f.step(1.0, &[volume("chrome", 0.0)]);
        assert_eq!(back, [("chrome".to_string(), 0.8)]);
        assert!(f.before.is_empty());
        assert!(f.step(1.0, &[volume("chrome", 0.8)]).0.is_empty());
    }

    #[test]
    fn a_program_that_was_closed_gets_its_volume_back_later() {
        let mut f = Fader::default();
        f.step(0.2, &[volume("vlc", 1.0)]);
        assert!(f.step(1.0, &[]).0.is_empty());
        let (back, _) = f.step(1.0, &[volume("vlc", 0.2)]);
        assert_eq!(back, [("vlc".to_string(), 1.0)]);
    }

    #[test]
    fn changing_the_volume_means_that_someone_is_here() {
        let mut f = Fader::default();
        f.step(0.5, &[volume("vlc", 1.0)]);
        let (changes, touched) = f.step(0.4, &[volume("vlc", 0.9)]);
        assert!(touched && changes.is_empty());
        // The new choice is not undone.
        assert!(f.step(1.0, &[volume("vlc", 0.9)]).0.is_empty());
    }

    #[test]
    fn silent_programs_are_left_alone() {
        let mut f = Fader::default();
        let mut quiet = volume("teams", 1.0);
        quiet.playing = false;
        assert!(f.step(0.5, &[quiet]).0.is_empty());
    }

    #[test]
    fn an_alarm_can_be_heard_after_the_music_is_off() {
        let mut f = Fader::default();
        f.step(0.5, &[volume("spotify", 1.0)]);
        let now = [volume("spotify", 0.5), volume("alarm", 1.0)];
        assert_eq!(f.step(0.0, &now).0, [("spotify".to_string(), 0.0)]);
    }

    #[test]
    fn volume_survives_a_crash() {
        let file = std::env::temp_dir().join(format!("apg-fade-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut f = Fader::new(file.clone());
        f.step(0.1, &[volume("vlc", 0.7)]);
        drop(f);
        let mut f = Fader::new(file.clone());
        let (back, _) = f.step(1.0, &[volume("vlc", 0.07)]);
        assert_eq!(back, [("vlc".to_string(), 0.7)]);
        assert!(!file.exists());
    }

    #[test]
    fn system_volume_is_read() {
        let pactl = "Volume: front-left: 48322 /  74% / -7.94 dB,   front-right: 48322 /  74%";
        assert_eq!(read_percent(pactl), Some(0.74));
        assert_eq!(read_percent("55\n"), Some(0.55));
        assert_eq!(read_percent("missing value"), None);
    }
}
