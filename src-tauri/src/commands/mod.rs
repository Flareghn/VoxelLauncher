pub mod java;
pub mod server;
pub mod skins;
pub mod store;
pub mod system;

use crate::{config, downloader};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter};

pub(crate) fn slug(s: &str) -> String {
    let t: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    t.trim_matches('-').to_string()
}

pub(crate) fn instance_path(id: &str) -> PathBuf {
    config::instance_dir(Path::new(&config::load().root_dir), id)
}

pub(crate) fn valid_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return Err("Некоректний id інстанції".into());
    }
    Ok(())
}

/// Безпечне обрізання хвоста байтів за межами UTF-8 (не розриває кириличні символи).
pub(crate) fn utf8_tail(bytes: &[u8], max_bytes: usize) -> String {
    if bytes.len() <= max_bytes {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut start = bytes.len() - max_bytes;
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        start += 1;
    }
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

pub(crate) fn chrono_stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

/// Конвертує фізичний розмір вікна у логічні пікселі для збереження (захист від HiDPI-розростання).
pub(crate) fn physical_to_logical_saved_size(width: u32, height: u32, scale_factor: f64) -> Option<(u32, u32)> {
    let scale = if scale_factor.is_finite() && scale_factor > 0.25 {
        scale_factor
    } else {
        1.0
    };
    let lw = (width as f64 / scale).round() as u32;
    let lh = (height as f64 / scale).round() as u32;
    if lw >= 980 && lh >= 620 {
        Some((lw.min(3840), lh.min(2160)))
    } else {
        None
    }
}

/// Хелпер для тротленого еміту події `download-progress` (~8 разів/с) у фронтенд.
pub(crate) fn emit_dl(
    app: &AppHandle,
    throttle: &mut downloader::ProgressThrottle,
    id: &str,
    name: &str,
    item_type: &str,
    status: &str,
    downloaded: u64,
    total: u64,
    error: Option<String>,
) {
    let percent = if status == "done" {
        100
    } else {
        downloader::calc_percent(downloaded, total)
    };
    if !throttle.should_emit(status, percent) {
        return;
    }
    let _ = app.emit(
        "download-progress",
        downloader::DownloadProgress {
            id: id.to_string(),
            name: name.to_string(),
            item_type: item_type.to_string(),
            status: status.to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent,
            error,
        },
    );
}

/// Емітить термінальну подію (`done` / `cancelled` / `error`) для завершеного завантаження.
pub(crate) fn emit_dl_result<T>(
    app: &AppHandle,
    throttle: &mut downloader::ProgressThrottle,
    id: &str,
    name: &str,
    item_type: &str,
    last_bytes: (u64, u64),
    res: &Result<T, String>,
) {
    match res {
        Ok(_) => emit_dl(app, throttle, id, name, item_type, "done", last_bytes.0, last_bytes.1, None),
        Err(e) if e == downloader::CANCELLED_ERR => {
            emit_dl(app, throttle, id, name, item_type, "cancelled", last_bytes.0, last_bytes.1, None)
        }
        Err(e) => emit_dl(app, throttle, id, name, item_type, "error", last_bytes.0, last_bytes.1, Some(e.clone())),
    }
}

#[cfg(windows)]
pub(crate) fn reveal(p: &Path) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub(crate) fn reveal(p: &Path) -> Result<(), String> {
    Err(format!("Відкрий теку вручну: {}", p.display()))
}

pub(crate) fn is_within_allowed_dirs(target: &Path, allowed_roots: &[PathBuf]) -> bool {
    // Забороняємо path traversal сегменти `..` у сирому шляху
    if target.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return false;
    }
    // Знаходимо найглибшого існуючого предка й звіряємо після canonicalize (працює ще до create_dir_all)
    let Some(existing_anc) = target.ancestors().find(|a| a.exists()) else {
        return false;
    };
    let Ok(anc_canon) = fs::canonicalize(existing_anc) else {
        return false;
    };
    allowed_roots.iter().any(|r| {
        fs::canonicalize(r)
            .map(|rc| anc_canon.starts_with(&rc))
            .unwrap_or(false)
    })
}

pub(crate) mod sysmem {
    #[cfg(windows)]
    pub fn total_mb() -> u64 {
        #[repr(C)]
        struct MemStatus {
            length: u32,
            load: u32,
            total_phys: u64,
            avail_phys: u64,
            total_page: u64,
            avail_page: u64,
            total_virtual: u64,
            avail_virtual: u64,
            avail_ext: u64,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(buf: *mut MemStatus) -> i32;
        }
        let mut m = MemStatus {
            length: std::mem::size_of::<MemStatus>() as u32,
            load: 0,
            total_phys: 0,
            avail_phys: 0,
            total_page: 0,
            avail_page: 0,
            total_virtual: 0,
            avail_virtual: 0,
            avail_ext: 0,
        };
        // SAFETY: структура відповідає MEMORYSTATUSEX, length заповнено
        if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
            m.total_phys / (1024 * 1024)
        } else {
            16384
        }
    }
    #[cfg(not(windows))]
    pub fn total_mb() -> u64 {
        16384
    }
}
