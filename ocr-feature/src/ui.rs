use crate::audio_engine::{AudioSession, CANDLE_COUNT, SPECTRUM_BANDS};
use crate::bg_engine::{self, BgDeps, BgPhase};
use crate::codecs::{self, CodecStatus};
use crate::config::{AppConfig, AppTheme, Language};
use crate::i18n::tr;
use crate::levels::{
    LevelsState, apply_lut_to_dynamic, compute_histogram_dynamic, handle_levels_shortcut,
    show_levels_window,
};
use crate::media_scanner::{MediaEntry, MediaKind, scan_directory};
use crate::photo_engine::{PhotoSession, SaveOptions};
use crate::updater::{self, UpdatePhase, Updater};
use crate::video_engine::VideoSession;
use egui::{
    Color32, ColorImage, FontData, FontDefinitions, FontFamily, Pos2, Rect, RichText, Rounding,
    Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
use image::{DynamicImage, GenericImageView, ImageBuffer, ImageFormat, Luma};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AudioVisualizerMode {
    Both,
    Spectrum,
    Candles,
}

pub struct MRSeeApp {
    pub config: AppConfig,
    pub updater: Updater,
    pub show_update_modal: bool,
    pub current_dir: PathBuf,
    pub subdirs: Vec<PathBuf>,
    pub files: Vec<MediaEntry>,
    pub selected_index: Option<usize>,
    pub photo: Option<PhotoSession>,
    pub video: Option<VideoSession>,
    pub audio: Option<AudioSession>,
    pub fullscreen: bool,
    pub show_about: bool,
    pub status_msg: String,
    pub new_meta_key: String,
    pub new_meta_val: String,
    pub timeline_ratio: f64,
    pub initial_theme_applied: bool,
    audio_viz_mode: AudioVisualizerMode,

    // Visualización de foto (ajustada por defecto o tamaño original)
    pub fit_to_screen: bool,
    pub show_rename_modal: bool,
    pub rename_input: String,
    pub show_delete_confirm: bool,

    // Códecs multimedia (FFmpeg)
    pub codec_status: CodecStatus,
    pub show_codec_modal: bool,
    pub codec_feedback: Option<String>,

    // Redimensionar
    pub show_resize_panel: bool,
    pub resize_w_input: String,
    pub resize_h_input: String,
    pub resize_keep_aspect: bool,

    // Recortar con ratón + ajuste numérico opcional
    pub show_crop_panel: bool,
    pub crop_x_input: String,
    pub crop_y_input: String,
    pub crop_w_input: String,
    pub crop_h_input: String,
    pub drag_start_pos: Option<Pos2>,
    pub drag_current_pos: Option<Pos2>,

    // Ajuste de niveles de color (Ctrl + L)
    pub levels_state: LevelsState,
    pub levels_histogram: [u32; 256],
    pub levels_preview_source: Option<DynamicImage>,
    pub levels_preview_texture: Option<TextureHandle>,

    // Guardar como — nivel de compresión (JPEG / PNG)
    pub show_compress_modal: bool,
    pub compress_target: PathBuf,
    pub compress_format: ImageFormat,
    pub compress_custom: bool,
    pub jpeg_quality: u8,
    pub png_level: u8,

    // Quitar fondo: RMBG-1.4 incrustado + dylib ONNX Runtime detectada
    pub show_bg_modal: bool,
    pub bg_deps: BgDeps,
    pub bg_alpha: Option<ImageBuffer<Luma<u8>, Vec<u8>>>,
    pub bg_result: Arc<Mutex<Option<bg_engine::BgResult>>>,
    pub bg_texture: Option<TextureHandle>,
    pub bg_dirty: bool,
    pub bg_busy: bool,
    pub bg_color: Color32,
    pub bg_transparent: bool,
    /// Vive mientras el hilo de inferencia corre (falso ⇒ hilo muerto).
    pub bg_thread_alive: Arc<AtomicBool>,

    // OCR: PaddleOCR PP-OCRv5 mobile incrustado (det + rec + diccionario).
    pub show_ocr_modal: bool,
    /// `None` = hilo corriendo; `Some(Ok)` = líneas; `Some(Err)` = error legible.
    pub ocr_lines: OcrLines,
    pub ocr_thread_alive: Arc<AtomicBool>,
}

/// Slot compartido UI↔hilo de inferencia OCR.
type OcrLines = Arc<Mutex<Option<Result<Vec<crate::ocr_engine::OcrLine>, String>>>>;

impl MRSeeApp {
    pub fn new(ctx: &egui::Context) -> Self {
        install_cjk_font(ctx);
        let config = AppConfig::load();
        apply_theme(ctx, config.theme);
        let t = tr(config.language);

        let codec_status = codecs::check_codecs();
        let show_codec_modal = !codec_status.is_complete();

        let updater = Updater::new(config.check_updates);
        if updater.auto_check {
            updater.check_async(ctx);
        }

        let start_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut app = Self {
            config,
            updater,
            show_update_modal: false,
            current_dir: start_dir.clone(),
            subdirs: Vec::new(),
            files: Vec::new(),
            selected_index: None,
            photo: None,
            video: None,
            audio: None,
            fullscreen: false,
            show_about: false,
            status_msg: t.private_mode.to_string(),
            new_meta_key: String::new(),
            new_meta_val: String::new(),
            timeline_ratio: 0.0,
            initial_theme_applied: false,
            audio_viz_mode: AudioVisualizerMode::Both,
            fit_to_screen: true,
            show_rename_modal: false,
            rename_input: String::new(),
            show_delete_confirm: false,
            codec_status,
            show_codec_modal,
            codec_feedback: None,
            show_resize_panel: false,
            resize_w_input: String::new(),
            resize_h_input: String::new(),
            resize_keep_aspect: true,
            show_crop_panel: false,
            crop_x_input: "0".to_string(),
            crop_y_input: "0".to_string(),
            crop_w_input: String::new(),
            crop_h_input: String::new(),
            drag_start_pos: None,
            drag_current_pos: None,
            levels_state: LevelsState::default(),
            levels_histogram: [0u32; 256],
            levels_preview_source: None,
            levels_preview_texture: None,
            show_compress_modal: false,
            compress_target: PathBuf::new(),
            compress_format: ImageFormat::Png,
            compress_custom: false,
            jpeg_quality: 100,
            png_level: 6,
            show_bg_modal: false,
            bg_deps: BgDeps::new(),
            bg_alpha: None,
            bg_result: Arc::new(Mutex::new(None)),
            bg_texture: None,
            bg_dirty: false,
            bg_busy: false,
            bg_color: Color32::from_rgb(56, 189, 248),
            bg_transparent: true,
            bg_thread_alive: Arc::new(AtomicBool::new(false)),
            show_ocr_modal: false,
            ocr_lines: Arc::new(Mutex::new(None)),
            ocr_thread_alive: Arc::new(AtomicBool::new(false)),
        };
        app.reload_dir(start_dir, ctx);
        app
    }

    fn reset_levels_session(&mut self) {
        self.levels_state.open = false;
        self.levels_state.reset();
        self.levels_histogram = [0u32; 256];
        self.levels_preview_source = None;
        self.levels_preview_texture = None;
    }

    fn prepare_levels_for_photo(&mut self, ctx: &egui::Context) {
        if let Some(photo) = &self.photo {
            self.levels_histogram = compute_histogram_dynamic(&photo.image);
            let (w, h) = photo.image.dimensions();
            let max_dim = 1280u32;
            let preview_base = if w > max_dim || h > max_dim {
                photo
                    .image
                    .resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
            } else {
                photo.image.clone()
            };
            self.levels_preview_source = Some(preview_base);
            self.levels_state.reset();
            self.rebuild_levels_preview(ctx);
        }
    }

    fn rebuild_levels_preview(&mut self, ctx: &egui::Context) {
        if !self.levels_state.open || !self.levels_state.preview || self.levels_state.is_identity()
        {
            self.levels_preview_texture = None;
            return;
        }
        if let Some(base) = &self.levels_preview_source {
            let lut = self.levels_state.build_lut();
            let adjusted = apply_lut_to_dynamic(base, &lut);
            let rgba = adjusted.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            self.levels_preview_texture =
                Some(ctx.load_texture("mrsee_levels_preview", color_image, TextureOptions::LINEAR));
        }
    }

    fn apply_levels_to_photo(&mut self, ctx: &egui::Context) {
        if let Some(photo) = &mut self.photo
            && !self.levels_state.is_identity()
        {
            let lut = self.levels_state.build_lut();
            let new_img = apply_lut_to_dynamic(&photo.image, &lut);
            let rgba = new_img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            photo.image = new_img;
            photo.texture =
                Some(ctx.load_texture("mrsee_photo_texture", color_image, TextureOptions::LINEAR));
            photo.dirty = true;
        }
        self.reset_levels_session();
    }

    fn clear_active_media(&mut self) {
        self.video = None;
        self.photo = None;
        self.audio = None;
        self.timeline_ratio = 0.0;
        self.reset_levels_session();
    }

    fn set_theme(&mut self, theme: AppTheme, ctx: &egui::Context) {
        self.config.theme = theme;
        apply_theme(ctx, theme);
        self.config.save();
        ctx.request_repaint();
    }

    fn set_language(&mut self, lang: Language, ctx: &egui::Context) {
        self.config.language = lang;
        self.config.save();
        ctx.request_repaint();
    }

    fn sync_edit_inputs_from_photo(&mut self) {
        if let Some(photo) = &self.photo {
            let (w, h) = photo.image.dimensions();
            self.resize_w_input = w.to_string();
            self.resize_h_input = h.to_string();
            self.crop_x_input = "0".to_string();
            self.crop_y_input = "0".to_string();
            self.crop_w_input = w.to_string();
            self.crop_h_input = h.to_string();
            self.rename_input = photo
                .source_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        self.drag_start_pos = None;
        self.drag_current_pos = None;
    }

    fn update_crop_inputs_from_rect(
        &mut self,
        crop_rect: Rect,
        fitted_rect: Rect,
        img_w: u32,
        img_h: u32,
    ) {
        if fitted_rect.width() <= 1.0 || fitted_rect.height() <= 1.0 || img_w == 0 || img_h == 0 {
            return;
        }
        let clamped = crop_rect.intersect(fitted_rect);
        let rel_x = ((clamped.min.x - fitted_rect.min.x) / fitted_rect.width()).clamp(0.0, 1.0);
        let rel_y = ((clamped.min.y - fitted_rect.min.y) / fitted_rect.height()).clamp(0.0, 1.0);
        let rel_w = (clamped.width() / fitted_rect.width()).clamp(0.0, 1.0 - rel_x);
        let rel_h = (clamped.height() / fitted_rect.height()).clamp(0.0, 1.0 - rel_y);

        let px_x = (rel_x * img_w as f32).round() as u32;
        let px_y = (rel_y * img_h as f32).round() as u32;
        let px_w = ((rel_w * img_w as f32).round() as u32)
            .max(1)
            .min(img_w.saturating_sub(px_x));
        let px_h = ((rel_h * img_h as f32).round() as u32)
            .max(1)
            .min(img_h.saturating_sub(px_y));

        self.crop_x_input = px_x.to_string();
        self.crop_y_input = px_y.to_string();
        self.crop_w_input = px_w.to_string();
        self.crop_h_input = px_h.to_string();
    }

    fn rename_current_photo(
        &mut self,
        new_name_raw: &str,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let Some(photo) = &mut self.photo else {
            return Err("No hay imagen activa".to_string());
        };
        let trimmed = new_name_raw.trim();
        if trimmed.is_empty() {
            return Err("El nombre no puede estar vacío".to_string());
        }

        let parent = photo
            .source_path
            .parent()
            .ok_or_else(|| "Ruta de carpeta inválida".to_string())?;

        let mut target = parent.join(trimmed);
        if target.extension().is_none()
            && let Some(ext) = photo.source_path.extension()
        {
            target.set_extension(ext);
        }

        if target == photo.source_path {
            return Ok(());
        }
        if target.exists() {
            return Err("Ya existe un archivo con ese nombre".to_string());
        }

        fs::rename(&photo.source_path, &target)
            .map_err(|e| format!("Error al renombrar archivo: {e}"))?;

        let new_file_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        let current_dir = self.current_dir.clone();
        let (_, files) = scan_directory(&current_dir);
        self.files = files;
        let new_idx = self.files.iter().position(|f| f.path == target);
        self.selected_index = new_idx;
        self.reload_dir(current_dir, ctx);
        if let Some(idx) = self.files.iter().position(|f| f.path == target) {
            self.select_index(idx, ctx);
        }
        self.status_msg = format!("Renombrado a: {new_file_name}");
        Ok(())
    }

    fn delete_current_photo(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let Some(photo) = &self.photo else {
            return Err("No hay imagen activa".to_string());
        };
        let target = photo.source_path.clone();
        let deleted_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| target.to_string_lossy().into_owned());

        fs::remove_file(&target).map_err(|e| format!("Error al eliminar archivo: {e}"))?;

        let prev_idx = self.selected_index.unwrap_or(0);
        let current_dir = self.current_dir.clone();
        let (_, files) = scan_directory(&current_dir);
        self.files = files;
        self.clear_active_media();

        if !self.files.is_empty() {
            let next_idx = prev_idx.min(self.files.len() - 1);
            self.select_index(next_idx, ctx);
        } else {
            self.selected_index = None;
            self.status_msg = tr(self.config.language).no_media.to_string();
        }
        self.status_msg = format!("Eliminado: {deleted_name}");
        Ok(())
    }

    /// Abre un archivo pasado por línea de comandos («Abrir con…» / MIME).
    /// Carga la carpeta contenedora y selecciona el archivo solicitado.
    pub fn open_path(&mut self, path: PathBuf, ctx: &egui::Context) {
        if let Some(dir) = path.parent() {
            self.reload_dir(dir.to_path_buf(), ctx);
        }
        if let Some(idx) = self.files.iter().position(|f| f.path == path) {
            self.select_index(idx, ctx);
        }
    }

    pub fn reload_dir(&mut self, dir: PathBuf, ctx: &egui::Context) {
        self.clear_active_media();
        self.reset_bg_state();
        self.show_resize_panel = false;
        self.show_crop_panel = false;
        self.show_rename_modal = false;
        self.show_delete_confirm = false;
        self.drag_start_pos = None;
        self.drag_current_pos = None;

        let (subdirs, files) = scan_directory(&dir);
        self.current_dir = dir;
        self.subdirs = subdirs;
        self.files = files;

        if !self.files.is_empty() {
            self.select_index(0, ctx);
        } else {
            self.selected_index = None;
            self.status_msg = tr(self.config.language).no_media.to_string();
        }
    }

    /// Limpia el estado de «Quitar fondo» al cambiar de medio: el alpha
    /// guardado pertenece a la foto anterior, no a la nueva.
    fn reset_bg_state(&mut self) {
        self.bg_alpha = None;
        self.bg_busy = false;
        self.bg_texture = None;
        self.bg_dirty = false;
        *self.bg_result.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn select_index(&mut self, idx: usize, ctx: &egui::Context) {
        if idx >= self.files.len() {
            return;
        }
        self.clear_active_media();
        self.reset_bg_state();
        self.show_resize_panel = false;
        self.show_crop_panel = false;
        self.show_rename_modal = false;
        self.show_delete_confirm = false;
        self.drag_start_pos = None;
        self.drag_current_pos = None;

        self.selected_index = Some(idx);
        let entry = self.files[idx].clone();

        match entry.kind {
            MediaKind::Image => match PhotoSession::load(&entry.path, ctx) {
                Ok(session) => {
                    self.photo = Some(session);
                    self.fit_to_screen = true;
                    self.sync_edit_inputs_from_photo();
                    self.status_msg = format!("({}/{}) {}", idx + 1, self.files.len(), entry.name);
                }
                Err(e) => self.status_msg = e,
            },
            MediaKind::Video => {
                if !self.codec_status.is_complete() {
                    self.codec_status = codecs::check_codecs();
                    if !self.codec_status.is_complete() {
                        self.show_codec_modal = true;
                    }
                }
                let session = VideoSession::load(&entry.path, ctx);
                self.video = Some(session);
                self.status_msg = format!("({}/{}) {}", idx + 1, self.files.len(), entry.name);
            }
            MediaKind::Audio => {
                if !self.codec_status.has_ffmpeg || self.codec_status.audio_bin.is_none() {
                    self.codec_status = codecs::check_codecs();
                    if !self.codec_status.has_ffmpeg || self.codec_status.audio_bin.is_none() {
                        self.show_codec_modal = true;
                    }
                }
                let session = AudioSession::load(&entry.path, self.config.language, ctx);
                self.audio = Some(session);
                self.status_msg = format!("({}/{}) {}", idx + 1, self.files.len(), entry.name);
            }
        }
    }

    pub fn step_media(&mut self, delta: isize, ctx: &egui::Context) {
        if self.files.is_empty() {
            return;
        }
        let len = self.files.len() as isize;
        let current = self.selected_index.unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        self.select_index(next, ctx);
    }

    fn handle_global_input(&mut self, ctx: &egui::Context) {
        let mut action_exit_fs = false;
        let mut action_toggle_fs = false;
        let mut action_step: Option<isize> = None;
        let mut action_toggle_play = false;

        let modal_open = self.show_about
            || self.show_codec_modal
            || self.show_rename_modal
            || self.show_delete_confirm
            || self.show_update_modal
            || self.show_compress_modal
            || self.show_bg_modal
            || self.show_ocr_modal;

        // Atajo Ctrl + L exclusivo para vista de imagen
        if handle_levels_shortcut(
            ctx,
            &mut self.levels_state,
            self.photo.is_some(),
            modal_open,
        ) {
            if self.levels_state.open {
                self.show_resize_panel = false;
                self.show_crop_panel = false;
                self.drag_start_pos = None;
                self.drag_current_pos = None;
                self.prepare_levels_for_photo(ctx);
            } else {
                self.reset_levels_session();
            }
        }

        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                if self.show_delete_confirm {
                    self.show_delete_confirm = false;
                } else if self.show_rename_modal {
                    self.show_rename_modal = false;
                } else if self.show_compress_modal {
                    self.show_compress_modal = false;
                } else if self.show_bg_modal {
                    self.show_bg_modal = false;
                } else if self.show_ocr_modal {
                    self.show_ocr_modal = false;
                } else if self.show_codec_modal {
                    self.show_codec_modal = false;
                } else if self.show_update_modal {
                    self.show_update_modal = false;
                } else if self.show_about {
                    self.show_about = false;
                } else if self.levels_state.open {
                    self.reset_levels_session();
                } else if self.fullscreen {
                    action_exit_fs = true;
                }
            }
            if i.key_pressed(egui::Key::F11) {
                action_toggle_fs = true;
            }
            if !self.show_crop_panel && !self.levels_state.open && !modal_open {
                if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowDown) {
                    action_step = Some(1);
                }
                if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowUp) {
                    action_step = Some(-1);
                }
                let scroll_y = i.smooth_scroll_delta.y;
                if scroll_y.abs() > 2.0 && !self.files.is_empty() && self.fit_to_screen {
                    if scroll_y < 0.0 {
                        action_step = Some(1);
                    } else {
                        action_step = Some(-1);
                    }
                }
            }
            if i.key_pressed(egui::Key::Space) && !modal_open {
                action_toggle_play = true;
            }
            // Atajo Ctrl+B: quitar fondo
            if i.key_pressed(egui::Key::B)
                && i.modifiers.command
                && !modal_open
                && self.photo.is_some()
            {
                self.show_bg_modal = true;
                if matches!(self.bg_deps.phase(), BgPhase::Idle) {
                    self.bg_deps.check();
                }
                self.bg_dirty = true;
            }
        });

        if action_exit_fs {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        if action_toggle_fs {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if let Some(delta) = action_step {
            self.step_media(delta, ctx);
        }
        if action_toggle_play {
            if let Some(v) = &mut self.video {
                let next_play = !v.playing;
                v.set_playing(next_play, ctx);
            } else if let Some(a) = &mut self.audio {
                let next_play = !a.playing;
                a.set_playing(next_play, ctx);
            }
        }
    }
}

impl eframe::App for MRSeeApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.config.check_updates = self.updater.auto_check;
        self.config.save();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.initial_theme_applied {
            apply_theme(ctx, self.config.theme);
            self.initial_theme_applied = true;
        }

        let t = tr(self.config.language);
        let is_dark = self.config.theme == AppTheme::Dark;

        let heading_color = if is_dark {
            Color32::from_rgb(248, 250, 252)
        } else {
            Color32::from_rgb(15, 23, 42)
        };
        let muted_color = if is_dark {
            Color32::from_rgb(148, 163, 184)
        } else {
            Color32::from_rgb(71, 85, 105)
        };
        let accent_color = if is_dark {
            Color32::from_rgb(56, 189, 248)
        } else {
            Color32::from_rgb(2, 132, 199)
        };
        let track_bg = if is_dark {
            Color32::from_rgb(30, 41, 59)
        } else {
            Color32::from_rgb(203, 213, 225)
        };

        if let Some(v) = &mut self.video {
            v.tick(ctx);
            if v.duration_secs > 0.0 {
                self.timeline_ratio = (v.position_secs / v.duration_secs).clamp(0.0, 1.0);
            }
            if v.playing {
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
        } else if let Some(a) = &mut self.audio {
            a.tick(ctx);
            if a.duration_secs > 0.0 {
                self.timeline_ratio = (a.position_secs / a.duration_secs).clamp(0.0, 1.0);
            }
            if a.playing {
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
        }

        self.handle_global_input(ctx);

        let screen_rect = ctx.screen_rect();
        let side_width = (screen_rect.width() * 0.18).clamp(180.0, 280.0);

        let mut need_sync_inputs = false;
        let mut need_close_crop = false;
        let mut need_close_resize = false;
        let open_levels_requested = false;
        let mut close_levels_requested = false;
        let mut new_theme_selected: Option<AppTheme> = None;
        let mut new_lang_selected: Option<Language> = None;

        let update_phase = self.updater.phase();

        if !self.fullscreen {
            egui::TopBottomPanel::top("top_toolbar")
                .exact_height(42.0)
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if ui.button(format!("📁 {}", t.folder)).clicked()
                            && let Some(folder) = rfd::FileDialog::new().pick_folder()
                        {
                            self.reload_dir(folder, ctx);
                        }

                        let fs_text = if self.fullscreen {
                            t.exit_fullscreen
                        } else {
                            t.fullscreen
                        };
                        if ui.button(format!("⛶ {fs_text}")).clicked() {
                            self.fullscreen = !self.fullscreen;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                                self.fullscreen,
                            ));
                        }

                        if !self.codec_status.is_complete() && ui.button("⚠ FFmpeg").clicked() {
                            self.show_codec_modal = true;
                        }

                        ui.separator();

                        // Herramientas de imagen y guardado EXCLUSIVAS cuando hay una imagen activa
                        // (espejo, girar, redimensionar y niveles viven en el menú
                        // contextual del clic derecho sobre la foto)
                        if let Some(photo) = &mut self.photo {
                            if ui.button(format!("✂ {}", t.crop)).clicked() {
                                self.show_crop_panel = !self.show_crop_panel;
                                if self.show_crop_panel {
                                    self.show_resize_panel = false;
                                    close_levels_requested = true;
                                    self.fit_to_screen = true;
                                    need_sync_inputs = true;
                                    self.status_msg = t.crop_mouse_hint.to_string();
                                } else {
                                    self.drag_start_pos = None;
                                    self.drag_current_pos = None;
                                }
                            }
                            if ui.button(format!("💾 {}", t.save)).clicked() {
                                match photo.save() {
                                    Ok(_) => self.status_msg = t.save.to_string(),
                                    Err(e) => self.status_msg = e,
                                }
                            }
                            if ui.button(format!("🖫 {}", t.save_as)).clicked() {
                                let stem = photo
                                    .source_path
                                    .file_stem()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "imagen".to_string());

                                let picked = rfd::FileDialog::new()
                                    .set_file_name(format!("{stem}.png"))
                                    .add_filter("PNG (*.png)", &["png"])
                                    .add_filter("JPEG (*.jpg, *.jpeg)", &["jpg", "jpeg"])
                                    .add_filter("WEBP (*.webp)", &["webp"])
                                    .add_filter("BMP (*.bmp)", &["bmp"])
                                    .add_filter("GIF (*.gif)", &["gif"])
                                    .save_file();

                                if let Some(path) = picked {
                                    let fallback = match path
                                        .extension()
                                        .map(|e| e.to_string_lossy().to_lowercase())
                                        .as_deref()
                                    {
                                        Some("jpg") | Some("jpeg") => Some(ImageFormat::Jpeg),
                                        Some("webp") => Some(ImageFormat::WebP),
                                        Some("bmp") => Some(ImageFormat::Bmp),
                                        Some("gif") => Some(ImageFormat::Gif),
                                        _ => Some(ImageFormat::Png),
                                    };
                                    let format = ImageFormat::from_path(&path)
                                        .ok()
                                        .or(fallback)
                                        .unwrap_or(ImageFormat::Png);

                                    match format {
                                        // Formatos con nivel de compresión: mostrar modal
                                        ImageFormat::Jpeg => {
                                            self.compress_target = path;
                                            self.compress_format = format;
                                            self.compress_custom = false; // modo por defecto: tradicional
                                            self.jpeg_quality = 95; // preset «Alta»
                                            self.show_compress_modal = true;
                                        }
                                        ImageFormat::Png => {
                                            self.compress_target = path;
                                            self.compress_format = format;
                                            self.compress_custom = false; // modo por defecto: tradicional
                                            self.png_level = 6; // preset «Óptimo»
                                            self.show_compress_modal = true;
                                        }
                                        // Resto: grabado tradicional (WebP lossless, GIF, BMP)
                                        _ => match photo.save_as(&path, fallback) {
                                            Ok(_) => {
                                                self.status_msg = format!(
                                                    "{} — {}",
                                                    path.display(),
                                                    t.traditional_note
                                                )
                                            }
                                            Err(e) => self.status_msg = e,
                                        },
                                    }
                                }
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(format!("ℹ {}", t.about)).clicked() {
                                self.show_about = !self.show_about;
                            }

                            let upd_label = match &update_phase {
                                UpdatePhase::Available(info) => {
                                    format!("⬆ {} {}", t.updates, info.version)
                                }
                                UpdatePhase::AppliedReadyToRestart { new_version, .. } => {
                                    format!("🔁 {} {}", t.updates, new_version)
                                }
                                _ => format!("🔄 {}", t.updates),
                            };
                            if ui.button(upd_label).clicked() {
                                self.show_update_modal = !self.show_update_modal;
                            }

                            egui::ComboBox::from_id_salt("lang_selector")
                                .selected_text(self.config.language.label())
                                .show_ui(ui, |ui| {
                                    for lang in Language::all() {
                                        if ui
                                            .selectable_label(
                                                self.config.language == lang,
                                                lang.label(),
                                            )
                                            .clicked()
                                        {
                                            new_lang_selected = Some(lang);
                                        }
                                    }
                                });

                            let theme_btn_label = if is_dark {
                                format!("☀ {}", t.theme_light)
                            } else {
                                format!("🌙 {}", t.theme_dark)
                            };
                            if ui.button(theme_btn_label).clicked() {
                                new_theme_selected = Some(if is_dark {
                                    AppTheme::Light
                                } else {
                                    AppTheme::Dark
                                });
                            }
                        });
                    });
                });

            if close_levels_requested {
                self.reset_levels_session();
            }
            if open_levels_requested && self.photo.is_some() {
                self.show_resize_panel = false;
                self.show_crop_panel = false;
                self.drag_start_pos = None;
                self.drag_current_pos = None;
                self.levels_state.open = true;
                self.prepare_levels_for_photo(ctx);
            }

            if let Some(lang) = new_lang_selected {
                self.set_language(lang, ctx);
            }
            if let Some(theme) = new_theme_selected {
                self.set_theme(theme, ctx);
            }

            if self.show_resize_panel && self.photo.is_some() {
                egui::TopBottomPanel::top("resize_bar").show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}:", t.resize)).strong());
                        ui.label(format!("{}:", t.width));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.resize_w_input)
                                .desired_width(70.0),
                        );
                        ui.label(format!("{}:", t.height));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.resize_h_input)
                                .desired_width(70.0),
                        );
                        ui.checkbox(&mut self.resize_keep_aspect, t.keep_aspect);

                        if ui.button(t.apply).clicked()
                            && let (Ok(w), Ok(h)) = (
                                self.resize_w_input.trim().parse::<u32>(),
                                self.resize_h_input.trim().parse::<u32>(),
                            )
                            && let Some(photo) = &mut self.photo
                        {
                            match photo.resize_image(w, h, self.resize_keep_aspect, ctx) {
                                Ok(_) => {
                                    need_sync_inputs = true;
                                    need_close_resize = true;
                                    self.status_msg = format!("{w}x{h} px");
                                }
                                Err(e) => self.status_msg = e,
                            }
                        }

                        if ui.button(t.close).clicked() {
                            need_close_resize = true;
                        }
                    });
                });
            }

            if self.show_crop_panel && self.photo.is_some() {
                egui::TopBottomPanel::top("crop_bar").show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}:", t.crop))
                                .strong()
                                .color(accent_color),
                        );
                        ui.label("X:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.crop_x_input).desired_width(60.0),
                        );
                        ui.label("Y:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.crop_y_input).desired_width(60.0),
                        );
                        ui.label(format!("{}:", t.width));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.crop_w_input).desired_width(70.0),
                        );
                        ui.label(format!("{}:", t.height));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.crop_h_input).desired_width(70.0),
                        );

                        if ui.button(format!("✂ {}", t.apply_crop)).clicked()
                            && let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                                self.crop_x_input.trim().parse::<u32>(),
                                self.crop_y_input.trim().parse::<u32>(),
                                self.crop_w_input.trim().parse::<u32>(),
                                self.crop_h_input.trim().parse::<u32>(),
                            )
                            && let Some(photo) = &mut self.photo
                        {
                            match photo.crop_image(x, y, w, h, ctx) {
                                Ok(_) => {
                                    need_sync_inputs = true;
                                    need_close_crop = true;
                                    self.status_msg = format!("({x},{y}) {w}x{h} px");
                                }
                                Err(e) => self.status_msg = e,
                            }
                        }

                        if ui.button(t.cancel).clicked() {
                            need_close_crop = true;
                        }
                    });
                });
            }

            if need_close_resize {
                self.show_resize_panel = false;
            }
            if need_close_crop {
                self.show_crop_panel = false;
                self.drag_start_pos = None;
                self.drag_current_pos = None;
            }
            if need_sync_inputs {
                self.sync_edit_inputs_from_photo();
            }

            egui::SidePanel::left("left_sidebar")
                .default_width(side_width)
                .resizable(true)
                .show(ctx, |ui| {
                    ui.heading(RichText::new(t.explorer).color(heading_color));
                    ui.label(
                        RichText::new(self.current_dir.to_string_lossy())
                            .small()
                            .color(muted_color),
                    );
                    ui.separator();

                    let mut clicked_parent = false;
                    let mut clicked_dir: Option<PathBuf> = None;
                    let mut clicked_file_idx: Option<usize> = None;

                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if self.current_dir.parent().is_some()
                            && ui
                                .selectable_label(false, format!("⬆ {}", t.parent_dir))
                                .clicked()
                        {
                            clicked_parent = true;
                        }

                        for d in &self.subdirs {
                            let label = format!(
                                "📂 {}",
                                d.file_name().unwrap_or_default().to_string_lossy()
                            );
                            if ui.selectable_label(false, label).clicked() {
                                clicked_dir = Some(d.clone());
                            }
                        }

                        ui.separator();

                        for (idx, entry) in self.files.iter().enumerate() {
                            let selected = self.selected_index == Some(idx);
                            let icon = match entry.kind {
                                MediaKind::Image => "🖼",
                                MediaKind::Video => "🎬",
                                MediaKind::Audio => "🎵",
                            };
                            let resp =
                                ui.selectable_label(selected, format!("{icon} {}", entry.name));
                            if resp.clicked() {
                                clicked_file_idx = Some(idx);
                            }
                        }
                    });

                    if clicked_parent {
                        if let Some(parent) = self.current_dir.parent() {
                            self.reload_dir(parent.to_path_buf(), ctx);
                        }
                    } else if let Some(d) = clicked_dir {
                        self.reload_dir(d, ctx);
                    } else if let Some(idx) = clicked_file_idx {
                        self.select_index(idx, ctx);
                    }
                });

            if self.photo.is_some() {
                egui::SidePanel::right("right_metadata_sidebar")
                    .default_width(side_width)
                    .resizable(true)
                    .show(ctx, |ui| {
                        if let Some(photo) = &mut self.photo {
                            ui.heading(RichText::new(t.metadata).color(heading_color));
                            ui.separator();

                            if ui.button(format!("🧹 {}", t.clear_metadata)).clicked() {
                                photo.clear_metadata();
                                self.status_msg = t.clear_metadata.to_string();
                            }

                            ui.separator();
                            egui::ScrollArea::vertical()
                                .max_height(screen_rect.height() * 0.45)
                                .show(ui, |ui| {
                                    let keys: Vec<String> =
                                        photo.metadata.keys().cloned().collect();
                                    for k in keys {
                                        if let Some(v) = photo.metadata.get_mut(&k) {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&k).strong().color(accent_color),
                                                );
                                                ui.text_edit_singleline(v);
                                            });
                                        }
                                    }
                                });

                            ui.separator();
                            ui.label(RichText::new(t.add_edit_field).strong());
                            ui.text_edit_singleline(&mut self.new_meta_key);
                            ui.text_edit_singleline(&mut self.new_meta_val);
                            if ui.button(format!("➕ {}", t.save_field)).clicked()
                                && !self.new_meta_key.trim().is_empty()
                            {
                                photo.metadata.insert(
                                    self.new_meta_key.trim().to_string(),
                                    self.new_meta_val.trim().to_string(),
                                );
                                photo.dirty = true;
                                self.new_meta_key.clear();
                                self.new_meta_val.clear();
                            }
                        }
                    });
            }
        }

        let mut open_rename_dialog = false;
        let mut open_delete_dialog = false;
        let mut action_mirror = false;
        let mut action_rotate = false;
        let mut action_levels_open = false;
        let mut action_levels_close = false;
        let mut action_ocr = false;

        if !self.fullscreen {
            egui::TopBottomPanel::bottom("bottom_status_bar")
                .exact_height(26.0)
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(RichText::new(&self.status_msg).small().color(muted_color));
                    });
                });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            let avail = ui.available_size();

            if let Some(photo) = &self.photo {
                let active_tex = if self.levels_state.open
                    && self.levels_state.preview
                    && !self.levels_state.is_identity()
                {
                    self.levels_preview_texture
                        .as_ref()
                        .or(photo.texture.as_ref())
                } else {
                    photo.texture.as_ref()
                };

                if let Some(tex) = active_tex {
                    let native_size = photo
                        .texture
                        .as_ref()
                        .map(|t0| t0.size_vec2())
                        .unwrap_or_else(|| tex.size_vec2());
                    let use_fit = self.fit_to_screen || self.show_crop_panel;
                    let draw_size = if use_fit {
                        fit_aspect_ratio(native_size, avail)
                    } else {
                        native_size
                    };

                    if use_fit {
                        let panel_rect = ui.available_rect_before_wrap();
                        let top_left = Pos2::new(
                            panel_rect.center().x - draw_size.x * 0.5,
                            panel_rect.center().y - draw_size.y * 0.5,
                        );
                        let fitted_rect = Rect::from_min_size(top_left, draw_size);

                        let sense = if self.show_crop_panel {
                            Sense::click_and_drag()
                        } else {
                            Sense::click()
                        };
                        let (_rect, response) = ui.allocate_exact_size(avail, sense);

                        response.context_menu(|ui| {
                            if ui
                                .selectable_label(
                                    self.fit_to_screen,
                                    "Ver imagen ajustada a pantalla",
                                )
                                .clicked()
                            {
                                self.fit_to_screen = true;
                                ui.close_menu();
                            }
                            if ui
                                .selectable_label(!self.fit_to_screen, "Ver imagen tamaño original")
                                .clicked()
                            {
                                self.fit_to_screen = false;
                                self.show_crop_panel = false;
                                self.drag_start_pos = None;
                                self.drag_current_pos = None;
                                ui.close_menu();
                            }

                            ui.separator();
                            ui.label(
                                RichText::new(format!("🧰 {}", t.tools_basic))
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            if ui.button(format!("⇄ {}", t.flip_h)).clicked() {
                                action_mirror = true;
                                ui.close_menu();
                            }
                            if ui.button(format!("↻ {}", t.rotate_90)).clicked() {
                                action_rotate = true;
                                ui.close_menu();
                            }
                            if ui.button(format!("📐 {}", t.resize)).clicked() {
                                self.show_resize_panel = true;
                                self.show_crop_panel = false;
                                action_levels_close = true;
                                self.drag_start_pos = None;
                                self.drag_current_pos = None;
                                ui.close_menu();
                            }
                            if ui.button(format!("🎚 {}", t.levels)).clicked() {
                                if self.levels_state.open {
                                    action_levels_close = true;
                                } else {
                                    action_levels_open = true;
                                }
                                ui.close_menu();
                            }

                            ui.separator();
                            ui.label(
                                RichText::new(format!("🤖 {}", t.tools_ai))
                                    .small()
                                    .color(egui::Color32::GRAY),
                            );
                            if ui.button(format!("🎭 {}", t.remove_bg)).clicked() {
                                self.show_bg_modal = true;
                                if matches!(self.bg_deps.phase(), BgPhase::Idle) {
                                    self.bg_deps.check();
                                }
                                self.bg_dirty = true;
                                ui.close_menu();
                            }
                            if ui.button(format!("📝 {}", t.ocr)).clicked() {
                                self.show_ocr_modal = true;
                                action_ocr = true;
                                ui.close_menu();
                            }

                            ui.separator();
                            if ui.button("✏ Renombrar imagen").clicked() {
                                self.rename_input = photo
                                    .source_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                open_rename_dialog = true;
                                ui.close_menu();
                            }
                            if ui.button("🗑 Eliminar imagen").clicked() {
                                open_delete_dialog = true;
                                ui.close_menu();
                            }
                        });

                        ui.painter().add(egui::Shape::image(
                            tex.id(),
                            fitted_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        ));

                        if self.show_crop_panel {
                            let (img_w, img_h) = photo.image.dimensions();

                            if response.drag_started() {
                                self.drag_start_pos = response.interact_pointer_pos();
                                self.drag_current_pos = self.drag_start_pos;
                            }
                            if response.dragged()
                                && let Some(pos) = response.interact_pointer_pos()
                            {
                                self.drag_current_pos = Some(pos);
                                if let Some(start) = self.drag_start_pos {
                                    let sel_rect = Rect::from_two_pos(start, pos);
                                    self.update_crop_inputs_from_rect(
                                        sel_rect,
                                        fitted_rect,
                                        img_w,
                                        img_h,
                                    );
                                }
                            }
                            if response.drag_stopped()
                                && let (Some(start), Some(end)) =
                                    (self.drag_start_pos, self.drag_current_pos)
                            {
                                let sel_rect = Rect::from_two_pos(start, end);
                                self.update_crop_inputs_from_rect(
                                    sel_rect,
                                    fitted_rect,
                                    img_w,
                                    img_h,
                                );
                            }

                            let active_rect = if let (Some(a), Some(b)) =
                                (self.drag_start_pos, self.drag_current_pos)
                            {
                                Rect::from_two_pos(a, b).intersect(fitted_rect)
                            } else if let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                                self.crop_x_input.trim().parse::<f32>(),
                                self.crop_y_input.trim().parse::<f32>(),
                                self.crop_w_input.trim().parse::<f32>(),
                                self.crop_h_input.trim().parse::<f32>(),
                            ) && img_w > 0
                                && img_h > 0
                            {
                                let rx =
                                    fitted_rect.min.x + (x / img_w as f32) * fitted_rect.width();
                                let ry =
                                    fitted_rect.min.y + (y / img_h as f32) * fitted_rect.height();
                                let rw = (w / img_w as f32) * fitted_rect.width();
                                let rh = (h / img_h as f32) * fitted_rect.height();
                                Rect::from_min_size(Pos2::new(rx, ry), Vec2::new(rw, rh))
                                    .intersect(fitted_rect)
                            } else {
                                fitted_rect
                            };

                            if active_rect.width() > 2.0 && active_rect.height() > 2.0 {
                                let dim_color = Color32::from_rgba_unmultiplied(0, 0, 0, 125);
                                let top_band = Rect::from_min_max(
                                    fitted_rect.min,
                                    Pos2::new(fitted_rect.max.x, active_rect.min.y),
                                );
                                let bot_band = Rect::from_min_max(
                                    Pos2::new(fitted_rect.min.x, active_rect.max.y),
                                    fitted_rect.max,
                                );
                                let left_band = Rect::from_min_max(
                                    Pos2::new(fitted_rect.min.x, active_rect.min.y),
                                    Pos2::new(active_rect.min.x, active_rect.max.y),
                                );
                                let right_band = Rect::from_min_max(
                                    Pos2::new(active_rect.max.x, active_rect.min.y),
                                    Pos2::new(fitted_rect.max.x, active_rect.max.y),
                                );

                                for band in [top_band, bot_band, left_band, right_band] {
                                    if band.width() > 0.5 && band.height() > 0.5 {
                                        ui.painter().rect_filled(band, Rounding::ZERO, dim_color);
                                    }
                                }

                                ui.painter().rect_stroke(
                                    active_rect,
                                    Rounding::ZERO,
                                    Stroke::new(2.0_f32, accent_color),
                                );
                            }
                        }
                    } else {
                        egui::ScrollArea::both().show(ui, |ui| {
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(draw_size.x.max(avail.x), draw_size.y.max(avail.y)),
                                Sense::click(),
                            );
                            response.context_menu(|ui| {
                                if ui
                                    .selectable_label(
                                        self.fit_to_screen,
                                        "Ver imagen ajustada a pantalla",
                                    )
                                    .clicked()
                                {
                                    self.fit_to_screen = true;
                                    ui.close_menu();
                                }
                                if ui
                                    .selectable_label(
                                        !self.fit_to_screen,
                                        "Ver imagen tamaño original",
                                    )
                                    .clicked()
                                {
                                    self.fit_to_screen = false;
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("✏ Renombrar imagen").clicked() {
                                    self.rename_input = photo
                                        .source_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    open_rename_dialog = true;
                                    ui.close_menu();
                                }
                                if ui.button("🗑 Eliminar imagen").clicked() {
                                    open_delete_dialog = true;
                                    ui.close_menu();
                                }
                            });

                            let img_top_left = Pos2::new(
                                rect.min.x + (rect.width() - draw_size.x).max(0.0) * 0.5,
                                rect.min.y + (rect.height() - draw_size.y).max(0.0) * 0.5,
                            );
                            let img_rect = Rect::from_min_size(img_top_left, draw_size);
                            ui.painter().add(egui::Shape::image(
                                tex.id(),
                                img_rect,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            ));
                        });
                    }
                }
            } else if let Some(video) = &mut self.video {
                let controls_h = if self.fullscreen { 0.0 } else { 82.0 };
                let view_size = Vec2::new(avail.x, (avail.y - controls_h).max(80.0));

                if let Some(tex) = &video.texture {
                    let fitted = fit_aspect_ratio(tex.size_vec2(), view_size);
                    ui.allocate_ui_with_layout(
                        view_size,
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui.add(egui::Image::new(tex).fit_to_exact_size(fitted));
                        },
                    );
                } else {
                    ui.allocate_ui(view_size, |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(&video.status_detail).color(muted_color));
                                if !self.codec_status.is_complete() {
                                    ui.add_space(8.0);
                                    if ui.button("⚙ Instalar códecs FFmpeg").clicked() {
                                        self.show_codec_modal = true;
                                    }
                                }
                            });
                        });
                    });
                }

                if !self.fullscreen {
                    ui.separator();
                    render_video_controls(
                        ui,
                        video,
                        &mut self.timeline_ratio,
                        &mut self.fullscreen,
                        ctx,
                        self.config.language,
                        track_bg,
                        accent_color,
                        muted_color,
                    );
                }
            } else if let Some(audio) = &mut self.audio {
                let controls_h = if self.fullscreen { 0.0 } else { 82.0 };
                let view_size = Vec2::new(avail.x, (avail.y - controls_h).max(120.0));

                ui.allocate_ui(view_size, |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("🎵 {}", audio.title))
                                    .strong()
                                    .color(heading_color),
                            );
                            if !audio.status_detail.is_empty() {
                                ui.label(
                                    RichText::new(&audio.status_detail)
                                        .small()
                                        .color(muted_color),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .selectable_label(
                                            self.audio_viz_mode == AudioVisualizerMode::Candles,
                                            format!("🕯 {}", t.viz_candles),
                                        )
                                        .clicked()
                                    {
                                        self.audio_viz_mode = AudioVisualizerMode::Candles;
                                    }
                                    if ui
                                        .selectable_label(
                                            self.audio_viz_mode == AudioVisualizerMode::Spectrum,
                                            format!("📊 {}", t.viz_spectrum),
                                        )
                                        .clicked()
                                    {
                                        self.audio_viz_mode = AudioVisualizerMode::Spectrum;
                                    }
                                    if ui
                                        .selectable_label(
                                            self.audio_viz_mode == AudioVisualizerMode::Both,
                                            format!("🎛 {}", t.viz_both),
                                        )
                                        .clicked()
                                    {
                                        self.audio_viz_mode = AudioVisualizerMode::Both;
                                    }
                                },
                            );
                        });

                        ui.add_space(6.0);
                        let viz_avail = ui.available_size();
                        render_audio_visualizer(
                            ui,
                            audio,
                            viz_avail,
                            self.audio_viz_mode,
                            is_dark,
                            accent_color,
                            track_bg,
                            muted_color,
                        );
                    });
                });

                if !self.fullscreen {
                    ui.separator();
                    render_audio_controls(
                        ui,
                        audio,
                        &mut self.timeline_ratio,
                        &mut self.fullscreen,
                        ctx,
                        self.config.language,
                        track_bg,
                        accent_color,
                        muted_color,
                    );
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(t.select_folder_hint).color(muted_color));
                });
            }
        });

        // Ventana flotante de Niveles de Color (solo cuando hay imagen activa)
        if self.photo.is_some() && self.levels_state.open {
            let levels_resp =
                show_levels_window(ctx, &mut self.levels_state, &self.levels_histogram, &t);
            if levels_resp.changed {
                self.rebuild_levels_preview(ctx);
            }
            if levels_resp.apply_requested {
                self.apply_levels_to_photo(ctx);
                self.status_msg = t.levels.to_string();
            } else if levels_resp.closed {
                self.reset_levels_session();
            }
        } else if self.levels_state.open {
            self.reset_levels_session();
        }

        // Acciones del menú contextual: se aplican aquí (tras el CentralPanel)
        // con efecto directo, porque los flags de la barra ya se consumieron.
        if action_levels_open && self.photo.is_some() {
            self.show_resize_panel = false;
            self.show_crop_panel = false;
            self.drag_start_pos = None;
            self.drag_current_pos = None;
            self.levels_state.open = true;
            self.prepare_levels_for_photo(ctx);
        }
        if action_levels_close {
            self.reset_levels_session();
        }

        // OCR: hilo de inferencia (PaddleOCR incrustado) con guard que marca
        // hilo muerto si panic.
        if action_ocr && self.photo.is_some() {
            let source = self.photo.as_ref().map(|p| p.image.clone());
            if let Some(src) = source {
                self.ocr_thread_alive.store(true, Ordering::Relaxed);
                *self.ocr_lines.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let res_arc = Arc::clone(&self.ocr_lines);
                let alive = Arc::clone(&self.ocr_thread_alive);
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    struct ThreadGuard(Arc<AtomicBool>);
                    impl Drop for ThreadGuard {
                        fn drop(&mut self) {
                            self.0.store(false, Ordering::Relaxed);
                        }
                    }
                    let _guard = ThreadGuard(alive);
                    let r = crate::ocr_engine::run_ocr(&src);
                    *res_arc.lock().unwrap() = Some(r);
                    ctx2.request_repaint();
                });
            }
        }
        if action_mirror || action_rotate {
            if action_mirror && let Some(photo) = &mut self.photo {
                photo.flip_horizontal(ctx);
                self.status_msg = t.flip_h.to_string();
            }
            if action_rotate && let Some(photo) = &mut self.photo {
                photo.rotate_90(ctx);
                self.drag_start_pos = None;
                self.drag_current_pos = None;
            }
            self.reset_levels_session();
            self.sync_edit_inputs_from_photo();
        }

        if open_rename_dialog {
            self.show_rename_modal = true;
        }
        if open_delete_dialog {
            self.show_delete_confirm = true;
        }

        // Modal de actualizaciones
        if self.show_update_modal {
            let mut close_update = false;
            let mut watch_changed = false;
            let mut trigger_check = false;
            let mut trigger_install: Option<updater::ReleaseInfo> = None;
            let mut trigger_restart: Option<PathBuf> = None;
            let mut trigger_open_folder: Option<PathBuf> = None;
            let mut trigger_open_releases = false;

            egui::Window::new(format!("🔄 {} — {}", t.updates, updater::repo_slug()))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .fixed_size(Vec2::new(520.0, 320.0))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Versión actual: v{}", env!("CARGO_PKG_VERSION")))
                            .strong()
                            .color(heading_color),
                    );
                    ui.add_space(6.0);

                    if ui
                        .checkbox(&mut self.updater.auto_check, t.watch_updates)
                        .changed()
                    {
                        watch_changed = true;
                    }

                    ui.separator();

                    egui::ScrollArea::vertical().max_height(155.0).show(
                        ui,
                        |ui| match &update_phase {
                            UpdatePhase::Idle => {
                                ui.label(RichText::new(t.check_now).color(muted_color));
                            }
                            UpdatePhase::Checking => {
                                ui.label(RichText::new(t.checking_updates).color(accent_color));
                            }
                            UpdatePhase::UpToDate(v) => {
                                ui.label(
                                    RichText::new(format!("{} (v{v})", t.up_to_date))
                                        .color(heading_color),
                                );
                            }
                            UpdatePhase::Available(info) => {
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {}",
                                        t.new_version_available, info.version
                                    ))
                                    .strong()
                                    .color(accent_color),
                                );
                                if let Some(asset) = &info.asset_name {
                                    ui.label(
                                        RichText::new(format!("Paquete: {asset}"))
                                            .small()
                                            .color(muted_color),
                                    );
                                }
                                if !info.notes.is_empty() {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(&info.notes).small().color(heading_color),
                                    );
                                }
                            }
                            UpdatePhase::Downloading(asset) => {
                                ui.label(
                                    RichText::new(format!("{} ({asset})", t.downloading_update))
                                        .color(accent_color),
                                );
                            }
                            UpdatePhase::AppliedReadyToRestart {
                                new_version,
                                zip_path,
                                bin_path,
                            } => {
                                ui.label(
                                    RichText::new(format!(
                                        "{new_version}: {}",
                                        t.restart_required_msg
                                    ))
                                    .strong()
                                    .color(accent_color),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{} {}",
                                        t.saved_zip_at,
                                        zip_path.display()
                                    ))
                                    .small()
                                    .color(muted_color),
                                );
                                trigger_restart = Some(bin_path.clone());
                                trigger_open_folder = Some(zip_path.clone());
                            }
                            UpdatePhase::DownloadedManual {
                                new_version,
                                zip_path,
                                reason,
                            } => {
                                ui.label(
                                    RichText::new(format!("{new_version}: {reason}"))
                                        .color(heading_color),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{} {}",
                                        t.saved_zip_at,
                                        zip_path.display()
                                    ))
                                    .small()
                                    .color(accent_color),
                                );
                                trigger_open_folder = Some(zip_path.clone());
                            }
                            UpdatePhase::Error(err) => {
                                ui.label(RichText::new(err).color(muted_color));
                            }
                        },
                    );

                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(format!("🔍 {}", t.check_now)).clicked() {
                            trigger_check = true;
                        }

                        if let UpdatePhase::Available(info) = &update_phase
                            && ui.button(format!("⬇ {}", t.download_and_install)).clicked()
                        {
                            trigger_install = Some(info.clone());
                        }

                        match &update_phase {
                            UpdatePhase::AppliedReadyToRestart {
                                bin_path, zip_path, ..
                            } => {
                                if ui.button(format!("🔁 {}", t.restart_now)).clicked() {
                                    updater::restart_application(bin_path, ctx);
                                }
                                if ui.button(format!("📂 {}", t.open_folder)).clicked() {
                                    updater::open_folder_for_path(zip_path);
                                }
                            }
                            UpdatePhase::DownloadedManual { zip_path, .. } => {
                                if ui.button(format!("📂 {}", t.open_folder)).clicked() {
                                    updater::open_folder_for_path(zip_path);
                                }
                            }
                            _ => {
                                let _ = (trigger_restart, trigger_open_folder);
                            }
                        }

                        if ui.button(format!("🌐 {}", t.open_releases_page)).clicked() {
                            trigger_open_releases = true;
                        }

                        if ui.button(t.close).clicked() {
                            close_update = true;
                        }
                    });
                });

            if watch_changed {
                let enabled = self.updater.auto_check;
                self.config.check_updates = enabled;
                self.config.save();
                self.updater.set_auto_check(enabled, ctx);
            }
            if trigger_check {
                self.updater.check_async(ctx);
            }
            if let Some(info) = trigger_install {
                self.updater.install_update_async(info, ctx);
            }
            if trigger_open_releases {
                updater::open_url_in_browser(updater::releases_url());
            }
            if close_update {
                self.show_update_modal = false;
            }
        }

        // Modal para renombrar imagen
        if self.show_rename_modal && self.photo.is_some() {
            let mut confirm_rename = false;
            let mut cancel_rename = false;

            egui::Window::new("✏ Renombrar imagen")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .fixed_size(Vec2::new(420.0, 150.0))
                .show(ctx, |ui| {
                    ui.label(RichText::new("Nuevo nombre del archivo:").color(heading_color));
                    ui.add_space(6.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.rename_input)
                            .desired_width(f32::INFINITY),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        confirm_rename = true;
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(t.apply).clicked() {
                            confirm_rename = true;
                        }
                        if ui.button(t.cancel).clicked() {
                            cancel_rename = true;
                        }
                    });
                });

            if confirm_rename {
                let candidate = self.rename_input.clone();
                match self.rename_current_photo(&candidate, ctx) {
                    Ok(_) => self.show_rename_modal = false,
                    Err(e) => self.status_msg = e,
                }
            }
            if cancel_rename {
                self.show_rename_modal = false;
            }
        }

        // Popup de verificación para eliminar imagen
        if self.show_delete_confirm {
            if let Some(photo) = &self.photo {
                let file_label = photo
                    .source_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| photo.source_path.to_string_lossy().into_owned());

                let mut do_delete = false;
                let mut cancel_delete = false;

                egui::Window::new("⚠ Confirmar eliminación")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .fixed_size(Vec2::new(440.0, 165.0))
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "¿Está seguro que quiere borrar el archivo {file_label}?"
                            ))
                            .strong()
                            .color(heading_color),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Esta acción eliminará el archivo permanentemente del disco.",
                            )
                            .small()
                            .color(muted_color),
                        );
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("🗑 Sí, eliminar").clicked() {
                                do_delete = true;
                            }
                            if ui.button(t.cancel).clicked() {
                                cancel_delete = true;
                            }
                        });
                    });

                if do_delete {
                    if let Err(e) = self.delete_current_photo(ctx) {
                        self.status_msg = e;
                    }
                    self.show_delete_confirm = false;
                }
                if cancel_delete {
                    self.show_delete_confirm = false;
                }
            } else {
                self.show_delete_confirm = false;
            }
        }

        // Modal de detección e instalación de códecs multimedia
        if self.show_codec_modal {
            let mut close_modal = false;
            let mut recheck_now = false;
            let missing_list = self.codec_status.missing_items().join(", ");

            egui::Window::new("🎬 Códecs multimedia requeridos (FFmpeg)")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .fixed_size(Vec2::new(500.0, 270.0))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Para reproducir videos y audio sincronizado en MRSee, necesitas tener instalados los componentes de FFmpeg:")
                            .color(heading_color),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("Faltantes detectados: {missing_list}"))
                            .strong()
                            .color(accent_color),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Las funciones de visualización y edición de imágenes funcionan normalmente sin estos códecs.")
                            .small()
                            .color(muted_color),
                    );

                    if let Some(msg) = &self.codec_feedback {
                        ui.add_space(6.0);
                        ui.label(RichText::new(msg).small().color(accent_color));
                    }

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("⬇ Instalar códecs ahora").clicked() {
                            match codecs::launch_codec_installer() {
                                Ok(_) => {
                                    self.codec_feedback = Some(
                                        "Instalador abierto. Cuando termine la instalación en la terminal, presiona 'Volver a comprobar'."
                                            .to_string(),
                                    );
                                }
                                Err(e) => {
                                    self.codec_feedback = Some(e);
                                }
                            }
                        }

                        if ui.button("🔄 Volver a comprobar").clicked() {
                            recheck_now = true;
                        }

                        if ui.button("Continuar sin video").clicked() {
                            close_modal = true;
                        }
                    });
                });

            if recheck_now {
                self.codec_status = codecs::check_codecs();
                if self.codec_status.is_complete() {
                    self.show_codec_modal = false;
                    self.codec_feedback = None;
                    if let Some(idx) = self.selected_index {
                        self.select_index(idx, ctx);
                    }
                } else {
                    self.codec_feedback = Some(format!(
                        "Aún faltan: {}",
                        self.codec_status.missing_items().join(", ")
                    ));
                }
            }
            if close_modal {
                self.show_codec_modal = false;
            }
        }

        if self.show_about {
            let mut close_about = false;
            egui::Window::new(format!("ℹ {}", t.about_title))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .fixed_size(Vec2::new(540.0, 380.0))
                .show(ctx, |ui| {
                    ui.heading(RichText::new("MRSee").color(heading_color));
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(270.0)
                        .show(ui, |ui| {
                            ui.label(t.about_body);
                        });
                    ui.separator();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(t.close).clicked() {
                            close_about = true;
                        }
                    });
                });
            if close_about {
                self.show_about = false;
            }
        }

        // Modal de compresión para «Guardar como» (JPEG / PNG)
        if self.show_compress_modal {
            if self.photo.is_none() {
                self.show_compress_modal = false;
            } else {
                let is_jpeg = self.compress_format == ImageFormat::Jpeg;
                let fmt_name = if is_jpeg { "JPEG" } else { "PNG" };
                let target_name = self
                    .compress_target
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();

                let mut do_save = false;
                let mut cancel = false;

                let modal_height = if self.compress_custom {
                    if is_jpeg { 385.0 } else { 320.0 }
                } else if is_jpeg {
                    295.0
                } else {
                    250.0
                };

                egui::Window::new(format!("🗜 {} — {fmt_name}", t.save_as))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .fixed_size(Vec2::new(480.0, modal_height))
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new(format!("{}: {fmt_name} — {target_name}", t.compression))
                                .strong()
                                .color(heading_color),
                        );
                        ui.add_space(4.0);

                        // Modo de grabado: tradicional o compresión personalizada
                        if ui
                            .selectable_label(
                                !self.compress_custom,
                                format!("📦 {}", t.mode_traditional),
                            )
                            .clicked()
                        {
                            self.compress_custom = false;
                        }
                        if ui
                            .selectable_label(self.compress_custom, format!("🗜 {}", t.mode_custom))
                            .clicked()
                        {
                            self.compress_custom = true;
                        }
                        ui.add_space(6.0);

                        if self.compress_custom {
                            if is_jpeg {
                                ui.label(RichText::new(t.quality_note).small().color(muted_color));
                                ui.add_space(8.0);
                                ui.label(RichText::new(t.quality).color(heading_color));
                                let presets: [(&str, u8); 4] = [
                                    (t.preset_lossless, 100),
                                    (t.preset_high, 95),
                                    (t.preset_medium, 85),
                                    (t.preset_low, 70),
                                ];
                                ui.horizontal_wrapped(|ui| {
                                    for (label, value) in presets {
                                        if ui
                                            .selectable_label(
                                                self.jpeg_quality == value,
                                                format!("{label} ({value})"),
                                            )
                                            .clicked()
                                        {
                                            self.jpeg_quality = value;
                                        }
                                    }
                                });
                                let mut q = self.jpeg_quality as f32;
                                if ui
                                    .add(
                                        egui::Slider::new(&mut q, 1.0..=100.0)
                                            .text(t.quality)
                                            .show_value(true),
                                    )
                                    .changed()
                                {
                                    self.jpeg_quality = q.round().clamp(1.0, 100.0) as u8;
                                }
                            } else {
                                ui.label(RichText::new(t.png_note).small().color(muted_color));
                                ui.add_space(8.0);
                                ui.label(RichText::new(t.compression_level).color(heading_color));
                                let presets: [(&str, u8); 3] =
                                    [(t.preset_optimal, 6), (t.preset_max, 9), (t.preset_fast, 1)];
                                ui.horizontal_wrapped(|ui| {
                                    for (label, value) in presets {
                                        if ui
                                            .selectable_label(
                                                self.png_level == value,
                                                format!("{label} ({value})"),
                                            )
                                            .clicked()
                                        {
                                            self.png_level = value;
                                        }
                                    }
                                });
                                let mut lvl = self.png_level as f32;
                                if ui
                                    .add(
                                        egui::Slider::new(&mut lvl, 1.0..=9.0)
                                            .text(t.compression_level)
                                            .show_value(true),
                                    )
                                    .changed()
                                {
                                    self.png_level = lvl.round().clamp(1.0, 9.0) as u8;
                                }
                            }
                        } else {
                            ui.label(
                                RichText::new(t.mode_traditional_note)
                                    .small()
                                    .color(muted_color),
                            );
                        }

                        ui.add_space(6.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button(format!("💾 {}", t.save)).clicked() {
                                do_save = true;
                            }
                            if ui.button(t.cancel).clicked() {
                                cancel = true;
                            }
                        });
                    });

                if do_save {
                    let options = if self.compress_custom {
                        SaveOptions {
                            jpeg_quality: if is_jpeg {
                                Some(self.jpeg_quality)
                            } else {
                                None
                            },
                            png_level: if is_jpeg { None } else { Some(self.png_level) },
                        }
                    } else {
                        // Grabado tradicional: JPEG 95 / PNG nivel 6
                        SaveOptions::default()
                    };
                    let target = self.compress_target.clone();
                    let format = self.compress_format;
                    if let Some(photo) = &mut self.photo {
                        match photo.save_as_with_options(&target, Some(format), options) {
                            Ok(_) => self.status_msg = format!("{}", target.display()),
                            Err(e) => self.status_msg = e,
                        }
                    }
                    self.show_compress_modal = false;
                }
                if cancel {
                    self.show_compress_modal = false;
                }
            }
        }

        // ── Modal OCR (PaddleOCR incrustado) ───────────────────────────────
        if self.show_ocr_modal {
            if self.photo.is_none() {
                self.show_ocr_modal = false;
            } else {
                let alive = self.ocr_thread_alive.load(Ordering::Relaxed);
                let guard = self.ocr_lines.lock().unwrap_or_else(|e| e.into_inner());
                let result: Option<Result<Vec<(String, f32)>, &String>> = guard.as_ref().map(|r| {
                    r.as_ref().map(|v| {
                        v.iter()
                            .map(|l| (l.text.clone(), l.score))
                            .collect::<Vec<(String, f32)>>()
                    })
                });
                egui::Window::new(format!("📝 {}", t.ocr))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .default_width(480.0)
                    .open(&mut self.show_ocr_modal)
                    .show(ctx, |ui| {
                        if alive {
                            ui.label(RichText::new(t.ocr_running).strong());
                            ui.add_space(6.0);
                            ui.spinner();
                            return;
                        }
                        match result {
                            Some(Ok(lines)) if !lines.is_empty() => {
                                // Texto seleccionable: el modal muestra un
                                // TextEdit multilinea (arrastre selecciona
                                // palabras/líneas, Ctrl+C copia la selección).
                                let mut buf = lines
                                    .iter()
                                    .map(|(l, _)| l.as_str())
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                let avg = lines.iter().map(|(_, s)| *s as f64).sum::<f64>()
                                    / lines.len() as f64;
                                egui::ScrollArea::vertical()
                                    .max_height(360.0)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::TextEdit::multiline(&mut buf)
                                                .font(egui::TextStyle::Monospace)
                                                .desired_rows(14)
                                                .lock_focus(true),
                                        );
                                    });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button(format!("📋 {}", t.ocr_copy)).clicked() {
                                        ctx.copy_text(buf.clone());
                                        self.status_msg = t.ocr_copied.to_string();
                                    }
                                    ui.label(RichText::new(t.ocr_hint).weak().small());
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!("{:.0}%", avg * 100.0))
                                                    .weak()
                                                    .small(),
                                            );
                                        },
                                    );
                                });
                            }
                            Some(Ok(_)) => {
                                ui.label(t.ocr_empty);
                            }
                            Some(Err(e)) => {
                                ui.label(RichText::new(e).strong().color(heading_color));
                            }
                            None => {
                                ui.label(t.ocr_empty);
                            }
                        }
                    });
            }
        }

        // Modal «Quitar fondo» — RMBG-1.4 incrustado + ONNX Runtime
        if self.show_bg_modal {
            if self.photo.is_none() {
                self.show_bg_modal = false;
            } else {
                let source = self.photo.as_ref().map(|p| p.image.clone());
                let prev_transparent = self.bg_transparent;

                // Recoger el resultado de la inferencia en segundo plano.
                // Si el hilo murió sin dejar resultado (pánico), libera el
                // estado para poder reintentar en vez de quedarse colgado.
                if let Some(r) = self.bg_result.lock().unwrap().take() {
                    self.bg_busy = false;
                    match r {
                        Ok(alpha) => {
                            self.bg_alpha = Some(alpha);
                            self.bg_dirty = true;
                            self.status_msg = t.bg_done.to_string();
                        }
                        Err(e) => self.status_msg = e,
                    }
                } else if self.bg_busy && !self.bg_thread_alive.load(Ordering::Relaxed) {
                    self.bg_busy = false;
                }

                // Reconstruir la textura de previsualización si cambió algo.
                if self.bg_dirty
                    && let Some(src) = &source
                {
                    let composed = match &self.bg_alpha {
                        Some(alpha) if self.bg_transparent => {
                            bg_engine::compose_checker(src, alpha, 16)
                        }
                        Some(alpha) => {
                            let c = self.bg_color.to_array();
                            bg_engine::compose(src, alpha, Some([c[0], c[1], c[2]]))
                        }
                        None => src.to_rgba8(),
                    };
                    let color_image = ColorImage {
                        size: [composed.width() as usize, composed.height() as usize],
                        pixels: composed
                            .pixels()
                            .map(|p| {
                                Color32::from_rgba_unmultiplied(p.0[0], p.0[1], p.0[2], p.0[3])
                            })
                            .collect(),
                    };
                    self.bg_texture =
                        Some(ctx.load_texture("bg_preview", color_image, TextureOptions::LINEAR));
                    self.bg_dirty = false;
                }

                let mut do_run = false;
                let mut do_restore = false;
                let mut do_save = false;
                let mut close_bg = false;
                let mut do_install = false;
                let mut do_update_model = false;
                let mut color_changed = false;

                egui::Window::new(format!("🎭 {}", t.remove_bg))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .default_width(560.0)
                    // «X» nativa en la esquina superior derecha.
                    .open(&mut self.show_bg_modal)
                    .show(ctx, |ui| {
                        let phase = self.bg_deps.phase();
                        match phase {
                            BgPhase::Missing { need_ort } => {
                                let _ = need_ort; // el modelo siempre va incrustado
                                ui.label(
                                    RichText::new(t.bg_need_ort).strong().color(heading_color),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "ONNX Runtime {} · ~13 MB · 100% CPU",
                                        bg_engine::ORT_VERSION
                                    ))
                                    .small()
                                    .color(muted_color),
                                );
                                ui.add_space(8.0);
                                if ui.button(format!("⬇ {}", t.bg_install)).clicked() {
                                    do_install = true;
                                }
                            }
                            BgPhase::Downloading {
                                item,
                                received,
                                total,
                            } => {
                                ui.label(
                                    RichText::new(format!("{} {item}…", t.bg_downloading))
                                        .strong()
                                        .color(heading_color),
                                );
                                ui.add_space(6.0);
                                let frac = if total > 0 {
                                    received as f32 / total as f32
                                } else {
                                    0.0
                                };
                                ui.add(egui::ProgressBar::new(frac).text(if total > 0 {
                                    format!(
                                        "{:.1} MB / {:.1} MB",
                                        received as f64 / 1e6,
                                        total as f64 / 1e6
                                    )
                                } else {
                                    format!("{:.1} MB", received as f64 / 1e6)
                                }));
                            }
                            BgPhase::Extracting(item) => {
                                ui.label(
                                    RichText::new(format!("{} {item}…", t.bg_extracting))
                                        .strong()
                                        .color(heading_color),
                                );
                                ui.add_space(6.0);
                                ui.spinner();
                            }
                            BgPhase::Checking | BgPhase::Idle => {
                                ui.label(RichText::new(t.bg_checking).color(muted_color));
                                ui.add_space(6.0);
                                ui.spinner();
                            }
                            BgPhase::Error(e) => {
                                ui.label(RichText::new(&e).color(heading_color));
                                ui.add_space(6.0);
                                if ui.button(format!("🔁 {}", t.bg_install)).clicked() {
                                    do_install = true;
                                }
                            }
                            BgPhase::Ready { ort, model } => {
                                if let Some(tex) = &self.bg_texture {
                                    ui.add(
                                        egui::Image::from_texture((tex.id(), tex.size_vec2()))
                                            .max_size(Vec2::new(520.0, 360.0)),
                                    );
                                }
                                if self.bg_busy {
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(RichText::new(t.bg_busy).color(muted_color));
                                    });
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    if ui
                                        .color_edit_button_srgba(&mut self.bg_color)
                                        .on_hover_text(t.bg_color)
                                        .changed()
                                    {
                                        color_changed = true;
                                    }
                                    ui.checkbox(&mut self.bg_transparent, t.bg_transparent);
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui.button(format!("✨ {}", t.bg_run)).clicked()
                                        && !self.bg_busy
                                    {
                                        do_run = true;
                                    }
                                    if ui.button(format!("↩ {}", t.bg_restore)).clicked() {
                                        do_restore = true;
                                    }
                                    if ui.button(format!("💾 {}", t.save)).clicked() {
                                        do_save = true;
                                    }
                                    if ui.button(format!("✖ {}", t.close)).clicked() {
                                        close_bg = true;
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .button(format!("⬇ {}", t.bg_update_model))
                                                .clicked()
                                            {
                                                do_update_model = true;
                                            }
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("{} {model}", t.bg_model_origin))
                                        .small()
                                        .color(muted_color),
                                );
                                ui.label(
                                    RichText::new(format!("ONNX Runtime: {ort}"))
                                        .small()
                                        .color(muted_color),
                                );
                                ui.label(RichText::new(t.bg_alpha_note).small().color(muted_color));
                            }
                        }
                    });

                if close_bg {
                    self.show_bg_modal = false;
                }

                if color_changed || self.bg_transparent != prev_transparent {
                    self.bg_dirty = true;
                }
                if do_restore {
                    self.bg_alpha = None;
                    self.bg_dirty = true;
                }
                if do_run && let Some(src) = &source {
                    bg_engine::ensure_ort_env();
                    self.bg_busy = true;
                    self.bg_thread_alive.store(true, Ordering::Relaxed);
                    *self.bg_result.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    let res_arc = Arc::clone(&self.bg_result);
                    let alive = Arc::clone(&self.bg_thread_alive);
                    let ctx2 = ctx.clone();
                    let src2 = src.clone();
                    std::thread::spawn(move || {
                        /// Marca el hilo como muerto al salir — también si
                        /// hay pánico, para que la UI pueda reintentar.
                        struct ThreadGuard(Arc<AtomicBool>);
                        impl Drop for ThreadGuard {
                            fn drop(&mut self) {
                                self.0.store(false, Ordering::Relaxed);
                            }
                        }
                        let _guard = ThreadGuard(alive);
                        let r = bg_engine::remove_background(&src2);
                        *res_arc.lock().unwrap() = Some(r);
                        ctx2.request_repaint();
                    });
                }
                if do_install {
                    self.bg_deps.install_async(ctx.clone());
                }
                if do_update_model {
                    self.bg_deps.update_model_async(ctx.clone());
                }
                if do_save && let Some(photo) = &self.photo {
                    let stem = photo
                        .source_path
                        .file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "imagen".to_string());
                    let picked = rfd::FileDialog::new()
                        .set_file_name(format!("{stem}.png"))
                        .add_filter("PNG (*.png)", &["png"])
                        .add_filter("WEBP (*.webp)", &["webp"])
                        .add_filter("JPEG (*.jpg, *.jpeg)", &["jpg", "jpeg"])
                        .save_file();
                    if let Some(path) = picked {
                        let ext = path
                            .extension()
                            .map(|e| e.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        let c = self.bg_color.to_array();
                        let composed = match &self.bg_alpha {
                            Some(alpha)
                                if self.bg_transparent && (ext == "png" || ext == "webp") =>
                            {
                                bg_engine::compose(&photo.image, alpha, None)
                            }
                            Some(alpha) => {
                                bg_engine::compose(&photo.image, alpha, Some([c[0], c[1], c[2]]))
                            }
                            None => photo.image.to_rgba8(),
                        };
                        let fmt = match ext.as_str() {
                            "webp" => ImageFormat::WebP,
                            "jpg" | "jpeg" => ImageFormat::Jpeg,
                            _ => ImageFormat::Png,
                        };
                        let img = DynamicImage::ImageRgba8(composed);
                        match img.save_with_format(&path, fmt) {
                            Ok(_) => self.status_msg = format!("{}", path.display()),
                            Err(e) => self.status_msg = e.to_string(),
                        }
                    }
                }
            }
        }
    }
}

fn install_cjk_font(ctx: &egui::Context) {
    let candidates: &[&str] = &[
        // Linux (Noto CJK, WenQuanYi, Droid)
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        // Windows
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        // macOS
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
    ];

    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk_fallback".to_owned(), FontData::from_owned(bytes));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("cjk_fallback".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("cjk_fallback".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_audio_visualizer(
    ui: &mut egui::Ui,
    audio: &AudioSession,
    avail: Vec2,
    mode: AudioVisualizerMode,
    is_dark: bool,
    accent_color: Color32,
    track_bg: Color32,
    muted_color: Color32,
) {
    let w = avail.x.max(180.0);
    let h = avail.y.max(120.0);
    let (rect, _resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter();

    let box_fill = if is_dark {
        Color32::from_rgb(12, 18, 32)
    } else {
        Color32::from_rgb(226, 232, 240)
    };
    painter.rect_filled(rect, Rounding::same(8.0), box_fill);
    painter.rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, track_bg));

    let pad = 16.0_f32;
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Pos2::new(rect.right() - pad, rect.bottom() - pad),
    );
    if inner.width() <= 20.0 || inner.height() <= 20.0 {
        return;
    }

    let (spec_rect, candle_rect) = match mode {
        AudioVisualizerMode::Spectrum => (Some(inner), None),
        AudioVisualizerMode::Candles => (None, Some(inner)),
        AudioVisualizerMode::Both => {
            let split_gap = 14.0_f32;
            let half_h = ((inner.height() - split_gap) * 0.5).max(30.0);
            let top_r = Rect::from_min_size(inner.min, Vec2::new(inner.width(), half_h));
            let bot_r = Rect::from_min_size(
                Pos2::new(inner.min.x, top_r.max.y + split_gap),
                Vec2::new(inner.width(), half_h),
            );
            (Some(top_r), Some(bot_r))
        }
    };

    if let Some(sr) = spec_rect {
        painter.text(
            Pos2::new(sr.left() + 4.0, sr.top() - 2.0),
            egui::Align2::LEFT_BOTTOM,
            "SPECTRUM",
            egui::FontId::proportional(11.0),
            muted_color,
        );
        let gap = 3.0_f32;
        let bar_w =
            ((sr.width() - gap * (SPECTRUM_BANDS as f32 - 1.0)) / SPECTRUM_BANDS as f32).max(2.0);
        let peak_color = if is_dark {
            Color32::from_rgb(125, 211, 252)
        } else {
            Color32::from_rgb(3, 105, 161)
        };

        for (i, &level) in audio.spectrum.iter().enumerate() {
            let bh = (sr.height() * level.clamp(0.04, 1.0)).max(3.0);
            let bx = sr.left() + i as f32 * (bar_w + gap);
            let bar_rect = Rect::from_min_max(
                Pos2::new(bx, sr.bottom() - bh),
                Pos2::new(bx + bar_w, sr.bottom()),
            );
            let c = if level > 0.65 {
                peak_color
            } else {
                accent_color
            };
            painter.rect_filled(bar_rect, Rounding::same(2.0), c);
        }
    }

    if let Some(cr) = candle_rect {
        painter.text(
            Pos2::new(cr.left() + 4.0, cr.top() - 2.0),
            egui::Align2::LEFT_BOTTOM,
            "CANDLESTICK RHYTHM",
            egui::FontId::proportional(11.0),
            muted_color,
        );
        let mid_y = cr.center().y;
        painter.line_segment(
            [Pos2::new(cr.left(), mid_y), Pos2::new(cr.right(), mid_y)],
            Stroke::new(1.0_f32, track_bg),
        );

        let gap = 4.0_f32;
        let step_w = (cr.width() / CANDLE_COUNT as f32).max(4.0);
        let body_w = (step_w - gap).max(2.0);

        let bull_color = if is_dark {
            Color32::from_rgb(52, 211, 153)
        } else {
            Color32::from_rgb(5, 150, 105)
        };
        let bear_color = if is_dark {
            Color32::from_rgb(251, 113, 133)
        } else {
            Color32::from_rgb(225, 29, 72)
        };

        let y_from_val = |v: f32| -> f32 {
            let c = v.clamp(0.05, 0.98);
            cr.bottom() - c * cr.height()
        };

        for (i, candle) in audio.candles.iter().enumerate() {
            let x_center = cr.left() + i as f32 * step_w + step_w * 0.5;
            let y_high = y_from_val(candle.high);
            let y_low = y_from_val(candle.low);
            let y_open = y_from_val(candle.open);
            let y_close = y_from_val(candle.close);

            let is_bull = candle.close >= candle.open;
            let color = if is_bull { bull_color } else { bear_color };

            painter.line_segment(
                [Pos2::new(x_center, y_high), Pos2::new(x_center, y_low)],
                Stroke::new(1.5_f32, color),
            );

            let top_y = y_open.min(y_close);
            let bot_y = y_open.max(y_close).max(top_y + 3.0);
            let body_rect = Rect::from_min_max(
                Pos2::new(x_center - body_w * 0.5, top_y),
                Pos2::new(x_center + body_w * 0.5, bot_y),
            );
            painter.rect_filled(body_rect, Rounding::same(2.0), color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_audio_controls(
    ui: &mut egui::Ui,
    audio: &mut AudioSession,
    timeline_ratio: &mut f64,
    fullscreen: &mut bool,
    ctx: &egui::Context,
    lang: Language,
    track_bg: Color32,
    accent_color: Color32,
    muted_color: Color32,
) {
    let t = tr(lang);

    ui.horizontal(|ui| {
        let play_label = if audio.playing {
            format!("⏸ {}", t.pause)
        } else {
            format!("▶ {}", t.play)
        };
        if ui.button(play_label).clicked() {
            let next_play = !audio.playing;
            audio.set_playing(next_play, ctx);
        }

        let loop_label = if audio.looping {
            format!("🔁 {}", t.loop_on)
        } else {
            format!("🔁 {}", t.loop_off)
        };
        if ui.button(loop_label).clicked() {
            audio.set_looping(!audio.looping, ctx);
        }

        let vol_icon = if audio.volume <= 0.01 {
            "🔇"
        } else if audio.volume < 0.5 {
            "🔉"
        } else {
            "🔊"
        };
        ui.label(RichText::new(vol_icon).color(muted_color));
        let mut vol_pct = (audio.volume * 100.0).round();
        if ui
            .add(
                egui::Slider::new(&mut vol_pct, 0.0..=150.0)
                    .suffix("%")
                    .show_value(true)
                    .clamping(egui::SliderClamping::Always),
            )
            .changed()
        {
            audio.set_volume(vol_pct / 100.0);
        }

        if ui.button(format!("⛶ {}", t.fullscreen)).clicked() {
            *fullscreen = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }

        if audio.duration_secs > 0.0 {
            ui.label(format!(
                "{:.1}s / {:.1}s",
                audio.position_secs, audio.duration_secs
            ));
        } else {
            ui.label(format!("{}: {:.1}s", t.position, audio.position_secs));
        }
    });

    let bar_width = ui.available_width().max(120.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(bar_width, 18.0), Sense::click_and_drag());
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let ratio = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
        *timeline_ratio = ratio;
        audio.seek_ratio(ratio, ctx);
    }

    let progress = (*timeline_ratio).clamp(0.0, 1.0) as f32;

    ui.painter()
        .rect_filled(rect, Rounding::same(4.0), track_bg);
    let mut fill_rect = rect;
    fill_rect.set_width(rect.width() * progress);
    ui.painter()
        .rect_filled(fill_rect, Rounding::same(4.0), accent_color);
}

#[allow(clippy::too_many_arguments)]
fn render_video_controls(
    ui: &mut egui::Ui,
    video: &mut VideoSession,
    timeline_ratio: &mut f64,
    fullscreen: &mut bool,
    ctx: &egui::Context,
    lang: Language,
    track_bg: Color32,
    accent_color: Color32,
    muted_color: Color32,
) {
    let t = tr(lang);

    ui.horizontal(|ui| {
        let play_label = if video.playing {
            format!("⏸ {}", t.pause)
        } else {
            format!("▶ {}", t.play)
        };
        if ui.button(play_label).clicked() {
            let next_play = !video.playing;
            video.set_playing(next_play, ctx);
        }

        let loop_label = if video.looping {
            format!("🔁 {}", t.loop_on)
        } else {
            format!("🔁 {}", t.loop_off)
        };
        if ui.button(loop_label).clicked() {
            video.set_looping(!video.looping, ctx);
        }

        ui.label(format!("{}:", t.speed));
        for spd in [0.5_f64, 1.0, 1.5, 2.0] {
            let active = (video.speed - spd).abs() < 0.01;
            if ui.selectable_label(active, format!("{spd:.1}x")).clicked() {
                video.set_speed(spd, ctx);
            }
        }

        let vol_icon = if video.volume <= 0.01 {
            "🔇"
        } else if video.volume < 0.5 {
            "🔉"
        } else {
            "🔊"
        };
        ui.label(RichText::new(vol_icon).color(muted_color));
        let mut vol_pct = (video.volume * 100.0).round();
        if ui
            .add(
                egui::Slider::new(&mut vol_pct, 0.0..=150.0)
                    .suffix("%")
                    .show_value(true)
                    .clamping(egui::SliderClamping::Always),
            )
            .changed()
        {
            video.set_volume(vol_pct / 100.0);
        }

        if ui.button(format!("⛶ {}", t.fullscreen)).clicked() {
            *fullscreen = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }

        if video.duration_secs > 0.0 {
            ui.label(format!(
                "{:.1}s / {:.1}s",
                video.position_secs, video.duration_secs
            ));
        } else {
            ui.label(format!("{}: {:.1}s", t.position, video.position_secs));
        }
    });

    let bar_width = ui.available_width().max(120.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(bar_width, 18.0), Sense::click_and_drag());
    if (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let ratio = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
        *timeline_ratio = ratio;
        video.seek_ratio(ratio, ctx);
    }

    let progress = (*timeline_ratio).clamp(0.0, 1.0) as f32;

    ui.painter()
        .rect_filled(rect, Rounding::same(4.0), track_bg);
    let mut fill_rect = rect;
    fill_rect.set_width(rect.width() * progress);
    ui.painter()
        .rect_filled(fill_rect, Rounding::same(4.0), accent_color);
}

fn fit_aspect_ratio(img_size: Vec2, box_size: Vec2) -> Vec2 {
    if img_size.x <= 0.0 || img_size.y <= 0.0 || box_size.x <= 0.0 || box_size.y <= 0.0 {
        return Vec2::new(100.0, 100.0);
    }
    let scale = (box_size.x / img_size.x)
        .min(box_size.y / img_size.y)
        .max(0.05);
    Vec2::new(img_size.x * scale, img_size.y * scale)
}

fn apply_theme(ctx: &egui::Context, theme: AppTheme) {
    match theme {
        AppTheme::Dark => {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = Color32::from_rgb(15, 23, 42);
            visuals.window_fill = Color32::from_rgb(15, 23, 42);
            visuals.extreme_bg_color = Color32::from_rgb(9, 13, 22);
            visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(24, 34, 54);
            visuals.widgets.noninteractive.fg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240));
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 41, 59);
            visuals.widgets.inactive.fg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(241, 245, 249));
            visuals.widgets.hovered.bg_fill = Color32::from_rgb(51, 65, 85);
            visuals.widgets.active.bg_fill = Color32::from_rgb(2, 132, 199);
            visuals.selection.bg_fill = Color32::from_rgb(3, 105, 161);
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(125, 211, 252));
            ctx.set_visuals(visuals);
        }
        AppTheme::Light => {
            let mut visuals = egui::Visuals::light();
            visuals.panel_fill = Color32::from_rgb(241, 245, 249);
            visuals.window_fill = Color32::from_rgb(248, 250, 252);
            visuals.extreme_bg_color = Color32::from_rgb(255, 255, 255);
            visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(226, 232, 240);
            visuals.widgets.noninteractive.fg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(15, 23, 42));
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(255, 255, 255);
            visuals.widgets.inactive.fg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(15, 23, 42));
            visuals.widgets.hovered.bg_fill = Color32::from_rgb(203, 213, 225);
            visuals.widgets.active.bg_fill = Color32::from_rgb(2, 132, 199);
            visuals.selection.bg_fill = Color32::from_rgb(186, 230, 253);
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(2, 132, 199));
            ctx.set_visuals(visuals);
        }
    }
}
