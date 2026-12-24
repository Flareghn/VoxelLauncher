use crate::{config, donations, friends, heartbeat, host, monitor, news, social, updater};
use tauri::{AppHandle, Manager, State};

// ------------------------------------------------------------------ монітор

#[tauri::command]
pub fn monitor_resolution(app: AppHandle) -> (u32, u32) {
    monitor::detect(&app).as_tuple()
}

// ------------------------------------------------------------------ друзі (5-значний ID)

#[tauri::command]
pub fn friend_my_id() -> u32 {
    friends::my_id()
}

#[tauri::command]
pub async fn friends_list() -> Vec<config::Friend> {
    tauri::async_runtime::spawn_blocking(friends::list)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn friend_add(id: u32) -> Result<config::Friend, String> {
    tauri::async_runtime::spawn_blocking(move || friends::add(id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_remove(id: u32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::remove(id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_requests() -> serde_json::Value {
    tauri::async_runtime::spawn_blocking(friends::requests)
        .await
        .unwrap_or(serde_json::json!({ "incoming": [], "outgoing": [] }))
}

#[tauri::command]
pub async fn friend_respond(from: u32, accept: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::respond(from, accept))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_register() -> Result<friends::DeviceIdentity, String> {
    tauri::async_runtime::spawn_blocking(friends::register_device)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_search(code: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || friends::search_by_code(&code))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_request(code: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || friends::request_by_code(&code))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_respond_code(code: String, accept: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::respond_by_code(&code, accept))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_delete_code(code: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::delete_by_code(&code))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn friend_heartbeat_now(app: AppHandle) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || friends::heartbeat_once(Some(&app)))
        .await
        .map_err(|e| e.to_string())?
}

/// Фронтенд готовий → показати головне вікно і знищити сплеш (звільнити WebView2).
#[tauri::command]
pub async fn frontend_ready(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
    if let Some(w) = app.get_webview_window("splash") {
        let _ = w.destroy();
    }
}

#[tauri::command]
pub async fn get_donations_leaderboard() -> donations::DonationsState {
    tauri::async_runtime::spawn_blocking(donations::fetch_leaderboard)
        .await
        .unwrap_or_else(|_| donations::parse_leaderboard_json(&serde_json::Value::Null, donations::DEFAULT_MONOBANK_JAR_URL))
}

#[tauri::command]
pub fn build_monobank_pay_url(
    jar_url: String,
    amount_uah: Option<u32>,
    comment: Option<String>,
) -> Result<String, String> {
    let target = if jar_url.trim().is_empty() {
        donations::DEFAULT_MONOBANK_JAR_URL
    } else {
        jar_url.as_str()
    };
    donations::build_monobank_pay_url(target, amount_uah, comment.as_deref())
}

/// Відкриває зовнішнє посилання (Monobank, Modrinth, CurseForge) у системному браузері
/// без створення додаткового вікна WebView2 всередині лаунчера.
#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    let parsed: tauri::Url = url.parse().map_err(|e| format!("{e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Дозволені лише http/https посилання".into());
    }
    let href = parsed.as_str();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", href])
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("Не вдалося відкрити браузер: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(href)
            .spawn()
            .map_err(|e| format!("Не вдалося відкрити браузер: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(href)
            .spawn()
            .map_err(|e| format!("Не вдалося відкрити браузер: {e}"))?;
    }
    Ok(())
}

// ------------------------------------------------------------------ телеметрія онлайну

#[tauri::command]
pub fn online_count() -> u64 {
    heartbeat::last_count()
}

#[tauri::command]
pub fn relaunch_app(app: AppHandle) {
    app.restart();
}

// ------------------------------------------------------------------ самооновлення (GitHub Releases)

#[tauri::command]
pub async fn check_github_update() -> Result<updater::UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(updater::check_github_update)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_self_update(
    app: AppHandle,
    download_url: String,
    expected_size: u64,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        updater::install_self_update(&app, download_url, expected_size, expected_sha256)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_nsis_update(
    app: AppHandle,
    installer_url: String,
    expected_size: u64,
    expected_sha256: Option<String>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        updater::install_nsis_update(&app, installer_url, expected_size, expected_sha256)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ новини

#[tauri::command]
pub async fn fetch_news(url: Option<String>) -> Result<Vec<news::NewsItem>, String> {
    let cfg = config::load();
    let feed = url
        .or_else(|| cfg.news_url.is_empty().then(|| news::DEFAULT_FEED.to_string()))
        .unwrap_or(cfg.news_url);
    tauri::async_runtime::spawn_blocking(move || news::fetch(&feed))
        .await
        .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ соціальна панель

#[tauri::command]
pub fn social_start(app: AppHandle, name: String, status: String, state: State<'_, social::SocialHandle>) -> Result<(), String> {
    social::start(app, &state.0, &name, &status)
}

#[tauri::command]
pub fn social_stop(state: State<'_, social::SocialHandle>) {
    social::stop(&state.0)
}

#[tauri::command]
pub fn social_send(peer_addr: String, text: String, state: State<'_, social::SocialHandle>) -> Result<(), String> {
    let g = state.0.lock().map_err(|_| "lock")?;
    let Some(st) = g.as_ref() else { return Err("Соціальну панель не ввімкнено".into()) };
    social::send_to(&peer_addr, &st.id, &st.name, &text)
}

// ------------------------------------------------------------------ host-a-world

#[tauri::command]
pub async fn host_world_start(app: AppHandle, port: u16) -> Result<host::HostInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<host::HostHandle>();
        host::start(&state.inner().0, port)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn host_world_stop(app: AppHandle, port: u16) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<host::HostHandle>();
        host::stop(&state.inner().0, port);
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn parse_invite_code(code: String) -> Result<serde_json::Value, String> {
    let (ip, port) = host::parse_invite(&code)?;
    Ok(serde_json::json!({ "ip": ip, "port": port }))
}
