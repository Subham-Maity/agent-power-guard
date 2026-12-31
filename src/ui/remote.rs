//! The same controls on a phone or in a browser.

use super::parts::*;
use super::theme::pal;
use super::Local;
use crate::*;

pub fn page(ui: &mut egui::Ui, s: &mut SharedState, local: &mut Local) {
    let t = pal(ui);
    title_row(
        ui,
        "Phone and web",
        "See and control this PC from your phone, in the same Wi-Fi.",
        |_| {},
    );
    let host = if s.config.allow_lan_access {
        s.local_ip.clone()
    } else {
        "127.0.0.1".to_string()
    };
    let address = format!("http://{}:{}/", host, s.config.web_server_port);
    let link = format!("{}#t={}", address, s.api_token);

    card(ui, |ui| {
        if toggle_setting(
            ui,
            "Allow other devices",
            "When off, only this PC can open the page.",
            &mut s.config.allow_lan_access,
        ) {
            s.config_dirty = true;
        }
        line(ui);
        setting(ui, "Address", &address, |ui| {
            if button(ui, "Open here", Kind::Primary).clicked() {
                open_browser_url(&link);
            }
            if button(ui, "Copy link", Kind::Normal)
                .on_hover_text("The link contains the key. Share it with nobody.")
                .clicked()
            {
                copy_text_reliable(ui.ctx(), &link);
                s.set_toast("Copied. The link contains the key, so share it with nobody.");
            }
        });
    });

    if s.config.allow_lan_access {
        card(ui, |ui| {
            card_title(ui, "Connect a phone");
            ui.horizontal(|ui| {
                if let Ok(qr) = qr::QrCode::encode_text(&link, qr::QrEcLevel::L) {
                    let size = 176.0;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
                    let p = ui.painter_at(rect);
                    p.rect_filled(rect, 6.0, egui::Color32::WHITE);
                    let inner = rect.shrink(10.0);
                    let cell = inner.width() / qr.size as f32;
                    for y in 0..qr.size {
                        for x in 0..qr.size {
                            if qr.get_module(x, y) {
                                let at = inner.min + egui::vec2(x as f32 * cell, y as f32 * cell);
                                p.rect_filled(
                                    egui::Rect::from_min_size(at, egui::Vec2::splat(cell + 0.2)),
                                    0.0,
                                    egui::Color32::BLACK,
                                );
                            }
                        }
                    }
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(
                            "Scan the code with the phone's camera. It opens the page already signed in.",
                        )
                        .color(t.soft),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "The code contains your key. Whoever has it can control this PC's power, so do not share a picture of it.",
                        )
                        .size(12.5)
                        .color(t.accent),
                    );
                });
            });
        });
    }

    card(ui, |ui| {
        card_title(ui, "Key");
        setting(
            ui,
            "Access key",
            "Needed by every device and script. A new key signs all of them out.",
            |ui| {
                if local.confirmed(ui, "token", "New key", "Yes, make a new key") {
                    s.api_token = regenerate_api_token();
                    s.set_toast("Connect your phone again with the new code.");
                }
                if button(ui, "Copy", Kind::Normal).clicked() {
                    copy_text_reliable(ui.ctx(), &s.api_token);
                    s.set_toast("Copied.");
                }
            },
        );
        let mac = s.mac_address.clone();
        setting(
            ui,
            "Turn the PC on from outside",
            &format!(
                "A sleeping PC cannot answer. Use a Wake-on-LAN app with this address: {}",
                mac
            ),
            |ui| {
                if button(ui, "Copy", Kind::Normal).clicked() {
                    copy_text_reliable(ui.ctx(), &mac);
                    s.set_toast("Copied.");
                }
            },
        );
    });
}
