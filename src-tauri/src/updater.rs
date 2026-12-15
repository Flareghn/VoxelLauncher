//! Самооновлення Voxel Launcher через GitHub Releases.
//!
//! Константу `UPDATE_REPO` підстав своїм репозиторієм у форматі "OWNER/REPO".

use serde::Serialize;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};

/// Репозиторій GitHub з релізами.
pub const UPDATE_REPO: &str = "Flareghn/voxeler";

/// Поточна версія пакета (з Cargo.toml).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Clone)]
pub struct UpdateInfo {
    pub has_update: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_notes: String,
    pub download_url: String,
    pub asset_size: u64,
}

#[derive(Serialize, Clone)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: u64,
}

/// Видаляє старий бінарник `<exe>.old`, якщо він є (залишився після оновлення).
pub fn cleanup_old_update() {
    if let Ok(exe) = std::env::current_exe() {
        let old = with_suffix(&exe, ".old");
        let _ = fs::remove_file(old);
    }
}

fn with_suffix(path: &PathBuf, suffix: &str) -> PathBuf {
    let mut p = path.clone();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    p.set_file_name(format!("{name}{suffix}"));
    p
}

/// Порівняння версій SemVer (`major.minor.patch[-pre]`). Повертає -1/0/1.
fn cmp_versions(a: &str, b: &str) -> i32 {
    fn parse(s: &str) -> ((u64, u64, u64), Option<Vec<String>>) {
        let s = s.trim().trim_start_matches('v');
        let s = s.split('+').next().unwrap_or(s);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p)),
            _ => (s, None),
        };
        let parts: Vec<&str> = core.split('.').collect();
        let n = |i: usize| parts.get(i).and_then(|p| p.parse().ok()).unwrap_or(0);
        let pre_parts = pre.map(|p| p.split('.').map(|seg| seg.to_ascii_lowercase()).collect());
        ((n(0), n(1), n(2)), pre_parts)
    }

    let (ca, pa) = parse(a);
    let (cb, pb) = parse(b);
    if ca != cb {
        return if ca < cb { -1 } else { 1 };
    }
    match (pa, pb) {
        (None, None) => 0,
        (Some(_), None) => -1, // pre-release < stable
        (None, Some(_)) => 1,  // stable > pre-release
        (Some(va), Some(vb)) => {
            for (sa, sb) in va.iter().zip(vb.iter()) {
                if sa == sb {
                    continue;
                }
                let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => sa.cmp(sb),
                };
                return if ord == std::cmp::Ordering::Less { -1 } else { 1 };
            }
            match va.len().cmp(&vb.len()) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Greater => 1,
                std::cmp::Ordering::Equal => 0,
            }
        }
    }
}

/// Старі релізи до переходу на нову схему версій `0.1.4-BETA` — не пропонуємо даунгрейд на них.
const LEGACY_IGNORED_VERSIONS: &[&str] = &["1.2.0", "1.2.1"];

fn is_update_available(current: &str, latest: &str) -> bool {
    let latest_clean = latest.trim().trim_start_matches('v');
    !latest_clean.is_empty()
        && !LEGACY_IGNORED_VERSIONS.contains(&latest_clean)
        && cmp_versions(current, latest_clean) < 0
}

/// Перевіряє, що URL оновлення належить довіреному GitHub Releases репозиторію
/// і не веде на NSIS-інсталятор (`*-setup.exe`).
pub fn is_allowed_update_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.contains("..") || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let prefix = format!("https://github.com/{UPDATE_REPO}/releases/download/");
    if !trimmed.starts_with(&prefix) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with(".exe") && !lower.contains("setup") && !lower.contains("installer")
}

fn pick_portable_exe_asset(assets: &[serde_json::Value]) -> (String, u64) {
    // 1. Точне ім'я портативного бінарника
    for a in assets {
        let name = a["name"].as_str().unwrap_or("");
        if name.eq_ignore_ascii_case("voxeler-launcher.exe") {
            let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
            let size = a["size"].as_u64().unwrap_or(0);
            if is_allowed_update_url(&url) {
                return (url, size);
            }
        }
    }
    // 2. Будь-який портативний .exe, окрім інсталяторів (*-setup.exe / *installer*.exe)
    for a in assets {
        let name = a["name"].as_str().unwrap_or("");
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".exe") && !lower.contains("setup") && !lower.contains("installer") {
            let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
            let size = a["size"].as_u64().unwrap_or(0);
            if is_allowed_update_url(&url) {
                return (url, size);
            }
        }
    }
    (String::new(), 0)
}

/// Перевіряє оновлення на GitHub Releases (включно з pre-release тегами на кшталт `v0.1.9-BETA`).
pub fn check_github_update() -> Result<UpdateInfo, String> {
    let url = format!("https://api.github.com/repos/{UPDATE_REPO}/releases?per_page=15");
    let client = crate::downloader::client();
    let resp = client
        .get(&url)
        .timeout(std::time::Duration::from_secs(15))
        .header("User-Agent", format!("VoxelLauncher/{CURRENT_VERSION}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("Мережа: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub: HTTP {}", resp.status()));
    }
    let releases: Vec<serde_json::Value> = resp.json().map_err(|e| format!("JSON: {e}"))?;

    // Обираємо не-чернетковий реліз із найвищою SemVer-версією (підтримує і BETA pre-release)
    let mut best: Option<(String, &serde_json::Value)> = None;
    for rel in &releases {
        if rel["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let tag = rel["tag_name"].as_str().unwrap_or("").trim().trim_start_matches('v').to_string();
        if tag.is_empty() || LEGACY_IGNORED_VERSIONS.contains(&tag.as_str()) {
            continue;
        }
        let replace = match &best {
            None => true,
            Some((cur, _)) => cmp_versions(cur, &tag) < 0,
        };
        if replace {
            best = Some((tag, rel));
        }
    }

    let Some((latest, v)) = best else {
        return Ok(UpdateInfo {
            has_update: false,
            current_version: CURRENT_VERSION.to_string(),
            latest_version: CURRENT_VERSION.to_string(),
            release_notes: String::new(),
            download_url: String::new(),
            asset_size: 0,
        });
    };

    let notes = v["body"].as_str().unwrap_or("").to_string();
    let (download_url, asset_size) = v["assets"]
        .as_array()
        .map(|a| pick_portable_exe_asset(a))
        .unwrap_or_default();

    let has_update = is_update_available(CURRENT_VERSION, &latest);

    Ok(UpdateInfo {
        has_update,
        current_version: CURRENT_VERSION.to_string(),
        latest_version: latest,
        release_notes: notes,
        download_url,
        asset_size,
    })
}

/// Завантажує новий exe і підміняє поточний. Після успіху запускає новий і виходить.
pub fn install_self_update(app: &AppHandle, download_url: String, expected_size: u64) -> Result<(), String> {
    if !is_allowed_update_url(&download_url) {
        return Err("Недозволений URL оновлення або несумісний інсталятор (очікується портативний .exe з офіційного GitHub Releases)".into());
    }
    let current_exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let new_path = with_suffix(&current_exe, ".new");
    let old_path = with_suffix(&current_exe, ".old");

    // очистити залишки
    let _ = fs::remove_file(&new_path);
    let _ = fs::remove_file(&old_path);

    // стрімінгове завантаження
    let client = crate::downloader::client();
    let mut resp = client
        .get(&download_url)
        .header("User-Agent", format!("VoxelLauncher/{CURRENT_VERSION}"))
        .send()
        .map_err(|e| format!("Мережа: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub: HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(expected_size);
    let mut file = fs::File::create(&new_path).map_err(|e| format!("create .new: {e}"))?;
    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("write: {e}"))?;
        downloaded += n as u64;
        let _ = app.emit("update-progress", UpdateProgress { downloaded, total });
    }
    file.flush().map_err(|e| format!("flush: {e}"))?;
    drop(file);

    // перевірка
    let meta = fs::metadata(&new_path).map_err(|e| format!("metadata: {e}"))?;
    if meta.len() == 0 {
        let _ = fs::remove_file(&new_path);
        return Err("Завантажений файл порожній".into());
    }
    if expected_size > 0 && meta.len() != expected_size {
        let _ = fs::remove_file(&new_path);
        return Err(format!("Розмір не збігається: {} != {}", meta.len(), expected_size));
    }

    // безпечна підміна
    let _ = fs::remove_file(&old_path);
    fs::rename(&current_exe, &old_path).map_err(|e| {
        let _ = fs::remove_file(&new_path);
        format!("rename current->old: {e}")
    })?;
    if let Err(e) = fs::rename(&new_path, &current_exe) {
        // повернути назад
        let _ = fs::rename(&old_path, &current_exe);
        let _ = fs::remove_file(&new_path);
        return Err(format!("rename new->current: {e}"));
    }

    // запустити новий і вийти
    let _ = std::process::Command::new(&current_exe).spawn();
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{cmp_versions, is_allowed_update_url, is_update_available, pick_portable_exe_asset};

    #[test]
    fn update_url_allowlist_and_installer_rejection() {
        assert!(is_allowed_update_url(
            "https://github.com/Flareghn/voxeler/releases/download/v0.1.9-BETA/voxeler-launcher.exe"
        ));
        // Забороняємо інсталятори NSIS (*-setup.exe)
        assert!(!is_allowed_update_url(
            "https://github.com/Flareghn/voxeler/releases/download/v0.1.9-BETA/Voxel-Launcher_0.1.9-BETA_x64-setup.exe"
        ));
        // Забороняємо сторонні домени та path traversal
        assert!(!is_allowed_update_url("https://evil.example/voxeler-launcher.exe"));
        assert!(!is_allowed_update_url(
            "https://github.com/Flareghn/voxeler/releases/download/v0.1.9/../evil.exe"
        ));

        let assets = vec![
            serde_json::json!({
                "name": "Voxel-Launcher_0.1.9-BETA_x64-setup.exe",
                "browser_download_url": "https://github.com/Flareghn/voxeler/releases/download/v0.1.9-BETA/Voxel-Launcher_0.1.9-BETA_x64-setup.exe",
                "size": 100
            }),
            serde_json::json!({
                "name": "voxeler-launcher.exe",
                "browser_download_url": "https://github.com/Flareghn/voxeler/releases/download/v0.1.9-BETA/voxeler-launcher.exe",
                "size": 200
            }),
        ];
        let (url, size) = pick_portable_exe_asset(&assets);
        assert!(url.ends_with("/voxeler-launcher.exe"));
        assert_eq!(size, 200);
    }

    #[test]
    fn prerelease_is_older_than_release() {
        assert_eq!(cmp_versions("0.1.4-BETA", "0.1.4"), -1);
        assert_eq!(cmp_versions("0.1.4", "0.1.4-BETA"), 1);
        assert_eq!(cmp_versions("v0.1.4-BETA", "0.1.4-beta"), 0);
    }

    #[test]
    fn prerelease_segments_and_core_versions_compare() {
        assert_eq!(cmp_versions("0.1.4-alpha", "0.1.4-beta"), -1);
        assert_eq!(cmp_versions("0.1.4-beta.1", "0.1.4-beta.2"), -1);
        assert_eq!(cmp_versions("0.1.4-beta.2", "0.1.4-beta.10"), -1);
        assert_eq!(cmp_versions("0.1.4", "0.2.0-alpha"), -1);
        assert_eq!(cmp_versions("1.2.0", "1.2.0"), 0);
    }

    #[test]
    fn legacy_releases_do_not_downgrade_new_branch() {
        assert!(!is_update_available("0.1.4-BETA", "1.2.0"));
        assert!(!is_update_available("0.1.4-BETA", "v1.2.1"));
        assert!(is_update_available("0.1.4-BETA", "0.1.4"));
        assert!(is_update_available("0.1.4-BETA", "0.1.5"));
    }
}
