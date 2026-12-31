//! Situations from daily life, played second by second. Each one says what must happen.

use crate::evaluator::{
    evaluate, Decision, EvalConfig, EvaluationState, Metrics, FADE_SECS, SOME_PROGRAM,
};
use crate::intent::{MediaPromptAction, OperationalMode, WakeClassification};
use crate::jobs::RunningJob;
use crate::signal::{MicSignalState, ProbeHealth};

const MIN: u64 = 60;
const HOUR: u64 = 3600;

struct Pc {
    cfg: EvalConfig,
    state: EvaluationState,
    now: u64,
    idle: u32,
}

impl Pc {
    /// "Balanced": screen off after 2 minutes, sleep after 3. The person has just left.
    fn new() -> Self {
        let cfg = EvalConfig::default();
        let state = EvaluationState {
            countdown_secs: cfg.idle_threshold_secs,
            last_wall_clock_secs: 999_999,
            ..Default::default()
        };
        Self {
            cfg,
            state,
            now: 1_000_000,
            idle: 0,
        }
    }

    fn tick(&mut self, change: impl Fn(&mut Metrics)) -> Decision {
        self.now += 1;
        self.idle += 1;
        let mut m = Metrics {
            idle_secs: self.idle,
            whole_pc_cpu: 4.0,
            whole_pc_disk_kbps: 40.0,
            whole_pc_net_kbps: 15.0,
            now_epoch_secs: self.now,
            // Like Windows without administrator rights
            screen_requested: Some(false),
            ..Default::default()
        };
        m.power_requests.health = ProbeHealth::Unavailable("no rights".to_string());
        change(&mut m);
        evaluate(&self.cfg, &m, &mut self.state)
    }

    /// Fails when the PC would sleep in this time. Returns the last second.
    fn stays_awake(&mut self, secs: u64, change: impl Fn(&mut Metrics)) -> Decision {
        let mut last = None;
        for t in 0..secs {
            let d = self.tick(&change);
            assert!(!d.trigger_sleep, "slept after {}", minutes(t));
            last = Some(d);
        }
        last.expect("at least one second")
    }

    /// The PC must sleep in this time, but not before.
    fn sleeps_between(&mut self, from: u64, to: u64, change: impl Fn(&mut Metrics)) {
        for t in 0..=to {
            if self.tick(&change).trigger_sleep {
                assert!(t >= from, "slept too early, after {}", minutes(t));
                return;
            }
        }
        panic!("still awake after {}", minutes(to));
    }

    fn touch(&mut self) {
        self.idle = 0;
    }
}

fn minutes(secs: u64) -> String {
    format!("{} min {} s", secs / 60, secs % 60)
}

fn nothing(_: &mut Metrics) {}

fn sound(m: &mut Metrics, app: &str) {
    m.media.render_active = true;
    m.media.render_peak = 0.2;
    m.media.render_app = app.to_string();
    m.media.audible_apps = vec![app.to_string()];
    m.media.browser_audio_active = app.starts_with("chrome");
}

fn music(m: &mut Metrics) {
    sound(m, "spotify.exe");
}

fn film(m: &mut Metrics) {
    sound(m, "vlc.exe");
    m.screen_requested = Some(true);
}

// ------------------------------------------------------------------ what people do

#[test]
fn nobody_and_nothing() {
    Pc::new().sleeps_between(3 * MIN - 5, 3 * MIN + 5, nothing);
}

#[test]
fn music_and_nobody_touches_the_pc() {
    let mut pc = Pc::new();
    let d = pc.stays_awake(2 * HOUR - 5, music);
    assert_eq!(d.sound_fade, 0.0);
    assert!(!d.media_prompt_active);
    assert!(d.stage1_display_off_allowed && !d.hold_display_on);
    let d = pc.stays_awake(5 + FADE_SECS / 2, music);
    assert!(d.media_prompt_active && !d.media_prompt_answered);
    assert!((0.4..0.6).contains(&d.sound_fade), "{}", d.sound_fade);
    pc.sleeps_between(50, FADE_SECS / 2 + MIN, music);
}

#[test]
fn the_fade_goes_on_when_the_music_can_no_longer_be_heard() {
    let mut pc = Pc::new();
    pc.stays_awake(2 * HOUR + 20, music);
    // Too quiet to be measured
    let d = pc.stays_awake(70, nothing);
    assert!(d.media_prompt_active && d.sound_fade > 0.7);
    pc.sleeps_between(20, 90, nothing);
}

#[test]
fn a_listener_touches_the_pc_and_the_music_goes_on() {
    let mut pc = Pc::new();
    pc.stays_awake(2 * HOUR + 60, music);
    pc.touch();
    let d = pc.stays_awake(5, music);
    assert_eq!(d.sound_fade, 0.0);
    // The question stays for a moment, so that "Sleep now" can still be chosen.
    assert!(d.media_prompt_active && d.media_prompt_answered);
    let d = pc.stays_awake(10, music);
    assert!(!d.media_prompt_active);
    pc.sleeps_between(2 * HOUR, 2 * HOUR + 4 * MIN, music);
}

#[test]
fn a_listener_answers_from_the_phone() {
    let mut pc = Pc::new();
    pc.stays_awake(2 * HOUR + 60, music);
    let sleep = pc
        .state
        .apply_media_prompt_action(MediaPromptAction::KeepAwake, pc.now);
    assert!(!sleep);
    let d = pc.stays_awake(2 * HOUR - 10, music);
    assert!(!d.media_prompt_active && d.sound_fade == 0.0);
    pc.sleeps_between(0, 4 * MIN, music);
}

#[test]
fn autoplay_starts_new_songs_all_night() {
    let mut pc = Pc::new();
    let start = pc.now;
    pc.sleeps_between(2 * HOUR, 2 * HOUR + 4 * MIN, |m| {
        let song = (m.now_epoch_secs - start) / 240;
        if (m.now_epoch_secs - start) % 240 > 8 {
            sound(
                m,
                if song % 2 == 0 {
                    "chrome.exe"
                } else {
                    "spotify.exe"
                },
            );
        }
        m.media.smtc_title = format!("Song {}", song);
    });
}

#[test]
fn music_as_long_as_it_plays_when_chosen() {
    let mut pc = Pc::new();
    pc.cfg.music_limit_mins = 0;
    let d = pc.stays_awake(9 * HOUR, music);
    assert_eq!(d.media_left_secs, None);
    pc.sleeps_between(2 * MIN, 4 * MIN, nothing);
}

#[test]
fn a_long_film() {
    let mut pc = Pc::new();
    let d = pc.stays_awake(3 * HOUR + 50 * MIN, film);
    assert!(d.hold_display_on && !d.stage1_display_off_allowed);
    assert!(!d.media_prompt_active);
    pc.sleeps_between(10 * MIN, 14 * MIN, film);
}

#[test]
fn a_film_that_ends() {
    let mut pc = Pc::new();
    pc.stays_awake(100 * MIN, film);
    pc.sleeps_between(2 * MIN, 4 * MIN, nothing);
}

#[test]
fn a_quiet_scene_keeps_the_screen_on() {
    let mut pc = Pc::new();
    pc.stays_awake(20 * MIN, film);
    let d = pc.stays_awake(5 * MIN, |m| m.screen_requested = Some(true));
    assert!(d.hold_display_on && !d.stage1_display_off_allowed);
}

#[test]
fn music_in_a_background_tab_lets_the_screen_turn_off() {
    let d = Pc::new().stays_awake(5 * MIN, |m| sound(m, "chrome.exe"));
    assert!(d.stage1_display_off_allowed && !d.hold_display_on);
}

#[test]
fn a_paused_player_is_nothing() {
    let mut pc = Pc::new();
    pc.stays_awake(10 * MIN, film);
    pc.touch();
    let d = pc.stays_awake(130, |m| m.media.smtc_paused_or_stopped = true);
    assert!(d.stage1_display_off_allowed && !d.hold_display_on);
    pc.sleeps_between(30, 70, |m| m.media.smtc_paused_or_stopped = true);
}

#[test]
fn a_player_that_says_playing_but_is_silent() {
    Pc::new().sleeps_between(3 * MIN, 5 * MIN, |m| {
        m.media.smtc_playing = true;
        m.media.smtc_app = "vlc.exe".to_string();
    });
}

#[test]
fn a_muted_video() {
    let d = Pc::new().stays_awake(25 * MIN, |m| m.screen_requested = Some(true));
    assert!(d.hold_display_on);
    assert_eq!(d.structured_blockers[0].who, SOME_PROGRAM);
    // Full screen is a clear sign, so it lasts as long as any film.
    Pc::new().stays_awake(3 * HOUR, |m| {
        m.screen_requested = Some(true);
        m.full_screen = true;
    });
}

#[test]
fn a_program_that_forgets_to_let_the_screen_go() {
    Pc::new().sleeps_between(30 * MIN, 34 * MIN, |m| m.screen_requested = Some(true));
    // It already did that for an hour while the person was working.
    let mut pc = Pc::new();
    for _ in 0..HOUR {
        pc.idle = 0;
        pc.tick(|m| m.screen_requested = Some(true));
    }
    pc.sleeps_between(3 * MIN - 5, 3 * MIN + 5, |m| {
        m.screen_requested = Some(true)
    });
}

#[test]
fn a_game_with_a_controller() {
    let mut pc = Pc::new();
    for _ in 0..HOUR {
        // The controller was used 10 seconds ago
        pc.idle = 9;
        let d = pc.tick(|m| {
            m.pad_in_use = true;
            m.full_screen = true;
        });
        assert!(!d.trigger_sleep);
        assert!(d.hold_display_on && !d.stage1_display_off_allowed);
    }
}

#[test]
fn reading_in_full_screen() {
    let mut pc = Pc::new();
    let full = |m: &mut Metrics| m.full_screen = true;
    let d = pc.stays_awake(14 * MIN, full);
    assert!(d.hold_display_on);
    pc.sleeps_between(30, 90, full);
}

#[test]
fn full_screen_does_not_change_a_wish_to_sleep_soon() {
    let mut pc = Pc::new();
    pc.cfg.idle_threshold_secs = 30;
    pc.sleeps_between(25, 40, |m| m.full_screen = true);
}

#[test]
fn recording_a_screen_where_nothing_moves() {
    let mut pc = Pc::new();
    let record = |m: &mut Metrics| {
        m.recording = Some("obs64.exe".to_string());
        m.screen_requested = Some(true);
    };
    let d = pc.stays_awake(6 * HOUR, record);
    assert!(d.hold_display_on && d.sound_fade == 0.0 && !d.media_prompt_active);
    assert!(
        d.blocker_banner_text.contains("OBS"),
        "{}",
        d.blocker_banner_text
    );
    pc.sleeps_between(2 * MIN, 4 * MIN, nothing);
}

#[test]
fn a_recording_with_sound_is_never_faded() {
    let d = Pc::new().stays_awake(5 * HOUR, |m| {
        music(m);
        m.recording = Some("obs64.exe".to_string());
    });
    assert_eq!(d.sound_fade, 0.0);
}

#[test]
fn a_call_while_muted() {
    let d = Pc::new().stays_awake(5 * HOUR, |m| {
        sound(m, "ms-teams.exe");
        m.mic_cam.mic_held = true;
        m.mic_cam.holder_app = "ms-teams.exe".to_string();
        m.mic_cam.capture_signal = MicSignalState::Dead;
    });
    assert!(d.hold_display_on && d.sound_fade == 0.0);
}

#[test]
fn a_slow_download_with_breaks() {
    let mut pc = Pc::new();
    let start = pc.now;
    let d = pc.stays_awake(3 * HOUR, |m| {
        if (m.now_epoch_secs - start) % 30 > 4 {
            m.max_dl_kbps = 150.0;
            m.max_dl_proc = "qbittorrent.exe".to_string();
        }
    });
    assert!(d.stage1_display_off_allowed);
    pc.sleeps_between(2 * MIN, 5 * MIN, nothing);
}

#[test]
fn always_on_never_touches_the_sound() {
    let mut pc = Pc::new();
    pc.cfg.operational_mode = OperationalMode::BestPerformance;
    let d = pc.stays_awake(5 * HOUR, music);
    assert!(d.sound_fade == 0.0 && !d.media_prompt_active && d.hold_display_on);
}

#[test]
fn a_night_wake_up_does_not_start_the_music_again() {
    let mut pc = Pc::new();
    pc.sleeps_between(2 * HOUR, 2 * HOUR + 4 * MIN, music);
    // Three hours later the network wakes the PC. The player goes on by itself.
    pc.now += 3 * HOUR;
    pc.idle += 3 * HOUR as u32;
    let d = pc.tick(|m| {
        music(m);
        m.wake_classification = Some(WakeClassification::UnattendedUnknown);
    });
    assert_eq!(d.sound_fade, 1.0);
    pc.sleeps_between(50, 3 * MIN, music);
    // In the morning someone presses a key.
    pc.now += 3 * HOUR;
    pc.touch();
    let d = pc.stays_awake(10, music);
    assert_eq!(d.sound_fade, 0.0);
}

#[test]
fn the_lid_was_closed_while_it_asked() {
    let mut pc = Pc::new();
    pc.stays_awake(2 * HOUR + 60, music);
    pc.now += 8 * HOUR;
    pc.idle += 8 * HOUR as u32;
    // Nobody has touched anything yet, but it must not go off again at once.
    let d = pc.stays_awake(100, music);
    assert!(d.media_prompt_active && d.sound_fade < 0.9);
    pc.touch();
    assert_eq!(pc.stays_awake(10, music).sound_fade, 0.0);
}

// ------------------------------------------------------------------ what agents do

fn agent(m: &mut Metrics) {
    m.reporting_agent = Some("Claude Code".to_string());
}

#[test]
fn an_agent_works_and_the_screen_may_turn_off() {
    let mut pc = Pc::new();
    let d = pc.stays_awake(6 * HOUR, agent);
    assert!(d.stage1_display_off_allowed && !d.hold_display_on);
    pc.sleeps_between(2 * MIN, 4 * MIN, nothing);
}

#[test]
fn an_agent_waits_for_an_answer() {
    let mut pc = Pc::new();
    let d = pc.stays_awake(15 * MIN, |m| {
        m.waiting_agent = Some("Claude Code".to_string())
    });
    assert_eq!(d.blocker_banner_text, "Claude Code waits for your answer");
    pc.sleeps_between(2 * MIN, 4 * MIN, nothing);
}

#[test]
fn one_agent_waits_and_another_one_works() {
    let d = Pc::new().stays_awake(5 * MIN, |m| {
        agent(m);
        m.waiting_agent = Some("Codex".to_string());
    });
    assert_eq!(d.blocker_banner_text, "Claude Code is working");
}

#[test]
fn music_ends_while_a_build_goes_on() {
    let mut pc = Pc::new();
    let build = |m: &mut Metrics| {
        m.running_job = Some(RunningJob {
            process: "cargo.exe".to_string(),
            label: "Cargo".to_string(),
            cpu_pct: 60.0,
        });
    };
    let d = pc.stays_awake(2 * HOUR + 10 * MIN, |m| {
        music(m);
        build(m);
    });
    assert_eq!(d.sound_fade, 1.0, "the sound is off");
    assert!(!d.media_prompt_active);
    // The build is done. Nobody has been here for hours, so no new waiting time.
    pc.sleeps_between(20, 60, music);
}
