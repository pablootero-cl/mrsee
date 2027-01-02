//! Motor de quitar fondo: dependencias ONNX Runtime + modelo RMBG-1.4.
//!
//! Detecta si las dependencias existen (junto al ejecutable, en el directorio
//! de datos o en el sistema) y, si faltan, las descarga con progreso.
//! La inferencia corre en un hilo aparte y devuelve la máscara alfa.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use image::{DynamicImage, ImageBuffer, Luma, Rgba, imageops::FilterType};
use ndarray::Array;
use ort::{
    inputs,
    session::{Session, builder::GraphOptimizationLevel},
    value::TensorRef,
};

/// Modelo RMBG-1.4 cuantizado INCROSTADO en el binario (44 MB, corre 100% CPU).
/// No necesita descarga ni verificación: viaja dentro del ejecutable.
pub const EMBEDDED_MODEL: &[u8] = include_bytes!("../assets/rmbg-quantized.onnx");

/// Origen del modelo: incrustado en el binario o descargado (actualización del usuario).
#[derive(Clone, Debug)]
pub enum ModelSource {
    Embedded,
    Downloaded(PathBuf),
}

/// Versión de ONNX Runtime emparejada con `ort` 2.0.x (fallback fijado).
pub const ORT_VERSION: &str = "1.32.0";

/// Resultado de una inferencia: máscara de alfa u error legible.
pub type BgResult = Result<ImageBuffer<Luma<u8>, Vec<u8>>, String>;

/// URL fijada de reserva si la API de GitHub falla.
const RMBG_MODEL_URL: &str = "https://huggingface.co/briaai/RMBG-1.4/resolve/main/onnx/model.onnx";
const ORT_LINUX_URL: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-linux-x64-1.32.0.tgz";
const ORT_WINDOWS_URL: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip";

/// Resuelve la URL del asset más reciente de ONNX Runtime en GitHub Releases.
/// Devuelve (url, nombre_de_archivo). Fija v1.32.0 si la API falla.
pub fn ort_release_url() -> (String, String) {
    let fallback = if cfg!(windows) {
        (
            ORT_WINDOWS_URL.to_string(),
            "onnxruntime-win-x64-1.32.0.zip".to_string(),
        )
    } else {
        (
            ORT_LINUX_URL.to_string(),
            "onnxruntime-linux-x64-1.32.0.tgz".to_string(),
        )
    };

    let want = if cfg!(windows) {
        "onnxruntime-win-x64-"
    } else {
        "onnxruntime-linux-x64-"
    };
    let ext = if cfg!(windows) { ".zip" } else { ".tgz" };

    let resp = match agent()
        .get("https://api.github.com/repos/microsoft/onnxruntime/releases/latest")
        .set(
            "User-Agent",
            &format!("MRSee/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
    {
        Ok(r) => r,
        Err(_) => return fallback,
    };
    let body: serde_json::Value = match resp.into_json() {
        Ok(v) => v,
        Err(_) => return fallback,
    };
    let assets = body.get("assets").and_then(|a| a.as_array());
    let Some(assets) = assets else {
        return fallback;
    };
    // Preferir el asset exacto de la plataforma; si no, cualquier .zip/.tgz de x64.
    for asset in assets {
        let Some(name) = asset.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        let Some(url) = asset.get("browser_download_url").and_then(|u| u.as_str()) else {
            continue;
        };
        if name.starts_with(want) && name.ends_with(ext) && !name.contains("gpu") {
            return (url.to_string(), name.to_string());
        }
    }
    fallback
}

/// Resuelve la última versión del modelo RMBG-1.4 en Hugging Face vía su API
/// (sha del último commit) y devuelve la URL de descarga. Fija main si falla.
pub fn rmbg_model_url() -> String {
    let resp = match agent()
        .get("https://huggingface.co/api/models/briaai/RMBG-1.4")
        .set(
            "User-Agent",
            &format!("MRSee/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
    {
        Ok(r) => r,
        Err(_) => return RMBG_MODEL_URL.to_string(),
    };
    let body: serde_json::Value = match resp.into_json() {
        Ok(v) => v,
        Err(_) => return RMBG_MODEL_URL.to_string(),
    };
    match body.get("sha").and_then(|s| s.as_str()) {
        Some(sha) if !sha.is_empty() => {
            format!("https://huggingface.co/briaai/RMBG-1.4/resolve/{sha}/onnx/model.onnx")
        }
        _ => RMBG_MODEL_URL.to_string(),
    }
}

/// Directorio de datos de MRSee (modelos + dylib descargadas).
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            return dir.join("mrsee-data");
        }
        return PathBuf::from("mrsee-data");
    }
    #[cfg(target_os = "macos")]
    {
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Library/Application Support/MRSee");
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()) {
            return PathBuf::from(xdg).join("mrsee");
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".local/share/mrsee")
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(|p| p.to_path_buf())
}

/// Busca la dylib de ONNX Runtime: ejecutable → datos → sistema.
pub fn find_ort_lib() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe_dir() {
        candidates.push(dir.join(if cfg!(windows) {
            "onnxruntime.dll"
        } else {
            "libonnxruntime.so"
        }));
        candidates.push(dir.join("mrsee-data/ort").join(if cfg!(windows) {
            "onnxruntime.dll"
        } else {
            "libonnxruntime.so.1.32.0"
        }));
    }
    candidates.push(data_dir().join("ort").join(if cfg!(windows) {
        "onnxruntime.dll"
    } else {
        "libonnxruntime.so.1.32.0"
    }));

    for c in &candidates {
        if c.is_file() {
            return Some(c.clone());
        }
    }

    // Sistema (solo Unix): librería del sistema en rutas estándar.
    #[cfg(not(windows))]
    {
        for root in [
            "/usr/lib",
            "/usr/lib64",
            "/usr/local/lib",
            "/usr/lib/x86_64-linux-gnu",
        ] {
            let base = Path::new(root);
            if let Ok(entries) = std::fs::read_dir(base) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with("libonnxruntime.so") {
                        return Some(entry.path());
                    }
                }
            }
        }
    }
    None
}

/// Busca el modelo RMBG-1.4 descargado (actualización del usuario).
pub fn find_model() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe_dir() {
        candidates.push(dir.join("models/rmbg.onnx"));
        candidates.push(dir.join("mrsee-data/models/rmbg.onnx"));
    }
    candidates.push(data_dir().join("models/rmbg.onnx"));
    candidates.into_iter().find(|p| p.is_file())
}

/// Origen del modelo: el descargado tiene prioridad; si no existe,
/// se usa el incrustado en el binario (nunca falta).
pub fn model_source() -> ModelSource {
    find_model()
        .map(ModelSource::Downloaded)
        .unwrap_or(ModelSource::Embedded)
}

impl ModelSource {
    /// Descripción para mostrar al usuario.
    pub fn describe(&self) -> String {
        match self {
            ModelSource::Embedded => "incrustado (44 MB)".to_string(),
            ModelSource::Downloaded(p) => format!("descargado ({})", p.display()),
        }
    }
}

/// Fija ORT_DYLIB_PATH si la dylib existe; devuelve la ruta encontrada.
pub fn ensure_ort_env() -> Option<PathBuf> {
    let path = find_ort_lib()?;
    // unsafe: edition 2024 exige bloque unsafe para set_var.
    unsafe { std::env::set_var("ORT_DYLIB_PATH", &path) };
    Some(path)
}

#[derive(Clone, Debug)]
pub enum BgPhase {
    Idle,
    Checking,
    /// Dependencias completas: (ruta dylib, descripción del modelo).
    Ready {
        ort: String,
        model: String,
    },
    /// Falta la dylib de ONNX Runtime (el modelo va incrustado en el binario).
    Missing {
        /// `true` cuando falta la dylib de ONNX Runtime (el modelo va incrustado).
        need_ort: bool,
    },
    Downloading {
        item: String,
        received: u64,
        total: u64,
    },
    Extracting(String),
    Error(String),
}

pub struct BgDeps {
    pub state: Arc<Mutex<BgPhase>>,
}

impl BgDeps {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(BgPhase::Idle)),
        }
    }

    pub fn phase(&self) -> BgPhase {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(BgPhase::Idle)
    }

    fn set(&self, phase: BgPhase) {
        if let Ok(mut guard) = self.state.lock() {
            *guard = phase;
        }
    }

    /// Comprueba qué dependencias faltan (síncrono, barato).
    /// El modelo RMBG-1.4 va incrustado en el binario: nunca falta.
    pub fn check(&self) -> BgPhase {
        self.set(BgPhase::Checking);
        let ort = find_ort_lib();
        let phase = match ort {
            Some(o) => BgPhase::Ready {
                ort: o.to_string_lossy().into_owned(),
                model: model_source().describe(),
            },
            None => BgPhase::Missing { need_ort: true },
        };
        self.set(phase.clone());
        phase
    }

    /// Actualiza el modelo descargando la última versión de Hugging Face
    /// (queda con prioridad sobre el incrustado). Corre en un hilo.
    pub fn update_model_async(&self, ctx: egui::Context) {
        self.set(BgPhase::Downloading {
            item: "RMBG-1.4".to_string(),
            received: 0,
            total: 0,
        });
        ctx.request_repaint();

        let state = Arc::clone(&self.state);
        thread::spawn(move || {
            let url = rmbg_model_url();
            let result = download_to(
                &url,
                &data_dir().join("models/rmbg.onnx"),
                "RMBG-1.4",
                &state,
            );
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            *guard = match result {
                Ok(_) => BgPhase::Ready {
                    ort: find_ort_lib()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    model: model_source().describe(),
                },
                Err(err) => BgPhase::Error(err),
            };
            ctx.request_repaint();
        });
    }

    /// Descarga lo que falta en un hilo; cada fase se publica en `state`.
    pub fn install_async(&self, ctx: egui::Context) {
        self.set(BgPhase::Checking);
        ctx.request_repaint();

        let state = Arc::clone(&self.state);
        thread::spawn(move || {
            let result = install_missing(&state);
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            *guard = match result {
                Ok(()) => BgPhase::Ready {
                    ort: find_ort_lib()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    model: model_source().describe(),
                },
                Err(err) => BgPhase::Error(err),
            };
            ctx.request_repaint();
        });
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(120))
        .build()
}

fn download_to(
    url: &str,
    dest: &Path,
    item: &str,
    state: &Arc<Mutex<BgPhase>>,
) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Error creando {}: {e}", parent.display()))?;
    }
    let resp = agent()
        .get(url)
        .set(
            "User-Agent",
            &format!("MRSee/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|e| format!("Error descargando {item}: {e}"))?;

    let total = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);

    let tmp = dest.with_extension("part");
    let mut reader = resp.into_reader();
    let mut file =
        std::fs::File::create(&tmp).map_err(|e| format!("Error creando {}: {e}", tmp.display()))?;
    let mut buf = [0u8; 64 * 1024];
    let mut received: u64 = 0;
    let mut last_tick = Instant::now();
    loop {
        let n = std::io::Read::read(&mut reader, &mut buf)
            .map_err(|e| format!("Error leyendo {item}: {e}"))?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut file, &buf[..n])
            .map_err(|e| format!("Error escribiendo {item}: {e}"))?;
        received += n as u64;
        if last_tick.elapsed() >= Duration::from_millis(120) {
            if let Ok(mut guard) = state.lock() {
                *guard = BgPhase::Downloading {
                    item: item.to_string(),
                    received,
                    total,
                };
            }
            last_tick = Instant::now();
        }
    }
    drop(file);
    std::fs::rename(&tmp, dest).map_err(|e| format!("Error renombrando {item}: {e}"))?;
    Ok(received)
}

/// Extrae la dylib de ORT desde el .tgz (Linux) o el .zip (Windows) a `dest`.
fn extract_ort_lib(archive: &Path, dest: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("Error creando {}: {e}", dest.display()))?;
    let lib_name = if cfg!(windows) {
        "onnxruntime.dll"
    } else {
        "libonnxruntime.so.1.32.0"
    };

    #[cfg(target_os = "windows")]
    {
        let file = std::fs::File::open(archive).map_err(|e| format!("Error abriendo zip: {e}"))?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Zip inválido: {e}"))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| format!("Error en zip: {e}"))?;
            let name = entry.name().to_string();
            if name.ends_with(&format!("lib/{lib_name}")) {
                let out = dest.join(lib_name);
                let mut file = std::fs::File::create(&out)
                    .map_err(|e| format!("Error escribiendo dll: {e}"))?;
                std::io::copy(&mut entry, &mut file)
                    .map_err(|e| format!("Error copiando dll: {e}"))?;
                return Ok(out);
            }
        }
        Err(format!("No se encontró {lib_name} dentro del zip"))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let file = std::fs::File::open(archive).map_err(|e| format!("Error abriendo tgz: {e}"))?;
        let decoder = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(decoder);
        let mut found: Option<PathBuf> = None;
        for entry in archive
            .entries()
            .map_err(|e| format!("Error leyendo tgz: {e}"))?
        {
            let mut entry = entry.map_err(|e| format!("Error en tgz: {e}"))?;
            let name = entry
                .path()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.ends_with(&format!("/lib/{lib_name}")) || name.ends_with(lib_name) {
                let out = dest.join(lib_name);
                entry
                    .unpack(&out)
                    .map_err(|e| format!("Error extrayendo {lib_name}: {e}"))?;
                found = Some(out);
            }
        }
        found.ok_or_else(|| format!("No se encontró {lib_name} dentro del tgz"))
    }
}

fn install_missing(state: &Arc<Mutex<BgPhase>>) -> Result<(), String> {
    // Modelo: incrustado en el binario, nunca falta.
    // Dylib: última release de GitHub (fallback fijado v1.32.0).
    if find_ort_lib().is_none() {
        let (url, asset_name) = ort_release_url();
        let archive = data_dir().join(&asset_name);
        download_to(&url, &archive, "ONNX Runtime", state)?;
        if let Ok(mut guard) = state.lock() {
            *guard = BgPhase::Extracting("ONNX Runtime".to_string());
        }
        extract_ort_lib(&archive, &data_dir().join("ort"))?;
        let _ = std::fs::remove_file(&archive);
    }

    ensure_ort_env();
    Ok(())
}

/// Quita el fondo de `image` con RMBG-1.4 y devuelve la máscara alfa
/// (mismo tamaño que la entrada, 0 = fondo, 255 = sujeto).
/// El modelo sale del archivo descargado si existe; si no, del incrustado.
pub fn remove_background(image: &DynamicImage) -> Result<ImageBuffer<Luma<u8>, Vec<u8>>, String> {
    // ort 2.0: Environment explícito + Session::builder(&env).
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let env = ort::init()
        .with_name("MRSee")
        .build()
        .map_err(|e| format!("Error creando el entorno ONNX: {e}"))?;
    let mut session = match model_source() {
        ModelSource::Downloaded(p) => Session::builder(&env)
            .map_err(|e| format!("Error creando sesión ONNX: {e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| format!("Error optimizando la sesión: {e}"))?
            .with_intra_threads(threads)
            .map_err(|e| format!("Error configurando hilos: {e}"))?
            .commit_from_file(&p)
            .map_err(|e| format!("Error cargando el modelo RMBG-1.4: {e}"))?,
        ModelSource::Embedded => Session::builder(&env)
            .map_err(|e| format!("Error creando sesión ONNX: {e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| format!("Error optimizando la sesión: {e}"))?
            .with_intra_threads(threads)
            .map_err(|e| format!("Error configurando hilos: {e}"))?
            .commit_from_memory(EMBEDDED_MODEL)
            .map_err(|e| format!("Error cargando el modelo RMBG-1.4 incrustado: {e}"))?,
    };

    let (w, h) = (image.width(), image.height());
    let resized = image.resize_exact(1024, 1024, FilterType::Triangle);
    let rgba = resized.to_rgba8();

    // Preprocess: NCHW, (v − 127.5)/127.5 — idéntico al pipeline oficial.
    let mut input = Array::zeros((1, 3, 1024, 1024));
    for y in 0..1024u32 {
        for x in 0..1024u32 {
            let p = rgba.get_pixel(x, y).0;
            input[[0, 0, y as usize, x as usize]] = (p[0] as f32 - 127.5) / 127.5;
            input[[0, 1, y as usize, x as usize]] = (p[1] as f32 - 127.5) / 127.5;
            input[[0, 2, y as usize, x as usize]] = (p[2] as f32 - 127.5) / 127.5;
        }
    }

    let in_name = session
        .inputs()
        .first()
        .map(|i| i.name().to_string())
        .unwrap_or_else(|| "input".to_string());
    let out_name = session
        .outputs()
        .first()
        .map(|o| o.name().to_string())
        .unwrap_or_else(|| "output".to_string());

    let tensor = TensorRef::from_array_view(input.view())
        .map_err(|e| format!("Error creando el tensor de entrada: {e}"))?;
    let outputs = session
        .run(inputs![in_name.as_str() => tensor])
        .map_err(|e| format!("Error en la inferencia: {e}"))?;

    let data = outputs[out_name.as_str()]
        .try_extract_array::<f32>()
        .map_err(|e| format!("Error leyendo la salida del modelo: {e}"))?;

    // Postprocess oficial: min-max normaliza la máscara a 0..255.
    let mut min = f32::MAX;
    let mut max = f32::MIN;
    for v in data.iter() {
        if *v < min {
            min = *v;
        }
        if *v > max {
            max = *v;
        }
    }
    let span = (max - min).max(1e-6);
    let mask: Vec<u8> = data
        .iter()
        .map(|v| (((*v - min) / span) * 255.0).clamp(0.0, 255.0) as u8)
        .collect();
    let mask_img =
        ImageBuffer::<Luma<u8>, Vec<u8>>::from_raw(1024, 1024, mask).ok_or("Máscara inválida")?;

    let alpha = image::imageops::resize(&mask_img, w, h, FilterType::Triangle);
    Ok(alpha)
}

/// Compone la imagen con el fondo elegido.
/// `bg = None` → conserva el alfa (para PNG/WebP); `bg = Some([r,g,b])` → compone sobre el color.
pub fn compose(
    image: &DynamicImage,
    alpha: &ImageBuffer<Luma<u8>, Vec<u8>>,
    bg: Option<[u8; 3]>,
) -> ImageBuffer<Rgba<u8>, Vec<u8>> {
    let rgba = image.to_rgba8();
    ImageBuffer::from_fn(rgba.width(), rgba.height(), |x, y| {
        let a = alpha.get_pixel(x, y).0[0] as f32 / 255.0;
        let p = rgba.get_pixel(x, y).0;
        match bg {
            None => Rgba([p[0], p[1], p[2], (a * 255.0) as u8]),
            Some([br, bg_g, bb]) => Rgba([
                (p[0] as f32 * a + br as f32 * (1.0 - a)) as u8,
                (p[1] as f32 * a + bg_g as f32 * (1.0 - a)) as u8,
                (p[2] as f32 * a + bb as f32 * (1.0 - a)) as u8,
                255,
            ]),
        }
    })
}

/// Modo retrato: foreground nítido sobre fondo desenfocado.
/// Desenfoque caja separable en 2 pasadas (horizontal + vertical),
/// mezcla por el alfa de la máscara RMBG.
pub fn compose_blur(
    image: &DynamicImage,
    alpha: &ImageBuffer<Luma<u8>, Vec<u8>>,
    radius: u32,
) -> ImageBuffer<Rgba<u8>, Vec<u8>> {
    let rgba = image.to_rgba8();
    let w = rgba.width() as usize;
    let h = rgba.height() as usize;
    let r = radius.max(1) as usize;
    let src: Vec<[f32; 3]> = rgba
        .pixels()
        .map(|p| [p.0[0] as f32, p.0[1] as f32, p.0[2] as f32])
        .collect();
    let mut blurred = src.clone();
    // Pasada horizontal: suma de prefijos por fila.
    for y in 0..h {
        let mut pre = vec![0.0f32; w + 1];
        for c in 0..3 {
            for x in 0..w {
                pre[x + 1] = pre[x] + src[y * w + x][c];
            }
            for x in 0..w {
                let lo = x.saturating_sub(r);
                let hi = (x + r).min(w - 1);
                blurred[y * w + x][c] = (pre[hi + 1] - pre[lo]) / (hi - lo + 1) as f32;
            }
        }
    }
    // Pasada vertical sobre el resultado horizontal.
    let tmp = blurred.clone();
    for x in 0..w {
        let mut pre = vec![0.0f32; h + 1];
        for c in 0..3 {
            for y in 0..h {
                pre[y + 1] = pre[y] + tmp[y * w + x][c];
            }
            for y in 0..h {
                let lo = y.saturating_sub(r);
                let hi = (y + r).min(h - 1);
                blurred[y * w + x][c] = (pre[hi + 1] - pre[lo]) / (hi - lo + 1) as f32;
            }
        }
    }
    ImageBuffer::from_fn(rgba.width(), rgba.height(), |x, y| {
        let a = alpha.get_pixel(x, y).0[0] as f32 / 255.0;
        let s = src[y as usize * w + x as usize];
        let b = blurred[y as usize * w + x as usize];
        Rgba([
            (s[0] * a + b[0] * (1.0 - a)) as u8,
            (s[1] * a + b[1] * (1.0 - a)) as u8,
            (s[2] * a + b[2] * (1.0 - a)) as u8,
            255,
        ])
    })
}

/// Vista previa sobre damero de transparencia (para el lienzo egui).
pub fn compose_checker(
    image: &DynamicImage,
    alpha: &ImageBuffer<Luma<u8>, Vec<u8>>,
    cell: u32,
) -> ImageBuffer<Rgba<u8>, Vec<u8>> {
    let rgba = image.to_rgba8();
    ImageBuffer::from_fn(rgba.width(), rgba.height(), |x, y| {
        let a = alpha.get_pixel(x, y).0[0] as f32 / 255.0;
        let p = rgba.get_pixel(x, y).0;
        let checker = (((x / cell) + (y / cell)) % 2) as u8;
        let base = if checker == 0 { 200 } else { 150 };
        Rgba([
            (p[0] as f32 * a + base as f32 * (1.0 - a)) as u8,
            (p[1] as f32 * a + base as f32 * (1.0 - a)) as u8,
            (p[2] as f32 * a + base as f32 * (1.0 - a)) as u8,
            255,
        ])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Solo corre si las dependencias ya están descargadas; si no, se salta.
    #[test]
    fn remove_background_on_real_photo() {
        // El modelo va incrustado: solo hace falta la dylib de ONNX Runtime.
        let Some(_ort) = find_ort_lib() else {
            println!("skip: dylib ONNX Runtime no encontrada");
            return;
        };
        ensure_ort_env();

        // Foto sintética: cuadrado blanco centrado sobre negro.
        let mut buf = image::ImageBuffer::new(256, 256);
        for (x, y, p) in buf.enumerate_pixels_mut() {
            let inside = (64..192).contains(&x) && (64..192).contains(&y);
            *p = if inside {
                image::Rgba([240, 240, 240, 255])
            } else {
                image::Rgba([20, 20, 20, 255])
            };
        }
        let img = DynamicImage::ImageRgba8(buf);

        let alpha = remove_background(&img).expect("inferencia");
        let center = alpha.get_pixel(128, 128).0[0];
        let corner = alpha.get_pixel(8, 8).0[0];
        assert!(
            center > corner,
            "el sujeto debe ser más opaque que el fondo"
        );
        assert!(center > 128, "el sujeto debe quedar claramente marcado");
        println!("alpha centro={center} esquina={corner}");
    }
}

#[test]
fn blur_compose_real() {
    let path = "/home/pablo/Escritorio/prueba_2.png";
    if !std::path::Path::new(path).exists() {
        return;
    }
    ensure_ort_env();
    let img = image::open(path).unwrap();
    let t0 = std::time::Instant::now();
    let alpha = remove_background(&img).expect("remove_background");
    let t1 = std::time::Instant::now();
    let out = compose_blur(&img, &alpha, 12);
    println!(
        "BLUR: {}x{} alpha en {:?}, blur en {:?}",
        out.width(),
        out.height(),
        t1.duration_since(t0),
        t0.elapsed()
    );
    out.save("/home/pablo/prueba-hermes/mrsee-tests/blur_real.png")
        .unwrap();
}
