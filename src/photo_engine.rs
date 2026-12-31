use egui::{ColorImage, TextureHandle, TextureOptions};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType as PngCompression, FilterType as PngFilter, PngEncoder};
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, GenericImageView, ImageEncoder, ImageFormat};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Nivel de compresión elegido en «Guardar como».
/// `jpeg_quality`: 1–100 (100 = sin pérdida apreciable).
/// `png_level`: 1–9 (PNG siempre es sin pérdida; el nivel solo varía el tamaño).
#[derive(Clone, Copy, Debug, Default)]
pub struct SaveOptions {
    pub jpeg_quality: Option<u8>,
    pub png_level: Option<u8>,
}

pub struct PhotoSession {
    pub source_path: PathBuf,
    pub image: DynamicImage,
    pub texture: Option<TextureHandle>,
    pub metadata: BTreeMap<String, String>,
    pub dirty: bool,
}

impl PhotoSession {
    pub fn load(path: &Path, ctx: &egui::Context) -> Result<Self, String> {
        let img = image::open(path).map_err(|e| format!("Error abriendo imagen: {e}"))?;
        let mut metadata = BTreeMap::new();

        let (w, h) = img.dimensions();
        metadata.insert("Ancho".to_string(), format!("{w} px"));
        metadata.insert("Alto".to_string(), format!("{h} px"));
        metadata.insert("Color".to_string(), format!("{:?}", img.color()));

        if let Ok(meta) = fs::metadata(path) {
            metadata.insert("Tamaño (bytes)".to_string(), meta.len().to_string());
        }
        if let Some(ext) = path.extension() {
            metadata.insert("Formato".to_string(), ext.to_string_lossy().to_uppercase());
        }

        let mut session = Self {
            source_path: path.to_path_buf(),
            image: img,
            texture: None,
            metadata,
            dirty: false,
        };
        session.rebuild_texture(ctx);
        Ok(session)
    }

    fn sync_dimensions_meta(&mut self) {
        let (w, h) = self.image.dimensions();
        self.metadata.insert("Ancho".to_string(), format!("{w} px"));
        self.metadata.insert("Alto".to_string(), format!("{h} px"));
    }

    pub fn rebuild_texture(&mut self, ctx: &egui::Context) {
        let rgba = self.image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_image =
            ColorImage::from_rgba_unmultiplied(size, rgba.as_flat_samples().as_slice());
        let name = format!("mrsee_photo_{}", self.source_path.to_string_lossy());
        self.texture = Some(ctx.load_texture(name, color_image, TextureOptions::LINEAR));
    }

    pub fn rotate_90(&mut self, ctx: &egui::Context) {
        self.image = self.image.rotate90();
        self.sync_dimensions_meta();
        self.dirty = true;
        self.rebuild_texture(ctx);
    }

    pub fn flip_horizontal(&mut self, ctx: &egui::Context) {
        self.image = self.image.fliph();
        self.dirty = true;
        self.rebuild_texture(ctx);
    }

    pub fn resize_image(
        &mut self,
        new_w: u32,
        new_h: u32,
        keep_aspect: bool,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if new_w == 0 || new_h == 0 {
            return Err("Ancho y alto deben ser mayores a 0".to_string());
        }
        self.image = if keep_aspect {
            self.image.resize(new_w, new_h, FilterType::Lanczos3)
        } else {
            self.image.resize_exact(new_w, new_h, FilterType::Lanczos3)
        };
        self.sync_dimensions_meta();
        self.dirty = true;
        self.rebuild_texture(ctx);
        Ok(())
    }

    pub fn crop_image(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let (img_w, img_h) = self.image.dimensions();
        if w == 0 || h == 0 {
            return Err("El ancho y alto del recorte deben ser mayores a 0".to_string());
        }
        if x >= img_w || y >= img_h {
            return Err("Las coordenadas X/Y exceden el tamaño de la imagen".to_string());
        }
        let max_w = img_w - x;
        let max_h = img_h - y;
        let crop_w = w.min(max_w);
        let crop_h = h.min(max_h);

        self.image = self.image.crop_imm(x, y, crop_w, crop_h);
        self.sync_dimensions_meta();
        self.dirty = true;
        self.rebuild_texture(ctx);
        Ok(())
    }

    pub fn clear_metadata(&mut self) {
        self.metadata.clear();
        self.sync_dimensions_meta();
        self.dirty = true;
    }

    pub fn save(&mut self) -> Result<(), String> {
        let target = self.source_path.clone();
        self.save_as(&target, None)
    }

    pub fn save_as(
        &mut self,
        target: &Path,
        fallback_format: Option<ImageFormat>,
    ) -> Result<(), String> {
        self.save_as_with_options(target, fallback_format, SaveOptions::default())
    }

    pub fn save_as_with_options(
        &mut self,
        target: &Path,
        fallback_format: Option<ImageFormat>,
        options: SaveOptions,
    ) -> Result<(), String> {
        let mut out_path = target.to_path_buf();
        let format = ImageFormat::from_path(&out_path)
            .ok()
            .or(fallback_format)
            .unwrap_or(ImageFormat::Png);

        if out_path.extension().is_none() {
            let ext = match format {
                ImageFormat::Jpeg => "jpg",
                ImageFormat::Png => "png",
                ImageFormat::WebP => "webp",
                ImageFormat::Bmp => "bmp",
                ImageFormat::Gif => "gif",
                _ => "png",
            };
            out_path.set_extension(ext);
        }

        let img_to_save = if matches!(format, ImageFormat::Jpeg) {
            DynamicImage::ImageRgb8(self.image.to_rgb8())
        } else {
            self.image.clone()
        };

        let (w, h) = img_to_save.dimensions();

        match format {
            ImageFormat::Jpeg => {
                let quality = options.jpeg_quality.unwrap_or(95).clamp(1, 100);
                let file = fs::File::create(&out_path)
                    .map_err(|e| format!("Error guardando imagen: {e}"))?;
                let mut writer = BufWriter::new(file);
                let rgb = img_to_save.to_rgb8();
                JpegEncoder::new_with_quality(&mut writer, quality)
                    .write_image(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
                    .map_err(|e| format!("Error guardando imagen: {e}"))?;
                writer
                    .flush()
                    .map_err(|e| format!("Error guardando imagen: {e}"))?;
            }
            ImageFormat::Png => {
                let level = options.png_level.unwrap_or(6).clamp(1, 9);
                let file = fs::File::create(&out_path)
                    .map_err(|e| format!("Error guardando imagen: {e}"))?;
                let mut writer = BufWriter::new(file);
                let rgba = img_to_save.to_rgba8();
                PngEncoder::new_with_quality(
                    &mut writer,
                    PngCompression::Level(level),
                    PngFilter::Adaptive,
                )
                .write_image(rgba.as_raw(), w, h, ExtendedColorType::Rgba8)
                .map_err(|e| format!("Error guardando imagen: {e}"))?;
                writer
                    .flush()
                    .map_err(|e| format!("Error guardando imagen: {e}"))?;
            }
            _ => {
                img_to_save
                    .save_with_format(&out_path, format)
                    .map_err(|e| format!("Error guardando imagen: {e}"))?;
            }
        }

        self.source_path = out_path.clone();
        if let Some(ext) = out_path.extension() {
            self.metadata
                .insert("Formato".to_string(), ext.to_string_lossy().to_uppercase());
        }
        if let Ok(meta) = fs::metadata(&out_path) {
            self.metadata
                .insert("Tamaño (bytes)".to_string(), meta.len().to_string());
        }
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageBuffer;
    use image::Rgba;

    fn session() -> PhotoSession {
        let img = DynamicImage::ImageRgba8(ImageBuffer::from_fn(128, 128, |x, y| {
            Rgba([(x * 2) as u8, (y * 2) as u8, ((x + y) % 256) as u8, 255])
        }));
        PhotoSession {
            source_path: PathBuf::from("/tmp/mrsee_test.png"),
            image: img,
            texture: None,
            metadata: BTreeMap::new(),
            dirty: false,
        }
    }

    #[test]
    fn jpeg_quality_reduces_size() {
        let mut s = session();
        let hi = std::env::temp_dir().join("mrsee_test_q100.jpg");
        let lo = std::env::temp_dir().join("mrsee_test_q30.jpg");
        s.save_as_with_options(
            &hi,
            Some(ImageFormat::Jpeg),
            SaveOptions {
                jpeg_quality: Some(100),
                png_level: None,
            },
        )
        .unwrap();
        s.save_as_with_options(
            &lo,
            Some(ImageFormat::Jpeg),
            SaveOptions {
                jpeg_quality: Some(30),
                png_level: None,
            },
        )
        .unwrap();
        assert!(fs::metadata(&hi).unwrap().len() > fs::metadata(&lo).unwrap().len());
        fs::remove_file(&hi).ok();
        fs::remove_file(&lo).ok();
    }

    #[test]
    fn png_level_changes_size_but_stays_valid() {
        let mut s = session();
        let fast = std::env::temp_dir().join("mrsee_test_png1.png");
        let best = std::env::temp_dir().join("mrsee_test_png9.png");
        s.save_as_with_options(
            &fast,
            Some(ImageFormat::Png),
            SaveOptions {
                jpeg_quality: None,
                png_level: Some(1),
            },
        )
        .unwrap();
        s.save_as_with_options(
            &best,
            Some(ImageFormat::Png),
            SaveOptions {
                jpeg_quality: None,
                png_level: Some(9),
            },
        )
        .unwrap();
        // Ambos PNG válidos (cabeecera + firma)
        assert_eq!(&fs::read(&fast).unwrap()[..4], &[137, 80, 78, 71]);
        assert_eq!(&fs::read(&best).unwrap()[..4], &[137, 80, 78, 71]);
        // Nivel 9 comprime al menos tanto como el 1 en esta imagen sintética
        assert!(fs::metadata(&best).unwrap().len() <= fs::metadata(&fast).unwrap().len());
        fs::remove_file(&fast).ok();
        fs::remove_file(&best).ok();
    }
}
