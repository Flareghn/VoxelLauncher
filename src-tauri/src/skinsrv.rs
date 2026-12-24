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
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use rand::rngs::OsRng;
use rsa::{
    pkcs1v15::SigningKey,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding},
    signature::{SignatureEncoding, Signer},
    RsaPrivateKey,
};
use serde_json::json;
use sha1::{Digest, Sha1};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct RsaKeys {
    signing_key: SigningKey<Sha1>,
    public_pem: String,
}

static KEYS: OnceLock<RsaKeys> = OnceLock::new();

fn key_path() -> PathBuf {
    config::voxeler_dir().join("skinsrv_key.pem")
}

fn load_or_generate_keys() -> RsaKeys {
    let path = key_path();
    let priv_key = fs::read_to_string(&path)
        .ok()
        .and_then(|pem| RsaPrivateKey::from_pkcs8_pem(&pem).ok())
        .unwrap_or_else(|| {
            let key = RsaPrivateKey::new(&mut OsRng, 2048).expect("failed to generate RSA 2048 key");
            if let Ok(pem) = key.to_pkcs8_pem(LineEnding::LF) {
                let _ = fs::create_dir_all(config::voxeler_dir());
                let _ = fs::write(&path, pem.as_bytes());
            }
            key
        });
    let public_pem = priv_key
        .to_public_key()
        .to_public_key_pem(LineEnding::LF)
        .expect("failed to encode RSA public key PEM");
    let signing_key = SigningKey::<Sha1>::new(priv_key);
    RsaKeys { signing_key, public_pem }
}

fn keys() -> &'static RsaKeys {
    KEYS.get_or_init(load_or_generate_keys)
}

fn sign_value(value: &str) -> String {
    let sig = keys().signing_key.sign(value.as_bytes());
    STANDARD.encode(sig.to_bytes())
}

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
    // Попередньо готуємо RSA-ключ у фоні, щоб перший HTTP-запит від гри не чекав генерації
    std::thread::spawn(|| {
        let _ = keys();
    });
    std::thread::spawn(move || {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        const MAX_CONNS: usize = 16;
        let active = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming().flatten() {
            if active.load(Ordering::Relaxed) >= MAX_CONNS {
                drop(stream);
                continue;
            }
            active.fetch_add(1, Ordering::Relaxed);
            let active_c = Arc::clone(&active);
            std::thread::spawn(move || {
                struct Guard(Arc<AtomicUsize>);
                impl Drop for Guard {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::Relaxed);
                    }
                }
                let _g = Guard(active_c);
                let _ = handle_conn(stream);
            });
        }
    });
    Some(port)
}

/// Готова HTTP-відповідь.
pub struct Reply {
    status: &'static str,
    content_type: &'static str,
    cache_control: Option<&'static str>,
    body: Vec<u8>,
}

fn reply(status: &'static str, content_type: &'static str, body: Vec<u8>) -> Reply {
    Reply { status, content_type, cache_control: None, body }
}

fn reply_no_cache(status: &'static str, content_type: &'static str, body: Vec<u8>) -> Reply {
    Reply {
        status,
        content_type,
        cache_control: Some("no-store, no-cache, must-revalidate"),
        body,
    }
}

fn short_hash(bytes: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(bytes);
    let digest = h.finalize();
    digest[..6].iter().map(|b| format!("{b:02x}")).collect()
}

// ---------- чиста неруйнівна адаптація slim-рук під Classic (PNG у пам'яті) ----------

fn png_crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    out.extend_from_slice(&png_crc32(chunk_type, data).to_be_bytes());
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let pa = (p - a as i32).abs();
    let pb = (p - b as i32).abs();
    let pc = (p - c as i32).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn decode_png_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 33 || bytes[..8] != SIG {
        return None;
    }
    let mut pos = 8usize;
    let mut w = 0u32;
    let mut h = 0u32;
    let mut color_type = 0u8;
    let mut idat = Vec::new();
    let mut plte: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        if pos + 12 + len > bytes.len() {
            return None;
        }
        let data = &bytes[pos + 8..pos + 8 + len];
        if ctype == b"IHDR" && len >= 13 {
            w = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            h = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
            let bit_depth = data[8];
            color_type = data[9];
            // підтримуємо 8-бітні RGBA (6), RGB (2) та індексовані Palette (3), не interlaced
            if bit_depth != 8 || !matches!(color_type, 2 | 3 | 6) || data[12] != 0 {
                return None;
            }
        } else if ctype == b"PLTE" {
            plte.clear();
            for chunk in data.chunks_exact(3) {
                plte.push([chunk[0], chunk[1], chunk[2]]);
            }
        } else if ctype == b"tRNS" {
            trns = data.to_vec();
        } else if ctype == b"IDAT" {
            idat.extend_from_slice(data);
        } else if ctype == b"IEND" {
            break;
        }
        pos += 12 + len;
    }
    if w == 0 || h == 0 || w > 1024 || h > 1024 || idat.is_empty() {
        return None;
    }
    if color_type == 3 && plte.is_empty() {
        return None;
    }
    let bpp = match color_type {
        6 => 4usize,
        2 => 3usize,
        3 => 1usize,
        _ => return None,
    };
    let stride = (w as usize).checked_mul(bpp)?;
    let expected = (stride + 1).checked_mul(h as usize)?;
    let mut raw = Vec::with_capacity(expected);
    ZlibDecoder::new(idat.as_slice()).read_to_end(&mut raw).ok()?;
    if raw.len() < expected {
        return None;
    }
    let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut prev = vec![0u8; stride];
    let mut cur = vec![0u8; stride];
    for y in 0..h as usize {
        let row_start = y * (stride + 1);
        let filter = raw[row_start];
        cur.copy_from_slice(&raw[row_start + 1..row_start + 1 + stride]);
        match filter {
            0 => {}
            1 => {
                for x in bpp..stride {
                    cur[x] = cur[x].wrapping_add(cur[x - bpp]);
                }
            }
            2 => {
                for x in 0..stride {
                    cur[x] = cur[x].wrapping_add(prev[x]);
                }
            }
            3 => {
                for x in 0..stride {
                    let a = if x >= bpp { cur[x - bpp] as u16 } else { 0 };
                    let b = prev[x] as u16;
                    cur[x] = cur[x].wrapping_add(((a + b) / 2) as u8);
                }
            }
            4 => {
                for x in 0..stride {
                    let a = if x >= bpp { cur[x - bpp] } else { 0 };
                    let b = prev[x];
                    let c = if x >= bpp { prev[x - bpp] } else { 0 };
                    cur[x] = cur[x].wrapping_add(paeth(a, b, c));
                }
            }
            _ => return None,
        }
        let dst_row = y * (w as usize) * 4;
        if bpp == 4 {
            out[dst_row..dst_row + stride].copy_from_slice(&cur);
        } else if bpp == 3 {
            for x in 0..w as usize {
                out[dst_row + x * 4] = cur[x * 3];
                out[dst_row + x * 4 + 1] = cur[x * 3 + 1];
                out[dst_row + x * 4 + 2] = cur[x * 3 + 2];
                out[dst_row + x * 4 + 3] = 255;
            }
        } else {
            for x in 0..w as usize {
                let idx = cur[x] as usize;
                let rgb = plte.get(idx).copied().unwrap_or([0, 0, 0]);
                let alpha = trns.get(idx).copied().unwrap_or(255);
                out[dst_row + x * 4] = rgb[0];
                out[dst_row + x * 4 + 1] = rgb[1];
                out[dst_row + x * 4 + 2] = rgb[2];
                out[dst_row + x * 4 + 3] = alpha;
            }
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    Some((w, h, out))
}

fn encode_png_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let stride = (w as usize) * 4;
    if rgba.len() != stride * (h as usize) {
        return None;
    }
    let mut raw = Vec::with_capacity((stride + 1) * (h as usize));
    for y in 0..h as usize {
        raw.push(0); // filter: None
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw).ok()?;
    let idat = enc.finish().ok()?;

    let mut out = Vec::with_capacity(idat.len() + 64);
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    push_png_chunk(&mut out, b"IHDR", &ihdr);
    push_png_chunk(&mut out, b"IDAT", &idat);
    push_png_chunk(&mut out, b"IEND", &[]);
    Some(out)
}

fn is_slim_rgba(w: u32, h: u32, rgba: &[u8]) -> bool {
    if w < 64 || h < 64 || w != h {
        return false;
    }
    let scale = w as f64 / 64.0;
    let is_trans = |x0: u32, y0: u32, rw: u32, rh: u32| -> bool {
        let sx = (x0 as f64 * scale) as usize;
        let sy = (y0 as f64 * scale) as usize;
        let sw = (rw as f64 * scale) as usize;
        let sh = (rh as f64 * scale) as usize;
        for y in sy..sy + sh {
            for x in sx..sx + sw {
                if rgba[(x + y * w as usize) * 4 + 3] != 0 {
                    return false;
                }
            }
        }
        true
    };
    let is_solid = |x0: u32, y0: u32, rw: u32, rh: u32, v: u8| -> bool {
        let sx = (x0 as f64 * scale) as usize;
        let sy = (y0 as f64 * scale) as usize;
        let sw = (rw as f64 * scale) as usize;
        let sh = (rh as f64 * scale) as usize;
        for y in sy..sy + sh {
            for x in sx..sx + sw {
                let o = (x + y * w as usize) * 4;
                if rgba[o] != v || rgba[o + 1] != v || rgba[o + 2] != v || rgba[o + 3] != 255 {
                    return false;
                }
            }
        }
        true
    };
    is_trans(50, 16, 2, 4)
        || is_trans(54, 20, 2, 12)
        || is_trans(42, 48, 2, 4)
        || is_trans(46, 52, 2, 12)
        || (is_solid(50, 16, 2, 4, 0)
            && is_solid(54, 20, 2, 12, 0)
            && is_solid(42, 48, 2, 4, 0)
            && is_solid(46, 52, 2, 12, 0))
        || (is_solid(50, 16, 2, 4, 255)
            && is_solid(54, 20, 2, 12, 255)
            && is_solid(42, 48, 2, 4, 255)
            && is_solid(46, 52, 2, 12, 255))
}

/// Неруйнівне дзеркало `adaptSlimPixelsForClassic`: адаптує slim-руки (3 px)
/// під Classic-модель (4 px) у пам'яті, не чіпаючи зовнішній шар і файл на диску.
fn adapt_slim_for_classic_png(bytes: &[u8]) -> Vec<u8> {
    let Some((w, h, src)) = decode_png_rgba(bytes) else {
        return bytes.to_vec();
    };
    if !is_slim_rgba(w, h, &src) {
        return bytes.to_vec();
    }
    let mut out = src.clone();
    let stride_px = w as usize;
    let scale = w as f64 / 64.0;
    let copy_px = |out: &mut [u8], sx: usize, sy: usize, dx: usize, dy: usize| {
        let so = (sx + sy * stride_px) * 4;
        let d = (dx + dy * stride_px) * 4;
        out[d..d + 4].copy_from_slice(&src[so..so + 4]);
    };
    let mut adapt_arm = |ox: u32, oy: u32| {
        let x0 = (ox as f64 * scale) as usize;
        let y_top = (oy as f64 * scale) as usize;
        let h_top = (4.0 * scale) as usize;
        let y_side = ((oy + 4) as f64 * scale) as usize;
        let h_side = (12.0 * scale) as usize;
        let w1 = (1.0 * scale) as usize;
        let w3 = (3.0 * scale) as usize;
        let w4 = (4.0 * scale) as usize;

        for dy in 0..h_top {
            let y = y_top + dy;
            let sx4 = x0 + (4.0 * scale) as usize;
            for i in 0..w3 {
                copy_px(&mut out, sx4 + i, y, sx4 + i, y);
            }
            for i in 0..w1 {
                copy_px(&mut out, sx4 + w3 - 1, y, sx4 + w3 + i, y);
            }
            let sx7 = x0 + (7.0 * scale) as usize;
            let dx8 = x0 + (8.0 * scale) as usize;
            for i in 0..w3 {
                copy_px(&mut out, sx7 + i, y, dx8 + i, y);
            }
            for i in 0..w1 {
                copy_px(&mut out, sx7 + w3 - 1, y, dx8 + w3 + i, y);
            }
        }
        for dy in 0..h_side {
            let y = y_side + dy;
            let f_src = x0 + (4.0 * scale) as usize;
            for i in 0..w1 {
                copy_px(&mut out, f_src + w3 - 1, y, f_src + w3 + i, y);
            }
            let l_src = x0 + (7.0 * scale) as usize;
            let l_dst = x0 + (8.0 * scale) as usize;
            for i in 0..w4 {
                copy_px(&mut out, l_src + i, y, l_dst + i, y);
            }
            let b_src = x0 + (11.0 * scale) as usize;
            let b_dst = x0 + (12.0 * scale) as usize;
            for i in 0..w3 {
                copy_px(&mut out, b_src + i, y, b_dst + i, y);
            }
            for i in 0..w1 {
                copy_px(&mut out, b_src + w3 - 1, y, b_dst + w3 + i, y);
            }
        }
    };
    adapt_arm(40, 16);
    adapt_arm(32, 48);
    encode_png_rgba(w, h, &out).unwrap_or_else(|| bytes.to_vec())
}

fn effective_skin_bytes(cfg: &config::Config, skin_path: &std::path::Path) -> Vec<u8> {
    let model = config::current_model(cfg);
    let raw = std::fs::read(skin_path).unwrap_or_else(|_| config::default_skin_png(model).to_vec());
    if model == "default" {
        adapt_slim_for_classic_png(&raw)
    } else {
        raw
    }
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
        if n == 0 || data.len() + n > 65536 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        // достатньо прочитати запит (рядок методу + заголовки), тіло для GET не потрібне
        if data.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let line = String::from_utf8_lossy(&data);
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("?").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let rep = route(&path, cfg, local_port().unwrap_or(0));
    println!("[skinsrv] {method} {path} -> {}", rep.status);
    let cc = match rep.cache_control {
        Some(v) => format!("Cache-Control: {v}\r\n"),
        None => String::new(),
    };
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
        rep.status,
        rep.content_type,
        cc,
        rep.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&rep.body)?;
    stream.flush()
}

fn is_valid_texture_route(path: &str, prefix: &str) -> bool {
    let Some(rest) = path.strip_prefix(prefix) else { return false };
    let Some(stem) = rest.strip_suffix(".png") else { return false };
    !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Чиста маршрутизація (тестується без мережі).
pub fn route(path: &str, cfg: &config::Config, port: u16) -> Reply {
    route_with_files(path, cfg, port, &config::current_skin_path(cfg), &config::current_cape_path(cfg))
}

fn route_with_files(path: &str, cfg: &config::Config, port: u16, skin_path: &std::path::Path, cape_path: &std::path::Path) -> Reply {
    let path = path.split('?').next().unwrap_or("");
    match path {
        // метадані Yggdrasil-кореня: authlib-injector читає це при старті;
        // skinDomains обов'язковий — інакше текстури з 127.0.0.1 будуть заблоковані;
        // signaturePublickey дозволяє клієнту/агенту перевірити SHA1withRSA-підпис textures
        "/" => reply(
            "200 OK",
            JSON,
            json!({
                "skinDomains": ["127.0.0.1", "localhost"],
                "signaturePublickey": keys().public_pem,
                "meta": {
                    "implementationName": "Voxel Launcher",
                    "implementationVersion": env!("CARGO_PKG_VERSION"),
                }
            })
            .to_string()
            .into_bytes(),
        ),
        // текстура скіну: /skin/<hash>.png або /skin/current.png;
        // завжди читається свіжою з диска; у Classic-режимі slim-руки адаптуються в пам'яті
        _ if is_valid_texture_route(path, "/skin/") => {
            reply_no_cache("200 OK", PNG, effective_skin_bytes(cfg, skin_path))
        }
        // текстура плаща: /cape/<hash>.png або /cape/current.png
        _ if is_valid_texture_route(path, "/cape/") => match std::fs::read(cape_path) {
            Ok(bytes) => reply_no_cache("200 OK", PNG, bytes),
            Err(_) => reply_no_cache("404 Not Found", JSON, br#"{"error":"no cape"}"#.to_vec()),
        },
        _ if path.starts_with(PROFILE_PREFIX) => {
            let hex = &path[PROFILE_PREFIX.len()..];
            // віддаємо профіль лише свого гравця: інші UUID офлайн-сервера — 204
            // (їхні скіни віддає сервер, на якому вони грають, не ми)
            let want = launch::offline_uuid(&cfg.active_account).replace('-', "");
            if hex == want && !hex.is_empty() {
                profile_reply(cfg, port, &cfg.active_account, hex, skin_path, cape_path)
            } else {
                reply("204 No Content", JSON, Vec::new())
            }
        }
        _ => reply("404 Not Found", JSON, br#"{"error":"not found"}"#.to_vec()),
    }
}

const PROFILE_PREFIX: &str = "/sessionserver/session/minecraft/profile/";

/// Профіль із властивістю textures (base64 JSON) — саме це читає SkinManager гри.
/// Хеш вмісту вшивається прямо в ім'я файлу URL (`/skin/<hash>.png` і `/cape/<hash>.png`),
/// тому що Minecraft's SkinManager будує ключ дискового кешу з `FilenameUtils.getBaseName(url.getPath())`
/// та ігнорує query-параметр `?h=...`.
fn profile_reply(
    cfg: &config::Config,
    port: u16,
    nick: &str,
    hex_id: &str,
    skin_path: &std::path::Path,
    cape_path: &std::path::Path,
) -> Reply {
    let model = config::current_model(cfg);
    let skin_bytes = effective_skin_bytes(cfg, skin_path);
    let skin_hash = short_hash(&skin_bytes);
    let skin_url = format!("http://127.0.0.1:{port}/skin/{skin_hash}.png");
    let mut skin = json!({ "url": skin_url });
    // модель Slim передається метаданими — без них гра показує Classic-руки
    if model == "slim" {
        skin["metadata"] = json!({ "model": "slim" });
    }
    let mut textures_map = json!({ "SKIN": skin });
    if let Ok(cape_bytes) = std::fs::read(cape_path) {
        let cape_hash = short_hash(&cape_bytes);
        textures_map["CAPE"] = json!({ "url": format!("http://127.0.0.1:{port}/cape/{cape_hash}.png") });
    }
    let textures = json!({
        "timestamp": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
        "profileId": hex_id,
        "profileName": nick,
        "isPublic": true,
        "textures": textures_map
    });
    let value = STANDARD.encode(textures.to_string().as_bytes());
    let signature = sign_value(&value);
    let profile = json!({
        "id": hex_id,
        "name": nick,
        "properties": [ { "name": "textures", "value": value, "signature": signature } ]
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
        assert!(t["textures"]["SKIN"]["url"].as_str().unwrap().ends_with(".png"));
        assert!(!t["textures"]["SKIN"]["url"].as_str().unwrap().contains("/current.png"));
    }

    #[test]
    fn switching_skin_a_to_b_updates_url_path_hash_and_bytes() {
        let dir = std::env::temp_dir().join(format!("voxel-skin-ab-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let skin_path = dir.join("active.png");
        let cape_path = dir.join("cape.png");
        let c = cfg("Barbos", Some("default"), false);

        let bytes_a = config::default_skin_png("default");
        let bytes_b = config::default_skin_png("slim");
        assert_ne!(bytes_a, bytes_b);

        // 1. Встановлюємо скін A
        fs::write(&skin_path, bytes_a).unwrap();
        let prof_a = textures_of(&route_with_files(&profile_path("Barbos"), &c, 42, &skin_path, &cape_path));
        let url_a = prof_a["textures"]["SKIN"]["url"].as_str().unwrap().to_string();
        let path_a = url_a.strip_prefix("http://127.0.0.1:42").unwrap();
        let rep_a = route_with_files(path_a, &c, 42, &skin_path, &cape_path);
        assert_eq!(rep_a.status, "200 OK");
        assert_eq!(rep_a.body, bytes_a);

        // 2. Перезаписуємо на скін B (у Classic-режимі slim-байти адаптуються в пам'яті)
        fs::write(&skin_path, bytes_b).unwrap();
        let prof_b = textures_of(&route_with_files(&profile_path("Barbos"), &c, 42, &skin_path, &cape_path));
        let url_b = prof_b["textures"]["SKIN"]["url"].as_str().unwrap().to_string();
        let path_b = url_b.strip_prefix("http://127.0.0.1:42").unwrap();
        assert_ne!(path_a, path_b, "ім'я файлу з хешем у URL має змінитись після заміни скіна A -> B");
        let rep_b = route_with_files(path_b, &c, 42, &skin_path, &cape_path);
        assert_eq!(rep_b.status, "200 OK");
        assert_ne!(rep_b.body, rep_a.body);
        assert_eq!(rep_b.body, adapt_slim_for_classic_png(bytes_b));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn classic_mode_adapts_slim_skin_bytes_and_updates_hash() {
        let dir = std::env::temp_dir().join(format!("voxel-slim-classic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let skin_path = dir.join("alex.png");
        let cape_path = dir.join("cape.png");
        let orig_slim = config::default_skin_png("slim");
        fs::write(&skin_path, orig_slim).unwrap();

        let c_classic = cfg("Barbos", Some("default"), false);
        let c_slim = cfg("Barbos", Some("slim"), false);

        let prof_classic = textures_of(&route_with_files(&profile_path("Barbos"), &c_classic, 42, &skin_path, &cape_path));
        let prof_slim = textures_of(&route_with_files(&profile_path("Barbos"), &c_slim, 42, &skin_path, &cape_path));
        let url_classic = prof_classic["textures"]["SKIN"]["url"].as_str().unwrap();
        let url_slim = prof_slim["textures"]["SKIN"]["url"].as_str().unwrap();
        assert_ne!(url_classic, url_slim, "хеш адаптованого Classic-URL має відрізнятися від Slim-URL");

        let path_classic = url_classic.strip_prefix("http://127.0.0.1:42").unwrap();
        let path_slim = url_slim.strip_prefix("http://127.0.0.1:42").unwrap();
        let bytes_classic = route_with_files(path_classic, &c_classic, 42, &skin_path, &cape_path).body;
        let bytes_slim = route_with_files(path_slim, &c_slim, 42, &skin_path, &cape_path).body;

        // Slim віддає оригінал без змін
        assert_eq!(bytes_slim, orig_slim);
        assert_eq!(prof_slim["textures"]["SKIN"]["metadata"]["model"], "slim");

        // Classic віддає валідний адаптований PNG без прозорої 4-ї колонки на руках
        let (w, h, rgba) = decode_png_rgba(&bytes_classic).expect("адаптований PNG має бути валідним");
        assert_eq!((w, h), (64, 64));
        assert!(!is_slim_rgba(w, h, &rgba), "після адаптації slim-колонки рук мають бути заповнені");

        // Файл на диску не змінився
        assert_eq!(fs::read(&skin_path).unwrap(), orig_slim);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_cape_a_to_b_updates_url_path_hash_and_bytes() {
        let dir = std::env::temp_dir().join(format!("voxel-cape-ab-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let skin_path = dir.join("skin.png");
        let cape_path = dir.join("cape.png");
        let c = cfg("Barbos", Some("default"), false);

        let cape_a = config::default_skin_png("default");
        let cape_b = config::default_skin_png("slim");
        fs::write(&cape_path, cape_a).unwrap();

        let prof_a = textures_of(&route_with_files(&profile_path("Barbos"), &c, 42, &skin_path, &cape_path));
        let url_a = prof_a["textures"]["CAPE"]["url"].as_str().unwrap().to_string();
        let path_a = url_a.strip_prefix("http://127.0.0.1:42").unwrap();
        let rep_a = route_with_files(path_a, &c, 42, &skin_path, &cape_path);
        assert_eq!(rep_a.status, "200 OK");
        assert_eq!(rep_a.content_type, PNG);
        assert_eq!(rep_a.cache_control, Some("no-store, no-cache, must-revalidate"));
        assert_eq!(rep_a.body, cape_a);

        fs::write(&cape_path, cape_b).unwrap();
        let prof_b = textures_of(&route_with_files(&profile_path("Barbos"), &c, 42, &skin_path, &cape_path));
        let url_b = prof_b["textures"]["CAPE"]["url"].as_str().unwrap().to_string();
        let path_b = url_b.strip_prefix("http://127.0.0.1:42").unwrap();
        assert_ne!(path_a, path_b);
        let rep_b = route_with_files(path_b, &c, 42, &skin_path, &cape_path);
        assert_eq!(rep_b.status, "200 OK");
        assert_eq!(rep_b.content_type, PNG);
        assert_eq!(rep_b.body, cape_b);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn texture_routes_block_traversal_and_keep_current_compat() {
        let dir = std::env::temp_dir().join(format!("voxel-tex-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let skin_path = dir.join("skin.png");
        let cape_path = dir.join("cape.png");
        fs::write(&cape_path, b"cape").unwrap();
        let c = cfg("Barbos", Some("default"), false);

        // Зворотна сумісність
        let cur_skin = route_with_files("/skin/current.png", &c, 42, &skin_path, &cape_path);
        assert_eq!(cur_skin.status, "200 OK");
        assert_eq!(cur_skin.cache_control, Some("no-store, no-cache, must-revalidate"));
        let cur_cape = route_with_files("/cape/current.png", &c, 42, &skin_path, &cape_path);
        assert_eq!(cur_cape.status, "200 OK");
        assert_eq!(cur_cape.cache_control, Some("no-store, no-cache, must-revalidate"));

        // Path traversal / невалідні імена блокуються
        for bad in [
            "/skin/../secret.png",
            "/cape/..%2fsecret.png",
            "/skin/a/b.png",
            "/cape/.png",
            "/skin/file.txt",
        ] {
            assert_eq!(
                route_with_files(bad, &c, 42, &skin_path, &cape_path).status,
                "404 Not Found",
                "шлях {bad} має повертати 404"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn texture_routes_set_no_cache_header() {
        let c = cfg("__no_such_skin_cache_test__", Some("default"), false);
        let r_skin = route("/skin/current.png", &c, 42);
        assert_eq!(r_skin.cache_control, Some("no-store, no-cache, must-revalidate"));
        let r_cape = route("/cape/current.png", &c, 42);
        assert_eq!(r_cape.cache_control, Some("no-store, no-cache, must-revalidate"));
    }

    #[test]
    fn classic_skin_has_no_model_metadata() {
        let c = cfg("Barbos", Some("default"), false);
        let t = textures_of(&route(&profile_path("Barbos"), &c, 42));
        assert!(t["textures"]["SKIN"].get("metadata").is_none());
    }

    #[test]
    fn current_skin_png_falls_back_to_steve_or_alex() {
        let c_classic = cfg("__no_such_skin_classic__", Some("default"), false);
        let r_classic = route("/skin/current.png", &c_classic, 42);
        assert_eq!(r_classic.status, "200 OK");
        assert_eq!(r_classic.content_type, PNG);
        assert_eq!(r_classic.body, config::default_skin_png("default"));

        let c_slim = cfg("__no_such_skin_slim__", Some("slim"), false);
        let r_slim = route("/skin/current.png", &c_slim, 42);
        assert_eq!(r_slim.status, "200 OK");
        assert_eq!(r_slim.content_type, PNG);
        assert_eq!(r_slim.body, config::default_skin_png("slim"));
        assert_ne!(r_classic.body, r_slim.body);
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
        assert!(v.get("meta").is_some(), "корінь Yggdrasil має містити meta: {v:?}");
        assert!(v.get("metaData").is_none(), "застаріле поле metaData має бути замінено на meta");
        let pem = v["signaturePublickey"].as_str().expect("signaturePublickey має бути присутнім");
        assert!(pem.starts_with("-----BEGIN PUBLIC KEY-----"));
        assert!(pem.trim_end().ends_with("-----END PUBLIC KEY-----"));
    }

    #[test]
    fn profile_signature_is_valid_sha1_with_rsa() {
        use rsa::{
            pkcs1v15::{Signature, VerifyingKey},
            pkcs8::DecodePublicKey,
            signature::Verifier,
            RsaPublicKey,
        };
        let c = cfg("Barbos", Some("slim"), false);
        let root_json: Value = serde_json::from_slice(&route("/", &c, 42).body).unwrap();
        let pub_pem = root_json["signaturePublickey"].as_str().unwrap();
        let pub_key = RsaPublicKey::from_public_key_pem(pub_pem).unwrap();
        let verifier = VerifyingKey::<Sha1>::new(pub_key);

        let prof: Value = serde_json::from_slice(&route(&profile_path("Barbos"), &c, 42).body).unwrap();
        let value = prof["properties"][0]["value"].as_str().unwrap();
        let sig_b64 = prof["properties"][0]["signature"].as_str().expect("signature має бути в properties[0]");
        let sig_bytes = STANDARD.decode(sig_b64).unwrap();
        let sig = Signature::try_from(sig_bytes.as_slice()).unwrap();
        verifier.verify(value.as_bytes(), &sig).expect("SHA1withRSA підпис має бути валідним");
    }

    #[test]
    fn cape_route_returns_404_when_missing() {
        let c = cfg("__no_such_cape__", None, false);
        let r = route("/cape/current.png", &c, 42);
        assert_eq!(r.status, "404 Not Found");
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

    #[test]
    fn parallel_requests_all_succeed_with_hash_and_signature() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let c = std::sync::Arc::new(cfg("Barbos", Some("slim"), false));
        let c_srv = c.clone();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let c_req = c_srv.clone();
                std::thread::spawn(move || {
                    let _ = handle_conn_with(s, &c_req);
                });
            }
        });
        let hex = launch::offline_uuid("Barbos").replace('-', "");
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let hex = hex.clone();
                std::thread::spawn(move || {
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
                    let (_head, body) = buf.split_once("\r\n\r\n").unwrap();
                    let v: Value = serde_json::from_str(body).unwrap();
                    assert!(v["properties"][0]["signature"].as_str().is_some());
                    let t: Value = serde_json::from_slice(&STANDARD.decode(v["properties"][0]["value"].as_str().unwrap()).unwrap()).unwrap();
                    assert!(t["textures"]["SKIN"]["url"].as_str().unwrap().ends_with(".png"));
                    assert!(!t["textures"]["SKIN"]["url"].as_str().unwrap().contains("/current.png"));
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }
}
