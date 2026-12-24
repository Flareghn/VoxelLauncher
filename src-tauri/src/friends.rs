//! Система друзів: кожен профіль має 5-значний ID (10000..99999), зберігається
//! в конфігу. Друзі додаються за ID; заявки й онлайн-статус синхронізуються через
//! сервер релею (`online_url`), за офлайну система працює локально
//! (список і статі «невідомо») і не падає.

use crate::config::{self, valid_friend_id, Config, Friend};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::Emitter;

/// База сервера релею: online_url з конфігу або вбудований дефолт.
fn base_url() -> String {
    let cfg = config::load();
    let u = cfg.online_url.trim();
    if u.is_empty() {
        "https://voxeler.app/api".to_string()
    } else if u.ends_with('/') {
        u.trim_end_matches('/').to_string()
    } else {
        u.to_string()
    }
}

/// Короткий HTTP-запит із таймаутом; помилка — текстом, без паник.
fn req(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let url = format!("{}{}", base_url(), path);
    let client = crate::downloader::client();
    let mut r = match method {
        "POST" => client.post(&url).json(&body.unwrap_or(json!({}))),
        "GET" => client.get(&url),
        _ => return Err("невідомий метод".into()),
    };
    r = r
        .timeout(std::time::Duration::from_secs(5))
        .header("Accept", "application/json");
    let resp = r.send().map_err(|_| "Сервер релею недоступний (офлайн-режим)".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Сервер релею: HTTP {}", resp.status()));
    }
    resp.json::<Value>().map_err(|e| format!("Пошкоджена відповідь сервера: {e}"))
}

// ---------------------------------------------------------------- мої дані

/// Свій 5-значний ID (генерується один раз і зберігається в конфігу).
pub fn my_id() -> u32 {
    let mut cfg = config::load();
    if !valid_friend_id(cfg.friend_id) {
        cfg.friend_id = config::generate_friend_id();
        let _ = config::save(&cfg);
    }
    cfg.friend_id
}

fn load_friends(cfg: &Config) -> Vec<Friend> {
    cfg.friends.clone()
}

fn save_friends(friends: &[Friend]) -> Result<(), String> {
    let mut cfg = config::load();
    cfg.friends = friends.to_vec();
    config::save(&cfg)
}

// ---------------------------------------------------------------- операції

/// Список друзів; якщо сервер доступний — оновлює онлайн-статуси й імена.
pub fn list() -> Vec<Friend> {
    let mut friends = load_friends(&config::load());
    // спроба підтягнути онлайн-статуси з сервера (тихо, без помилок в UI)
    let _ = refresh_online(&mut friends);
    friends
}

fn refresh_online(friends: &mut [Friend]) -> Result<(), String> {
    if friends.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = friends.iter().map(|f| f.id.to_string()).collect();
    let v = req("GET", &format!("/friends/status?ids={}", ids.join(",")), None)?;
    if let Some(arr) = v["online"].as_array() {
        let online_set: Vec<u32> = arr
            .iter()
            .filter_map(|x| x.as_u64().map(|n| n as u32))
            .collect();
        for f in friends.iter_mut() {
            f.status = if online_set.contains(&f.id) { "online".into() } else { "offline".into() };
        }
    }
    Ok(())
}

/// Додавання друга за 5-значним ID. Якщо сервер доступний — надсилає заявку;
/// локально друг одразу з'являється зі статусом «очікує підтвердження».
pub fn add(id: u32) -> Result<Friend, String> {
    if !valid_friend_id(id) {
        return Err(format!("ID має бути 5 цифр у межах 10000–99999 (отримано {id})"));
    }
    let mine = my_id();
    if id == mine {
        return Err("Це твій власний ID — додати себе в друзі не можна".into());
    }
    let mut friends = load_friends(&config::load());
    if friends.iter().any(|f| f.id == id) {
        return Err(format!("Друг із ID {id} вже є у списку"));
    }
    // спробуємо дізнатися ім'я з сервера
    let name = match req("GET", &format!("/friends/{id}"), None) {
        Ok(v) => v["name"].as_str().unwrap_or("").to_string(),
        Err(_) => String::new(),
    };
    let display = if name.is_empty() { format!("Гравець {id}") } else { name };
    // заявка серверу (не фатально, якщо офлайн)
    let _ = req("POST", "/friends/add", Some(json!({ "from": mine, "to": id })));
    let f = Friend { id, name: display, status: "pending".into() };
    friends.push(f.clone());
    save_friends(&friends)?;
    Ok(f)
}

pub fn remove(id: u32) -> Result<(), String> {
    let mut friends = load_friends(&config::load());
    let n = friends.len();
    friends.retain(|f| f.id != id);
    if friends.len() == n {
        return Err(format!("Друга з ID {id} не знайдено"));
    }
    let mine = my_id();
    let _ = req("POST", "/friends/remove", Some(json!({ "from": mine, "to": id })));
    save_friends(&friends)
}

/// Вхідні/вихідні заявки з сервера (офлайн — порожньо).
pub fn requests() -> Value {
    let mine = my_id();
    match req("GET", &format!("/friends/requests/{mine}"), None) {
        Ok(v) => v,
        Err(_) => json!({ "incoming": [], "outgoing": [] }),
    }
}

/// Прийняти/відхилити заявку друга за ID.
pub fn respond(from: u32, accept: bool) -> Result<(), String> {
    let mine = my_id();
    req(
        "POST",
        "/friends/respond",
        Some(json!({ "from": mine, "to": from, "accept": accept })),
    )?;
    if accept {
        let mut friends = load_friends(&config::load());
        if let Some(f) = friends.iter_mut().find(|f| f.id == from) {
            f.status = "online".into();
        } else {
            let name = match req("GET", &format!("/friends/{from}"), None) {
                Ok(v) => v["name"].as_str().unwrap_or("").to_string(),
                Err(_) => String::new(),
            };
            let display = if name.is_empty() { format!("Гравець {from}") } else { name };
            friends.push(Friend { id: from, name: display, status: "online".into() });
        }
        save_friends(&friends)?;
    }
    Ok(())
}

/// Тестовий URL для синхронізації (використовується юніт-тестами косвенно).
pub fn current_base_url() -> String {
    base_url()
}

/// Подія для UI: оновлення списку друзів.
pub fn emit_friends(app: &tauri::AppHandle) {
    let _ = app.emit("friends-updated", list());
}

/// Присутність на релеї: реєструє friend_id + ім'я на 75 с.
/// Викликається лише коли соціальна панель увімкнена — анонімний heartbeat онлайну
/// (heartbeat.rs) залишаються повністю анонімним і не пересікається з цим.
pub fn send_presence() {
    let id = my_id();
    let name = crate::config::load().active_account;
    if name.trim().is_empty() {
        return;
    }
    let _ = req("POST", "/friends/presence", Some(json!({ "id": id, "name": name })));
}

#[derive(Default)]
pub struct FriendsHandle(pub Mutex<()>);

// ---------------------------------------------------------------- HWID + device.key + live activity

const FRIENDS_HEARTBEAT_SECS: u64 = 20;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DeviceIdentity {
    pub friend_code: String,
    pub device_token: String,
}

#[derive(Clone, Debug, Default)]
struct Activity {
    /// "lobby" | "playing"
    state: String,
    server_address: Option<String>,
    session_started_at: Option<u64>,
}

static ACTIVITY: OnceLock<(Mutex<Activity>, Condvar)> = OnceLock::new();

fn activity_sync() -> &'static (Mutex<Activity>, Condvar) {
    ACTIVITY.get_or_init(|| {
        (
            Mutex::new(Activity {
                state: "lobby".into(),
                server_address: None,
                session_started_at: None,
            }),
            Condvar::new(),
        )
    })
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn device_key_path() -> PathBuf {
    config::voxeler_dir().join("device.key")
}

/// Детермінований SHA-256 HWID на основі MachineGuid (Windows) та ідентифікатора ПК.
pub fn compute_hwid_hash() -> String {
    let mut parts: Vec<String> = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey("SOFTWARE\\Microsoft\\Cryptography")
        {
            if let Ok(guid) = key.get_value::<String, _>("MachineGuid") {
                if !guid.trim().is_empty() {
                    parts.push(guid.trim().to_string());
                }
            }
        }
    }
    if let Ok(host) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
        if !host.trim().is_empty() {
            parts.push(host.trim().to_string());
        }
    }
    if let Ok(cpu) = std::env::var("PROCESSOR_IDENTIFIER") {
        if !cpu.trim().is_empty() {
            parts.push(cpu.trim().to_string());
        }
    }
    if parts.is_empty() {
        parts.push(format!("voxel-fallback-{}", my_id()));
    }
    let mut h = Sha256::new();
    h.update(b"voxel-hwid-v1:");
    h.update(parts.join("|").as_bytes());
    format!("{:x}", h.finalize())
}

pub fn load_device_key() -> Option<DeviceIdentity> {
    let raw = std::fs::read_to_string(device_key_path()).ok()?;
    let id: DeviceIdentity = serde_json::from_str(&raw).ok()?;
    if id.friend_code.is_empty() || id.device_token.is_empty() {
        None
    } else {
        Some(id)
    }
}

fn save_device_key(id: &DeviceIdentity) -> Result<(), String> {
    std::fs::create_dir_all(config::voxeler_dir()).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(id).map_err(|e| e.to_string())?;
    std::fs::write(device_key_path(), json).map_err(|e| e.to_string())
}

fn req_authed(method: &str, path: &str, token: Option<&str>, body: Option<Value>) -> Result<Value, String> {
    let url = format!("{}{}", base_url(), path);
    let client = crate::downloader::client();
    let mut r = match method {
        "POST" => client.post(&url).json(&body.unwrap_or(json!({}))),
        "GET" => client.get(&url),
        "DELETE" => client.delete(&url),
        _ => return Err("невідомий метод".into()),
    };
    r = r
        .timeout(Duration::from_secs(6))
        .header("Accept", "application/json");
    if let Some(t) = token {
        r = r.header("X-Device-Token", t);
    }
    let resp = r.send().map_err(|_| "Сервер друзів недоступний (офлайн-режим)".to_string())?;
    let status = resp.status();
    let v = resp.json::<Value>().unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = v["error"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| format!("Сервер друзів: HTTP {status}"));
        return Err(msg);
    }
    Ok(v)
}

fn current_nickname() -> String {
    let n = config::load().active_account;
    if n.trim().is_empty() {
        "Гравець".into()
    } else {
        n.trim().to_string()
    }
}

/// Реєструє ПК по HWID на сервері та зберігає `device.key`.
pub fn register_device() -> Result<DeviceIdentity, String> {
    let hwid_hash = compute_hwid_hash();
    let nickname = current_nickname();
    let v = req_authed(
        "POST",
        "/friends/register",
        None,
        Some(json!({ "hwid_hash": hwid_hash, "nickname": nickname })),
    )?;
    let friend_code = v["friend_code"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Сервер не повернув friend_code")?
        .to_string();
    let device_token = v["device_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Сервер не повернув device_token")?
        .to_string();
    let id = DeviceIdentity { friend_code, device_token };
    let _ = save_device_key(&id);
    Ok(id)
}

fn ensure_device() -> Result<DeviceIdentity, String> {
    if let Some(id) = load_device_key() {
        return Ok(id);
    }
    register_device()
}

pub fn search_by_code(code: &str) -> Result<Value, String> {
    let dev = ensure_device()?;
    let clean = code.trim().to_uppercase();
    if clean.is_empty() {
        return Err("Введіть код друга".into());
    }
    req_authed("GET", &format!("/friends/search?code={clean}"), Some(&dev.device_token), None)
}

pub fn request_by_code(code: &str) -> Result<Value, String> {
    let dev = ensure_device()?;
    let clean = code.trim().to_uppercase();
    req_authed(
        "POST",
        "/friends/request",
        Some(&dev.device_token),
        Some(json!({ "code": clean })),
    )
}

pub fn respond_by_code(code: &str, accept: bool) -> Result<(), String> {
    let dev = ensure_device()?;
    let clean = code.trim().to_uppercase();
    req_authed(
        "POST",
        "/friends/respond-code",
        Some(&dev.device_token),
        Some(json!({ "code": clean, "accept": accept })),
    )?;
    Ok(())
}

pub fn delete_by_code(code: &str) -> Result<(), String> {
    let dev = ensure_device()?;
    let clean = code.trim().to_uppercase();
    req_authed("DELETE", &format!("/friends/{clean}"), Some(&dev.device_token), None)?;
    Ok(())
}

/// Парсер рядків логу Minecraft для живого статусу активності.
#[derive(Debug, PartialEq, Eq)]
pub enum LogActivity {
    Server(String),
    Singleplayer,
    Disconnected,
}

pub fn parse_game_log_activity(line: &str) -> Option<LogActivity> {
    if let Some(pos) = line.find("Connecting to ") {
        let rest = line[pos + "Connecting to ".len()..].trim();
        let mut parts = rest.split(',');
        let host = parts.next()?.trim().trim_end_matches('.');
        if host.is_empty() {
            return None;
        }
        let port = parts
            .next()
            .and_then(|p| p.trim().split_whitespace().next())
            .and_then(|p| p.parse::<u16>().ok());
        let addr = match port {
            Some(25565) | None => host.to_string(),
            Some(p) => format!("{host}:{p}"),
        };
        return Some(LogActivity::Server(addr));
    }
    if line.contains("Starting integrated minecraft server") {
        return Some(LogActivity::Singleplayer);
    }
    if line.contains("Disconnected")
        || line.contains("Stopping singleplayer server")
        || line.contains("Stopping server")
    {
        return Some(LogActivity::Disconnected);
    }
    None
}

pub fn set_game_started() {
    let (lock, cv) = activity_sync();
    if let Ok(mut a) = lock.lock() {
        a.state = "playing".into();
        a.server_address = None;
        a.session_started_at = Some(now_secs());
    }
    cv.notify_all();
}

pub fn on_game_log_line(line: &str) {
    let Some(ev) = parse_game_log_activity(line) else {
        return;
    };
    let (lock, cv) = activity_sync();
    let changed = if let Ok(mut a) = lock.lock() {
        match ev {
            LogActivity::Server(addr) => {
                let c = a.server_address.as_deref() != Some(addr.as_str()) || a.state != "playing";
                a.state = "playing".into();
                a.server_address = Some(addr);
                if a.session_started_at.is_none() {
                    a.session_started_at = Some(now_secs());
                }
                c
            }
            LogActivity::Singleplayer => {
                let c = a.server_address.is_some() || a.state != "playing";
                a.state = "playing".into();
                a.server_address = None;
                if a.session_started_at.is_none() {
                    a.session_started_at = Some(now_secs());
                }
                c
            }
            LogActivity::Disconnected => {
                let c = a.server_address.is_some();
                a.server_address = None;
                c
            }
        }
    } else {
        false
    };
    if changed {
        cv.notify_all();
    }
}

pub fn set_game_exited() {
    let (lock, cv) = activity_sync();
    if let Ok(mut a) = lock.lock() {
        a.state = "lobby".into();
        a.server_address = None;
        a.session_started_at = None;
    }
    cv.notify_all();
}

pub fn heartbeat_once(app: Option<&tauri::AppHandle>) -> Result<Value, String> {
    let dev = ensure_device()?;
    let act = activity_sync()
        .0
        .lock()
        .map(|a| a.clone())
        .unwrap_or_default();
    let payload = json!({
        "nickname": current_nickname(),
        "state": if act.state.is_empty() { "lobby" } else { act.state.as_str() },
        "server_address": act.server_address,
        "session_started_at": act.session_started_at,
    });
    let res = match req_authed("POST", "/friends/heartbeat", Some(&dev.device_token), Some(payload.clone())) {
        Ok(v) => v,
        Err(e) if e.contains("401") || e.contains("авторизація") => {
            let fresh = register_device()?;
            req_authed("POST", "/friends/heartbeat", Some(&fresh.device_token), Some(payload))?
        }
        Err(e) => return Err(e),
    };
    if let Some(a) = app {
        let _ = a.emit("friends-sync", res.clone());
    }
    Ok(res)
}

/// Сповіщає фоновий воркер друзів про зміну налаштування `social_enabled`.
pub fn notify_social_changed() {
    let (_, cv) = activity_sync();
    cv.notify_all();
}

/// Фоновий воркер: реєструє HWID і шле `POST /friends/heartbeat` кожні 20 с
/// ТІЛЬКИ коли користувач явно увімкнув `social_enabled` у налаштуваннях.
pub fn spawn_heartbeat(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut registered = false;
        let (lock, cv) = activity_sync();
        loop {
            if config::load().social_enabled {
                if !registered {
                    registered = register_device().is_ok();
                }
                if registered {
                    let _ = heartbeat_once(Some(&app));
                }
            }
            let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let _ = cv.wait_timeout(guard, Duration::from_secs(FRIENDS_HEARTBEAT_SECS));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::generate_friend_id;

    #[test]
    fn add_rejects_invalid_ids() {
        // 4 цифри
        assert!(add(9999).is_err());
        // 6 цифр
        assert!(add(100000).is_err());
        // нуль
        assert!(add(0).is_err());
    }

    #[test]
    fn base_url_normalizes_trailing_slash() {
        let u = current_base_url();
        assert!(!u.ends_with('/') || u.len() <= 1);
    }

    #[test]
    fn generated_id_in_range() {
        for _ in 0..100 {
            let id = generate_friend_id();
            assert!(valid_friend_id(id));
        }
    }

    #[test]
    fn hwid_hash_is_64_hex_and_deterministic() {
        let a = compute_hwid_hash();
        let b = compute_hwid_hash();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(a, b);
    }

    #[test]
    fn parse_game_log_detects_server_singleplayer_and_disconnect() {
        assert_eq!(
            parse_game_log_activity("[12:00:01] [Render thread/INFO]: Connecting to play.hypixel.net, 25565"),
            Some(LogActivity::Server("play.hypixel.net".into()))
        );
        assert_eq!(
            parse_game_log_activity("[12:00:01] [Render thread/INFO]: Connecting to mc.example.ua, 25570"),
            Some(LogActivity::Server("mc.example.ua:25570".into()))
        );
        assert_eq!(
            parse_game_log_activity("[12:01:00] [Server thread/INFO]: Starting integrated minecraft server version 1.21.1"),
            Some(LogActivity::Singleplayer)
        );
        assert_eq!(
            parse_game_log_activity("[12:05:00] [Render thread/INFO]: Disconnected from server"),
            Some(LogActivity::Disconnected)
        );
    }
}
