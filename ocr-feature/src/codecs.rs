#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct CodecStatus {
    pub has_ffmpeg: bool,
    pub has_ffprobe: bool,
    pub has_audio_player: bool,
    pub ffmpeg_bin: String,
    pub ffprobe_bin: String,
    pub audio_bin: Option<String>,
}

impl CodecStatus {
    pub fn is_complete(&self) -> bool {
        self.has_ffmpeg && self.has_ffprobe && self.has_audio_player
    }

    pub fn missing_items(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if !self.has_ffmpeg {
            missing.push("ffmpeg");
        }
        if !self.has_ffprobe {
            missing.push("ffprobe");
        }
        if !self.has_audio_player {
            missing.push("ffplay / vlc");
        }
        missing
    }
}

fn find_binary(name: &str) -> Option<String> {
    // 1. Buscar en el mismo directorio que el ejecutable
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = if cfg!(windows) {
            dir.join(format!("{name}.exe"))
        } else {
            dir.join(name)
        };
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }

    // 2. Probar directamente en el PATH
    let mut cmd = Command::new(name);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    if cmd.status().map(|s| s.success()).unwrap_or(false) {
        return Some(name.to_string());
    }

    // 3. Rutas típicas en Windows (winget / instalaciones manuales / VLC)
    #[cfg(target_os = "windows")]
    {
        let exe_name = format!("{name}.exe");
        let mut search_roots = vec![
            PathBuf::from(r"C:\ffmpeg\bin"),
            PathBuf::from(r"C:\Program Files\ffmpeg\bin"),
            PathBuf::from(r"C:\Program Files\VideoLAN\VLC"),
            PathBuf::from(r"C:\Program Files (x86)\VideoLAN\VLC"),
        ];
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            search_roots.push(local.join(r"Microsoft\WinGet\Links"));
            let winget_pkgs = local.join(r"Microsoft\WinGet\Packages");
            if let Ok(entries) = std::fs::read_dir(&winget_pkgs) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.to_ascii_lowercase().contains("ffmpeg"))
                        .unwrap_or(false)
                    {
                        if let Some(found) = find_file_recursive(&p, &exe_name, 4) {
                            return Some(found.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
        for root in search_roots {
            let c = root.join(&exe_name);
            if c.is_file() {
                return Some(c.to_string_lossy().into_owned());
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        for root in [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/Applications/VLC.app/Contents/MacOS",
        ] {
            let c = PathBuf::from(root).join(name);
            if c.is_file() {
                return Some(c.to_string_lossy().into_owned());
            }
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn find_file_recursive(dir: &std::path::Path, target: &str, depth: usize) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(target))
                .unwrap_or(false)
        {
            return Some(path);
        } else if path.is_dir() {
            if let Some(found) = find_file_recursive(&path, target, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

pub fn check_codecs() -> CodecStatus {
    let ffmpeg = find_binary("ffmpeg");
    let ffprobe = find_binary("ffprobe");
    let audio = find_binary("ffplay")
        .or_else(|| find_binary("cvlc"))
        .or_else(|| find_binary("vlc"));

    CodecStatus {
        has_ffmpeg: ffmpeg.is_some(),
        has_ffprobe: ffprobe.is_some(),
        has_audio_player: audio.is_some(),
        ffmpeg_bin: ffmpeg.unwrap_or_else(|| "ffmpeg".to_string()),
        ffprobe_bin: ffprobe.unwrap_or_else(|| "ffprobe".to_string()),
        audio_bin: audio,
    }
}

/// Lanza el instalador recomendado del sistema en una terminal visible para que el usuario confirme.
pub fn launch_codec_installer() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args([
                "/C",
                "start",
                "Instalando FFmpeg para MRSee",
                "cmd",
                "/K",
                "winget install -e --id Gyan.FFmpeg --accept-package-agreements --accept-source-agreements",
            ])
            .spawn()
            .map_err(|e| format!("No se pudo abrir winget: {e}"))?;
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("osascript")
            .args([
                "-e",
                "tell application \"Terminal\" to do script \"brew install ffmpeg\"",
            ])
            .spawn()
            .map_err(|e| format!("No se pudo abrir Terminal/Homebrew: {e}"))?;
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        let script = "if command -v apt >/dev/null; then sudo apt update && sudo apt install -y ffmpeg; \
                      elif command -v dnf >/dev/null; then sudo dnf install -y ffmpeg; \
                      elif command -v pacman >/dev/null; then sudo pacman -S --noconfirm ffmpeg; \
                      else echo 'Instala ffmpeg manualmente desde tu gestor de paquetes.'; fi; read -p 'Presiona Enter para cerrar...'";
        for term in [
            "x-terminal-emulator",
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "xterm",
        ] {
            let res = if term == "gnome-terminal" {
                Command::new(term)
                    .args(["--", "bash", "-c", script])
                    .spawn()
            } else {
                Command::new(term)
                    .args(["-e", "bash", "-c", script])
                    .spawn()
            };
            if res.is_ok() {
                return Ok(());
            }
        }
        Err(
            "No se encontró un emulador de terminal. Instala 'ffmpeg' desde tu gestor de paquetes."
                .to_string(),
        )
    }
}
