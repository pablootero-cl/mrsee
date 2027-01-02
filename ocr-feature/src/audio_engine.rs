use crate::codecs::{CodecStatus, check_codecs};
use crate::config::Language;
use crate::i18n::tr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const SPECTRUM_BANDS: usize = 32;
pub const CANDLE_COUNT: usize = 24;

fn new_bg_command(program: &str) -> Command {
    #[cfg(target_os = "windows")]
    let mut cmd = Command::new(program);
    #[cfg(not(target_os = "windows"))]
    let cmd = Command::new(program);

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CandleBar {
    pub open: f32,
    pub close: f32,
    pub high: f32,
    pub low: f32,
}

struct SharedAudioAnalysis {
    samples: Vec<f32>,
    sample_rate: f64,
    duration_secs: f64,
    status_detail: String,
    ready: bool,
}

pub struct AudioSession {
    pub path: PathBuf,
    pub title: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub playing: bool,
    pub looping: bool,
    pub volume: f32, // 0.0 ..= 1.5 (1.0 = 100%)
    pub status_detail: String,
    pub spectrum: [f32; SPECTRUM_BANDS],
    pub candles: [CandleBar; CANDLE_COUNT],
    codecs: CodecStatus,
    cancel_flag: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedAudioAnalysis>>,
    audio_child: Option<Child>,
    last_tick: Instant,
    candle_accum_timer: f64,
}

impl AudioSession {
    pub fn load(path: &Path, lang: Language, ctx: &egui::Context) -> Self {
        let codecs = check_codecs();
        let t = tr(lang);
        let can_play = codecs.has_ffmpeg && codecs.audio_bin.is_some();
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Audio".to_string())
            });

        let initial_status = if can_play {
            t.audio_loading.to_string()
        } else {
            "FFmpeg / ffplay / VLC".to_string()
        };

        let shared = Arc::new(Mutex::new(SharedAudioAnalysis {
            samples: Vec::new(),
            sample_rate: 8000.0,
            duration_secs: 0.0,
            status_detail: initial_status.clone(),
            ready: false,
        }));

        let cancel_flag = Arc::new(AtomicBool::new(false));

        let mut session = Self {
            path: path.to_path_buf(),
            title,
            duration_secs: 0.0,
            position_secs: 0.0,
            playing: can_play,
            looping: false,
            volume: 1.0,
            status_detail: initial_status,
            spectrum: [0.04; SPECTRUM_BANDS],
            candles: [CandleBar {
                open: 0.25,
                close: 0.25,
                high: 0.30,
                low: 0.20,
            }; CANDLE_COUNT],
            codecs,
            cancel_flag: Arc::clone(&cancel_flag),
            shared: Arc::clone(&shared),
            audio_child: None,
            last_tick: Instant::now(),
            candle_accum_timer: 0.0,
        };

        if can_play {
            let p_clone = session.path.clone();
            let c_clone = session.codecs.clone();
            let s_clone = Arc::clone(&shared);
            let f_clone = Arc::clone(&cancel_flag);
            let ctx_clone = ctx.clone();

            thread::spawn(move || {
                analyze_audio_in_ram(p_clone, c_clone, f_clone, s_clone, ctx_clone);
            });

            session.start_audio_process(0.0, session.looping, session.volume);
        }

        session
    }

    fn start_audio_process(&mut self, start_secs: f64, looping: bool, volume: f32) {
        self.stop_audio_process();

        let Some(audio_bin) = &self.codecs.audio_bin else {
            return;
        };

        let is_vlc = audio_bin.to_ascii_lowercase().contains("vlc");
        let clamped_vol = volume.clamp(0.0, 1.5);

        if !is_vlc {
            // ffplay: -volume acepta 0..100+ (100 = normal)
            let ffplay_vol = (clamped_vol * 100.0).round().clamp(0.0, 150.0) as u32;
            let mut args = vec![
                "-nodisp".to_string(),
                "-autoexit".to_string(),
                "-volume".to_string(),
                ffplay_vol.to_string(),
                "-loglevel".to_string(),
                "error".to_string(),
            ];
            if start_secs > 0.05 {
                args.push("-ss".to_string());
                args.push(format!("{start_secs:.2}"));
            }
            if looping {
                args.push("-loop".to_string());
                args.push("0".to_string());
            }
            args.push(self.path.to_string_lossy().to_string());

            if let Ok(child) = new_bg_command(audio_bin)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                self.audio_child = Some(child);
            }
        } else {
            // VLC / cvlc: --gain 1.0 = normal
            let mut args = vec![
                "--intf".to_string(),
                "dummy".to_string(),
                "--no-video".to_string(),
                "--quiet".to_string(),
                "--gain".to_string(),
                format!("{clamped_vol:.2}"),
            ];
            if start_secs > 0.05 {
                args.push("--start-time".to_string());
                args.push(format!("{start_secs:.2}"));
            }
            if looping {
                args.push("--loop".to_string());
            }
            args.push(self.path.to_string_lossy().to_string());

            if let Ok(child) = new_bg_command(audio_bin)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                self.audio_child = Some(child);
            }
        }
    }

    fn stop_audio_process(&mut self) {
        if let Some(mut child) = self.audio_child.take() {
            let _ = child.kill();
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }

    pub fn stop_playback(&mut self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.stop_audio_process();
    }

    pub fn set_playing(&mut self, play: bool, ctx: &egui::Context) {
        if self.playing == play {
            return;
        }
        self.playing = play;
        self.last_tick = Instant::now();
        if self.playing {
            self.start_audio_process(self.position_secs, self.looping, self.volume);
            ctx.request_repaint();
        } else {
            self.stop_audio_process();
        }
    }

    pub fn set_looping(&mut self, loop_on: bool, ctx: &egui::Context) {
        self.looping = loop_on;
        if self.playing {
            self.start_audio_process(self.position_secs, self.looping, self.volume);
            ctx.request_repaint();
        }
    }

    pub fn set_volume(&mut self, vol: f32) {
        self.volume = vol.clamp(0.0, 1.5);
        if self.playing {
            self.start_audio_process(self.position_secs, self.looping, self.volume);
        }
    }

    pub fn seek_ratio(&mut self, ratio: f64, ctx: &egui::Context) {
        let clamped = ratio.clamp(0.0, 1.0);
        if self.duration_secs > 0.0 {
            self.position_secs = clamped * self.duration_secs;
        } else {
            self.position_secs = clamped * 180.0;
        }
        self.last_tick = Instant::now();
        self.update_visualizers(0.05);
        if self.playing {
            self.start_audio_process(self.position_secs, self.looping, self.volume);
        }
        ctx.request_repaint();
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f64().min(0.25);
        self.last_tick = now;

        if let Ok(guard) = self.shared.lock() {
            if guard.duration_secs > 0.0 && self.duration_secs <= 0.0 {
                self.duration_secs = guard.duration_secs;
            }
            if !guard.status_detail.is_empty() {
                self.status_detail = guard.status_detail.clone();
            } else if guard.ready {
                self.status_detail.clear();
            }
        }

        if self.playing {
            self.position_secs += dt;
            if self.duration_secs > 0.0 && self.position_secs >= self.duration_secs {
                if self.looping {
                    self.position_secs = 0.0;
                    self.start_audio_process(0.0, self.looping, self.volume);
                } else {
                    self.position_secs = self.duration_secs;
                    self.playing = false;
                    self.stop_audio_process();
                }
            }
            self.update_visualizers(dt);
        } else {
            self.decay_visualizers(dt);
        }

        if self.playing {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }

    fn update_visualizers(&mut self, dt: f64) {
        let mut instant_energy = 0.15_f32;
        let mut band_targets = [0.05_f32; SPECTRUM_BANDS];
        let mut has_samples = false;

        if let Ok(guard) = self.shared.lock()
            && !guard.samples.is_empty()
            && guard.sample_rate > 1.0
        {
            has_samples = true;
            let center_idx = (self.position_secs * guard.sample_rate) as usize;
            let window_len = 256usize;
            let start = center_idx.saturating_sub(window_len / 2);
            let end = (start + window_len).min(guard.samples.len());

            if end > start {
                let slice = &guard.samples[start..end];
                let mut sum_sq = 0.0_f32;
                for &s in slice {
                    sum_sq += s * s;
                }
                instant_energy = ((sum_sq / slice.len() as f32).sqrt() * 3.4).clamp(0.04, 1.0);

                let chunk = (slice.len() / SPECTRUM_BANDS).max(1);
                for (b, target) in band_targets.iter_mut().enumerate().take(SPECTRUM_BANDS) {
                    let b_start = b * chunk;
                    let b_end = ((b + 1) * chunk).min(slice.len());
                    if b_start < b_end {
                        let mut peak = 0.0_f32;
                        let mut acc = 0.0_f32;
                        for &v in &slice[b_start..b_end] {
                            let av = v.abs();
                            if av > peak {
                                peak = av;
                            }
                            acc += av;
                        }
                        let avg = acc / (b_end - b_start) as f32;
                        let shape_weight = 1.0 - (b as f32 / SPECTRUM_BANDS as f32) * 0.35;
                        let val =
                            ((peak * 0.65 + avg * 0.85) * 3.2 * shape_weight).clamp(0.05, 1.0);
                        *target = val;
                    }
                }
            }
        }

        if !has_samples {
            let phase = (self.position_secs * 6.0) as f32;
            instant_energy = (0.35 + 0.25 * phase.sin().abs()).clamp(0.1, 0.9);
            for (b, target) in band_targets.iter_mut().enumerate() {
                let wave = ((phase + b as f32 * 0.45).sin().abs() * 0.7 + 0.15).clamp(0.08, 0.95);
                *target = wave;
            }
        }

        let attack = (dt * 18.0).clamp(0.1, 0.85) as f32;
        let release = (dt * 8.0).clamp(0.05, 0.5) as f32;

        for i in 0..SPECTRUM_BANDS {
            let cur = self.spectrum[i];
            let tgt = band_targets[i];
            let rate = if tgt > cur { attack } else { release };
            self.spectrum[i] = (cur + (tgt - cur) * rate).clamp(0.04, 1.0);
        }

        self.candle_accum_timer += dt;
        if self.candle_accum_timer >= 0.11 {
            self.candle_accum_timer = 0.0;
            let prev_close = self.candles.last().map(|c| c.close).unwrap_or(0.35);
            let delta = ((instant_energy - 0.35) * 0.55).clamp(-0.35, 0.35);
            let new_close = (prev_close + delta).clamp(0.12, 0.92);
            let high = prev_close
                .max(new_close)
                .max(instant_energy)
                .clamp(0.18, 0.98);
            let low = prev_close
                .min(new_close)
                .min(instant_energy * 0.65)
                .clamp(0.06, 0.85);

            for i in 0..(CANDLE_COUNT - 1) {
                self.candles[i] = self.candles[i + 1];
            }
            self.candles[CANDLE_COUNT - 1] = CandleBar {
                open: prev_close,
                close: new_close,
                high,
                low,
            };
        }
    }

    fn decay_visualizers(&mut self, dt: f64) {
        let decay = (dt * 5.0).clamp(0.02, 0.4) as f32;
        for val in &mut self.spectrum {
            *val = (*val + (0.04 - *val) * decay).max(0.04);
        }
    }
}

impl Drop for AudioSession {
    fn drop(&mut self) {
        self.stop_playback();
    }
}

fn analyze_audio_in_ram(
    path: PathBuf,
    codecs: CodecStatus,
    cancel: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedAudioAnalysis>>,
    ctx: egui::Context,
) {
    if cancel.load(Ordering::SeqCst) {
        return;
    }

    let duration = probe_audio_duration(&path, &codecs.ffprobe_bin).unwrap_or(0.0);
    if duration > 0.0
        && let Ok(mut guard) = shared.lock()
    {
        guard.duration_secs = duration;
    }

    let sample_rate = 8000u32;
    let out = new_bg_command(&codecs.ffmpeg_bin)
        .args([
            "-v",
            "error",
            "-i",
            &path.to_string_lossy(),
            "-vn",
            "-ac",
            "1",
            "-ar",
            &sample_rate.to_string(),
            "-f",
            "s16le",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();

    if cancel.load(Ordering::SeqCst) {
        return;
    }

    if let Ok(output) = out {
        let mut samples = Vec::with_capacity(output.stdout.len() / 2);
        for chunk in output.stdout.as_chunks::<2>().0 {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0;
            samples.push(s);
        }
        let computed_dur = if duration > 0.0 {
            duration
        } else {
            samples.len() as f64 / sample_rate as f64
        };

        if let Ok(mut guard) = shared.lock() {
            guard.samples = samples;
            guard.sample_rate = sample_rate as f64;
            if computed_dur > 0.0 {
                guard.duration_secs = computed_dur;
            }
            guard.status_detail.clear();
            guard.ready = true;
        }
        ctx.request_repaint();
    }
}

fn probe_audio_duration(path: &Path, ffprobe_bin: &str) -> Option<f64> {
    let out = new_bg_command(ffprobe_bin)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            &path.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()
}
