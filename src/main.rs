#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_engine;
mod codecs;
mod config;
mod desktop_integration;
mod i18n;
mod levels;
mod media_scanner;
mod photo_engine;
mod ui;
mod updater;
mod video_engine;

use eframe::egui;
use ui::MRSeeApp;

fn main() -> eframe::Result<()> {
    desktop_integration::ensure_desktop_integration();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MRSee")
            .with_inner_size([1150.0, 680.0])
            .with_min_inner_size([720.0, 460.0]),
        ..Default::default()
    };

    eframe::run_native(
        "MRSee",
        options,
        Box::new(|cc| {
            if let Some(monitor_size) = cc.egui_ctx.input(|i| i.viewport().monitor_size) {
                let safe_w = (monitor_size.x * 0.88).max(720.0);
                let safe_h = (monitor_size.y * 0.86).max(460.0);
                cc.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                        safe_w, safe_h,
                    )));
            }
            Ok(Box::new(MRSeeApp::new(&cc.egui_ctx)))
        }),
    )
}
