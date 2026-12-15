//! Локальний Yggdrasil-сумісний сервер скінів.
//!
//! Гра запускається офлайн (`user_type: legacy`, порожній токен), тому Mojang
//! sessionserver не знає офлайн-UUID і завжди віддає стандартного Стіва —
//! саме на цьому етапі вибраний скін «скидався» до стандартного.
//!
//! Виправлення: перед стартом гри піднімається HTTP-сервер на 127.0.0.1,
//! а до JVM-аргументів додається `-javaagent:authlib-injector.jar=http://127.0.0.1:<порт>`.
//! authlib-injector переписує запити sessionserver.mojang.com на наш сервер,
//! який віддає профіль активного акаунта з текстурою вибраного скіну
//! (модель slim/standard береться з account_models).

use crate::{config, launch};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Порт активного сервера (None — ще не запущено). Сервер живе весь час процесу:
/// кожна відповідь свіже читає конфіг і файл скіну, тому завжди актуальна.
static PORT: OnceLock<u16> = OnceLock::new();

pub fn local_port() -> Option<u16> {
    PORT.get().copied()
}

/// Піднімає сервер (один раз за процес) і повертає порт. None — не вдалося біндитись.
pub fn ensure_started() -> Option<u16> {
    if let Some(p) = PORT.get() {
        return Some(*p);
    }
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    PORT.set(port).ok()?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = handle_conn(stream);
        }
    });
    Some(port)
}

/// Готова HTTP-відповідь.
pub struct Reply {
    status: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

fn reply(status: &'static str, content_type: &'static str, body: Vec<u8>) -> Reply {
    Reply { status, content_type, body }
}

const JSON: &str = "application/json";
const PNG: &str = "image/png";

fn handle_conn(stream: TcpStream) -> std::io::Result<()> {
    // конфіг читається при кожному запиті — відповіді завжди актуальні
    handle_conn_with(stream, &config::load())
}

fn handle_conn_with(mut stream: TcpStream, cfg: &config::Config) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 || data.len() > 65536 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        // достатньо прочитати запит (рядок методу + заголовки), тіло для GET не потрібне
        if data.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let line = String::from_utf8_lossy(&data);
    let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
    let rep = route(&path, cfg, local_port().unwrap_or(0));
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        rep.status,
        rep.content_type,
        rep.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&rep.body)?;
    stream.flush()
}

/// Чиста маршрутизація (тестується без мережі).
pub fn route(path: &str, cfg: &config::Config, port: u16) -> Reply {
    let path = path.split('?').next().unwrap_or("");
    match path {
        // метадані Yggdrasil-кореня: authlib-injector читає це при старті;
        // skinDomains обов'язковий — інакше текстури з 127.0.0.1 будуть заблоковані
        "/" => reply(
            "200 OK",
            JSON,
            json!({
                "skinDomains": ["127.0.0.1", "localhost"],
                "metaData": {
                    "implementationName": "Voxel Launcher",
                    "implementationVersion": env!("CARGO_PKG_VERSION"),
                }
            })
            .to_string()
            .into_bytes(),
        ),
        // текстура скіну: читається з диска при кожному запиті (завжди актуальна)
        "/skin/current.png" => match std::fs::read(config::current_skin_path(cfg)) {
            Ok(bytes) => reply("200 OK", PNG, bytes),
            Err(_) => reply("404 Not Found", JSON, br#"{"error":"no skin"}"#.to_vec()),
        },
        _ if path.starts_with(PROFILE_PREFIX) => {
            let hex = &path[PROFILE_PREFIX.len()..];
            // віддаємо профіль лише свого гравця: інші UUID офлайн-сервера — 204
            // (їхні скіни віддає сервер, на якому вони грають, не ми)
            let want = launch::offline_uuid(&cfg.active_account).replace('-', "");
            if hex == want && !hex.is_empty() {
                profile_reply(cfg, port, &cfg.active_account, hex)
            } else {
                reply("204 No Content", JSON, Vec::new())
            }
        }
        _ => reply("404 Not Found", JSON, br#"{"error":"not found"}"#.to_vec()),
    }
}

const PROFILE_PREFIX: &str = "/sessionserver/session/minecraft/profile/";

/// Профіль із властивістю textures (base64 JSON) — саме це читає SkinManager гри.
fn profile_reply(cfg: &config::Config, port: u16, nick: &str, hex_id: &str) -> Reply {
    let skin_url = format!("http://127.0.0.1:{port}/skin/current.png");
    let mut skin = json!({ "url": skin_url });
    // модель Slim передається метаданими — без них гра показує Classic-руки
    if config::current_model(cfg) == "slim" {
        skin["metadata"] = json!({ "model": "slim" });
    }
    let textures = json!({
        "timestamp": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
        "profileId": hex_id,
        "profileName": nick,
        "isPublic": true,
        "textures": { "SKIN": skin }
    });
    let value = STANDARD.encode(textures.to_string().as_bytes());
    let profile = json!({
        "id": hex_id,
        "name": nick,
        "properties": [ { "name": "textures", "value": value } ]
    });
    reply("200 OK", JSON, profile.to_string().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use serde_json::Value;
    use std::collections::HashMap;

    fn cfg(nick: &str, model: Option<&str>, sync: bool) -> Config {
        let mut c = Config::default();
        c.active_account = nick.into();
        c.skin_sync = sync;
        if let Some(m) = model {
            let mut models = HashMap::new();
            models.insert(if sync { "__shared".to_string() } else { nick.to_string() }, m.to_string());
            c.account_models = models;
        }
        c
    }

    /// Шлях профілю з офлайн-UUID акаунта.
    fn profile_path(nick: &str) -> String {
        format!("{PROFILE_PREFIX}{}", launch::offline_uuid(nick).replace('-', ""))
    }

    /// Декодує властивість textures із відповіді профілю.
    fn textures_of(r: &Reply) -> Value {
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        let b64 = v["properties"][0]["value"].as_str().unwrap();
        serde_json::from_slice(&STANDARD.decode(b64).unwrap()).unwrap()
    }

    #[test]
    fn profile_uses_slim_metadata_when_model_is_slim() {
        let c = cfg("Barbos", Some("slim"), false);
        let r = route(&profile_path("Barbos"), &c, 42);
        assert_eq!(r.status, "200 OK");
        let t = textures_of(&r);
        assert_eq!(t["textures"]["SKIN"]["metadata"]["model"], "slim");
        assert_eq!(t["profileName"], "Barbos");
        assert_eq!(t["profileId"], launch::offline_uuid("Barbos").replace('-', ""));
        assert!(t["textures"]["SKIN"]["url"].as_str().unwrap().contains("127.0.0.1:42"));
    }

    #[test]
    fn classic_skin_has_no_model_metadata() {
        let c = cfg("Barbos", Some("default"), false);
        let t = textures_of(&route(&profile_path("Barbos"), &c, 42));
        assert!(t["textures"]["SKIN"].get("metadata").is_none());
    }

    #[test]
    fn profile_only_served_for_own_offline_uuid() {
        let c = cfg("Barbos", None, false);
        let own = launch::offline_uuid("Barbos").replace('-', "");
        assert_eq!(route(&format!("{PROFILE_PREFIX}{own}"), &c, 42).status, "200 OK");
        // чужий офлайн-UUID → 204 (гра покаже йому стандартний скін, як і годиться)
        assert_eq!(route(&format!("{PROFILE_PREFIX}e3b0c44298fc1c149afbf4c8996fb924"), &c, 42).status, "204 No Content");
    }

    #[test]
    fn metadata_root_declares_skin_domains() {
        let c = cfg("N", None, false);
        let v: Value = serde_json::from_slice(&route("/", &c, 42).body).unwrap();
        let domains: Vec<&str> = v["skinDomains"].as_array().unwrap().iter().map(|d| d.as_str().unwrap()).collect();
        assert!(domains.contains(&"127.0.0.1"), "skinDomains мають містити 127.0.0.1: {v:?}");
    }

    #[test]
    fn unknown_path_is_404() {
        let c = cfg("N", None, false);
        assert_eq!(route("/whatever", &c, 42).status, "404 Not Found");
    }

    /// Повний круг по сокету: запит як від authlib-injector → 200 + властивість textures.
    #[test]
    fn round_trip_profile_over_real_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let c = cfg("Barbos", Some("slim"), false);
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let _ = handle_conn_with(s, &c);
            }
        });
        let hex = launch::offline_uuid("Barbos").replace('-', "");
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            s,
            "GET /sessionserver/session/minecraft/profile/{hex}?unsigned=false HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        )
        .unwrap();
        s.flush().unwrap();
        let mut buf = String::new();
        s.read_to_string(&mut buf).unwrap();
        assert!(buf.starts_with("HTTP/1.1 200 OK"), "отримано: {buf:.120}");
        // значення textures — base64, тож перевіряємо після розбору відповіді
        let (_head, body) = buf.split_once("\r\n\r\n").unwrap();
        let v: Value = serde_json::from_str(body).unwrap();
        assert_eq!(v["properties"][0]["name"], "textures");
        let t: Value = serde_json::from_slice(&STANDARD.decode(v["properties"][0]["value"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(t["textures"]["SKIN"]["metadata"]["model"], "slim");
        assert_eq!(t["profileName"], "Barbos");
    }
}
