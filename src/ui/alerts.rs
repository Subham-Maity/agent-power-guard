//! Messages to a phone or a chat.

use super::parts::*;
use crate::*;

pub fn page(ui: &mut egui::Ui, s: &mut SharedState) {
    title_row(
        ui,
        "Notifications",
        "Get a message on your phone or in a chat. Fill in only what you use.",
        |ui| {
            if button(ui, "Send a test", Kind::Primary).clicked() {
                send_notification(&s.config, &NotificationEvent::TestMessage);
                s.set_toast("Test sent.");
            }
        },
    );
    let c = &mut s.config;
    let mut changed = false;
    let mut field = |ui: &mut egui::Ui,
                     title: &str,
                     about: &str,
                     v: &mut String,
                     secret: bool,
                     example: &str| {
        setting(ui, title, about, |ui| {
            changed |= ui
                .add(
                    egui::TextEdit::singleline(v)
                        .password(secret)
                        .desired_width(310.0)
                        .hint_text(example),
                )
                .changed();
        });
    };
    card(ui, |ui| {
        card_title(ui, "Where to");
        field(
            ui,
            "ntfy",
            "Free app for the phone",
            &mut c.notify_ntfy_url,
            false,
            "https://ntfy.sh/my-secret-topic",
        );
        field(
            ui,
            "ntfy key",
            "Only for a protected topic",
            &mut c.notify_ntfy_token,
            true,
            "",
        );
        field(
            ui,
            "Telegram bot key",
            "From @BotFather",
            &mut c.notify_telegram_token,
            true,
            "",
        );
        field(
            ui,
            "Telegram chat",
            "The number of the chat",
            &mut c.notify_telegram_chat_id,
            false,
            "123456789",
        );
        field(
            ui,
            "Webhook",
            "Discord, Slack or your own server",
            &mut c.notify_webhook_url,
            false,
            "https://",
        );
        hint(ui, "Keys are stored only on this PC.");
    });
    card(ui, |ui| {
        card_title(ui, "When");
        changed |= toggle_setting(
            ui,
            "The PC is about to sleep",
            "",
            &mut c.notify_on_sleep_imminent,
        );
        changed |= toggle_setting(ui, "The PC woke up", "", &mut c.notify_on_pc_woke);
        changed |= toggle_setting(
            ui,
            "An agent waits for your answer",
            "Sent when nobody is at the PC.",
            &mut c.notify_on_agent_waiting,
        );
        changed |= toggle_setting(ui, "An agent is done", "", &mut c.notify_on_lease_ended);
        let mut hours = |ui: &mut egui::Ui, title: &str, on: &mut bool, h: &mut u32| {
            setting(ui, title, "", |ui| {
                changed |= toggle(ui, on, title).changed();
                changed |= ui
                    .add(egui::DragValue::new(h).range(1..=24).suffix(" h"))
                    .changed();
            });
        };
        hours(
            ui,
            "Something keeps the PC awake for",
            &mut c.notify_on_blocked_long,
            &mut c.notify_blocked_long_hours,
        );
        hours(
            ui,
            "The app is off or always on for",
            &mut c.notify_on_guard_paused_long,
            &mut c.notify_guard_paused_hours,
        );
    });
    s.config_dirty |= changed;
}
