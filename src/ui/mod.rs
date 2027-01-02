//! The window: sidebar, pages and tray icon.

mod alerts;
mod app_page;
mod checkup_card;
mod dashboard;
mod history;
mod icons;
mod ignored;
mod insights;
mod parts;
mod remote;
mod rules;
mod savings;
mod selftest;
mod theme;
mod timing;
mod tools;
mod usb_card;
mod watt;

use crate::*;
use parts::*;
use theme::pal;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};

/// Things only the window itself needs to remember.
#[derive(Default)]
pub struct Local {
    links: Vec<agents::Link>,
    links_read: Option<Instant>,
    tool_message: Option<(usize, Result<String, String>)>,
    new_ignored: String,
    new_wake: String,
    history: history::View,
    usb: usb_card::View,
    own_currency: bool,
    insights: insights::View,
    /// How far down the dashboard they begin
    insights_place: Option<f32>,
    /// The button that waits for a second click.
    confirm: Option<&'static str>,
}

impl Local {
    /// Two clicks for things that cannot be undone. True on the second one.
    fn confirmed(&mut self, ui: &mut egui::Ui, key: &'static str, text: &str, sure: &str) -> bool {
        if self.confirm != Some(key) {
            if button(ui, text, Kind::Normal).clicked() {
                self.confirm = Some(key);
            }
            return false;
        }
        let yes = button(ui, sure, Kind::Danger).clicked();
        if yes || button(ui, "Cancel", Kind::Normal).clicked() {
            self.confirm = None;
        }
        yes
    }
}

struct Tray {
    icon: tray_icon::TrayIcon,
    show: MenuItem,
    modes: [(OperationalMode, CheckMenuItem); 3],
    profiles: [(PowerMode, CheckMenuItem); 4],
    awake_hour: MenuItem,
    pause: MenuItem,
    screen_off: MenuItem,
    sleep: MenuItem,
    exit: MenuItem,
    /// Plug or battery. Only to read.
    power: MenuItem,
    tooltip: String,
    badge: Badge,
}

/// The small sign in the corner of the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Badge {
    Plug,
    /// Tenths of the battery, and whether it is almost empty
    Battery(u8, bool),
}

impl Badge {
    fn of(s: &SharedState) -> Self {
        let b = &s.live_battery_status;
        if !b.on_battery() {
            return Badge::Plug;
        }
        let percent = b.percent.unwrap_or(50);
        Badge::Battery(
            percent.min(100).div_ceil(10),
            percent <= s.config.low_battery_percent_threshold,
        )
    }

    /// Rectangles of (left, top, right, bottom, colour) on a 32 x 32 icon.
    fn shapes(self) -> Vec<(u32, u32, u32, u32, [u8; 4])> {
        const BACK: [u8; 4] = [15, 20, 23, 255];
        const LINE: [u8; 4] = [255, 255, 255, 255];
        const GREEN: [u8; 4] = [124, 203, 162, 255];
        const ORANGE: [u8; 4] = [240, 180, 70, 255];
        const RED: [u8; 4] = [240, 90, 75, 255];
        match self {
            Badge::Plug => vec![
                (15, 13, 32, 32, BACK),
                (19, 14, 21, 19, LINE),
                (26, 14, 28, 19, LINE),
                (17, 19, 30, 22, GREEN),
                (18, 22, 29, 26, GREEN),
                (20, 26, 27, 28, GREEN),
                (22, 28, 25, 32, LINE),
            ],
            Badge::Battery(tenths, low) => vec![
                (9, 17, 32, 32, BACK),
                (10, 18, 29, 31, LINE),
                (29, 22, 31, 27, LINE),
                (12, 20, 27, 29, BACK),
                (
                    13,
                    21,
                    13 + (13 * tenths as u32).div_ceil(10).max(2),
                    28,
                    if low { RED } else { ORANGE },
                ),
            ],
        }
    }
}

fn load_tray_icon(badge: Badge) -> Option<tray_icon::Icon> {
    let img = image::load_from_memory(include_bytes!("../../assets/icon_32.png")).ok()?;
    let mut rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    for (left, top, right, bottom, color) in badge.shapes() {
        for y in top..bottom.min(h) {
            for x in left..right.min(w) {
                rgba.put_pixel(x, y, image::Rgba(color));
            }
        }
    }
    tray_icon::Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

impl Tray {
    fn new() -> Option<Self> {
        let item = |text: &str| MenuItem::new(text, true, None);
        let check = |text: &str| CheckMenuItem::new(text, true, false, None);
        let show = item("Open Agent Power Guard");
        let modes = [
            (OperationalMode::SmartGuard, check("Automatic")),
            (OperationalMode::BestPerformance, check("Always on")),
            (OperationalMode::GuardOff, check("Off")),
        ];
        let profiles = [
            (
                PowerMode::Balanced,
                check("Balanced: sleep after 3 minutes"),
            ),
            (PowerMode::Work, check("Work: sleep after 10 minutes")),
            (PowerMode::Night, check("Night: sleep after 1 minute")),
            (PowerMode::Away, check("Away: sleep after 30 seconds")),
        ];
        let awake_hour = item("Keep awake for 1 hour");
        let pause = item("Do not sleep for 15 minutes");
        let screen_off = item("Turn the screen off now");
        let sleep = item("Sleep now");
        let exit = item("Exit");
        let sep = PredefinedMenuItem::separator;

        let power = MenuItem::new("Plugged in", false, None);

        let menu = Menu::new();
        let _ = menu.append(&show);
        let _ = menu.append(&power);
        let _ = menu.append(&sep());
        for (_, m) in &modes {
            let _ = menu.append(m);
        }
        let _ = menu.append(&sep());
        for (_, p) in &profiles {
            let _ = menu.append(p);
        }
        let _ = menu.append(&sep());
        let _ = menu.append_items(&[&awake_hour, &pause, &screen_off, &sleep]);
        let _ = menu.append(&sep());
        let _ = menu.append(&exit);

        let icon = tray_icon::TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Agent Power Guard")
            .with_icon(load_tray_icon(Badge::Plug)?)
            .build()
            .ok()?;
        Some(Self {
            icon,
            show,
            modes,
            profiles,
            awake_hour,
            pause,
            screen_off,
            sleep,
            exit,
            power,
            tooltip: String::new(),
            badge: Badge::Plug,
        })
    }

    fn handle(&self, event: &MenuEvent, ctx: &egui::Context, state: &Arc<Mutex<SharedState>>) {
        let id = &event.id;
        if id == self.show.id() {
            bring_to_front(ctx);
        } else if id == self.sleep.id() {
            sleep_soon();
        } else if id == self.screen_off.id() {
            screen_off_soon();
        }
        let mut s = state.lock().unwrap();
        if let Some((mode, _)) = self.modes.iter().find(|(_, m)| id == m.id()) {
            s.set_operational_mode(*mode, None);
        } else if let Some((profile, _)) = self.profiles.iter().find(|(_, m)| id == m.id()) {
            s.apply_profile(*profile);
        } else if id == self.awake_hour.id() {
            s.set_operational_mode(OperationalMode::BestPerformance, Some(1));
        } else if id == self.pause.id() {
            pause_sleep(&mut s);
        } else if id == self.exit.id() {
            leave(&mut s);
        }
    }

    fn refresh(&mut self, s: &SharedState) {
        for (mode, item) in &self.modes {
            let on = *mode == s.operational_mode;
            if item.is_checked() != on {
                item.set_checked(on);
            }
        }
        for (profile, item) in &self.profiles {
            let on = *profile == s.config.active_mode;
            if item.is_checked() != on {
                item.set_checked(on);
            }
        }
        let badge = Badge::of(s);
        if self.badge != badge {
            self.badge = badge;
            if let Some(icon) = load_tray_icon(badge) {
                let _ = self.icon.set_icon(Some(icon));
            }
        }
        let power = s.live_battery_status.text();
        if self.power.text() != power {
            self.power.set_text(&power);
        }
        // Windows cuts the text off at 128 characters.
        let text: String = format!("Agent Power Guard\n{}\n{}", headline(s), power)
            .chars()
            .take(120)
            .collect();
        if text != self.tooltip {
            let _ = self.icon.set_tooltip(Some(&text));
            self.tooltip = text;
        }
    }
}

fn bring_to_front(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

/// Not on this thread: Windows only returns from this after the PC has woken up again.
fn sleep_soon() {
    std::thread::spawn(|| sleep_because("You clicked \"Sleep now\""));
}

/// A moment later, because letting go of the mouse button would turn the screen on again.
fn screen_off_soon() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(800));
        story::will_go_dark("You clicked \"Screen off\"");
        display::turn_off_now();
    });
}

fn pause_sleep(s: &mut SharedState) {
    s.postponed_until = Some(Instant::now() + Duration::from_secs(15 * 60));
    s.set_toast("No sleep for the next 15 minutes.");
}

fn leave(s: &mut SharedState) {
    release_system_settings(s);
    s.config.save();
    s.usage.save();
    s.story.save();
    std::process::exit(0);
}

/// "3:05"
fn clock(secs: u32) -> String {
    if secs < 60 {
        format!("{} s", secs)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// What the app is doing, in one sentence.
fn headline(s: &SharedState) -> String {
    match s.operational_mode {
        OperationalMode::GuardOff => "Off".to_string(),
        OperationalMode::BestPerformance => "Always on".to_string(),
        OperationalMode::SmartGuard => {
            if s.human_present {
                "You're using the PC".to_string()
            } else if s.all_conditions_pass {
                format!("Sleeping in {}", clock(s.countdown_secs))
            } else {
                s.structured_blockers
                    .iter()
                    .find(|b| b.condition != 1)
                    .map(blocker_text)
                    .unwrap_or_else(|| s.blocker_banner_text.clone())
            }
        }
    }
}

/// "FFmpeg is working"
fn blocker_text(b: &BlockerInfo) -> String {
    let who = jobs::friendly_name(&b.who);
    match b.name.as_str() {
        "Job running" => format!("{} is working", who),
        "Download" => format!("{} is downloading", who),
        "Processor busy" => "The processor is busy".to_string(),
        "Disk busy" => format!("{} is using the disk", who),
        "Network busy" => "Something is using the network".to_string(),
        "Video" => format!("{} is showing a video", who),
        "Call" => format!("You're in a call ({})", who),
        "Recording" => format!("{} is recording", who),
        "Playing" => format!("{} is playing", who),
        "Agent Lease" => format!("Working: {}", b.who),
        "Paused" => "You paused sleep".to_string(),
        "Keep awake" => "You asked to keep the PC awake".to_string(),
        "In use" => "You're using the PC".to_string(),
        other => format!("{}: {}", other, b.who),
    }
}

fn profile_text(p: PowerMode) -> &'static str {
    match p {
        PowerMode::Balanced => "Screen off after 2 min, sleep after 3",
        PowerMode::Work => "Screen off after 5 min, sleep after 10",
        PowerMode::Night => "Screen off and sleep after 1 min",
        PowerMode::Away => "Sleep after 30 seconds",
        PowerMode::Custom => "Your own times",
    }
}

fn open_folder(path: &std::path::Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(program).arg(path).spawn();
}

const PAGES: &[(&str, &[(Page, &str, UiIcon)])] = &[
    (
        "",
        &[
            (Page::Dashboard, "Dashboard", UiIcon::Activity),
            (Page::History, "History", UiIcon::History),
            (Page::Savings, "Savings", UiIcon::Coin),
        ],
    ),
    (
        "Settings",
        &[
            (Page::Timing, "When to sleep", UiIcon::Clock),
            (Page::Rules, "What keeps it awake", UiIcon::Shield),
            (Page::Ignored, "Ignored programs", UiIcon::Pause),
        ],
    ),
    (
        "Connect",
        &[
            (Page::Tools, "Coding tools", UiIcon::Cpu),
            (Page::Remote, "Phone and web", UiIcon::Globe),
            (Page::Alerts, "Notifications", UiIcon::Bell),
        ],
    ),
    (
        "More",
        &[
            (Page::SelfTest, "Self-test", UiIcon::Check),
            (Page::App, "App and updates", UiIcon::Sliders),
        ],
    ),
];

impl Page {
    /// For `--page <name>`, which opens the window on a page.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "dashboard" => Page::Dashboard,
            "history" => Page::History,
            "savings" => Page::Savings,
            "timing" => Page::Timing,
            "rules" => Page::Rules,
            "ignored" => Page::Ignored,
            "tools" => Page::Tools,
            "remote" => Page::Remote,
            "alerts" => Page::Alerts,
            "selftest" => Page::SelfTest,
            "app" => Page::App,
            _ => return None,
        })
    }
}

pub struct AgentPowerGuardApp {
    state: Arc<Mutex<SharedState>>,
    tray: Option<Tray>,
    local: Local,
    was_minimized: bool,
    dark: Option<bool>,
}

impl AgentPowerGuardApp {
    pub fn new(cc: &eframe::CreationContext<'_>, state: Arc<Mutex<SharedState>>) -> Self {
        cleanup_old_update_backup();
        theme::install_fonts(&cc.egui_ctx);

        // The tray needs GTK on Linux, which only works on a desktop that has it.
        #[cfg(target_os = "linux")]
        let tray = if gtk::init().is_ok() {
            Tray::new()
        } else {
            None
        };
        #[cfg(not(target_os = "linux"))]
        let tray = Tray::new();

        let web_port = state.lock().unwrap().config.web_server_port;
        start_web_server(Arc::clone(&state), web_port, Arc::new(RateLimiter::new()));
        start_watchdog_thread(Arc::clone(&state), Some(cc.egui_ctx.clone()));

        Self {
            state,
            tray,
            local: Local::default(),
            was_minimized: false,
            dark: None,
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, s: &mut SharedState) {
        let t = pal(ui);
        ui.horizontal(|ui| {
            draw_icon_inline(ui, 20.0, t.accent, UiIcon::Shield);
            ui.label(heavy("Power Guard", 18.0).color(t.accent));
        });
        ui.add_space(10.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for (group, pages) in PAGES {
            if !group.is_empty() {
                ui.add_space(9.0);
                ui.label(egui::RichText::new(*group).size(12.0).color(t.mute));
            }
            for (page, name, icon) in *pages {
                let selected = s.page == *page;
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 35.0),
                    egui::Sense::click(),
                );
                if selected || resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(
                        rect,
                        9.0,
                        if selected {
                            t.raised
                        } else {
                            t.hover.gamma_multiply(0.6)
                        },
                    );
                }
                paint_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(
                        egui::pos2(rect.left() + 20.0, rect.center().y),
                        egui::vec2(16.0, 16.0),
                    ),
                    if selected { t.accent } else { t.mute },
                    *icon,
                );
                ui.painter().text(
                    egui::pos2(rect.left() + 38.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    name,
                    if selected {
                        egui::FontId::new(13.5, theme::bold())
                    } else {
                        egui::FontId::proportional(13.5)
                    },
                    if selected { t.text } else { t.soft },
                );
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Tab, true, selected, name)
                });
                if resp.clicked() {
                    s.page = *page;
                    self.local.confirm = None;
                    self.local.links_read = None;
                }
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_only(ui, UiIcon::Info, "How it works").clicked() {
                    s.show_info_guide = true;
                }
                let (icon, what) = if s.config.dark_mode {
                    (UiIcon::Sun, "Light colours")
                } else {
                    (UiIcon::Moon, "Dark colours")
                };
                if icon_only(ui, icon, what).clicked() {
                    s.config.dark_mode = !s.config.dark_mode;
                    s.config_dirty = true;
                }
                if self.tray.is_some() && icon_only(ui, UiIcon::Tray, "Hide in the tray").clicked()
                {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }
            });
            ui.add_space(2.0);
            let color = match s.operational_mode {
                OperationalMode::SmartGuard => t.good,
                OperationalMode::BestPerformance => t.accent,
                OperationalMode::GuardOff => t.mute,
            };
            ui.add(
                egui::Label::new(egui::RichText::new(headline(s)).size(12.0).color(t.mute))
                    .truncate(),
            );
            status_dot(ui, color, s.operational_mode.name());
            checkup_card::power_badge(ui, s, 12.5);
        });
    }

    /// Things that need an answer, above every page.
    fn notices(&mut self, ui: &mut egui::Ui, s: &mut SharedState) {
        if s.operational_mode == OperationalMode::BestPerformance && !s.config.mode_chosen {
            notice(
                ui,
                "Always on is active, so nothing turns off. Is that what you want?",
                |ui| {
                    if button(ui, "Switch to Automatic", Kind::Primary).clicked() {
                        s.set_operational_mode(OperationalMode::SmartGuard, None);
                    }
                    if button(ui, "Keep it on", Kind::Normal).clicked() {
                        s.config.mode_chosen = true;
                        s.config_dirty = true;
                    }
                },
            );
        }
        if s.grace_active {
            notice(
                ui,
                &format!("Sleeping in {} seconds", s.countdown_secs),
                |ui| {
                    if button(ui, "Stay awake", Kind::Primary).clicked() {
                        pause_sleep(s);
                    }
                    if button(ui, "Sleep now", Kind::Normal).clicked() {
                        sleep_soon();
                    }
                },
            );
        }
        if s.media_prompt_active {
            notice(ui, &media_question(s), |ui| media_buttons(ui, s));
        }
        if let Some(path) = s.update_downloaded_path.clone() {
            let version = s.update_downloaded_version.clone().unwrap_or_default();
            notice(
                ui,
                &format!("Version {} is ready to install", version),
                |ui| {
                    if button(ui, "Install and restart", Kind::Primary).clicked() {
                        if let Err(e) = install_downloaded_update(&path) {
                            s.set_toast(e);
                        }
                    }
                },
            );
        } else if let (Some(version), false) =
            (s.update_available.clone(), s.update_download_in_progress)
        {
            if s.page != Page::App {
                notice(ui, &format!("Version {} is available", version), |ui| {
                    if button(ui, "Show", Kind::Normal).clicked() {
                        s.page = Page::App;
                    }
                });
            }
        }
    }

    fn windows(&mut self, ctx: &egui::Context, s: &mut SharedState) {
        let t = theme::of(ctx);
        let mut open = s.show_info_guide;
        if open {
            egui::Window::new("How it works")
                .open(&mut open)
                .collapsible(false)
                .default_size([600.0, 520.0])
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for part in get_info_guide_sections() {
                            card_title(ui, part.title);
                            ui.label(egui::RichText::new(part.body).color(t.soft));
                            ui.add_space(12.0);
                        }
                    });
                });
            s.show_info_guide = open;
        }

        let mut open = s.show_uninstall_modal;
        if open {
            egui::Window::new("Uninstall Agent Power Guard")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(440.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label("This stops the app from starting with the system, disconnects your coding tools, puts your screen timer back and starts the uninstaller.");
                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut s.uninstall_wipe_data,
                        "Also delete settings, history and savings",
                    );
                    if let Some(msg) = &s.uninstall_status_msg {
                        ui.label(egui::RichText::new(msg).color(t.danger));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if button(ui, "Uninstall", Kind::Danger).clicked() {
                            let wipe = s.uninstall_wipe_data;
                            release_system_settings(s);
                            if let Err(e) = execute_software_uninstall(wipe) {
                                s.uninstall_status_msg = Some(e);
                            }
                        }
                        if button(ui, "Cancel", Kind::Normal).clicked() {
                            s.show_uninstall_modal = false;
                        }
                    });
                });
            s.show_uninstall_modal &= open;
        }
        watt::window(ctx, s, &self.state);

        if let Some((text, since)) = s.toast_message.clone() {
            if since.elapsed() < Duration::from_secs(5) {
                egui::Area::new(egui::Id::unique("toast"))
                    .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-22.0, -18.0))
                    .order(egui::Order::Foreground)
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(t.raised)
                            .stroke(egui::Stroke::new(1.0, t.accent))
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::symmetric(16, 11))
                            .show(ui, |ui| {
                                ui.set_max_width(420.0);
                                ui.label(egui::RichText::new(text).color(t.text));
                            });
                    });
            }
        }
    }
}

fn notice(ui: &mut egui::Ui, text: &str, actions: impl FnOnce(&mut egui::Ui)) {
    let t = pal(ui);
    egui::Frame::new()
        .fill(t.accent_deep)
        .stroke(egui::Stroke::new(1.0, t.accent))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(16, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(heavy(text, 14.0).color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), actions);
            });
        });
    ui.add_space(8.0);
}

fn media_question(s: &SharedState) -> String {
    let app = jobs::friendly_name(&s.media_prompt_app);
    if s.media_prompt_answered {
        format!("{} keeps playing", app)
    } else {
        format!("{} is still playing. Still there?", app)
    }
}

fn media_buttons(ui: &mut egui::Ui, s: &mut SharedState) {
    if button(ui, "Keep playing", Kind::Primary).clicked() {
        s.apply_media_action(MediaPromptAction::KeepAwake);
    }
    if button(ui, "Sleep now", Kind::Normal).clicked()
        && s.apply_media_action(MediaPromptAction::SleepNow)
    {
        sleep_soon();
    }
}

impl eframe::App for AgentPowerGuardApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Closing the window keeps the app running in the tray.
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.tray.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                flush_working_set();
            } else {
                release_system_settings(&mut self.state.lock().unwrap());
            }
        }

        while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
            if matches!(
                event,
                tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } | tray_icon::TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                }
            ) {
                bring_to_front(ctx);
            }
        }
        if let Some(tray) = &mut self.tray {
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                tray.handle(&event, ctx, &self.state);
            }
            tray.refresh(&self.state.lock().unwrap());
        }
        #[cfg(target_os = "linux")]
        while self.tray.is_some() && gtk::events_pending() {
            gtk::main_iteration_do(false);
        }

        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if minimized && !self.was_minimized {
            flush_working_set();
        }
        self.was_minimized = minimized;
        ctx.request_repaint_after(Duration::from_millis(1000));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // A small window that stays on top without taking the keyboard, also from the tray
        if self.state.lock().unwrap().media_prompt_active {
            let state = Arc::clone(&self.state);
            ui.ctx().show_viewport_deferred(
                egui::ViewportId::from_hash_of("media_prompt"),
                egui::ViewportBuilder::default()
                    .with_title("Agent Power Guard")
                    .with_inner_size([430.0, 130.0])
                    .with_resizable(false)
                    .with_always_on_top()
                    .with_active(false),
                move |ui, _class| {
                    egui::CentralPanel::default_margins().show(ui, |ui| {
                        let mut s = state.lock().unwrap();
                        ui.label(heavy(media_question(&s), 15.0));
                        hint(
                            ui,
                            if s.media_prompt_answered {
                                "The sound is back. Nothing else to do."
                            } else {
                                "The sound goes down slowly. Move the mouse and it is back."
                            },
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| media_buttons(ui, &mut s));
                    });
                },
            );
        }

        // Nothing to draw while hidden
        if ui.ctx().input(|i| i.viewport().visible() == Some(false)) {
            return;
        }

        let state = Arc::clone(&self.state);
        let mut guard = state.lock().unwrap();
        let s = &mut *guard;
        if self.dark != Some(s.config.dark_mode) {
            self.dark = Some(s.config.dark_mode);
            theme::apply(ui.ctx(), s.config.dark_mode);
        }
        let t = theme::of(ui.ctx());

        egui::Panel::left("sidebar")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(222.0)
            .frame(
                egui::Frame::new()
                    .fill(t.panel)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ui, |ui| self.sidebar(ui, s));

        egui::CentralPanel::default_margins()
            .frame(
                egui::Frame::new()
                    .fill(t.ink)
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(format!("{:?}", s.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Room for the scroll bar, and no endless lines on a wide screen
                        ui.set_width((ui.available_width() - 10.0).min(1240.0));
                        self.notices(ui, s);
                        let local = &mut self.local;
                        match s.page {
                            Page::Dashboard => dashboard::page(ui, s, local),
                            Page::History => history::page(ui, s, local),
                            Page::Savings => savings::page(ui, s, local),
                            Page::Timing => timing::page(ui, s, local),
                            Page::Rules => rules::page(ui, s, local),
                            Page::Ignored => ignored::page(ui, s, local, &self.state),
                            Page::Tools => tools::page(ui, s, local),
                            Page::Remote => remote::page(ui, s, local),
                            Page::Alerts => alerts::page(ui, s),
                            Page::SelfTest => selftest::page(ui, s, &self.state),
                            Page::App => app_page::page(ui, s, local, &self.state),
                        }
                        ui.add_space(24.0);
                    });
            });
        let ctx = ui.ctx().clone();
        self.windows(&ctx, s);
    }
}

#[cfg(test)]
mod tests {
    use super::Badge;

    #[test]
    fn the_sign_fits_on_the_tray_icon() {
        let all = (0..=10)
            .flat_map(|t| [Badge::Battery(t, false), Badge::Battery(t, true)])
            .chain([Badge::Plug]);
        for badge in all {
            for (left, top, right, bottom, _) in badge.shapes() {
                assert!(left < right && top < bottom, "{:?}", badge);
                assert!(right <= 32 && bottom <= 32, "{:?}", badge);
            }
            assert!(super::load_tray_icon(badge).is_some());
        }
    }
}
