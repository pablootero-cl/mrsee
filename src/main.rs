#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_engine;
mod bg_engine;
mod codecs;
mod config;
mod desktop_integration;
mod i18n;
mod levels;
mod media_scanner;
mod ocr_engine;
mod photo_engine;
mod ui;
mod updater;
mod video_engine;

use eframe::egui;
use ui::MRSeeApp;

fn main() -> eframe::Result<()> {
    desktop_integration::ensure_desktop_integration();

    // «Abrir con…» / MIME: el gestor de archivos pasa la ruta (argv[1])
    // o una URI file:// (con «%20» para espacios).
    let initial_file = std::env::args().skip(1).find_map(|a| {
        let raw = if let Some(rest) = a.strip_prefix("file://") {
            // file:///ruta → /ruta · file://localhost/ruta → /ruta
            let path = match rest.split_once('/') {
                Some((_, p)) => p,
                None => "",
            };
            percent_decode(&format!("/{path}"))
        } else {
            a
        };
        let p = std::path::PathBuf::from(&raw);
        p.is_file().then_some(p)
    });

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
            let mut app = MRSeeApp::new(&cc.egui_ctx);
            if let Some(file) = initial_file {
                app.open_path(file, &cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Decodifica escapes «%XX» mínimo (para URIs file:// con espacios etc.).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
