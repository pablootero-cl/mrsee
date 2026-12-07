use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
}

#[derive(Clone, Debug)]
pub struct MediaEntry {
    pub path: PathBuf,
    pub name: String,
    pub kind: MediaKind,
}

pub fn detect_kind(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif" => Some(MediaKind::Image),
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" => Some(MediaKind::Video),
        "mp3" | "wav" | "ogg" | "flac" | "m4a" | "aac" | "wma" | "opus" | "aiff" | "mka" => {
            Some(MediaKind::Audio)
        }
        _ => None,
    }
}

pub fn scan_directory(dir: &Path) -> (Vec<PathBuf>, Vec<MediaEntry>) {
    let mut dirs = Vec::new();
    let mut media = Vec::new();

    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) {
                    if !name.starts_with('.') {
                        dirs.push(path);
                    }
                }
            } else if path.is_file() {
                if let Some(kind) = detect_kind(&path) {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    media.push(MediaEntry { path, name, kind });
                }
            }
        }
    }

    dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    media.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    (dirs, media)
}
