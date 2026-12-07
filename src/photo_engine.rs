use egui::{ColorImage, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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

        img_to_save
            .save_with_format(&out_path, format)
            .map_err(|e| format!("Error guardando imagen: {e}"))?;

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
