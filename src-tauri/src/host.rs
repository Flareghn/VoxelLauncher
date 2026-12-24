//! Host-a-World: відкриває локальний світ друзям через інтернет без ручного
//! пробросу портів. P2P-first: UPnP-мапінг на роутері + код-запрошення.
//! (Майбутній TURN-релей підключається тим самим кодом-запрошенням.)

use base64::Engine as _;
use serde::Serialize;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, UdpSocket},
    sync::Mutex,
    time::Duration,
};

const IGD_TIMEOUT: Duration = Duration::from_secs(5);

fn find_gateway(local: Ipv4Addr) -> Result<igd::Gateway, igd::SearchError> {
    igd::search_gateway(igd::SearchOptions {
        bind_addr: SocketAddr::new(IpAddr::V4(local), 0),
        timeout: Some(IGD_TIMEOUT),
        ..Default::default()
    })
}

pub struct HostHandle(pub Mutex<Vec<u16>>);

#[derive(Serialize)]
pub struct HostInfo {
    pub invite: String,
    pub port: u16,
    pub upnp: bool,
    pub hint: String,
}

fn local_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    match s.local_addr().ok()? {
        SocketAddr::V4(a) => Some(*a.ip()),
        _ => None,
    }
}

fn public_ip() -> Option<String> {
    crate::downloader::client()
        .get("https://api.ipify.org")
        .timeout(Duration::from_secs(6))
        .send()
        .ok()?
        .text()
        .ok()
}

/// Відкриває порт: UPnP-мапінг (якщо роутер вміє) + код-запрошення для друзів.
pub fn start(state: &Mutex<Vec<u16>>, port: u16) -> Result<HostInfo, String> {
    if port < 1024 {
        return Err("Порт має бути 1024–65535".into());
    }
    // порт має бути вільний з нашого боку (Minecraft віддасть його сам через «Відкрити для мережі»)
    let Some(local) = local_ip() else {
        return Err("Не вдалося визначити локальну IP-адресу".into());
    };

    // перевіряємо, що щось слухає цей порт локально (сервер/хост світу)
    if TcpListener::bind(SocketAddr::from((local, port))).is_ok() {
        return Err(format!(
            "Ніхто не слухає порт {port}. Спершу відкрий світ у грі (Esc → «Відкрити для мережі») або запусти сервер."
        ));
    }

    let mut upnp = false;
    let mut hint = String::new();
    if let Ok(gw) = find_gateway(local) {
        let lease = 7200u32;
        match gw.add_port(igd::PortMappingProtocol::TCP, port, SocketAddrV4::new(local, port), lease, "Voxel Launcher") {
            Ok(()) => {
                upnp = true;
                if let Ok(mut g) = state.lock() {
                    if !g.contains(&port) {
                        g.push(port);
                    }
                }
            }
            Err(e) => hint = format!("UPnP відмовив ({e}). Відкрий TCP-порт {port} вручну на роутері."),
        }
    } else {
        hint = "UPnP-шлюз не знайдено. Відкрий TCP-порт вручну на роутері або підключись через реле.".into();
    }

    let ext_ip = public_ip().or_else(|| find_gateway(local).ok().and_then(|g| g.get_external_ip().ok()).map(|i| i.to_string()));
    let Some(ip) = ext_ip else {
        return Err("Не вдалося визначити зовнішню IP-адресу (немає інтернету?)".into());
    };

    let invite = format!(
        "VXH-{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{ip}:{port}"))
    );
    Ok(HostInfo { invite, port, upnp, hint })
}

pub fn stop(state: &Mutex<Vec<u16>>, port: u16) {
    let Some(local) = local_ip() else { return };
    if let Ok(gw) = find_gateway(local) {
        let _ = gw.remove_port(igd::PortMappingProtocol::TCP, port);
    }
    if let Ok(mut g) = state.lock() {
        g.retain(|p| *p != port);
    }
}

/// Розбір коду-запрошення: VXH-<b64url(ip:port)> → (ip, порт)
pub fn parse_invite(code: &str) -> Result<(String, u16), String> {
    let body = code.trim().strip_prefix("VXH-").ok_or("Це не код-запрошення Voxel")?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(body.trim())
        .map_err(|e| format!("Пошкоджений код: {e}"))?;
    let s = String::from_utf8(raw).map_err(|e| e.to_string())?;
    let (ip, port) = s.rsplit_once(':').ok_or("Пошкоджений код (немає порту)")?;
    let port: u16 = port.parse().map_err(|_| "Пошкоджений код (порт)")?;
    Ok((ip.to_string(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_invite(ip: &str, port: u16) -> String {
        format!("VXH-{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{ip}:{port}")))
    }

    #[test]
    fn invite_round_trip() {
        let code = make_invite("192.168.1.50", 25565);
        let (ip, port) = parse_invite(&code).unwrap();
        assert_eq!(ip, "192.168.1.50");
        assert_eq!(port, 25565);
        // IPv6 з двокрапками — порт береться після ОСТАННЬОГО ':'
        let code6 = make_invite("[2001:db8::1]", 25565);
        let (ip6, port6) = parse_invite(&code6).unwrap();
        assert_eq!(ip6, "[2001:db8::1]");
        assert_eq!(port6, 25565);
    }

    #[test]
    fn invite_rejects_garbage() {
        assert!(parse_invite("").is_err());
        assert!(parse_invite("not-a-voxel-code").is_err(), "без префікса VXH-");
        assert!(parse_invite("VXH-!!!").is_err(), "пошкоджений base64");
        // base64 валідний, але всередині немає порту
        let no_port = format!("VXH-{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("192.168.1.5"));
        assert!(parse_invite(&no_port).is_err());
        // порт не число
        let bad_port = format!("VXH-{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("1.2.3.4:abc"));
        assert!(parse_invite(&bad_port).is_err());
    }

    #[test]
    fn invite_rejects_port_out_of_u16() {
        let big = format!("VXH-{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("1.2.3.4:99999"));
        assert!(parse_invite(&big).is_err());
    }
}
