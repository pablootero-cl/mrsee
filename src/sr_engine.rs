//! ✨ Mejora de imagen: super-resolución ONNX (model zoo, familia ESPCN).
//!
//! Modelo incrustado `assets/super-resolution-10.onnx` (240 KB, CPU).
//! Entrada RGB float 0..1 en CHW; salida [1,3,H·s,W·s] — el factor lo da
//! la propia forma de salida, no se asume.

use image::{DynamicImage, ImageBuffer, Rgba};
use ndarray::Array;
use ort::{
    inputs,
    session::{Session, builder::GraphOptimizationLevel},
    value::TensorRef,
};

pub const SR_MODEL: &[u8] = include_bytes!("../assets/super-resolution-10.onnx");

/// Escala `image` por el factor del modelo. Devuelve la imagen ampliada.
///
/// El modelo fija entrada gris 224x224 ([1,1,224,224]): se trocea la foto en
/// teselas y se ejecuta una vez por canal de color (R/G/B) para conservar el
/// color; las teselas se cosen al final con borde replicado en los margenes.
pub fn upscale(image: &DynamicImage) -> Result<DynamicImage, String> {
    // El entorno ORT del proceso debe existir antes de crear sesiones.
    crate::bg_engine::ensure_ort_env();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let env = ort::init()
        .with_name("MRSeeSr")
        .build()
        .map_err(|e| format!("Error creando el entorno ONNX: {e}"))?;
    let mut sess = Session::builder(&env)
        .map_err(|e| format!("Error creando sesion ONNX: {e}"))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| format!("Error optimizando la sesion: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| format!("Error configurando hilos: {e}"))?
        .commit_from_memory(SR_MODEL)
        .map_err(|e| format!("Error cargando el modelo de super-resolucion: {e}"))?;
    let in_name = sess
        .inputs()
        .first()
        .map(|i| i.name())
        .unwrap_or("input")
        .to_string();
    let out_name = sess
        .outputs()
        .first()
        .map(|o| o.name())
        .unwrap_or("output")
        .to_string();

    const TILE: usize = 224;
    let rgba = image.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let nx = w.div_ceil(TILE);
    let ny = h.div_ceil(TILE);

    // Sonda: forma real de la salida de una tesela ([1,C,OH,OW]).
    let arr0 = Array::from_shape_vec((1, 1, TILE, TILE), vec![0.5f32; TILE * TILE])
        .map_err(|e| format!("Error creando tesela: {e}"))?;
    let t0 = TensorRef::from_array_view(arr0.view())
        .map_err(|e| format!("Error creando el tensor de entrada: {e}"))?;
    let shape0 = {
        let o0 = sess
            .run(inputs![in_name.as_str() => t0])
            .map_err(|e| format!("Error en la super-resolucion: {e}"))?;
        o0[out_name.as_str()]
            .try_extract_array::<f32>()
            .map_err(|e| format!("Error leyendo la salida del modelo: {e}"))?
            .shape()
            .to_vec()
    };
    if shape0.len() != 4 {
        return Err(format!("Salida inesperada del modelo: {shape0:?}"));
    }
    let (oh, ow) = (shape0[2], shape0[3]);
    let fw = ow * nx;
    let fh = oh * ny;
    // Un plano por canal de color, cosido tesela a tesela.
    let mut planes = [
        vec![0f32; fw * fh],
        vec![0f32; fw * fh],
        vec![0f32; fw * fh],
    ];

    for ty in 0..ny {
        for tx in 0..nx {
            for (ch, plane) in planes.iter_mut().enumerate() {
                let mut data = vec![0f32; TILE * TILE];
                for y in 0..TILE {
                    let sy = (ty * TILE + y).min(h - 1);
                    for x in 0..TILE {
                        let sx = (tx * TILE + x).min(w - 1);
                        data[y * TILE + x] =
                            rgba.get_pixel(sx as u32, sy as u32).0[ch] as f32 / 255.0;
                    }
                }
                let arr = Array::from_shape_vec((1, 1, TILE, TILE), data)
                    .map_err(|e| format!("Error creando tesela: {e}"))?;
                let t = TensorRef::from_array_view(arr.view())
                    .map_err(|e| format!("Error creando el tensor de entrada: {e}"))?;
                let outs = sess
                    .run(inputs![in_name.as_str() => t])
                    .map_err(|e| format!("Error en la super-resolucion: {e}"))?;
                let out = outs[out_name.as_str()]
                    .try_extract_array::<f32>()
                    .map_err(|e| format!("Error leyendo la salida del modelo: {e}"))?;
                let shp = out.shape().to_vec();
                for y in 0..shp[2] {
                    for x in 0..shp[3] {
                        plane[(ty * shp[2] + y) * fw + tx * shp[3] + x] = out[[0, 0, y, x]];
                    }
                }
            }
        }
    }

    let mut img = ImageBuffer::new(fw as u32, fh as u32);
    for y in 0..fh {
        for x in 0..fw {
            img.put_pixel(
                x as u32,
                y as u32,
                Rgba([
                    (planes[0][y * fw + x] * 255.0).clamp(0.0, 255.0) as u8,
                    (planes[1][y * fw + x] * 255.0).clamp(0.0, 255.0) as u8,
                    (planes[2][y * fw + x] * 255.0).clamp(0.0, 255.0) as u8,
                    255,
                ]),
            );
        }
    }
    Ok(DynamicImage::ImageRgba8(img))
}

#[test]
fn upscale_real_photo_timed() {
    use image::GenericImageView;
    let path = "/home/pablo/Escritorio/prueba_2.png";
    if !std::path::Path::new(path).exists() {
        return;
    }
    let img = image::open(path).unwrap();
    let (w, h) = img.dimensions();
    let t0 = std::time::Instant::now();
    let out = upscale(&img).expect("upscale real");
    let (ow, oh) = out.dimensions();
    println!("REAL: {w}x{h} -> {ow}x{oh} en {:?}", t0.elapsed());
    out.save("/home/pablo/prueba-hermes/mrsee-tests/sr_real.png")
        .unwrap();
}

#[test]
fn upscale_works() {
    use image::GenericImageView;
    let img = DynamicImage::ImageRgba8(ImageBuffer::from_fn(32, 32, |x, y| {
        Rgba([(x * 8) as u8, (y * 8) as u8, 128, 255])
    }));
    let out = upscale(&img).expect("upscale 32x32");
    let (w, h) = out.dimensions();
    assert!(w > 32 && h > 32, "esperaba ampliación, got {w}x{h}");
}
