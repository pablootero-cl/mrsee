# MRSee · OCR imagen→texto — snapshot para retomar

Estado: **funcional**. Módulo 📝 de MRSee (Rust/egui) que convierte texto de imágenes
a texto seleccionable, con PaddleOCR PP-OCRv5 mobile ONNX incrustado (100% CPU, offline).
Snapshot tomado en el commit `129d560` (main), tras `cf9fb63`.

## Qué hay en esta carpeta

| Archivo | Qué es |
|---|---|
| `src/` | Copia completa de `src/` con la integración OCR funcional (ocr_engine.rs, ui.rs con hilo 📝 + modal + menú, i18n.rs con claves `ocr_*`, bg_engine.rs con `ensure_ort_env()`, main.rs). |
| `ppocrv5-det-mobile.onnx` | Detector de texto (DBNet), 4.8 MB. Origen HF: `m92/rapidocr-pp-ocrv5-mobile-onnx`. |
| `ppocrv5-rec-mobile.onnx` | Recognizer CTC, 16.6 MB. Mismo origen HF. |
| `ppocrv5-dict.txt` | Diccionario CTC: 18 383 entradas; idx 0 = `'\u3000'`; **no tiene espacio ASCII** (ver «Espacios»). |

## Cómo retomar si el OCR sale de main o se rompe

1. **Diffls contra main actual**: `diff -u ocr-feature/src/X.rs ../src/X.rs` por archivo
   y reintegra los bloques: `ocr_engine.rs` (módulo entero), `ui.rs` (hilo 📝, menú
   contextual, modal OCR), `i18n.rs` (claves `ocr_copy`, `ocr_hint`, `ocr_copied`, …
   en 6 idiomas: Es/En/Pt/Fr/De/Zh), `main.rs` + `assets/`.
2. **Regla de oro**: todo hilo que cree sesiones ORT debe llamar antes a
   `bg_engine::ensure_ort_env()`. El bug «no encuentra texto» en la GUI era exactamente
   el hilo 📝 sin esa llamada.
3. **Espacios**: el dict CTC no trae espacio ASCII → se segmenta cada línea por huecos
   de tinta (hueco ≥ alto de letra/4) y se lee palabra por palabra (mismo rec,
   `REC_HEIGHT=48`), uniendo con espacio. No intentar «añadir espacios» al dict.
4. **Fondo oscuro**: inversión automática si la media de luminancia < 110.
5. **Formas**: det in/out `[1,1,96,96]` f32; rec in `[1,3,48,rw]`, out `[1,t,18385]`;
   CTC: carácter = `dict[idx-1]`, blank = 0.
6. **Dependencia ORT**: dylib onnxruntime 1.32 auto-instalada por la app (detección +
   sugerencia de descarga al usuario). Linux y Windows.

## Cómo probar

- Motor solo: `MRSEE_OCR_FILE=/ruta/imagen.png cargo test --release ocr_file -- --nocapture`
- Debug de cajas/líneas: `MRSEE_OCR_DEBUG=1`
- GUI: abrir MRSee con una imagen → clic derecho → 📝 Texto → modal con texto
  **seleccionable** (arrastre elige palabras/líneas; Ctrl+C copia la selección;
  botón 📋 copia todo; % de confianza a la derecha).
- Calular: `cargo fmt`, `cargo clippy --release --all-targets` (0 warnings), `cargo test --release` (6/6).

## Verificado / pendiente en el snapshot

- ✅ Motor con imágenes reales: `prueba_2.png` (21 líneas), documento con espacios
  (`doc_test.png`: «El samoyedo es una raza de perro.» 0.93, …).
- ✅ Tests 6/6, clippy 0, fmt OK; binarios Linux (`Escritorio/MRSee`) y Windows (`MRSee.exe`).
- ⚠️ Pendiente: verificación en runtime del modal seleccionable en la GUI
  (el escritorio virtual cayó a mitad de las pruebas; el motor y el binario están bien).

## Hashes útiles

- `ebc7453` OCR inicial incrustado · `59d10ae` inversión + fusión · `cf9fb63` segmentación
  por palabras + fix entorno ORT · `129d560` texto seleccionable + pista i18n.
- Tag `respaldo-v0.3.0` = estado **sin** OCR (punto de reversión).