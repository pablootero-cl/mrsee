use crate::codecs::{check_codecs, CodecStatus};
use egui::{ColorImage, TextureHandle, TextureOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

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

struct FramePacket {
    rgba: Vec<u8>,
    width: usize,
    height: usize,
    pts_secs: f64,
}

struct SharedVideoState {
    latest_frame: Mutex<Option<FramePacket>>,
    duration_secs: Mutex<f64>,
    status_detail: Mutex<String>,
    ffmpeg_child: Mutex<Option<Child>>,
}

pub struct VideoSession {
    pub path: PathBuf,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub playing: bool,
    pub looping: bool,
    pub speed: f64,
    pub volume: f32,
    pub texture: Option<TextureHandle>,
    pub status_detail: String,
    codecs: CodecStatus,
    cancel_flag: Arc<AtomicBool>,
    shared: Arc<SharedVideoState>,
    audio_child: Option<Child>,
    last_tick: Instant,
}

impl VideoSession {
    pub fn load(path: &Path, ctx: &egui::Context) -> Self {
        let codecs = check_codecs();
        let can_decode = codecs.has_ffmpeg && codecs.has_ffprobe;
        let initial_status = if can_decode {
            "Cargando video en RAM...".to_string()
        } else {
            "Instala ffmpeg para reproducción embebida".to_string()
        };

        let shared = Arc::new(SharedVideoState {
            latest_frame: Mutex::new(None),
            duration_secs: Mutex::new(0.0),
            status_detail: Mutex::new(initial_status.clone()),
            ffmpeg_child: Mutex::new(None),
        });

        let mut session = Self {
            path: path.to_path_buf(),
            duration_secs: 0.0,
            position_secs: 0.0,
            playing: can_decode,
            looping: false,
            speed: 1.0,
            volume: 1.0,
            texture: None,
            status_detail: initial_status,
            codecs,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            shared,
            audio_child: None,
            last_tick: Instant::now(),
        };

        if can_decode {
            session.restart_playback(ctx);
        }
        session
    }

    fn restart_playback(&mut self, ctx: &egui::Context) {
        self.stop_playback();
        self.codecs = check_codecs();

        if !self.codecs.has_ffmpeg || !self.codecs.has_ffprobe {
            self.playing = false;
            return;
        }

        let new_cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Arc::clone(&new_cancel);

        let shared = Arc::new(SharedVideoState {
            latest_frame: Mutex::new(None),
            duration_secs: Mutex::new(self.duration_secs),
            status_detail: Mutex::new("Cargando video en RAM...".to_string()),
            ffmpeg_child: Mutex::new(None),
        });
        self.shared = Arc::clone(&shared);

        let path = self.path.clone();
        let start_secs = self.position_secs.max(0.0);
        let speed = self.speed.clamp(0.5, 2.0);
        let looping = self.looping;
        let known_duration = self.duration_secs;
        let codecs_clone = self.codecs.clone();
        let ctx_clone = ctx.clone();

        self.start_audio_process(start_secs, speed, looping, self.volume);

        thread::spawn(move || {
            run_decode_loop(
                path,
                start_secs,
                speed,
                looping,
                known_duration,
                codecs_clone,
                new_cancel,
                shared,
                ctx_clone,
            );
        });
    }

    fn start_audio_process(&mut self, start_secs: f64, speed: f64, looping: bool, volume: f32) {
        self.stop_audio_process();

        let Some(audio_bin) = &self.codecs.audio_bin else {
            return;
        };

        let is_vlc = audio_bin.to_ascii_lowercase().contains("vlc");
        let clamped_vol = volume.clamp(0.0, 1.5);

        if !is_vlc {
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
            if (speed - 1.0).abs() > 0.01 {
                args.push("-af".to_string());
                args.push(format!("atempo={speed:.2}"));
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
                return;
            }
        } else {
            let mut args = vec![
                "--intf".to_string(),
                "dummy".to_string(),
                "--no-video".to_string(),
                "--quiet".to_string(),
                "--gain".to_string(),
                format!("{clamped_vol:.2}"),
                "--rate".to_string(),
                format!("{speed:.2}"),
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

        // Mata inmediatamente el proceso ffmpeg activo para desbloquear cualquier read()
        if let Ok(mut guard) = self.shared.ffmpeg_child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                thread::spawn(move || {
                    let _ = child.wait();
                });
            }
        }
        // Libera de inmediato cualquier frame retenido en RAM
        if let Ok(mut frame_guard) = self.shared.latest_frame.lock() {
            *frame_guard = None;
        }
    }

    pub fn set_playing(&mut self, play: bool, ctx: &egui::Context) {
        if self.playing == play {
            return;
        }
        self.playing = play;
        self.last_tick = Instant::now();
        if self.playing {
            self.restart_playback(ctx);
        } else {
            self.stop_playback();
        }
    }

    pub fn set_looping(&mut self, loop_on: bool, ctx: &egui::Context) {
        self.looping = loop_on;
        if self.playing {
            self.restart_playback(ctx);
        }
    }

    pub fn set_speed(&mut self, speed: f64, ctx: &egui::Context) {
        self.speed = speed;
        if self.playing {
            self.restart_playback(ctx);
        }
    }

    pub fn set_volume(&mut self, vol: f32) {
        self.volume = vol.clamp(0.0, 1.5);
        if self.playing {
            self.start_audio_process(self.position_secs, self.speed, self.looping, self.volume);
        }
    }

    pub fn seek_ratio(&mut self, ratio: f64, ctx: &egui::Context) {
        let clamped = ratio.clamp(0.0, 1.0);
        if self.duration_secs > 0.0 {
            self.position_secs = clamped * self.duration_secs;
        } else {
            self.position_secs = clamped * 60.0;
        }
        self.last_tick = Instant::now();
        if self.playing {
            self.restart_playback(ctx);
        } else {
            let path = self.path.clone();
            let pos = self.position_secs;
            let codecs_clone = self.codecs.clone();
            let shared = Arc::clone(&self.shared);
            let ctx_clone = ctx.clone();
            thread::spawn(move || {
                if let Some(pkt) = extract_single_frame(&path, pos, &codecs_clone) {
                    if let Ok(mut guard) = shared.latest_frame.lock() {
                        *guard = Some(pkt);
                    }
                    ctx_clone.request_repaint();
                }
            });
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f64().min(0.25);
        self.last_tick = now;

        if self.duration_secs <= 0.0 {
            if let Ok(d) = self.shared.duration_secs.lock() {
                if *d > 0.0 {
                    self.duration_secs = *d;
                }
            }
        }

        if let Ok(st) = self.shared.status_detail.lock() {
            if !st.is_empty() {
                self.status_detail = st.clone();
            }
        }

        let latest = self
            .shared
            .latest_frame
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());

        if let Some(pkt) = latest {
            self.position_secs = pkt.pts_secs;
            let color_image =
                ColorImage::from_rgba_unmultiplied([pkt.width, pkt.height], &pkt.rgba);
            if let Some(tex) = &mut self.texture {
                tex.set(color_image, TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture(
                    "mrsee_video_frame",
                    color_image,
                    TextureOptions::LINEAR,
                ));
            }
            self.status_detail.clear();
        } else if self.playing {
            self.position_secs += dt * self.speed;
            if self.duration_secs > 0.0 && self.position_secs >= self.duration_secs {
                if self.looping {
                    self.position_secs = 0.0;
                    self.restart_playback(ctx);
                } else {
                    self.position_secs = self.duration_secs;
                    self.playing = false;
                    self.stop_playback();
                }
            }
        }
    }
}

impl Drop for VideoSession {
    fn drop(&mut self) {
        self.stop_playback();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_decode_loop(
    path: PathBuf,
    start_secs: f64,
    speed: f64,
    looping: bool,
    known_duration: f64,
    codecs: CodecStatus,
    cancel: Arc<AtomicBool>,
    shared: Arc<SharedVideoState>,
    ctx: egui::Context,
) {
    if cancel.load(Ordering::SeqCst) {
        return;
    }

    let duration_secs = if known_duration > 0.0 {
        known_duration
    } else {
        probe_duration(&path, &codecs.ffprobe_bin).unwrap_or(0.0)
    };
    if let Ok(mut d) = shared.duration_secs.lock() {
        *d = duration_secs;
    }

    if cancel.load(Ordering::SeqCst) {
        return;
    }

    let (w, h) = probe_scaled_dims(&path, &codecs.ffprobe_bin).unwrap_or((960, 540));
    let frame_bytes = w * h * 4;
    if frame_bytes == 0 {
        return;
    }

    let mut current_start = start_secs;

    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }

        let target_fps = (18.0 * speed).clamp(10.0, 30.0);
        let mut args = vec![
            "-threads".to_string(),
            "2".to_string(),
            "-fflags".to_string(),
            "+discardcorrupt+genpts".to_string(),
        ];
        if current_start > 0.05 {
            args.push("-ss".to_string());
            args.push(format!("{current_start:.2}"));
        }
        args.extend([
            "-i".to_string(),
            path.to_string_lossy().to_string(),
            "-an".to_string(),
            "-sn".to_string(),
            "-dn".to_string(),
            "-vf".to_string(),
            format!("fps={target_fps:.1},scale={w}:{h}:flags=fast_bilinear"),
            "-pix_fmt".to_string(),
            "rgba".to_string(),
            "-f".to_string(),
            "rawvideo".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "pipe:1".to_string(),
        ]);

        let Ok(mut child) = new_bg_command(&codecs.ffmpeg_bin)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            break;
        };

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            break;
        };

        if let Ok(mut guard) = shared.ffmpeg_child.lock() {
            if cancel.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            *guard = Some(child);
        }

        let mut buf = vec![0u8; frame_bytes];
        let mut frame_idx: u64 = 0;
        let step_secs = 1.0 / target_fps;
        let pace_duration = Duration::from_secs_f64((step_secs / speed).clamp(0.015, 0.25));

        loop {
            if cancel.load(Ordering::SeqCst) {
                break;
            }

            let frame_start = Instant::now();
            if !read_exact_or_stop(&mut stdout, &mut buf, &cancel) {
                break;
            }

            let pts_secs = if duration_secs > 0.0 {
                (current_start + (frame_idx as f64) * step_secs).min(duration_secs)
            } else {
                current_start + (frame_idx as f64) * step_secs
            };
            frame_idx += 1;

            if let Ok(mut guard) = shared.latest_frame.lock() {
                *guard = Some(FramePacket {
                    rgba: buf.clone(),
                    width: w,
                    height: h,
                    pts_secs,
                });
            }
            if let Ok(mut st) = shared.status_detail.lock() {
                st.clear();
            }
            ctx.request_repaint();

            let elapsed = frame_start.elapsed();
            if elapsed < pace_duration {
                thread::sleep(pace_duration - elapsed);
            }
        }

        if let Ok(mut guard) = shared.ffmpeg_child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }

        if looping && !cancel.load(Ordering::SeqCst) {
            current_start = 0.0;
        } else {
            break;
        }
    }
}

fn read_exact_or_stop<R: std::io::Read>(
    reader: &mut R,
    buf: &mut [u8],
    cancel: &Arc<AtomicBool>,
) -> bool {
    let mut read_total = 0;
    while read_total < buf.len() {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        match reader.read(&mut buf[read_total..]) {
            Ok(0) => return false,
            Ok(n) => read_total += n,
            Err(_) => return false,
        }
    }
    true
}

fn extract_single_frame(path: &Path, secs: f64, codecs: &CodecStatus) -> Option<FramePacket> {
    let (w, h) = probe_scaled_dims(path, &codecs.ffprobe_bin).unwrap_or((960, 540));
    let out = new_bg_command(&codecs.ffmpeg_bin)
        .args([
            "-ss",
            &format!("{:.2}", secs.max(0.0)),
            "-i",
            &path.to_string_lossy(),
            "-an",
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={w}:{h}:flags=fast_bilinear"),
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "-loglevel",
            "error",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;

    if out.stdout.len() >= w * h * 4 {
        Some(FramePacket {
            rgba: out.stdout[..w * h * 4].to_vec(),
            width: w,
            height: h,
            pts_secs: secs,
        })
    } else {
        None
    }
}

fn probe_duration(path: &Path, ffprobe_bin: &str) -> Option<f64> {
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
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().ok()
}

fn probe_scaled_dims(path: &Path, ffprobe_bin: &str) -> Option<(usize, usize)> {
    let out = new_bg_command(ffprobe_bin)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0:s=x",
            &path.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let parts: Vec<&str> = s.split('x').collect();
    if parts.len() == 2 {
        let orig_w = parts[0].parse::<f64>().ok()?;
        let orig_h = parts[1].parse::<f64>().ok()?;
        if orig_w > 0.0 && orig_h > 0.0 {
            let target_w = 854.0_f64.min(orig_w);
            let mut target_h = ((orig_h * target_w) / orig_w).round() as usize;
            if target_h % 2 != 0 {
                target_h += 1;
            }
            let mut final_w = target_w.round() as usize;
            if final_w % 2 != 0 {
                final_w += 1;
            }
            return Some((final_w.max(2), target_h.max(2)));
        }
    }
    None
}

#[allow(dead_code)]
fn command_exists(cmd: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        let exe_name = if cmd.ends_with(".exe") {
            cmd.to_string()
        } else {
            format!("{cmd}.exe")
        };
        if new_bg_command("where")
            .arg(&exe_name)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return true;
        }
        let fallback_paths = [
            format!(r"C:\ffmpeg\bin\{exe_name}"),
            format!(r"C:\Program Files\VideoLAN\VLC\{exe_name}"),
        ];
        fallback_paths.iter().any(|p| Path::new(p).exists())
    }

    #[cfg(not(target_os = "windows"))]
    {
        if Command::new("which")
            .arg(cmd)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return true;
        }

        #[cfg(target_os = "macos")]
        {
            let mac_paths = [
                format!("/opt/homebrew/bin/{cmd}"),
                format!("/usr/local/bin/{cmd}"),
                format!("/Applications/VLC.app/Contents/MacOS/{cmd}"),
            ];
            return mac_paths.iter().any(|p| Path::new(p).exists());
        }

        #[cfg(not(target_os = "macos"))]
        false
    }
}
