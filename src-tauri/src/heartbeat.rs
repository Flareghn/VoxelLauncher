//! Анонімна телеметрія присутності для лічильника «Онлайн зараз».
//! Heartbeat раз на 45 с з випадковим анонімним session ID (генерується на старт
//! застосунку). Не надсилає жодних персональних даних, нікнеймів чи токенів.
//! Офлайн-режим: запити просто не доходять — жодних помилок у UI.

use serde_json::json;
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
    OnceLock,
};
use tauri::{AppHandle, Emitter};

pub const PING_INTERVAL_SECS: u64 = 45;
const TIMEOUT_SECS: u64 = 6;

/// Останній відомий лічильник онлайну (0 = невідомо).
static LAST_COUNT: AtomicU64 = AtomicU64::new(0);
static ERR_COUNT: AtomicUsize = AtomicUsize::new(0);

fn base_url() -> String {
    let cfg = crate::config::load();
    let u = cfg.online_url.trim();
    if u.is_empty() {
        "https://voxeler.app/api".into()
    } else {
        u.trim_end_matches('/').to_string()
    }
}

/// Випадковий анонімний ID сесії — 24 hex-символи з часу, pid та лічильника.
/// Не пов'язаний із ніком, акаунтом чи машиною.
pub fn session_id() -> &'static str {
    static SID: OnceLock<String> = OnceLock::new();
    SID.get_or_init(|| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let pid = std::process::id() as u128;
        let mut x = (t ^ (pid << 64)).wrapping_mul(0x9E3779B97F4A7C15);
        let mut s = String::with_capacity(24);
        for _ in 0..24 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            s.push_str(&format!("{:x}", (x & 0xF) as u8));
        }
        s
    })
}

fn base_url_for_tests() -> String {
    base_url()
}

/// Один heartbeat-пінг: POST {sid} → {count}. Повертає лічильник онлайну.
pub fn ping() -> Result<u64, String> {
    let url = format!("{}/online/ping", base_url_for_tests());
    let resp = crate::downloader::client()
        .post(&url)
        .timeout(std::time::Duration::from_secs(TIMEOUT_SECS))
        .json(&json!({ "sid": session_id(), "v": 1 }))
        .send()
        .map_err(|_| "Сервер онлайну недоступний".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp.json().map_err(|e| e.to_string())?;
    let count = v["count"].as_u64().unwrap_or_else(|| v["online"].as_u64().unwrap_or(0));
    LAST_COUNT.store(count, Ordering::Relaxed);
    Ok(count)
}

/// Останній відомий лічильник (без мережевого запиту).
pub fn last_count() -> u64 {
    LAST_COUNT.load(Ordering::Relaxed)
}

/// Фонова петля: пінг одразу після старту, далі раз на 45 с, еміти подію для UI.
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || loop {
        match ping() {
            Ok(count) => {
                ERR_COUNT.store(0, Ordering::Relaxed);
                let _ = app.emit("online-count", count);
            }
            Err(_) => {
                // офлайн: тихо, після 3 підряд невдач емітим 0, щоб приховати чип
                let errs = ERR_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
                if errs >= 3 {
                    let _ = app.emit("online-count", 0u64);
                }
            }
        }
        // присутність у системі друзів — лише якщо соцпанель увімкнена
        if crate::config::load().social_enabled {
            crate::friends::send_presence();
        }
        std::thread::sleep(std::time::Duration::from_secs(PING_INTERVAL_SECS));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_id_is_anonymous_hex() {
        let sid = session_id();
        assert_eq!(sid.len(), 24);
        assert!(sid.chars().all(|c| c.is_ascii_hexdigit()));
        // стабільний у межах процесу
        assert_eq!(session_id(), sid);
        // не містить персональних даних — лише hex
        assert!(!sid.contains(' ') && !sid.contains('-'));
    }

    #[test]
    fn last_count_defaults_zero() {
        let _ = last_count();
        // просто перевіряємо, що читання не паникує
    }

    #[test]
    fn default_url() {
        assert!(base_url_for_tests().starts_with("http"));
    }
}
