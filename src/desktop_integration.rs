use std::fs;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::process::Command;

const ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/MRSee.png");

#[cfg(target_os = "windows")]
const ICON_ICO_BYTES: &[u8] = include_bytes!("../assets/MRSee.ico");

pub fn ensure_desktop_integration() {
    let Ok(exe_path) = std::env::current_exe() else {
        return;
    };

    #[cfg(target_os = "linux")]
    install_linux(&exe_path);

    #[cfg(target_os = "windows")]
    install_windows(&exe_path);

    #[cfg(target_os = "macos")]
    install_macos(&exe_path);
}

#[cfg(target_os = "linux")]
fn install_linux(exe_path: &Path) {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return;
    };

    let icons_dir = home.join(".local/share/icons");
    let apps_dir = home.join(".local/share/applications");
    let marker_dir = home.join(".config/mrsee");

    let desktop_dir = {
        let es_dir = home.join("Escritorio");
        let en_dir = home.join("Desktop");
        if es_dir.exists() {
            es_dir
        } else {
            en_dir
        }
    };

    let icon_dest = icons_dir.join("mrsee.png");
    let menu_launcher = apps_dir.join("mrsee.desktop");
    let desktop_launcher = desktop_dir.join("MRSee.desktop");
    let marker_file = marker_dir.join(".desktop_integration_v2");

    if marker_file.exists() && icon_dest.exists() && menu_launcher.exists() {
        return;
    }

    let _ = fs::create_dir_all(&icons_dir);
    let _ = fs::create_dir_all(&apps_dir);
    let _ = fs::create_dir_all(&marker_dir);

    if fs::write(&icon_dest, ICON_PNG_BYTES).is_err() {
        return;
    }

    let entry_content = format!(
        "[Desktop Entry]\n\
         Version=1.0\n\
         Type=Application\n\
         Name=MRSee\n\
         Comment=Media RAM See - Private RAM image and video viewer\n\
         Exec=\"{}\"\n\
         Icon={}\n\
         Terminal=false\n\
         Categories=Graphics;AudioVideo;Viewer;\n\
         StartupWMClass=MRSee\n",
        exe_path.display(),
        icon_dest.display()
    );

    let _ = fs::write(&menu_launcher, &entry_content);

    if desktop_dir.exists() {
        let _ = fs::write(&desktop_launcher, &entry_content);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(mut perms) = fs::metadata(&desktop_launcher).map(|m| m.permissions()) {
                perms.set_mode(0o755);
                let _ = fs::set_permissions(&desktop_launcher, perms);
            }
        }
    }

    let _ = Command::new("update-desktop-database")
        .arg(&apps_dir)
        .output();

    let _ = fs::write(&marker_file, "ok");
}

#[cfg(target_os = "windows")]
fn install_windows(exe_path: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return;
    };

    let app_data_dir = appdata.join("MRSee");
    let start_menu_dir = appdata.join(r"Microsoft\Windows\Start Menu\Programs");

    let icon_png = app_data_dir.join("MRSee.png");
    let icon_ico = app_data_dir.join("MRSee.ico");
    let start_lnk = start_menu_dir.join("MRSee.lnk");
    let marker_file = app_data_dir.join(".desktop_integration_v3");

    if marker_file.exists() && start_lnk.exists() && icon_ico.exists() {
        return;
    }

    let _ = fs::create_dir_all(&app_data_dir);
    let _ = fs::create_dir_all(&start_menu_dir);
    let _ = fs::write(&icon_png, ICON_PNG_BYTES);
    let _ = fs::write(&icon_ico, ICON_ICO_BYTES);

    let exe_str = exe_path.to_string_lossy().replace('\'', "''");
    let ico_str = icon_ico.to_string_lossy().replace('\'', "''");
    let work_dir = exe_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_string_lossy()
        .replace('\'', "''");
    let start_lnk_str = start_lnk.to_string_lossy().replace('\'', "''");

    // Usa [Environment]::GetFolderPath('Desktop') para soportar también escritorios redirigidos por OneDrive
    let ps_script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $ws = New-Object -ComObject WScript.Shell; \
         $iconLoc = if (Test-Path '{ico_str}') {{ '{ico_str},0' }} else {{ '{exe_str},0' }}; \
         $s1 = $ws.CreateShortcut('{start_lnk_str}'); \
         $s1.TargetPath = '{exe_str}'; \
         $s1.WorkingDirectory = '{work_dir}'; \
         $s1.IconLocation = $iconLoc; \
         $s1.Description = 'MRSee - Private RAM Media Viewer'; \
         $s1.Save(); \
         $desktop = [Environment]::GetFolderPath('Desktop'); \
         if ($desktop -and (Test-Path $desktop)) {{ \
           $deskLnk = Join-Path $desktop 'MRSee.lnk'; \
           $s2 = $ws.CreateShortcut($deskLnk); \
           $s2.TargetPath = '{exe_str}'; \
           $s2.WorkingDirectory = '{work_dir}'; \
           $s2.IconLocation = $iconLoc; \
           $s2.Description = 'MRSee - Private RAM Media Viewer'; \
           $s2.Save(); \
         }}; \
         Start-Process -FilePath 'ie4uinit.exe' -ArgumentList '-show' -WindowStyle Hidden -ErrorAction SilentlyContinue"
    );

    let status = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &ps_script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    if status.map(|s| s.success()).unwrap_or(false) && start_lnk.exists() {
        let _ = fs::write(&marker_file, "ok");
    }
}

#[cfg(target_os = "macos")]
fn install_macos(exe_path: &Path) {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return;
    };

    let support_dir = home.join("Library/Application Support/MRSee");
    let apps_dir = home.join("Applications");
    let desktop_dir = home.join("Desktop");
    let marker_file = support_dir.join(".desktop_integration_v2");

    if marker_file.exists() {
        return;
    }

    let _ = fs::create_dir_all(&support_dir);
    let _ = fs::create_dir_all(&apps_dir);

    let icon_png = support_dir.join("MRSee.png");
    let _ = fs::write(&icon_png, ICON_PNG_BYTES);

    let app_bundle = apps_dir.join("MRSee.app");
    let contents_dir = app_bundle.join("Contents");
    let macos_dir = contents_dir.join("MacOS");
    let resources_dir = contents_dir.join("Resources");

    let _ = fs::create_dir_all(&macos_dir);
    let _ = fs::create_dir_all(&resources_dir);
    let _ = fs::write(resources_dir.join("MRSee.png"), ICON_PNG_BYTES);

    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>MRSee</string>
    <key>CFBundleExecutable</key>
    <string>mrsee-launcher</string>
    <key>CFBundleIdentifier</key>
    <string>org.pablootero.mrsee</string>
    <key>CFBundleVersion</key>
    <string>0.1.0</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
</dict>
</plist>
"#;
    let _ = fs::write(contents_dir.join("Info.plist"), plist);

    let launcher_script = macos_dir.join("mrsee-launcher");
    let script_body = format!("#!/bin/sh\nexec \"{}\" \"$@\"\n", exe_path.display());
    if fs::write(&launcher_script, script_body).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(mut perms) = fs::metadata(&launcher_script).map(|m| m.permissions()) {
                perms.set_mode(0o755);
                let _ = fs::set_permissions(&launcher_script, perms);
            }
        }
    }

    if desktop_dir.exists() {
        let desktop_link = desktop_dir.join("MRSee.app");
        if !desktop_link.exists() {
            #[cfg(unix)]
            {
                let _ = std::os::unix::fs::symlink(&app_bundle, &desktop_link);
            }
        }
    }

    let _ = fs::write(&marker_file, "ok");
}
