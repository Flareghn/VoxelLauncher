//! Соцпанель: присутність друзів у локальній мережі через UDP-broadcast
//! + особисті повідомлення. P2P-first — працює без жодного сервера.

use serde::Serialize;
use serde_json::json;
use std::{
    collections::HashMap,
    net::UdpSocket,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter};

const PORT: u16 = 45455;
const PROTO: u8 = 1;

pub struct SocialState {
    pub id: String,
    pub name: String,
    pub stop: Arc<AtomicBool>,
    pub rx_thread: Option<std::thread::JoinHandle<()>>,
    pub tx_thread: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
pub struct SocialHandle(pub Mutex<Option<SocialState>>);

#[derive(Serialize, Clone)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub addr: String,
    pub status: String,
    pub online: bool,
}

#[derive(Serialize, Clone)]
pub struct IncomingMsg {
    pub from: String,
    pub name: String,
    pub text: String,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn device_id() -> String {
    // стабільний id машини: hostname + mac-подібна випадковість у конфігу лаунчера
    let path = crate::config::voxeler_dir().join("device-id");
    if let Ok(s) = std::fs::read_to_string(&path) {
        if !s.trim().is_empty() {
            return s.trim().to_string();
        }
    }
    let id = format!(
        "vx-{:08x}",
        std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u32
            ^ std::process::id()
    );
    let _ = std::fs::create_dir_all(crate::config::voxeler_dir());
    let _ = std::fs::write(&path, &id);
    id
}

/// Запускає присутність. Bind-помилка = уже працює інший лаунчер (або порт зайнятий).
pub fn start(app: AppHandle, handle: &Mutex<Option<SocialState>>, name: &str, status: &str) -> Result<(), String> {
    stop(handle);
    let sock = UdpSocket::bind(("0.0.0.0", PORT)).map_err(|e| {
        format!(
            "Не вдалося відкрити UDP {PORT}: {e}. Ймовірно, уже працює ще один Voxel Launcher у мережі."
        )
    })?;
    sock.set_broadcast(true).map_err(|e| e.to_string())?;
    sock.set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let id = device_id();

    let peers: Arc<Mutex<HashMap<String, (Peer, u64)>>> = Arc::new(Mutex::new(HashMap::new()));

    // потік-приймач
    let sock_rx = sock.try_clone().map_err(|e| e.to_string())?;
    let stop_rx = stop.clone();
    let peers_rx = peers.clone();
    let app_rx = app.clone();
    let my_id = id.clone();
    let rx_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 2048];
        loop {
            if stop_rx.load(Ordering::Relaxed) {
                return;
            }
            match sock_rx.recv_from(&mut buf) {
                Ok((n, from)) => {
                    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) else { continue };
                    let t = v["t"].as_str().unwrap_or("");
                    let pid = v["id"].as_str().unwrap_or("");
                    if pid == my_id || pid.is_empty() {
                        continue;
                    }
                    match t {
                        "hello" | "status" => {
                            let peer = Peer {
                                id: pid.to_string(),
                                name: v["name"].as_str().unwrap_or("Друг").to_string(),
                                addr: from.to_string(),
                                status: v["status"].as_str().unwrap_or("online").to_string(),
                                online: true,
                            };
                            let mut g = peers_rx.lock().unwrap_or_else(|e| e.into_inner());
                            g.insert(pid.to_string(), (peer, now()));
                        }
                        "msg" => {
                            let _ = app_rx.emit(
                                "social-msg",
                                IncomingMsg {
                                    from: pid.to_string(),
                                    name: v["name"].as_str().unwrap_or("Друг").to_string(),
                                    text: v["text"].as_str().unwrap_or("").to_string(),
                                },
                            );
                        }
                        "bye" => {
                            peers_rx.lock().unwrap_or_else(|e| e.into_inner()).remove(pid);
                        }
                        _ => {}
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    });

    // потік-анонсер
    let sock_tx = sock;
    let stop_tx = stop.clone();
    let peers_tx = peers;
    let app_tx = app.clone();
    let name_saved = name.to_string();
    let name = name.to_string();
    let status = status.to_string();
    let my_id2 = id.clone();
    let tx_thread = std::thread::spawn(move || {
        let hello = |name: &str, status: &str| {
            json!({ "t": "hello", "v": PROTO, "id": my_id2, "name": name, "status": status }).to_string()
        };
        let bcast = std::net::SocketAddr::from(([255, 255, 255, 255], PORT));
        let _ = sock_tx.send_to(hello(&name, &status).as_bytes(), bcast);
        let mut tick = 0u64;
        loop {
            for _ in 0..6 {
                if stop_tx.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            tick += 1;
            let _ = sock_tx.send_to(hello(&name, &status).as_bytes(), bcast);
            // чищення офлайн-пірів і подія в UI
            let mut changed = false;
            {
                let mut g = peers_tx.lock().unwrap_or_else(|e| e.into_inner());
                g.retain(|_, (_, seen)| now().saturating_sub(*seen) < 12);
                if tick % 2 == 0 {
                    for (_, (p, seen)) in g.iter_mut() {
                        let online = now().saturating_sub(*seen) < 8;
                        if p.online != online {
                            p.online = online;
                            changed = true;
                        }
                    }
                }
            }
            if tick % 2 == 0 || changed {
                let list: Vec<Peer> = peers_tx
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .values()
                    .map(|(p, _)| p.clone())
                    .collect();
                let _ = app_tx.emit("social-peers", list);
            }
        }
    });
    {
        let mut g = handle.lock().map_err(|_| "lock")?;
        *g = Some(SocialState {
            id,
            name: name_saved,
            stop,
            rx_thread: Some(rx_thread),
            tx_thread: Some(tx_thread),
        });
    }
    Ok(())
}

pub fn stop(handle: &Mutex<Option<SocialState>>) {
    let taken = handle.lock().ok().and_then(|mut g| g.take());
    if let Some(mut st) = taken {
        st.stop.store(true, Ordering::Relaxed);
        if let Some(t) = st.rx_thread.take() {
            let _ = t.join();
        }
        if let Some(t) = st.tx_thread.take() {
            let _ = t.join();
        }
    }
}

/// Одноадресне повідомлення конкретному піру (адресу беремо зі збереженого списку UI).
pub fn send_to(peer_addr: &str, from_id: &str, name: &str, text: &str) -> Result<(), String> {
    let sock = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| e.to_string())?;
    let msg = json!({ "t": "msg", "id": from_id, "name": name, "text": text }).to_string();
    sock.send_to(msg.as_bytes(), peer_addr).map_err(|e| format!("Не вдалося надіслати: {e}"))?;
    Ok(())
}
