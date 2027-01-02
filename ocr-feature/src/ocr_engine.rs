//! Motor OCR: PaddleOCR PP-OCRv5 mobile (det + rec) INCROSTADO en el binario.
//!
//! Detección: DBNet (mapa de probabilidad → umbral → componentes conexos).
//! Recognición: CTC codón por codón con el diccionario embebido en el propio
//! ONNX (extraído una vez a `ppocrv5-dict.txt` e incrustado aquí).
//! Todo corre en CPU con la dylib de ONNX Runtime que ya gestiona `bg_engine`.

use image::{DynamicImage, ImageBuffer, Rgba, imageops::FilterType};
use ndarray::Array;
use ort::{
    inputs,
    session::{Session, builder::GraphOptimizationLevel},
    value::TensorRef,
};
use std::sync::OnceLock;

/// Modelo de detección (DBNet) incrustado: 4.6 MB.
pub const DET_MODEL: &[u8] = include_bytes!("../assets/ppocrv5-det-mobile.onnx");
/// Modelo de reconocimiento (CTC) incrustado: 15.9 MB.
pub const REC_MODEL: &[u8] = include_bytes!("../assets/ppocrv5-rec-mobile.onnx");
/// Diccionario CTC embebido en el ONNX (18 383 entradas); índice 0 = blank.
pub const DICT_RAW: &str = include_str!("../assets/ppocrv5-dict.txt");

/// Una línea de texto detectada: contenido y confianza media (0..1).
#[derive(Clone, Debug)]
pub struct OcrLine {
    pub text: String,
    pub score: f32,
}

fn dict() -> &'static Vec<String> {
    static DICT: OnceLock<Vec<String>> = OnceLock::new();
    DICT.get_or_init(|| DICT_RAW.lines().map(|l| l.to_string()).collect())
}

/// Crea las dos sesiones ONNX desde los modelos incrustados.
fn make_sessions() -> Result<(Session, Session), String> {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let env = ort::init()
        .with_name("MRSeeOcr")
        .build()
        .map_err(|e| format!("Error creando el entorno ONNX: {e}"))?;
    let mut det = Session::builder(&env)
        .map_err(|e| format!("Error creando sesión ONNX: {e}"))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| format!("Error optimizando la sesión: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| format!("Error configurando hilos: {e}"))?
        .commit_from_memory(DET_MODEL)
        .map_err(|e| format!("Error cargando el modelo de detección: {e}"))?;
    let mut rec = Session::builder(&env)
        .map_err(|e| format!("Error creando sesión ONNX: {e}"))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| format!("Error optimizando la sesión: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| format!("Error configurando hilos: {e}"))?
        .commit_from_memory(REC_MODEL)
        .map_err(|e| format!("Error cargando el modelo de reconocimiento: {e}"))?;
    let _ = (&mut det, &mut rec);
    Ok((det, rec))
}

/// Lado máximo de entrada del detector (igual que RapidOCR: limit_side_len 960).
const DET_LIMIT: u32 = 960;
/// Altura de entrada del reconocimiento (PP-OCRv5 mobile: 48 px).
const REC_HEIGHT: u32 = 48;

/// Ejecuta OCR sobre `image`: devuelve las líneas en orden de lectura.
pub fn run_ocr(image: &DynamicImage) -> Result<Vec<OcrLine>, String> {
    // El entorno ORT (dylib del proceso) debe existir antes de crear
    // sesiones: el hilo 🎭 lo hacía, el hilo 📝 no — causa del «no
    // encuentra texto» en la GUI.
    crate::bg_engine::ensure_ort_env();
    let (mut det, mut rec) = make_sessions()?;
    let src = image.to_rgba8();
    let (ow, oh) = (src.width(), src.height());
    // Texto claro sobre fondo oscuro (capturas de pantalla): PP-OCR entrena
    // con texto negro sobre blanco, así que se invierte si la luminancia
    // media del fotograma es baja.
    let mean: f32 = src
        .pixels()
        .map(|p| (p.0[0] as u32 + p.0[1] as u32 + p.0[2] as u32) as f32 / 3.0)
        .sum::<f32>()
        / (ow * oh).max(1) as f32;
    let rgba = if mean < 110.0 {
        image::ImageBuffer::from_fn(ow, oh, |x, y| {
            let p = src.get_pixel(x, y).0;
            image::Rgba([255 - p[0], 255 - p[1], 255 - p[2], p[3]])
        })
    } else {
        src
    };
    if std::env::var("MRSEE_OCR_DEBUG").is_ok() {
        for i in det.inputs() {
            eprintln!("DEBUG det input: name={:?} ty={:?}", i.name(), i.dtype());
        }
        for o in det.outputs() {
            eprintln!("DEBUG det output: name={:?} ty={:?}", o.name(), o.dtype());
        }
        for i in rec.inputs() {
            eprintln!("DEBUG rec input: name={:?} ty={:?}", i.name(), i.dtype());
        }
        for o in rec.outputs() {
            eprintln!("DEBUG rec output: name={:?} ty={:?}", o.name(), o.dtype());
        }
    }

    // ── Preprocess det: lado largo ≤ 960 y múltiplos de 32 ────────────────
    let scale = (DET_LIMIT as f32 / ow.max(oh).max(1) as f32).min(1.0);
    let dw = (((ow as f32 * scale) / 32.0).round().max(1.0) * 32.0) as u32;
    let dh = (((oh as f32 * scale) / 32.0).round().max(1.0) * 32.0) as u32;
    // Experimento: alimentar det con el tamaño original (sin múltiplo de 32).
    let (dw, dh) = if std::env::var("MRSEE_OCR_NORESIZE").is_ok() {
        (ow, oh)
    } else {
        (dw, dh)
    };
    let small = image::imageops::resize(&rgba, dw, dh, FilterType::Triangle);

    let mut input = Array::zeros((1, 3, dh as usize, dw as usize));
    for y in 0..dh {
        for x in 0..dw {
            let p = small.get_pixel(x, y).0;
            input[[0, 0, y as usize, x as usize]] = (p[0] as f32 - 127.5) / 127.5;
            input[[0, 1, y as usize, x as usize]] = (p[1] as f32 - 127.5) / 127.5;
            input[[0, 2, y as usize, x as usize]] = (p[2] as f32 - 127.5) / 127.5;
        }
    }

    let in_name = det
        .inputs()
        .first()
        .map(|i| i.name())
        .unwrap_or("x")
        .to_string();
    let out_name = det
        .outputs()
        .first()
        .map(|o| o.name())
        .unwrap_or("y")
        .to_string();
    let tensor = TensorRef::from_array_view(input.view())
        .map_err(|e| format!("Error creando el tensor de detección: {e}"))?;
    let outputs = det
        .run(inputs![in_name.as_str() => tensor])
        .map_err(|e| format!("Error en la detección: {e}"))?;
    let probs = outputs[out_name.as_str()]
        .try_extract_array::<f32>()
        .map_err(|e| format!("Error leyendo la salida del detector: {e}"))?;

    // ── Postprocess det: umbral 0.3 → componentes conexos (8-conexidad) ───
    let ph = probs.shape()[2];
    let pw = probs.shape()[3];

    let mut bin = vec![false; ph * pw];
    for i in 0..ph * pw {
        bin[i] = probs[[0, 0, i / pw, i % pw]] > 0.3;
    }
    let mut boxes: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut seen = vec![false; ph * pw];
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..ph * pw {
        if !bin[start] || seen[start] {
            continue;
        }
        stack.push(start);
        seen[start] = true;
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut area = 0u32;
        while let Some(idx) = stack.pop() {
            let (y, x) = ((idx / pw) as u32, (idx % pw) as u32);
            area += 1;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            for dy in 0i32..=1 {
                for dx in -1i32..=2 {
                    if dy == 0 && (dx == -1 || dx == 2) {
                        continue;
                    }
                    let ny = y as i32 + dy;
                    let nx = x as i32 + dx;
                    if ny < 0 || nx < 0 || ny >= ph as i32 || nx >= pw as i32 {
                        continue;
                    }
                    let nidx = (ny as usize) * pw + nx as usize;
                    if bin[nidx] && !seen[nidx] {
                        seen[nidx] = true;
                        stack.push(nidx);
                    }
                }
            }
        }
        if area >= 12 && max_x - min_x >= 5 && max_y - min_y >= 4 {
            boxes.push((min_x, min_y, max_x, max_y));
        }
    }
    // ── Orden de lectura: arriba→abajo, luego izquierda→derecha.
    boxes.sort_by_key(|(x0, y0, _, _)| (*y0, *x0));
    // El detector/CC parte una misma línea en fragmentes por palabra: los
    // fusiona en líneas completas (misma banda vertical + hueco < 30 px).
    let mut rows: Vec<Vec<(u32, u32, u32, u32)>> = Vec::new();
    for b in boxes.drain(..) {
        let placed = rows.iter_mut().any(|row| {
            row.iter().any(|m| {
                let ov = m.3.min(b.3) as i32 - m.1.max(b.1) as i32;
                let mh = (m.3 - m.1).min(b.3 - b.1).max(1) as i32;
                ov * 5 >= mh * 3
            })
        });
        if placed {
            rows.iter_mut()
                .find(|row| {
                    row.iter().any(|m| {
                        let ov = m.3.min(b.3) as i32 - m.1.max(b.1) as i32;
                        let mh = (m.3 - m.1).min(b.3 - b.1).max(1) as i32;
                        ov * 5 >= mh * 3
                    })
                })
                .unwrap()
                .push(b);
        } else {
            rows.push(vec![b]);
        }
    }
    let mut merged: Vec<(u32, u32, u32, u32)> = Vec::new();
    for mut row in rows {
        row.sort_by_key(|b| b.0);
        let mut cur = row.remove(0);
        for b in row {
            if b.0 <= cur.2 + 30 {
                cur = (
                    cur.0.min(b.0),
                    cur.1.min(b.1),
                    cur.2.max(b.2),
                    cur.3.max(b.3),
                );
            } else {
                merged.push(cur);
                cur = b;
            }
        }
        merged.push(cur);
    }
    boxes = merged;
    if std::env::var("MRSEE_OCR_DEBUG").is_ok() {
        eprintln!("DEBUG boxes map={boxes:?} map={ph}x{pw}");
        // Perfil vertical de probabilidad > 0.3 (primeras 20 columnas útiles)
        let mut prof: Vec<u32> = vec![0; ph];
        for y in 0..ph {
            let mut c = 0;
            for x in 0..pw {
                if probs[[0, 0, y, x]] > 0.3 {
                    c += 1;
                }
            }
            prof[y] = c;
        }
        eprintln!("DEBUG prob profile per row: {prof:?}");
        // ASCII de la imagen redimensionada (entrada al modelo)
        let mut sart = String::new();
        for y in (0..dh).step_by(2) {
            for x in (0..dw).step_by(4) {
                let p = small.get_pixel(x, y).0;
                sart.push(if p[0] < 128 { '#' } else { '.' });
            }
            sart.push('\n');
        }
        eprintln!("DEBUG small art:\n{sart}");
        // ASCII del mapa de probabilidad (filas paso 2, cols paso 4)
        let mut art = String::new();
        for y in (0..ph).step_by(2) {
            for x in (0..pw).step_by(4) {
                art.push(if probs[[0, 0, y, x]] > 0.3 { '#' } else { '.' });
            }
            art.push('\n');
        }
        eprintln!("DEBUG map art:\n{art}");
        let mut oprof: Vec<u32> = vec![0; oh as usize];
        for (idx, p) in rgba.pixels().enumerate() {
            let y = idx / ow as usize;
            if p.0[0] < 128 {
                oprof[y] += 1;
            }
        }
        eprintln!("DEBUG orig profile per row ({ow}x{oh}): {oprof:?}");
    }
    if std::env::var("MRSEE_OCR_DEBUG").is_ok() {
        eprintln!(
            "DEBUG det: dw={dw} dh={dh} ph={ph} pw={pw} boxes={:?}",
            boxes.len()
        );
        let mut maxp = 0f32;
        for i in 0..ph * pw {
            maxp = maxp.max(probs[[0, 0, i / pw, i % pw]]);
        }
        eprintln!("DEBUG prob max = {maxp}");
    }

    // ── Recognición por línea ─────────────────────────────────────────────
    let d = dict();
    let mut lines: Vec<OcrLine> = Vec::new();
    // El mapa det se redimensiona a múltiplos de 32: mapear con la razón
    // real mapa→original (no con 1/scale, que deja la caja corta).
    let ix = ow as f32 / dw as f32;
    let iy = oh as f32 / dh as f32;
    for (bx0, by0, bx1, by1) in boxes {
        // Mapear la caja del mapa al original con margen generoso (20% del
        // ancho, 35% del alto): el núcleo suave de DBNet queda ceñido al
        // trazo y el rec tolera bordes blancos, así las curvas no se cortan.
        let px = 0.20 * (bx1 - bx0) as f32 + 3.0;
        let py = 0.35 * (by1 - by0) as f32 + 3.0;
        let x0 = ((bx0 as f32 - px) * ix).floor().max(0.0) as u32;
        let y0 = ((by0 as f32 - py) * iy).floor().max(0.0) as u32;
        let x1 = ((bx1 as f32 + px) * ix).ceil().min(ow as f32) as u32;
        let y1 = ((by1 as f32 + py) * iy).ceil().min(oh as f32) as u32;
        let (cw, ch) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        if cw < 4 || ch < 4 {
            continue;
        }
        let crop = image::imageops::crop_imm(&rgba, x0, y0, cw, ch).to_image();
        if std::env::var("MRSEE_OCR_DEBUG").is_ok() {
            let _ = crop.save("/tmp/ocr_crop.png");
        }
        // ── Segmentación de palabras: un hueco de columnas sin tinta
        //    ≥ ch/4 corta la línea en palabras. El rec lee palabra por
        //    palabra y las unimos con espacio; el modelo solo no emite
        //    espacios y el texto saldría pegado.
        let bg = {
            let p = crop.get_pixel(0, 0).0;
            (p[0] as u32 + p[1] as u32 + p[2] as u32) / 3
        };
        let thr = (ch / 4).max(2) as usize;
        let mut words: Vec<(usize, usize)> = Vec::new();
        let mut ws = 0usize;
        let mut have = false;
        let mut run = 0usize;
        for x in 0..cw as usize {
            let col_ink = (0..ch as usize).any(|y| {
                let p = crop.get_pixel(x as u32, y as u32).0;
                let l = (p[0] as u32 + p[1] as u32 + p[2] as u32) / 3;
                l.abs_diff(bg) > 50
            });
            if col_ink {
                if !have {
                    ws = x;
                    have = true;
                }
                run = 0;
            } else if have {
                run += 1;
                if run >= thr {
                    words.push((ws, x - run + 1));
                    have = false;
                }
            }
        }
        if have {
            words.push((ws, cw as usize));
        }
        if words.is_empty() {
            words.push((0, cw as usize));
        }

        let mut line_text = String::new();
        let mut score_sum = 0.0f64;
        let mut score_n = 0u32;
        for (a, b) in words {
            if b - a < 2 {
                continue;
            }
            let wcrop =
                image::imageops::crop_imm(&crop, a as u32, 0, (b - a) as u32, ch).to_image();
            let rw = ((b - a) as f32 * REC_HEIGHT as f32 / ch as f32)
                .round()
                .clamp(4.0, 1600.0) as u32;
            let line_img = image::imageops::resize(&wcrop, rw, REC_HEIGHT, FilterType::Triangle);
            if std::env::var("MRSEE_OCR_DEBUG").is_ok() {
                let _ = line_img.save("/tmp/ocr_line.png");
            }

            let mut input = Array::zeros((1, 3, REC_HEIGHT as usize, rw as usize));
            for y in 0..REC_HEIGHT {
                for x in 0..rw {
                    let p = line_img.get_pixel(x, y).0;
                    input[[0, 0, y as usize, x as usize]] = (p[0] as f32 - 127.5) / 127.5;
                    input[[0, 1, y as usize, x as usize]] = (p[1] as f32 - 127.5) / 127.5;
                    input[[0, 2, y as usize, x as usize]] = (p[2] as f32 - 127.5) / 127.5;
                }
            }
            let in_name = rec
                .inputs()
                .first()
                .map(|i| i.name())
                .unwrap_or("x")
                .to_string();
            let out_name = rec
                .outputs()
                .first()
                .map(|o| o.name())
                .unwrap_or("y")
                .to_string();
            let tensor = TensorRef::from_array_view(input.view())
                .map_err(|e| format!("Error creando el tensor de reconocimiento: {e}"))?;
            let outputs = rec
                .run(inputs![in_name.as_str() => tensor])
                .map_err(|e| format!("Error en el reconocimiento: {e}"))?;
            let logits = outputs[out_name.as_str()]
                .try_extract_array::<f32>()
                .map_err(|e| format!("Error leyendo la salida del reconocedor: {e}"))?;

            // CTC greedy: blank = 0, sin repeticiones consecutivas.
            let t = logits.shape()[1];
            let vocab = logits.shape()[2];
            if std::env::var("MRSEE_OCR_DEBUG").is_ok() {
                eprintln!(
                    "DEBUG rec: crop={cw}x{ch} seg={a}-{b} rw={rw} logits={:?}",
                    logits.shape()
                );
            }
            let mut text = String::new();
            let mut last = usize::MAX;
            let mut w_score_sum = 0.0f64;
            let mut w_score_n = 0u32;
            for step in 0..t {
                let mut best = 0usize;
                let mut best_p = f32::MIN;
                for v in 0..vocab {
                    let p = logits[[0, step, v]];
                    if p > best_p {
                        best_p = p;
                        best = v;
                    }
                }
                if best == 0 || best == last {
                    last = best;
                    continue;
                }
                last = best;
                // El vocabulario del modelo arranca con un hueco: la clase
                // c ≥ 1 corresponde a dict[c - 1] (verificado con texto real).
                if let Some(s) = d.get(best - 1) {
                    text.push_str(s);
                    w_score_sum += best_p as f64;
                    w_score_n += 1;
                }
            }
            if !text.trim().is_empty() {
                if !line_text.is_empty() {
                    line_text.push(' ');
                }
                line_text.push_str(text.trim());
                score_sum += if w_score_n > 0 {
                    w_score_sum / w_score_n as f64
                } else {
                    0.0
                };
                score_n += 1;
            }
        }
        if !line_text.is_empty() {
            lines.push(OcrLine {
                text: line_text,
                score: if score_n > 0 {
                    (score_sum / score_n as f64) as f32
                } else {
                    0.0
                },
            });
        }
    }
    Ok(lines)
}

/// Fuente 5×7 para el test: dibuja texto negro sobre blanco.
#[allow(dead_code)]
const FONT: [(&str, [u16; 7]); 8] = [
    (
        "H",
        [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        "O",
        [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
    ),
    (
        "L",
        [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
    ),
    (
        "A",
        [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        "M",
        [
            0b10001, 0b11011, 0b10101, 0b10001, 0b10001, 0b10001, 0b10001,
        ],
    ),
    (
        "R",
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
    ),
    (
        "S",
        [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
    ),
    (
        "E",
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
    ),
];

/// Imagen sintética con el texto `word` (fuente 5×7, escala `scale`).
#[allow(dead_code)]
pub fn render_word(word: &str, scale: u32) -> DynamicImage {
    let cell_w = 5 * scale + scale;
    let cell_h = 7 * scale + scale;
    let w = 8 + word.len() as u32 * cell_w;
    let h = 8 + cell_h;
    let mut buf = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    for (ci, ch) in word.chars().enumerate() {
        let Some((_, rows)) = FONT.iter().find(|(g, _)| g.starts_with(ch)) else {
            continue;
        };
        let ox = 8 + ci as u32 * cell_w;
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5 {
                if row & (1 << (4 - rx)) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let x = ox + rx * scale + sx;
                            let y = 8 + ry as u32 * scale + sy;
                            if x < w && y < h {
                                buf.put_pixel(x, y, Rgba([0, 0, 0, 255]));
                            }
                        }
                    }
                }
            }
        }
    }
    DynamicImage::ImageRgba8(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Solo corre si la dylib de ONNX Runtime ya está; si no, se salta.
    #[test]
    fn ocr_file() {
        let path = std::env::var("MRSEE_OCR_FILE")
            .unwrap_or_else(|_| "/home/pablo/Escritorio/prueba_texto.png".into());
        crate::bg_engine::ensure_ort_env();
        let img = image::open(&path).expect("abrir imagen");
        let lines = run_ocr(&img).expect("inferencia OCR");
        println!("FILE {path}: {lines:?}");
    }

    #[test]
    fn ocr_reads_synthetic_text() {
        let Some(_ort) = crate::bg_engine::find_ort_lib() else {
            println!("skip: dylib ONNX Runtime no encontrada");
            return;
        };
        crate::bg_engine::ensure_ort_env();

        let img = image::load_from_memory(include_bytes!("../assets/test_ocr.png"))
            .expect("test_ocr.png");
        let lines = run_ocr(&img).expect("inferencia OCR");
        let joined: String = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        println!("líneas: {lines:?}");
        assert!(
            joined.contains("HOLA"),
            "debería leer HOLA, obtuvo: {joined:?}"
        );
    }
}
