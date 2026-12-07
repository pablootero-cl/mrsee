use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum AppTheme {
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Language {
    Es,
    En,
    Pt,
    Fr,
    De,
    Zh,
}

impl Language {
    pub fn label(&self) -> &'static str {
        match self {
            Language::Es => "Español",
            Language::En => "English",
            Language::Pt => "Português",
            Language::Fr => "Français",
            Language::De => "Deutsch",
            Language::Zh => "简体中文",
        }
    }

    pub fn all() -> [Language; 6] {
        [
            Language::Es,
            Language::En,
            Language::Pt,
            Language::Fr,
            Language::De,
            Language::Zh,
        ]
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct AppConfig {
    pub theme: AppTheme,
    pub language: Language,
    #[serde(default = "default_true")]
    pub check_updates: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: AppTheme::Dark,
            language: Language::Es,
            check_updates: true,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            if let Ok(exe_path) = std::env::current_exe() {
                if let Some(exe_dir) = exe_path.parent() {
                    return Some(exe_dir.join("config.json"));
                }
            }
            Some(PathBuf::from("config.json"))
        }

        #[cfg(target_os = "macos")]
        {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| {
                    p.join("Library")
                        .join("Application Support")
                        .join("MRSee")
                        .join("config.json")
                })
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                if !xdg.is_empty() {
                    return Some(PathBuf::from(xdg).join("mrsee").join("config.json"));
                }
            }
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".config").join("mrsee").join("config.json"))
        }
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if let Ok(mut file) = File::create(&path) {
                let _ = file.write_all(json.as_bytes());
                let _ = file.sync_all();
            }
        }
    }
}
