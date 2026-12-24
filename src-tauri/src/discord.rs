//! Discord Rich Presence: нативний клієнт IPC (named pipe на Windows,
//! unix-сокет на Linux/macOS) без зовнішніх крейтів.
//!
//! ⚠️ DISCORD_APP_ID — плейсхолдер. Створи застосунок на https://discord.com/developers/applications
//! (Rich Presence → Add), скопіюй Application ID сюди — і статус з'явиться у Discord.

use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;

const MAX_LOG_BYTES: u64 = 64 * 1024;

fn dlog(msg: &str) {
    if !crate::config::load().drp_enabled {
        return;
    }
    let path = crate::config::voxeler_dir().join("discord-rpc.log");
    let truncate = std::fs::metadata(&path).map(|m| m.len() > MAX_LOG_BYTES).unwrap_or(false);
    let mut opts = OpenOptions::new();
    opts.create(true).write(true);
    if truncate {
        opts.truncate(true);
    } else {
        opts.append(true);
    }
    if let Ok(mut f) = opts.open(&path) {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}
#[cfg(unix)]
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Duration;

pub const DISCORD_APP_ID: &str = "1569682451553583124";

#[derive(Clone)]
enum Msg {
    Activity { details: String, state: String, start_ts: Option<i64> },
    Clear,
}

fn send(msg: Msg) {
    if let Ok(mut g) = LAST.lock() {
        *g = Some(msg.clone());
    }
    if let Some(tx) = TX.get() {
        let _ = tx.send(msg);
    }
}

static TX: std::sync::OnceLock<mpsc::Sender<Msg>> = std::sync::OnceLock::new();
static LAST: std::sync::Mutex<Option<Msg>> = std::sync::Mutex::new(None);

/// Запускає фоновий IPC-клієнт. Викликається один раз при старті лаунчера.
pub fn init() {
    dlog("init() called");
    let (tx, rx) = mpsc::channel::<Msg>();
    if TX.set(tx).is_err() {
        dlog("TX already set, returning");
        return;
    }
    std::thread::spawn(move || worker(rx));
    dlog("worker thread spawned");
}

/// Статус «грає в …» з таймером (поважає налаштування `drp_enabled`).
pub fn playing(pack_name: &str, mc_version: &str) {
    if !crate::config::load().drp_enabled {
        clear();
        return;
    }
    send(Msg::Activity {
        details: format!("Грає: {pack_name}"),
        state: format!("Minecraft {mc_version} · Voxel Launcher"),
        start_ts: Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64,
        ),
    });
}

/// Лаунчер відкритий, гра не запущена (поважає налаштування `drp_enabled`).
pub fn launcher_idle() {
    if !crate::config::load().drp_enabled {
        clear();
        return;
    }
    dlog("launcher_idle() called");
    send(Msg::Activity {
        details: "В лаунчері Voxel".into(),
        state: "Обирає збірку".into(),
        start_ts: None,
    });
}

pub fn clear() {
    send(Msg::Clear);
}

// ---------------------------------------------------------------- клієнт

fn worker(rx: mpsc::Receiver<Msg>) {
    loop {
        match open_pipe() {
            Some(mut conn) => {
                let hello = json!({ "v": 1, "client_id": DISCORD_APP_ID });
                if write_frame(&mut conn, 0, &hello).is_err() {
                    dlog("handshake write failed");
                    std::thread::sleep(Duration::from_secs(10));
                    continue;
                }
                // витягнути відповідь handshake (READY)
                let resp = read_frame(&mut conn);
                match &resp {
                    Some((op, v)) => dlog(&format!("handshake resp op={} evt={:?}", op, v.get("evt"))),
                    None => dlog("handshake read returned None"),
                }
                // відтворити останній статус (щоб після підключення Discord
                // показував «в лаунчері», навіть якщо повідомлення прийшло,
                // коли пайп ще не був доступний)
                if let Ok(g) = LAST.lock() {
                    if let Some(m) = g.clone() {
                        send_pending_one(&mut conn, m);
                    }
                }
                send_pending(&mut conn, &rx);
                dlog("send_pending done, entering active loop");
                loop {
                    match rx.recv_timeout(Duration::from_secs(15)) {
                        Ok(m) => {
                            dlog("active loop received message");
                            match m {
                                Msg::Activity { .. } | Msg::Clear => send_pending_one(&mut conn, m),
                            }
                            // тимчасово спорожнити чергу, щоб статус завжди був свіжий
                            while let Ok(m) = rx.try_recv() {
                                send_pending_one(&mut conn, m);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            // не блокуємося на ReadFile (Discord не шле спонтанних фреймів);
                            // при закритому пайпі наступний write_frame поверне помилку і перепідключиться
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
            None => {
                dlog("open_pipe returned None (Discord not running?)");
                // Discord не запущено — перепробуємо через 30 с
                match rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(m) => {
                        dlog("queued message stored while disconnected");
                        // зберегти останній статус, щоб відтворити його при підключенні
                        if let Ok(mut g) = LAST.lock() {
                            *g = Some(m);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }
}

fn send_pending(conn: &mut Conn, rx: &mpsc::Receiver<Msg>) {
    while let Ok(m) = rx.try_recv() {
        send_pending_one(conn, m);
    }
}

fn send_pending_one(conn: &mut Conn, m: Msg) {
    dlog(&format!("send_pending_one: {:?}", std::mem::discriminant(&m)));
    let payload = match m {
        Msg::Activity { details, state, start_ts } => {
            let mut activity = json!({
                "details": details,
                "state": state,
                "assets": {
                    "large_image": "voxel",
                    "large_text": "Voxel Launcher"
                },
                "buttons": [
                    { "label": "Voxel Launcher", "url": "https://github.com/Flareghn/VoxelLauncher" }
                ]
            });
            // Discord відхиляє timestamps.start < 1 — додаємо поле лише коли є реальний час
            if let Some(ts) = start_ts {
                activity["timestamps"] = json!({ "start": ts });
            }
            json!({
                "cmd": "SET_ACTIVITY",
                "args": {
                    "pid": std::process::id(),
                    "activity": activity
                },
                "nonce": format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos())
            })
        }
        Msg::Clear => json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": Value::Null }, "nonce": "clear" }),
    };
    let _ = write_frame(conn, 1, &payload);
}

// ---------------------------------------------------------------- транспорт

enum Conn {
    #[cfg(windows)]
    Win(WinPipe),
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
}

#[cfg(windows)]
struct WinPipe(*mut std::ffi::c_void);

#[cfg(windows)]
unsafe impl Send for WinPipe {}

fn open_pipe() -> Option<Conn> {
    for i in 0..10 {
        #[cfg(windows)]
        {
            if let Some(p) = WinPipe::open(&format!(r"\\.\pipe\discord-ipc-{i}")) {
                return Some(Conn::Win(p));
            }
        }
        #[cfg(unix)]
        {
            let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
            if let Ok(s) = std::os::unix::net::UnixStream::connect(format!("{dir}/discord-ipc-{i}")) {
                return Some(Conn::Unix(s));
            }
            if let Ok(s) = std::os::unix::net::UnixStream::connect(format!("/tmp/discord-ipc-{i}")) {
                return Some(Conn::Unix(s));
            }
        }
    }
    None
}

fn write_frame(c: &mut Conn, op: u32, payload: &Value) -> std::io::Result<()> {
    let body = payload.to_string();
    let mut buf = Vec::with_capacity(8 + body.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(body.as_bytes());
    match c {
        #[cfg(windows)]
        Conn::Win(p) => p.write_all(&buf),
        #[cfg(unix)]
        Conn::Unix(s) => s.write_all(&buf),
    }
}

/// None = з'єднання втрачено
fn read_frame(c: &mut Conn) -> Option<(u32, Value)> {
    let mut head = [0u8; 8];
    match c {
        #[cfg(windows)]
        Conn::Win(p) => p.read_exact(&mut head).ok()?,
        #[cfg(unix)]
        Conn::Unix(s) => s.read_exact(&mut head).ok()?,
    }
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 1 << 20 {
        return None;
    }
    let mut body = vec![0u8; len];
    match c {
        #[cfg(windows)]
        Conn::Win(p) => p.read_exact(&mut body).ok()?,
        #[cfg(unix)]
        Conn::Unix(s) => s.read_exact(&mut body).ok()?,
    }
    serde_json::from_slice(&body).ok().map(|v| (op, v))
}

#[cfg(windows)]
impl WinPipe {
    fn open(path: &str) -> Option<WinPipe> {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateFileW(
                name: *const u16,
                access: u32,
                share: u32,
                security: *const std::ffi::c_void,
                disposition: u32,
                flags: u32,
                template: *const std::ffi::c_void,
            ) -> *mut std::ffi::c_void;
        }
        const GENERIC_READ: u32 = 0x8000_0000;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const OPEN_EXISTING: u32 = 3;
        let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect();
        let handle = unsafe {
            CreateFileW(wide.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null())
        };
        if handle as isize == -1 || handle.is_null() {
            None
        } else {
            Some(WinPipe(handle))
        }
    }

    fn write_all(&mut self, mut buf: &[u8]) -> std::io::Result<()> {
        #[link(name = "kernel32")]
        extern "system" {
            fn WriteFile(handle: *mut std::ffi::c_void, buf: *const u8, len: u32, written: *mut u32, overlapped: *const std::ffi::c_void) -> i32;
        }
        while !buf.is_empty() {
            let mut written = 0u32;
            let ok = unsafe { WriteFile(self.0, buf.as_ptr(), buf.len().min(u32::MAX as usize) as u32, &mut written, std::ptr::null()) };
            if ok == 0 || written == 0 {
                return Err(std::io::Error::last_os_error());
            }
            buf = &buf[written as usize..];
        }
        Ok(())
    }

    fn read_exact(&mut self, mut buf: &mut [u8]) -> std::io::Result<()> {
        #[link(name = "kernel32")]
        extern "system" {
            fn ReadFile(handle: *mut std::ffi::c_void, buf: *mut u8, len: u32, read: *mut u32, overlapped: *const std::ffi::c_void) -> i32;
        }
        while !buf.is_empty() {
            let mut rd = 0u32;
            let ok = unsafe { ReadFile(self.0, buf.as_mut_ptr(), buf.len().min(u32::MAX as usize) as u32, &mut rd, std::ptr::null()) };
            if ok == 0 || rd == 0 {
                return Err(std::io::Error::last_os_error());
            }
            buf = &mut buf[rd as usize..];
        }
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for WinPipe {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        extern "system" {
            fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
        }
        if !self.0.is_null() && self.0 as isize != -1 {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
