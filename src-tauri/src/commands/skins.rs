use crate::{accounts, config};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn skin_b64(p: &Path) -> Option<String> {
    fs::read(p).ok().map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[derive(Serialize)]
pub struct SkinState {
    /// Увімкнено синхронізацію скінів між акаунтами
    pub sync: bool,
    /// Скін поточного контексту (sync ? спільний : активний акаунт)
    pub skin: Option<String>,
    /// Спільний синхронізований скін
    pub shared_skin: Option<String>,
    /// Індивідуальний скін кожного акаунта (data URL або null)
    pub account_skins: std::collections::HashMap<String, Option<String>>,
}

/// Повний стан скінів: спільний скін, скіни кожного акаунта та режим sync.
#[tauri::command]
pub async fn get_skin_state() -> SkinState {
    tauri::async_runtime::spawn_blocking(|| {
        let cfg = config::load();
        let shared = skin_b64(&config::shared_skin_path());
        let mut account_skins = std::collections::HashMap::new();
        for a in &cfg.accounts {
            account_skins.insert(a.clone(), skin_b64(&config::account_skin_path(a)));
        }
        let skin = skin_b64(&config::current_skin_path(&cfg));
        SkinState { sync: cfg.skin_sync, skin, shared_skin: shared, account_skins }
    })
    .await
    .unwrap_or(SkinState {
        sync: false,
        skin: None,
        shared_skin: None,
        account_skins: std::collections::HashMap::new(),
    })
}

/// Перемикач «Синхронізувати скіни між аккаунтами».
#[tauri::command]
pub async fn set_skin_sync(on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut cfg = config::load();
        cfg.skin_sync = on;
        config::save(&cfg)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(crate) const MAX_SKIN_BYTES: u64 = 2 * 1024 * 1024;
static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SKIN_LIB_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn write_file_atomic(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dest.with_extension(format!("png.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, dest).is_err() {
        let _ = fs::remove_file(dest);
        fs::rename(&tmp, dest).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.to_string()
        })?;
    }
    Ok(())
}

pub(crate) fn validate_png_bytes(bytes: &[u8], cape: bool) -> Result<(), String> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    const IEND: [u8; 12] = [0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82];
    if bytes.len() > MAX_SKIN_BYTES as usize {
        return Err("Файл занадто великий (максимум 2 МБ)".into());
    }
    if bytes.len() < 36 || bytes[..8] != SIG {
        return Err("Файл не є PNG".into());
    }
    if !bytes.ends_with(&IEND) {
        return Err("Файл PNG пошкоджено (відсутній завершальний чанк IEND)".into());
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    let ok = if cape {
        (w == 64 && h == 32) || (w == 92 && h == 64)
    } else {
        w == 64 && (h == 64 || h == 32)
    };
    if !ok {
        let want = if cape { "64×32 або 92×64" } else { "64×64 або 64×32" };
        return Err(format!("Розмір має бути {want}, а це {w}×{h}"));
    }
    Ok(())
}

/// Перевірка PNG-скіну/плаща (ліміт 2 МБ + IEND) та атомарний запис у цільовий файл.
fn write_png_checked(src: &str, dest: &Path, cape: bool) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(src).map_err(|e| format!("Не вдалося прочитати файл: {e}"))?;
    if meta.len() > MAX_SKIN_BYTES {
        return Err("Файл занадто великий (максимум 2 МБ)".into());
    }
    let bytes = fs::read(src).map_err(|e| format!("Не вдалося прочитати файл: {e}"))?;
    validate_png_bytes(&bytes, cape)?;
    write_file_atomic(dest, &bytes)?;
    Ok(bytes)
}

// ------------------------------------------------------------------ бібліотека скінів (історія)

const SKIN_LIBRARY_MAX: usize = 10;

#[derive(Serialize, serde::Deserialize, Clone)]
struct SkinLibraryMeta {
    id: String,
    name: String,
    model: String,
    added_at: u64,
}

#[derive(Serialize)]
pub struct SkinLibraryItem {
    pub id: String,
    pub name: String,
    pub model: String,
    pub added_at: u64,
    pub data_url: String,
}

fn skin_library_dir() -> PathBuf {
    config::skins_dir().join("library")
}

fn skin_library_index_path() -> PathBuf {
    skin_library_dir().join("index.json")
}

fn load_skin_library_index() -> Vec<SkinLibraryMeta> {
    fs::read_to_string(skin_library_index_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_skin_library_index(items: &[SkinLibraryMeta]) -> Result<(), String> {
    let dir = skin_library_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(items).map_err(|e| e.to_string())?;
    let path = skin_library_index_path();
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    if fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&path);
        fs::rename(&tmp, &path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.to_string()
        })?;
    }
    Ok(())
}

fn add_to_skin_library(src: &str, bytes: &[u8], model: &str) {
    let _guard = SKIN_LIB_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(bytes);
    let digest = h.finalize();
    let id: String = digest[..6].iter().map(|b| format!("{b:02x}")).collect();
    let name = Path::new(src)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Skin")
        .chars()
        .take(32)
        .collect::<String>();
    let added_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let dir = skin_library_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    if write_file_atomic(&dir.join(format!("{id}.png")), bytes).is_err() {
        return;
    }

    let mut items = load_skin_library_index();
    items.retain(|it| it.id != id);
    items.insert(0, SkinLibraryMeta { id, name, model: model.to_string(), added_at });
    while items.len() > SKIN_LIBRARY_MAX {
        if let Some(old) = items.pop() {
            let _ = fs::remove_file(dir.join(format!("{}.png", old.id)));
        }
    }
    let _ = save_skin_library_index(&items);
}

pub(crate) fn valid_skin_lib_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[tauri::command]
pub async fn skin_library_list() -> Vec<SkinLibraryItem> {
    tauri::async_runtime::spawn_blocking(|| {
        let dir = skin_library_dir();
        load_skin_library_index()
            .into_iter()
            .filter_map(|m| {
                let data_url = skin_b64(&dir.join(format!("{}.png", m.id)))?;
                Some(SkinLibraryItem {
                    id: m.id,
                    name: m.name,
                    model: m.model,
                    added_at: m.added_at,
                    data_url,
                })
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn skin_library_select(id: String) -> Result<String, String> {
    if !valid_skin_lib_id(&id) {
        return Err("INVALID_SKIN_ID".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let src = skin_library_dir().join(format!("{id}.png"));
        let bytes = fs::read(&src).map_err(|_| "Скін не знайдено в бібліотеці".to_string())?;
        let cfg = config::load();
        let dest = config::current_skin_path(&cfg);
        write_file_atomic(&dest, &bytes)?;
        skin_b64(&dest).ok_or_else(|| "Не вдалося прочитати скін".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn skin_library_delete(id: String) -> Result<(), String> {
    if !valid_skin_lib_id(&id) {
        return Err("INVALID_SKIN_ID".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SKIN_LIB_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut items = load_skin_library_index();
        items.retain(|it| it.id != id);
        let _ = fs::remove_file(skin_library_dir().join(format!("{id}.png")));
        save_skin_library_index(&items)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Імпорт скіну: sync ON → спільний скін (для всіх акаунтів), sync OFF → скін активного акаунта.
#[tauri::command]
pub async fn import_skin(src: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let dest = config::current_skin_path(&cfg);
        let bytes = write_png_checked(&src, &dest, false)?;
        add_to_skin_library(&src, &bytes, config::current_model(&cfg));
        skin_b64(&dest).ok_or_else(|| "Не вдалося прочитати скін".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Скидання скіну до стандартного: за вибраною моделлю (Classic → Стів, Slim → Алекс)
/// вбудований стандартний скін записується в поточний слот (sync → спільний, інакше акаунт).
/// Кастомні скіни інших акаунтів не чіпаються. Повертає data URL нового скіну.
#[tauri::command]
pub async fn reset_skin(model: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let model = model.unwrap_or_else(|| config::current_model(&cfg).to_string());
        let dest = config::current_skin_path(&cfg);
        write_file_atomic(&dest, config::default_skin_png(&model))?;
        skin_b64(&dest).ok_or_else(|| "Не вдалося прочитати скін".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Плащ поточного контексту (sync ? спільний : активний акаунт).
#[tauri::command]
pub async fn get_cape() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| {
        let cfg = config::load();
        skin_b64(&config::current_cape_path(&cfg))
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
pub async fn import_cape(src: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let dest = config::current_cape_path(&cfg);
        write_png_checked(&src, &dest, true)?;
        skin_b64(&dest).ok_or_else(|| "Не вдалося прочитати плащ".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reset_cape() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        let cfg = config::load();
        let p = config::current_cape_path(&cfg);
        if p.exists() {
            fs::remove_file(p).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ мультиакаунтна авторизація

#[tauri::command]
pub async fn accounts_list() -> Vec<accounts::AccountPublic> {
    tauri::async_runtime::spawn_blocking(accounts::list_public)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn accounts_add_offline(username: String) -> Result<accounts::AccountPublic, String> {
    tauri::async_runtime::spawn_blocking(move || accounts::add_offline(&username))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_select(account_id: String) -> Result<accounts::AccountPublic, String> {
    tauri::async_runtime::spawn_blocking(move || accounts::select_account(&account_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn accounts_remove(account_id: String) -> Result<Vec<accounts::AccountPublic>, String> {
    tauri::async_runtime::spawn_blocking(move || accounts::remove_account(&account_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn auth_elyby_login(
    login: String,
    password: String,
    totp_token: Option<String>,
) -> Result<accounts::AccountPublic, String> {
    tauri::async_runtime::spawn_blocking(move || {
        accounts::elyby_login(&login, &password, totp_token.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn auth_elyby_refresh(account_id: String) -> Result<accounts::AccountPublic, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let acc = accounts::elyby_refresh(&account_id)?;
        Ok(accounts::AccountPublic {
            id: acc.id,
            account_type: acc.account_type,
            username: acc.username,
            uuid: acc.uuid,
            expires_at: acc.expires_at,
            skin_url: acc.skin_url,
            active: true,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn auth_microsoft_start() -> Result<accounts::MsDeviceCode, String> {
    tauri::async_runtime::spawn_blocking(accounts::microsoft_start)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn auth_microsoft_poll(
    device_code: String,
    interval: u64,
    expires_in: u64,
) -> Result<accounts::AccountPublic, String> {
    tauri::async_runtime::spawn_blocking(move || {
        accounts::microsoft_poll(&device_code, interval, expires_in)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn auth_microsoft_cancel() {
    accounts::microsoft_cancel_poll();
}

#[tauri::command]
pub async fn auth_microsoft_refresh(account_id: String) -> Result<accounts::AccountPublic, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let acc = accounts::microsoft_refresh(&account_id)?;
        Ok(accounts::AccountPublic {
            id: acc.id,
            account_type: acc.account_type,
            username: acc.username,
            uuid: acc.uuid,
            expires_at: acc.expires_at,
            skin_url: acc.skin_url,
            active: true,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
