use crate::i18n::Texts;
use egui::{Color32, Pos2, Rounding, Sense, Stroke, Vec2};
use image::{DynamicImage, Rgba, RgbaImage};

#[derive(Clone, Debug, PartialEq)]
pub struct LevelsState {
    pub black: u8,
    pub gamma: f32,
    pub white: u8,
    pub preview: bool,
    pub open: bool,
}

impl Default for LevelsState {
    fn default() -> Self {
        Self {
            black: 0,
            gamma: 1.0,
            white: 255,
            preview: true,
            open: false,
        }
    }
}

impl LevelsState {
    pub fn reset(&mut self) {
        self.black = 0;
        self.gamma = 1.0;
        self.white = 255;
    }

    pub fn is_identity(&self) -> bool {
        self.black == 0 && self.white == 255 && (self.gamma - 1.0).abs() < 0.001
    }

    /// Calcula el punto negro y blanco automáticamente ignorando un pequeño porcentaje de extremos.
    pub fn auto_adjust(&mut self, histogram: &[u32; 256], clip_percent: f32) {
        let total_pixels: u32 = histogram.iter().sum();
        if total_pixels == 0 {
            self.reset();
            return;
        }

        let clip_count =
            ((total_pixels as f32) * (clip_percent.clamp(0.0, 10.0) / 100.0)).round() as u32;

        let mut cumulative_low = 0u32;
        let mut new_black = 0u8;
        for (i, &count) in histogram.iter().enumerate() {
            cumulative_low += count;
            if cumulative_low > clip_count {
                new_black = i as u8;
                break;
            }
        }

        let mut cumulative_high = 0u32;
        let mut new_white = 255u8;
        for (i, &count) in histogram.iter().enumerate().rev() {
            cumulative_high += count;
            if cumulative_high > clip_count {
                new_white = i as u8;
                break;
            }
        }

        if new_white <= new_black {
            new_white = new_black.saturating_add(1).max(1);
        }

        self.black = new_black;
        self.white = new_white;
        self.gamma = 1.0;
    }

    /// Genera una tabla LUT de 256 entradas para transformar píxeles de forma rápida.
    pub fn build_lut(&self) -> [u8; 256] {
        let mut lut = [0u8; 256];
        let black_f = self.black as f32;
        let white_f = self.white as f32;
        let range = (white_f - black_f).max(1.0);
        let inv_gamma = 1.0 / self.gamma.clamp(0.10, 3.00);

        for (idx, entry) in lut.iter_mut().enumerate() {
            let val = idx as f32;
            if val <= black_f {
                *entry = 0;
            } else if val >= white_f {
                *entry = 255;
            } else {
                let normalized = ((val - black_f) / range).clamp(0.0, 1.0);
                let adjusted = normalized.powf(inv_gamma);
                *entry = (adjusted * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }

        lut
    }
}

/// Calcula el histograma de luminancia (0..=255) desde cualquier `DynamicImage`.
pub fn compute_histogram_dynamic(img: &DynamicImage) -> [u32; 256] {
    let rgba = img.to_rgba8();
    compute_histogram(&rgba)
}

/// Calcula el histograma de luminancia (0..=255) de una imagen RGBA.
pub fn compute_histogram(img: &RgbaImage) -> [u32; 256] {
    let mut hist = [0u32; 256];
    for pixel in img.pixels() {
        let [r, g, b, _] = pixel.0;
        let luma = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32)
            .round()
            .clamp(0.0, 255.0) as usize;
        hist[luma] += 1;
    }
    hist
}

/// Aplica una LUT a una `DynamicImage` devolviendo una nueva `DynamicImage::ImageRgba8`.
pub fn apply_lut_to_dynamic(img: &DynamicImage, lut: &[u8; 256]) -> DynamicImage {
    let rgba = img.to_rgba8();
    DynamicImage::ImageRgba8(apply_lut_to_image(&rgba, lut))
}

/// Aplica una LUT a una copia nueva de la imagen RGBA sin modificar el original.
pub fn apply_lut_to_image(img: &RgbaImage, lut: &[u8; 256]) -> RgbaImage {
    let mut out = img.clone();
    for pixel in out.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        *pixel = Rgba([lut[r as usize], lut[g as usize], lut[b as usize], a]);
    }
    out
}

pub struct LevelsUiResponse {
    pub changed: bool,
    pub apply_requested: bool,
    pub closed: bool,
}

/// Escucha el atajo Ctrl + L (solo si hay imagen activa y no hay modales bloqueantes).
pub fn handle_levels_shortcut(
    ctx: &egui::Context,
    state: &mut LevelsState,
    has_photo: bool,
    modal_blocking: bool,
) -> bool {
    if !has_photo || modal_blocking {
        return false;
    }
    let triggered = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::L));
    if triggered {
        state.open = !state.open;
        return true;
    }
    false
}

/// Dibuja la ventana de ajuste de niveles en `egui` respetando el idioma activo.
pub fn show_levels_window(
    ctx: &egui::Context,
    state: &mut LevelsState,
    histogram: &[u32; 256],
    t: &Texts,
) -> LevelsUiResponse {
    let mut response = LevelsUiResponse {
        changed: false,
        apply_requested: false,
        closed: false,
    };

    if !state.open {
        return response;
    }

    let mut is_open = state.open;

    egui::Window::new(t.levels_window_title)
        .id(egui::Id::new("mrsee_levels_window"))
        .open(&mut is_open)
        .resizable(false)
        .collapsible(false)
        .default_width(310.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.checkbox(&mut state.preview, t.levels_preview).changed() {
                    response.changed = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(t.levels_auto)
                        .on_hover_text(t.levels_auto_hint)
                        .clicked()
                    {
                        state.auto_adjust(histogram, 0.5);
                        response.changed = true;
                    }
                });
            });

            ui.separator();

            draw_histogram(ui, histogram, state.black, state.white);

            ui.add_space(8.0);

            // Control 1: Negros
            let max_black = state.white.saturating_sub(1);
            if state.black > max_black {
                state.black = max_black;
            }
            if ui
                .add(
                    egui::Slider::new(&mut state.black, 0..=max_black)
                        .text(t.levels_blacks)
                        .clamping(egui::SliderClamping::Always),
                )
                .changed()
            {
                response.changed = true;
            }

            // Control 2: Grises (Gamma)
            if ui
                .add(
                    egui::Slider::new(&mut state.gamma, 0.10..=3.00)
                        .text(t.levels_grays)
                        .logarithmic(true)
                        .custom_formatter(|v, _| format!("{v:.2}")),
                )
                .changed()
            {
                response.changed = true;
            }

            // Control 3: Blancos
            let min_white = state.black.saturating_add(1);
            if state.white < min_white {
                state.white = min_white;
            }
            if ui
                .add(
                    egui::Slider::new(&mut state.white, min_white..=255)
                        .text(t.levels_whites)
                        .clamping(egui::SliderClamping::Always),
                )
                .changed()
            {
                response.changed = true;
            }

            ui.add_space(10.0);
            ui.separator();

            ui.horizontal(|ui| {
                if ui.button(t.levels_reset).clicked() {
                    state.reset();
                    response.changed = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t.apply).clicked() {
                        response.apply_requested = true;
                    }
                });
            });
        });

    if !is_open && state.open {
        response.closed = true;
    }
    state.open = is_open;
    response
}

fn draw_histogram(ui: &mut egui::Ui, histogram: &[u32; 256], black: u8, white: u8) {
    let desired_size = Vec2::new(ui.available_width().max(220.0), 74.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, Sense::hover());
    let painter = ui.painter_at(rect);

    let visuals = ui.visuals();
    painter.rect_filled(rect, Rounding::same(4.0), visuals.extreme_bg_color);
    painter.rect_stroke(
        rect,
        Rounding::same(4.0),
        visuals.widgets.noninteractive.bg_stroke,
    );

    let max_val = (*histogram.iter().max().unwrap_or(&1)).max(1) as f32;
    let bar_color = visuals
        .widgets
        .inactive
        .fg_stroke
        .color
        .gamma_multiply(0.75);

    for (i, &count) in histogram.iter().enumerate().take(256) {
        let norm_x = i as f32 / 255.0;
        let x = egui::lerp(rect.left()..=rect.right(), norm_x);
        let h = (count as f32 / max_val) * (rect.height() - 4.0);
        if h > 0.0 {
            painter.line_segment(
                [
                    Pos2::new(x, rect.bottom() - 2.0),
                    Pos2::new(x, rect.bottom() - 2.0 - h),
                ],
                Stroke::new(1.0_f32, bar_color),
            );
        }
    }

    let black_x = egui::lerp(rect.left()..=rect.right(), black as f32 / 255.0);
    let white_x = egui::lerp(rect.left()..=rect.right(), white as f32 / 255.0);

    painter.line_segment(
        [
            Pos2::new(black_x, rect.top()),
            Pos2::new(black_x, rect.bottom()),
        ],
        Stroke::new(1.5_f32, Color32::from_rgb(56, 189, 248)),
    );
    painter.line_segment(
        [
            Pos2::new(white_x, rect.top()),
            Pos2::new(white_x, rect.bottom()),
        ],
        Stroke::new(1.5_f32, Color32::from_rgb(250, 204, 21)),
    );
}
