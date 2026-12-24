use super::{emit_dl, emit_dl_result, reveal, utf8_tail, valid_id};
use crate::{config, curseforge, downloader, mcserver, modrinth};
use std::{fs, path::Path};
use tauri::{AppHandle, Manager};

/// Список підтримуваних релізних версій Minecraft для вибраного серверного ядра.
#[tauri::command]
pub async fn server_core_versions(core: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || mcserver::core_versions(&core))
        .await
        .map_err(|e| e.to_string())?
}

/// Quick Create: завантажує jar ядра, створює eula.txt і server.properties, додає в конфіг.
#[tauri::command]
pub async fn server_quick_create(name: String, mc_version: String, core: String, ram_mb: u32, port: u16) -> Result<config::McServer, String> {
    tauri::async_runtime::spawn_blocking(move || mcserver::create(&name, &mc_version, &core, ram_mb, port))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn server_list() -> Vec<config::McServer> {
    config::load().servers
}

#[tauri::command]
pub async fn server_start(app: AppHandle, id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let srv = config::load()
            .servers
            .into_iter()
            .find(|s| s.id == id)
            .ok_or("Сервер не знайдено")?;
        let state = app.state::<mcserver::ServerState>();
        mcserver::start(&app, state.inner(), &srv)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Коректна зупинка: `stop` у stdin (світ зберігається) + очікування до 12 с + kill при таймауті.
#[tauri::command]
pub async fn server_stop(app: AppHandle, id: String) -> Result<(), String> {
    valid_id(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<mcserver::ServerState>();
        mcserver::stop(&app, state.inner(), &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Рестарт: stop → очікування завершення → start.
#[tauri::command]
pub async fn server_restart(app: AppHandle, id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let srv = config::load()
            .servers
            .into_iter()
            .find(|s| s.id == id)
            .ok_or("Сервер не знайдено")?;
        let state = app.state::<mcserver::ServerState>();
        mcserver::restart(&app, state.inner(), &srv)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Встановлення мода або плагіна з Modrinth/CurseForge напряму в теку plugins/ або mods/ локального сервера.
#[tauri::command]
pub async fn server_install_store_item(
    app: AppHandle,
    server_id: String,
    source: String,
    project_id: String,
    name: Option<String>,
) -> Result<Vec<String>, String> {
    valid_id(&server_id)?;
    let label = name.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| project_id.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let srv = cfg
            .servers
            .iter()
            .find(|s| s.id == server_id)
            .cloned()
            .ok_or("Сервер не знайдено")?;
        if srv.core == "vanilla" {
            return Err("Vanilla-сервер не підтримує моди та плагіни — обери Paper, Purpur, Fabric або Forge".into());
        }
        let dir = mcserver::files_dir(&srv.core, &mcserver::server_dir(Path::new(&cfg.root_dir), &srv.id));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let _cancel = downloader::CancelGuard::register(&project_id);
        let mut throttle = downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
        let mut last_bytes = (0u64, 0u64);
        emit_dl(&app, &mut throttle, &project_id, &label, "mod", "downloading", 0, 0, None);
        let res = {
            let mut on_p = |d: u64, t: u64| {
                last_bytes = (d, t);
                emit_dl(&app, &mut throttle, &project_id, &label, "mod", "downloading", d, t, None);
            };
            if source == "curseforge" && matches!(srv.core.as_str(), "fabric" | "forge") {
                curseforge::install_with_progress(&project_id, &srv.mc_version, &srv.core, &dir, &mut on_p)
            } else {
                modrinth::install_with_progress(&project_id, &srv.mc_version, &srv.core, &dir, &mut on_p)
            }
        };
        emit_dl_result(&app, &mut throttle, &project_id, &label, "mod", last_bytes, &res);
        res
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Увімкнення/вимкнення мода або плагіна локального сервера (.jar ↔ .jar.disabled).
#[tauri::command]
pub fn server_toggle_file(id: String, name: String) -> Result<(), String> {
    valid_id(&id)?;
    let cfg = config::load();
    let srv = cfg.servers.iter().find(|s| s.id == id).ok_or("Сервер не знайдено")?;
    let dir = mcserver::server_dir(Path::new(&cfg.root_dir), &srv.id);
    mcserver::toggle_file_in(&srv.core, &dir, &name)
}

/// Видалення сервера (конфіг + тека).
#[tauri::command]
pub async fn server_remove(app: AppHandle, id: String) -> Result<(), String> {
    valid_id(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<mcserver::ServerState>();
        mcserver::remove(&app, state.inner(), &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Серверна команда (op, gamemode, whitelist add, time set, say…) → stdin.
#[tauri::command]
pub async fn server_send(app: AppHandle, id: String, line: String) -> Result<(), String> {
    valid_id(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<mcserver::ServerState>();
        mcserver::send_command(&app, state.inner(), &id, &line)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Чи запущений сервер (для синхронізації статусу після перезапуску лаунчера).
#[tauri::command]
pub fn server_running(app: AppHandle, id: String) -> bool {
    if valid_id(&id).is_err() {
        return false;
    }
    let state = app.state::<mcserver::ServerState>();
    mcserver::is_running(state.inner(), &id)
}

/// RAM (МБ) та CPU (%) процесу сервера.
#[tauri::command]
pub async fn server_stats(app: AppHandle, id: String) -> Result<(f64, f64), String> {
    valid_id(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<mcserver::ServerState>();
        mcserver::stats(state.inner(), &id).ok_or_else(|| "Сервер не запущено".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Хвіст логу сервера (спочатку з кільцевого буфера в RAM, інакше з файлу логу).
#[tauri::command]
pub fn server_logs(app: AppHandle, id: String) -> String {
    if valid_id(&id).is_err() {
        return String::new();
    }
    let state = app.state::<mcserver::ServerState>();
    let mem = mcserver::buffered_logs(state.inner(), &id);
    if !mem.is_empty() {
        return mem.into_iter().map(|e| e.line).collect::<Vec<_>>().join("\n");
    }
    let cfg = config::load();
    let logs = mcserver::server_dir(Path::new(&cfg.root_dir), &id).join("logs");
    let console = logs.join("launcher-console.log");
    let path = if console.exists() { console } else { logs.join("latest.log") };
    let bytes = fs::read(path).unwrap_or_default();
    utf8_tail(&bytes, 100_000)
}

/// server.properties інстанції сервера (key=value).
#[tauri::command]
pub fn server_properties_get(id: String) -> Vec<(String, String)> {
    if valid_id(&id).is_err() {
        return Vec::new();
    }
    let cfg = config::load();
    mcserver::properties_get(&mcserver::server_dir(Path::new(&cfg.root_dir), &id))
}

/// Збереження server.properties (key=value, з збереженням коментарів).
#[tauri::command]
pub async fn server_properties_save(id: String, props: Vec<(String, String)>) -> Result<(), String> {
    valid_id(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        mcserver::properties_set(&mcserver::server_dir(Path::new(&cfg.root_dir), &id), &props)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Файли сервера: моди (Fabric/Forge) або плагіни (Paper/Purpur).
#[tauri::command]
pub fn server_list_files(id: String) -> Vec<modrinth::ModFile> {
    if valid_id(&id).is_err() {
        return Vec::new();
    }
    let cfg = config::load();
    let root = Path::new(&cfg.root_dir);
    match cfg.servers.iter().find(|s| s.id == id) {
        Some(srv) => mcserver::list_files(&srv.core, &mcserver::server_dir(root, &id)),
        None => Vec::new(),
    }
}

/// Додавання мода/плагіна копіюванням з обраного файлу.
#[tauri::command]
pub async fn server_add_file(id: String, src: String) -> Result<String, String> {
    valid_id(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let root = Path::new(&cfg.root_dir);
        let srv = cfg.servers.iter().find(|s| s.id == id).ok_or("Сервер не знайдено")?;
        let dir = mcserver::server_dir(root, &srv.id);
        mcserver::add_file(&srv.core, &dir, Path::new(&src))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Видалення мода/плагіна сервера.
#[tauri::command]
pub async fn server_delete_file(id: String, name: String) -> Result<(), String> {
    valid_id(&id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let root = Path::new(&cfg.root_dir);
        let srv = cfg.servers.iter().find(|s| s.id == id).ok_or("Сервер не знайдено")?;
        let dir = mcserver::server_dir(root, &srv.id);
        mcserver::remove_file_in(&srv.core, &dir, &name)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn server_open_folder(id: String) -> Result<(), String> {
    valid_id(&id)?;
    let cfg = config::load();
    let dir = mcserver::server_dir(Path::new(&cfg.root_dir), &id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    reveal(&dir)
}

/// Локальна IP-адреса ПК для підключення друзів.
#[tauri::command]
pub fn server_local_ip() -> Option<String> {
    mcserver::local_ip()
}
