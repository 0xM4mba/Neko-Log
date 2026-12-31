use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

pub const GITHUB_REPO: &str = "0xM4mba/Neko-Log";

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateInfo {
    pub tag_name: String,
    pub version: String,
    pub name: String,
    pub release_notes: String,
    pub download_url: Option<String>,
    pub html_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    UpdateAvailable(UpdateInfo),
    Downloading { progress: f32, message: String },
    ReadyToRestart { path: PathBuf, version: String },
    Error(String),
}

pub struct UpdateManager {
    pub current_version: String,
    pub status: UpdateStatus,
    #[allow(dead_code)]
    pub auto_check: bool,
    pub show_update_dialog: bool,
    pending_version: Option<String>,
    check_rx: Option<Receiver<Result<Option<UpdateInfo>, String>>>,
    download_rx: Option<Receiver<Result<PathBuf, String>>>,
    progress_rx: Option<Receiver<f32>>,
}

impl UpdateManager {
    pub fn new() -> Self {
        let current_version = env!("CARGO_PKG_VERSION").to_string();
        Self {
            current_version,
            status: UpdateStatus::Idle,
            auto_check: true,
            show_update_dialog: false,
            pending_version: None,
            check_rx: None,
            download_rx: None,
            progress_rx: None,
        }
    }

    pub fn start_check(&mut self) {
        if self.status == UpdateStatus::Checking {
            return;
        }

        self.status = UpdateStatus::Checking;
        let (tx, rx) = channel();
        self.check_rx = Some(rx);
        let curr_ver = self.current_version.clone();

        thread::spawn(move || {
            let res = check_github_release(&curr_ver);
            let _ = tx.send(res);
        });
    }

    pub fn start_download(&mut self, info: &UpdateInfo) {
        if matches!(self.status, UpdateStatus::Downloading { .. }) {
            return;
        }

        let download_url = match &info.download_url {
            Some(url) => url.clone(),
            None => {
                self.status = UpdateStatus::Error("No AppImage asset found in release.".into());
                return;
            }
        };

        self.pending_version = Some(info.version.clone());
        self.status = UpdateStatus::Downloading {
            progress: 0.1,
            message: "Connecting to GitHub Releases...".into(),
        };

        let (progress_tx, progress_rx) = channel();
        let (res_tx, res_rx) = channel();
        self.progress_rx = Some(progress_rx);
        self.download_rx = Some(res_rx);

        thread::spawn(move || {
            let res = download_and_install(&download_url, progress_tx);
            let _ = res_tx.send(res);
        });
    }

    pub fn update(&mut self) {
        // Poll check results
        if let Some(ref rx) = self.check_rx {
            if let Ok(res) = rx.try_recv() {
                self.check_rx = None;
                match res {
                    Ok(Some(info)) => {
                        self.status = UpdateStatus::UpdateAvailable(info);
                        self.show_update_dialog = true;
                    }
                    Ok(None) => {
                        self.status = UpdateStatus::UpToDate;
                    }
                    Err(e) => {
                        self.status = UpdateStatus::Error(e);
                    }
                }
            }
        }

        // Poll progress
        if let Some(ref rx) = self.progress_rx {
            while let Ok(prog) = rx.try_recv() {
                self.status = UpdateStatus::Downloading {
                    progress: prog,
                    message: format!("Downloading update... {:.0}%", prog * 100.0),
                };
            }
        }

        // Poll download results
        if let Some(ref rx) = self.download_rx {
            if let Ok(res) = rx.try_recv() {
                self.download_rx = None;
                self.progress_rx = None;
                match res {
                    Ok(path) => {
                        let version = self
                            .pending_version
                            .take()
                            .unwrap_or_else(|| "latest".to_string());
                        self.status = UpdateStatus::ReadyToRestart { path, version };
                        self.show_update_dialog = true;
                    }
                    Err(e) => {
                        self.pending_version = None;
                        self.status = UpdateStatus::Error(e);
                    }
                }
            }
        }
    }
}

fn check_github_release(current_ver: &str) -> Result<Option<UpdateInfo>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", GITHUB_REPO);
    let output = Command::new("curl")
        .args(&[
            "-sSL",
            "-H", "User-Agent: NekoLog-App",
            "-H", "Accept: application/vnd.github.v3+json",
            &url,
        ])
        .output()
        .map_err(|e| format!("Failed to run curl: {}", e))?;

    if !output.status.success() {
        return Err("Curl request failed".to_string());
    }

    let json_str = String::from_utf8_lossy(&output.stdout);
    let v: Value = serde_json::from_str(&json_str)
        .map_err(|e| format!("Invalid response from GitHub API: {}", e))?;

    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        if msg.contains("Not Found") {
            return Ok(None); // No releases published yet
        }
        if msg.contains("rate limit") {
            return Err("GitHub API rate limit reached. Try again later!".to_string());
        }
    }

    let tag_name = v.get("tag_name").and_then(|t| t.as_str()).unwrap_or("").to_string();
    if tag_name.is_empty() {
        return Ok(None);
    }

    let remote_ver = tag_name.trim_start_matches('v').to_string();
    if is_newer_version(&remote_ver, current_ver) {
        let name = v.get("name").and_then(|n| n.as_str()).unwrap_or(&tag_name).to_string();
        let release_notes = v.get("body").and_then(|b| b.as_str()).unwrap_or("").to_string();
        let html_url = v.get("html_url").and_then(|h| h.as_str()).unwrap_or("").to_string();

        let mut download_url = None;
        if let Some(assets) = v.get("assets").and_then(|a| a.as_array()) {
            for asset in assets {
                if let Some(asset_name) = asset.get("name").and_then(|n| n.as_str()) {
                    if asset_name.ends_with(".AppImage") || asset_name.ends_with(".appimage") {
                        if let Some(url) = asset.get("browser_download_url").and_then(|u| u.as_str()) {
                            // Prefer version-tagged AppImage (e.g. neko-log-v1.1.1.AppImage) if available
                            if asset_name.contains(&remote_ver) {
                                download_url = Some(url.to_string());
                                break;
                            } else if download_url.is_none() {
                                download_url = Some(url.to_string());
                            }
                        }
                    }
                }
            }
        }

        Ok(Some(UpdateInfo {
            tag_name,
            version: remote_ver,
            name,
            release_notes,
            download_url,
            html_url,
        }))
    } else {
        Ok(None)
    }
}

pub fn is_newer_version(remote: &str, current: &str) -> bool {
    let parse_ver = |s: &str| -> (u32, u32, u32) {
        let clean = s.trim_start_matches('v');
        let parts: Vec<&str> = clean.split('.').collect();
        let major = parts.get(0).and_then(|x| x.parse().ok()).unwrap_or(0);
        let minor = parts.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
        let patch = parts.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
        (major, minor, patch)
    };

    let r = parse_ver(remote);
    let c = parse_ver(current);

    r > c
}

pub fn verify_elf_binary(path: &Path) -> Result<(), String> {
    use std::io::Read;
    let meta = fs::metadata(path).map_err(|e| format!("Cannot inspect downloaded update: {}", e))?;
    if meta.len() < 100_000 {
        return Err(format!(
            "Downloaded file is unexpectedly small ({} bytes). Aborting update.",
            meta.len()
        ));
    }
    let mut f = fs::File::open(path).map_err(|e| format!("Cannot open downloaded update: {}", e))?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic)
        .map_err(|e| format!("Cannot read downloaded update header: {}", e))?;
    if magic != [0x7f, b'E', b'L', b'F'] {
        return Err("Downloaded file is not a valid Linux ELF/AppImage executable.".to_string());
    }
    Ok(())
}

fn atomic_copy_executable(src: &Path, dst: &Path) -> Result<(), String> {
    let tmp = dst.with_extension("install.tmp");
    fs::copy(src, &tmp).map_err(|e| format!("Failed to stage executable: {}", e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&tmp) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&tmp, perms);
        }
    }
    fs::rename(&tmp, dst).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to replace executable at {}: {}", dst.display(), e)
    })
}

fn download_and_install(download_url: &str, progress_tx: Sender<f32>) -> Result<PathBuf, String> {
    // 1. Identify target file path
    // If running as an AppImage, std::env::var("APPIMAGE") contains the path to the current .AppImage!
    let target_path = if let Ok(appimage_env) = std::env::var("APPIMAGE") {
        PathBuf::from(appimage_env)
    } else {
        std::env::current_exe().map_err(|e| format!("Cannot locate current executable: {}", e))?
    };

    let temp_target = target_path.with_extension("update.tmp");

    let _ = progress_tx.send(0.25);

    // 2. Download via curl (--fail ensures HTTP 4xx/5xx pages are rejected)
    let status = Command::new("curl")
        .args(&[
            "-fsSL",
            "-o",
            temp_target.to_string_lossy().as_ref(),
            download_url,
        ])
        .status()
        .map_err(|e| format!("Curl execution failed: {}", e))?;

    if !status.success() {
        let _ = fs::remove_file(&temp_target);
        return Err("Download failed. Check your internet connection or release asset URL.".to_string());
    }

    let _ = progress_tx.send(0.75);

    // 3. Validate ELF magic header & size before touching existing executable
    if let Err(e) = verify_elf_binary(&temp_target) {
        let _ = fs::remove_file(&temp_target);
        return Err(e);
    }

    let _ = progress_tx.send(0.85);

    // 4. Make downloaded file executable
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&temp_target) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&temp_target, perms);
        }
    }

    // 5. Atomically replace the existing AppImage/binary
    fs::rename(&temp_target, &target_path).map_err(|e| {
        let _ = fs::remove_file(&temp_target);
        format!("Failed to apply update (permission error?): {}", e)
    })?;

    // 6. If user has NekoLog installed in ~/.local/bin/nekolog via App Menu,
    //    refresh the installed copy atomically as well!
    if is_installed_in_menu() {
        if let Ok(home) = std::env::var("HOME") {
            let menu_bin = PathBuf::from(home).join(".local/bin/nekolog");
            if menu_bin != target_path {
                let _ = atomic_copy_executable(&target_path, &menu_bin);
            }
        }
        let _ = install_to_desktop_menu();
    }

    let _ = progress_tx.send(1.0);

    Ok(target_path)
}

pub fn restart_application(path: &Path) {
    let _ = Command::new(path).spawn();
    std::process::exit(0);
}

pub fn is_installed_in_menu() -> bool {
    if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".local/share/applications/nekolog.desktop").exists()
    } else {
        false
    }
}

pub fn install_to_desktop_menu() -> Result<String, String> {
    let home = std::env::var("HOME").map_err(|_| "Could not find HOME environment variable".to_string())?;
    let home_path = PathBuf::from(home);

    let bin_dir = home_path.join(".local/bin");
    let app_dir = home_path.join(".local/share/applications");
    let icon_dir = home_path.join(".local/share/icons/hicolor/256x256/apps");
    let pixmaps_dir = home_path.join(".local/share/pixmaps");

    let _ = fs::create_dir_all(&bin_dir);
    let _ = fs::create_dir_all(&app_dir);
    let _ = fs::create_dir_all(&icon_dir);
    let _ = fs::create_dir_all(&pixmaps_dir);

    // Identify current executable or AppImage
    let current_exe = if let Ok(appimage) = std::env::var("APPIMAGE") {
        PathBuf::from(appimage)
    } else {
        std::env::current_exe().map_err(|e| format!("Could not get current exe: {}", e))?
    };

    let target_bin = bin_dir.join("nekolog");
    if current_exe != target_bin {
        atomic_copy_executable(&current_exe, &target_bin)
            .map_err(|e| format!("Failed to install executable to ~/.local/bin/nekolog: {}", e))?;
    }

    // Install icon
    let icon_dest = icon_dir.join("nekolog.png");
    let pixmap_dest = pixmaps_dir.join("nekolog.png");
    for candidate in &["nekolog.png", "AppDir/nekolog.png", "/usr/share/pixmaps/nekolog.png"] {
        let p = Path::new(candidate);
        if p.exists() {
            let _ = fs::copy(p, &icon_dest);
            let _ = fs::copy(p, &pixmap_dest);
            break;
        }
    }

    // Write desktop entry
    let desktop_content = format!(
r#"[Desktop Entry]
Name=NekoLog (ログニャン)
GenericName=Anime Linux Log Analyst
Comment=Futuristic Anime-Style Linux Log Analyst with Live Streaming, Analytics, Pattern/IoC Extraction & Reporting
Exec={}
Icon=nekolog
Terminal=false
Type=Application
Categories=System;Utility;
Keywords=log;logs;analyst;viewer;journalctl;syslog;dmesg;ioc;analytics;anime;neko;
StartupNotify=true
StartupWMClass=nekolog
"#, target_bin.display());

    let desktop_path = app_dir.join("nekolog.desktop");
    fs::write(&desktop_path, desktop_content).map_err(|e| format!("Failed to write desktop entry: {}", e))?;

    // Refresh system desktop database
    let _ = Command::new("update-desktop-database").arg(&app_dir).status();

    Ok("🌸 Successfully installed/updated NekoLog in your Desktop Application Menu! ✨".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_comparison() {
        assert!(is_newer_version("1.0.1", "1.0.0"));
        assert!(is_newer_version("v1.1.0", "1.0.9"));
        assert!(is_newer_version("2.0.0", "1.99.99"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.1"));
        assert!(!is_newer_version("0.9.0", "1.0.0"));
    }

    #[test]
    fn test_verify_elf_binary_rejects_bad_file() {
        let tmp = std::env::temp_dir().join("nekolog_bad_update_test.bin");
        let _ = fs::write(&tmp, b"not an elf");
        assert!(verify_elf_binary(&tmp).is_err());
        let _ = fs::remove_file(&tmp);

        let fake_elf = std::env::temp_dir().join("nekolog_fake_elf_test.bin");
        let mut buf = vec![0x7f, b'E', b'L', b'F'];
        buf.resize(120_000, 0);
        let _ = fs::write(&fake_elf, &buf);
        assert!(verify_elf_binary(&fake_elf).is_ok());
        let _ = fs::remove_file(&fake_elf);
    }
}
