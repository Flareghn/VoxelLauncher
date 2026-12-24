//! Самооновлення Voxel Launcher через GitHub Releases.
//!
//! Константу `UPDATE_REPO` підстав своїм репозиторієм у форматі "OWNER/REPO".

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

/// Репозиторій GitHub з релізами.
pub const UPDATE_REPO: &str = "Flareghn/VoxelLauncher";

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
    pub expected_sha256: String,
    pub installer_url: String,
    pub installer_size: u64,
    pub installer_sha256: String,
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("open for sha256: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("read for sha256: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn verify_file_sha256(path: &Path, expected: &str) -> Result<(), String> {
    let want = expected.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&want) {
        return Err("Реліз не містить валідного SHA-256 хешу (.sha256 або latest.json) — автооновлення зупинено".into());
    }
    let got = sha256_file(path)?;
    if got != want {
        return Err(format!("SHA-256 не збігається (очікувано {want}, отримано {got})"));
    }
    Ok(())
}

/// Парсить SHA-256 із `.sha256` файлу (формат `sha256sum`: `<hex>  <file>` або чистий `<hex>`).
pub fn parse_sha256_text(text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim().to_ascii_lowercase();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let hex = hash.to_ascii_lowercase();
        if !is_valid_sha256_hex(&hex) {
            continue;
        }
        match parts.next() {
            None => return Some(hex),
            Some(fname) => {
                let clean = fname.trim_start_matches('*').to_ascii_lowercase();
                if target.is_empty() || clean == target || clean.ends_with(&target) {
                    return Some(hex);
                }
            }
        }
    }
    None
}

/// Парсить SHA-256 із `latest.json` (`{"sha256": "..."}` або `{"assets": {"<name>": {"sha256": "..."}}}`).
pub fn parse_latest_json_sha256(v: &serde_json::Value, asset_name: &str) -> Option<String> {
    if let Some(s) = v["assets"][asset_name]["sha256"].as_str() {
        let hex = s.trim().to_ascii_lowercase();
        if is_valid_sha256_hex(&hex) {
            return Some(hex);
        }
    }
    if let Some(s) = v["sha256"].as_str() {
        let hex = s.trim().to_ascii_lowercase();
        if is_valid_sha256_hex(&hex) {
            return Some(hex);
        }
    }
    None
}

fn is_allowed_checksum_url(url: &str) -> bool {
    let trimmed = url.trim();
    let prefix = format!("https://github.com/{UPDATE_REPO}/releases/download/");
    !trimmed.contains("..") && trimmed.starts_with(&prefix)
}

fn fetch_release_sha256(assets: &[serde_json::Value], asset_url: &str) -> String {
    let asset_name = asset_url.rsplit('/').next().unwrap_or("");
    if asset_name.is_empty() {
        return String::new();
    }
    let want_sum = format!("{asset_name}.sha256").to_ascii_lowercase();
    for a in assets {
        let name = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
        let url = a["browser_download_url"].as_str().unwrap_or("");
        if name == want_sum && is_allowed_checksum_url(url) {
            if let Ok(resp) = crate::downloader::client()
                .get(url)
                .timeout(std::time::Duration::from_secs(15))
                .header("User-Agent", format!("VoxelLauncher/{CURRENT_VERSION}"))
                .send()
            {
                if resp.status().is_success() {
                    if let Ok(text) = resp.text() {
                        if let Some(hex) = parse_sha256_text(&text, asset_name) {
                            return hex;
                        }
                    }
                }
            }
        }
    }
    for a in assets {
        let name = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
        let url = a["browser_download_url"].as_str().unwrap_or("");
        if name == "latest.json" && is_allowed_checksum_url(url) {
            if let Ok(resp) = crate::downloader::client()
                .get(url)
                .timeout(std::time::Duration::from_secs(15))
                .header("User-Agent", format!("VoxelLauncher/{CURRENT_VERSION}"))
                .send()
            {
                if resp.status().is_success() {
                    if let Ok(v) = resp.json::<serde_json::Value>() {
                        if let Some(hex) = parse_latest_json_sha256(&v, asset_name) {
                            return hex;
                        }
                    }
                }
            }
        }
    }
    String::new()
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

/// Перевіряє, що URL NSIS-інсталятора належить довіреному GitHub Releases репозиторію.
pub fn is_allowed_installer_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.contains("..") || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let prefix = format!("https://github.com/{UPDATE_REPO}/releases/download/");
    if !trimmed.starts_with(&prefix) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("installer"))
}

fn pick_installer_asset(assets: &[serde_json::Value]) -> (String, u64) {
    for a in assets {
        let name = a["name"].as_str().unwrap_or("");
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".exe") && (lower.contains("setup") || lower.contains("installer")) {
            let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
            let size = a["size"].as_u64().unwrap_or(0);
            if is_allowed_installer_url(&url) {
                return (url, size);
            }
        }
    }
    (String::new(), 0)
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
            expected_sha256: String::new(),
            installer_url: String::new(),
            installer_size: 0,
            installer_sha256: String::new(),
        });
    };

    let notes = v["body"].as_str().unwrap_or("").to_string();
    let assets_slice = v["assets"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let (download_url, asset_size) = pick_portable_exe_asset(assets_slice);
    let (installer_url, installer_size) = pick_installer_asset(assets_slice);
    let expected_sha256 = if !download_url.is_empty() {
        fetch_release_sha256(assets_slice, &download_url)
    } else {
        String::new()
    };
    let installer_sha256 = if !installer_url.is_empty() {
        fetch_release_sha256(assets_slice, &installer_url)
    } else {
        String::new()
    };

    let has_update = is_update_available(CURRENT_VERSION, &latest);

    Ok(UpdateInfo {
        has_update,
        current_version: CURRENT_VERSION.to_string(),
        latest_version: latest,
        release_notes: notes,
        download_url,
        asset_size,
        expected_sha256,
        installer_url,
        installer_size,
        installer_sha256,
    })
}

/// Завантажує новий exe і підміняє поточний. Після успіху запускає новий і виходить.
pub fn install_self_update(
    app: &AppHandle,
    download_url: String,
    expected_size: u64,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    if !is_allowed_update_url(&download_url) {
        return Err("Недозволений URL оновлення або несумісний інсталятор (очікується портативний .exe з офіційного GitHub Releases)".into());
    }
    let want_sha = expected_sha256.unwrap_or_default();
    if !is_valid_sha256_hex(want_sha.trim()) {
        return Err("Реліз не містить валідного SHA-256 хешу (.sha256 або latest.json) — автооновлення зупинено".into());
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
    let mut throttle = crate::downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("write: {e}"))?;
        downloaded += n as u64;
        let pct = crate::downloader::calc_percent(downloaded, total);
        if throttle.should_emit("downloading", pct) {
            let _ = app.emit("update-progress", UpdateProgress { downloaded, total });
        }
    }
    let _ = app.emit("update-progress", UpdateProgress { downloaded, total });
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
    if let Err(e) = verify_file_sha256(&new_path, &want_sha) {
        let _ = fs::remove_file(&new_path);
        return Err(e);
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

    // запустити новий і вийти лише якщо запуск реально вдався
    if let Err(e) = std::process::Command::new(&current_exe).spawn() {
        return Err(format!("Не вдалося запустити оновлений лаунчер: {e}"));
    }
    app.exit(0);
    Ok(())
}

/// Завантажує NSIS-інсталятор (`Voxel Launcher_<ver>_x64-setup.exe`) у `%TEMP%` і запускає його.
/// Використовується, коли реліз на GitHub не містить портативного `voxeler-launcher.exe`.
pub fn install_nsis_update(
    app: &AppHandle,
    installer_url: String,
    expected_size: u64,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    if !is_allowed_installer_url(&installer_url) {
        return Err("Недозволений URL інсталятора оновлення".into());
    }
    let want_sha = expected_sha256.unwrap_or_default();
    if !is_valid_sha256_hex(want_sha.trim()) {
        return Err("Реліз не містить валідного SHA-256 хешу (.sha256 або latest.json) — запуск інсталятора зупинено".into());
    }
    let tmp_path = std::env::temp_dir().join("VoxelLauncher-update-setup.exe");
    let _ = fs::remove_file(&tmp_path);

    let client = crate::downloader::client();
    let mut resp = client
        .get(&installer_url)
        .header("User-Agent", format!("VoxelLauncher/{CURRENT_VERSION}"))
        .send()
        .map_err(|e| format!("Мережа: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub: HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(expected_size);
    let mut file = fs::File::create(&tmp_path).map_err(|e| format!("create setup: {e}"))?;
    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    let mut throttle = crate::downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("write: {e}"))?;
        downloaded += n as u64;
        let pct = crate::downloader::calc_percent(downloaded, total);
        if throttle.should_emit("downloading", pct) {
            let _ = app.emit("update-progress", UpdateProgress { downloaded, total });
        }
    }
    let _ = app.emit("update-progress", UpdateProgress { downloaded, total });
    file.flush().map_err(|e| format!("flush: {e}"))?;
    drop(file);

    let meta = fs::metadata(&tmp_path).map_err(|e| format!("metadata: {e}"))?;
    if meta.len() == 0 {
        let _ = fs::remove_file(&tmp_path);
        return Err("Завантажений інсталятор порожній".into());
    }
    if expected_size > 0 && meta.len() != expected_size {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Розмір інсталятора не збігається: {} != {}", meta.len(), expected_size));
    }
    if let Err(e) = verify_file_sha256(&tmp_path, &want_sha) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }

    if let Err(e) = std::process::Command::new(&tmp_path).spawn() {
        return Err(format!("Не вдалося запустити інсталятор оновлення: {e}"));
    }
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        cmp_versions, is_allowed_installer_url, is_allowed_update_url, is_update_available,
        pick_installer_asset, pick_portable_exe_asset,
    };

    #[test]
    fn sha256_verify_accepts_valid_and_rejects_tampered() {
        let p = std::env::temp_dir().join(format!("voxel-upd-sha-{}.bin", std::process::id()));
        std::fs::write(&p, b"voxel-update-payload").unwrap();
        let good = super::sha256_file(&p).unwrap();
        assert!(super::verify_file_sha256(&p, &good).is_ok());
        let bad = "0".repeat(64);
        assert!(super::verify_file_sha256(&p, &bad).is_err());
        assert!(super::verify_file_sha256(&p, "").is_err());
        let _ = std::fs::remove_file(&p);

        assert_eq!(
            super::parse_sha256_text(&format!("{good}  Voxel.Launcher_0.1.9_x64-setup.exe\n"), "Voxel.Launcher_0.1.9_x64-setup.exe").as_deref(),
            Some(good.as_str())
        );
        assert_eq!(super::parse_sha256_text(&good, "any.exe").as_deref(), Some(good.as_str()));
        let j = serde_json::json!({ "assets": { "app.exe": { "sha256": good } } });
        assert_eq!(super::parse_latest_json_sha256(&j, "app.exe").as_deref(), Some(good.as_str()));
    }

    #[test]
    fn installer_url_allowlist_and_asset_picker() {
        assert!(is_allowed_installer_url(
            "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9/Voxel.Launcher_0.1.9_x64-setup.exe"
        ));
        assert!(!is_allowed_installer_url(
            "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9/voxeler-launcher.exe"
        ));
        assert!(!is_allowed_installer_url("https://evil.example/VoxelLauncher_x64-setup.exe"));
        assert!(!is_allowed_installer_url(
            "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9/../evil-setup.exe"
        ));
        let assets = vec![serde_json::json!({
            "name": "Voxel Launcher_0.1.9_x64-setup.exe",
            "browser_download_url": "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9/Voxel.Launcher_0.1.9_x64-setup.exe",
            "size": 2980000
        })];
        let (url, size) = pick_installer_asset(&assets);
        assert!(url.ends_with("-setup.exe"));
        assert_eq!(size, 2980000);
    }

    #[test]
    fn update_url_allowlist_and_installer_rejection() {
        assert!(is_allowed_update_url(
            "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9-BETA/voxeler-launcher.exe"
        ));
        // Забороняємо інсталятори NSIS (*-setup.exe)
        assert!(!is_allowed_update_url(
            "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9-BETA/Voxel-Launcher_0.1.9-BETA_x64-setup.exe"
        ));
        // Забороняємо сторонні домени та path traversal
        assert!(!is_allowed_update_url("https://evil.example/voxeler-launcher.exe"));
        assert!(!is_allowed_update_url(
            "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9/../evil.exe"
        ));

        let assets = vec![
            serde_json::json!({
                "name": "Voxel-Launcher_0.1.9-BETA_x64-setup.exe",
                "browser_download_url": "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9-BETA/Voxel-Launcher_0.1.9-BETA_x64-setup.exe",
                "size": 100
            }),
            serde_json::json!({
                "name": "voxeler-launcher.exe",
                "browser_download_url": "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.1.9-BETA/voxeler-launcher.exe",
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
