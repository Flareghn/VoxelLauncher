//! Мультиакаунтна система автентифікації для Voxel Launcher:
//! - Офлайн (Voxel)
//! - Ely.by (Yggdrasil + 2FA + skinsystem)
//! - Microsoft (OAuth 2.0 Device Code Flow → Xbox Live → XSTS → Minecraft Services)
//!
//! Усі акаунти зберігаються атомарно в `%APPDATA%\Voxeler\accounts.json` із
//! синхронізацією базового списку нікнеймів у `config.json` для сумісності.

use crate::{config, downloader, launch};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const ELYBY_AUTH_BASE: &str = "https://authserver.ely.by/auth";
const ELYBY_SKINS_BASE: &str = "https://skinsystem.ely.by/textures";

const MS_DEVICECODE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const MS_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_AUTH_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_XBOX_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

/// Таймаут для HTTP-запитів авторизації (не залежить від 900-секундного таймауту завантаження великих файлів).
const AUTH_HTTP_TIMEOUT: Duration = Duration::from_secs(15);

/// Застарілий Live SDK ID, несумісний з Azure AD v2.0 Device Code Flow.
const LEGACY_LIVE_SDK_CLIENT_ID: &str = "00000000402b5328";

/// Монотонне покоління Microsoft polling — скасовує будь-який попередній polling без стану гонки.
static MS_POLL_GEN: AtomicU64 = AtomicU64::new(0);
static UUID_COUNTER: AtomicU64 = AtomicU64::new(1);
/// М'ютекс для серіалізації записів в `accounts.json`.
static STORE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AccountType {
    Offline,
    Elyby,
    Microsoft,
}

impl AccountType {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountType::Offline => "offline",
            AccountType::Elyby => "elyby",
            AccountType::Microsoft => "microsoft",
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Account {
    pub id: String,
    pub account_type: AccountType,
    pub username: String,
    pub uuid: String,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub client_token: Option<String>,
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub skin_url: Option<String>,
}

/// Безпечний Debug: токени завжди приховуються, щоб виключити випадковий витік у логи чи паніки.
impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account")
            .field("id", &self.id)
            .field("account_type", &self.account_type)
            .field("username", &self.username)
            .field("uuid", &self.uuid)
            .field("access_token", &self.access_token.as_ref().map(|_| "<redacted>"))
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| "<redacted>"))
            .field("client_token", &self.client_token.as_ref().map(|_| "<redacted>"))
            .field("expires_at", &self.expires_at)
            .field("skin_url", &self.skin_url)
            .finish()
    }
}

/// Публічне представлення акаунта для фронтенду (без токенів доступу).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AccountPublic {
    pub id: String,
    pub account_type: AccountType,
    pub username: String,
    pub uuid: String,
    pub expires_at: Option<u64>,
    pub skin_url: Option<String>,
    pub active: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AccountStore {
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub active_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct MsDeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    pub device_code: String,
    pub interval: u64,
    pub expires_in: u64,
}

impl fmt::Debug for MsDeviceCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MsDeviceCode")
            .field("user_code", &self.user_code)
            .field("verification_uri", &self.verification_uri)
            .field("device_code", &"<redacted>")
            .field("interval", &self.interval)
            .field("expires_in", &self.expires_in)
            .finish()
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Генерує унікальний UUID v4 без зовнішніх залежностей.
pub fn generate_uuid() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = UUID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut h = Sha256::new();
    h.update(nanos.to_le_bytes());
    h.update(seq.to_le_bytes());
    h.update(pid.to_le_bytes());
    let digest = h.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&digest[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// Форматує 32-символьний hex UUID у стандартний вигляд із дефісами (якщо ще без дефісів).
pub fn format_uuid(raw: &str) -> String {
    let clean: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.len() == 32 {
        format!(
            "{}-{}-{}-{}-{}",
            &clean[0..8],
            &clean[8..12],
            &clean[12..16],
            &clean[16..20],
            &clean[20..32]
        )
        .to_lowercase()
    } else {
        raw.to_string()
    }
}

/// Повертає 32-символьний hex UUID у нижньому регістрі без дефісів (стандарт Mojang/Ely.by).
pub fn undashed_uuid(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_lowercase()
}

pub fn accounts_path() -> PathBuf {
    config::voxeler_dir().join("accounts.json")
}

/// Атомарний запис файлу (через тимчасовий файл + sync_all + rename), щоб
/// унеможливити пошкодження `accounts.json` при раптовому вимкненні живлення чи краші.
fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let seq = UUID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
    {
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
        let _ = f.sync_all();
    }
    if fs::rename(&tmp, path).is_err() {
        // На Windows rename поверх існуючого файлу може потребувати попереднього видалення
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.to_string()
        })?;
    }
    Ok(())
}

const DPAPI_PREFIX: &str = "dpapi:";

#[cfg(windows)]
mod dpapi {
    use std::ptr;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            sz_data_descr: *const u16,
            optional_entropy: *const DataBlob,
            pv_reserved: *mut std::ffi::c_void,
            prompt_struct: *mut std::ffi::c_void,
            dw_flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            optional_entropy: *const DataBlob,
            pv_reserved: *mut std::ffi::c_void,
            prompt_struct: *mut std::ffi::c_void,
            dw_flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut input = DataBlob {
            cb_data: u32::try_from(plain.len()).map_err(|_| "Секрет завеликий для DPAPI".to_string())?,
            pb_data: plain.as_ptr() as *mut u8,
        };
        let mut output = DataBlob { cb_data: 0, pb_data: ptr::null_mut() };
        // SAFETY: input вказує на валідний зріз plain протягом виклику; output звільняємо через LocalFree.
        let ok = unsafe {
            CryptProtectData(
                &mut input,
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("DPAPI CryptProtectData failed".into());
        }
        let out = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize).to_vec() };
        unsafe { LocalFree(output.pb_data as *mut std::ffi::c_void) };
        Ok(out)
    }

    pub fn unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        let mut input = DataBlob {
            cb_data: u32::try_from(cipher.len()).map_err(|_| "Шифр завеликий для DPAPI".to_string())?,
            pb_data: cipher.as_ptr() as *mut u8,
        };
        let mut output = DataBlob { cb_data: 0, pb_data: ptr::null_mut() };
        // SAFETY: input вказує на валідний зріз cipher протягом виклику; output звільняємо через LocalFree.
        let ok = unsafe {
            CryptUnprotectData(
                &mut input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("DPAPI CryptUnprotectData failed".into());
        }
        let out = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize).to_vec() };
        unsafe { LocalFree(output.pb_data as *mut std::ffi::c_void) };
        Ok(out)
    }
}

fn encrypt_secret(plain: &str) -> Result<String, String> {
    if plain.is_empty() || plain.starts_with(DPAPI_PREFIX) {
        return Ok(plain.to_string());
    }
    #[cfg(windows)]
    {
        use base64::Engine;
        let enc = dpapi::protect(plain.as_bytes())?;
        Ok(format!("{DPAPI_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(enc)))
    }
    #[cfg(not(windows))]
    {
        Ok(plain.to_string())
    }
}

fn decrypt_secret(stored: &str) -> (Option<String>, bool) {
    if !stored.starts_with(DPAPI_PREFIX) {
        // Легасі відкритий текст — повертаємо та позначаємо до міграції на DPAPI при збереженні
        return (Some(stored.to_string()), !stored.is_empty());
    }
    #[cfg(windows)]
    {
        use base64::Engine;
        let b64 = &stored[DPAPI_PREFIX.len()..];
        let Ok(cipher) = base64::engine::general_purpose::STANDARD.decode(b64) else {
            eprintln!("[accounts] Пошкоджене base64-значення DPAPI-токена");
            return (None, false);
        };
        match dpapi::unprotect(&cipher) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(plain) => (Some(plain), false),
                Err(_) => (None, false),
            },
            Err(e) => {
                eprintln!("[accounts] Не вдалося розшифрувати токен DPAPI: {e}");
                (None, false)
            }
        }
    }
    #[cfg(not(windows))]
    {
        (None, false)
    }
}

fn load_store_from_path(path: &Path, cfg: &config::Config) -> (AccountStore, bool) {
    let mut store: AccountStore = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let mut changed = false;

    // Розшифрування DPAPI-токенів (і виявлення легасі відкритих токенів для міграції)
    for acc in &mut store.accounts {
        if let Some(tok) = acc.access_token.take() {
            let (dec, legacy) = decrypt_secret(&tok);
            acc.access_token = dec;
            if legacy {
                changed = true;
            }
        }
        if let Some(tok) = acc.refresh_token.take() {
            let (dec, legacy) = decrypt_secret(&tok);
            acc.refresh_token = dec;
            if legacy {
                changed = true;
            }
        }
    }

    // Міграція існуючих офлайн-ніків із config.accounts, яких ще немає в accounts.json
    for nick in &cfg.accounts {
        let trimmed = nick.trim();
        if trimmed.is_empty() {
            continue;
        }
        let exists = store
            .accounts
            .iter()
            .any(|a| a.username.eq_ignore_ascii_case(trimmed));
        if !exists {
            store.accounts.push(Account {
                id: generate_uuid(),
                account_type: AccountType::Offline,
                username: trimmed.to_string(),
                uuid: launch::offline_uuid(trimmed),
                access_token: None,
                refresh_token: None,
                client_token: None,
                expires_at: None,
                skin_url: None,
            });
            changed = true;
        }
    }

    if store.accounts.is_empty() {
        let def_nick = if cfg.active_account.trim().is_empty() {
            "Player".to_string()
        } else {
            cfg.active_account.clone()
        };
        let id = generate_uuid();
        store.accounts.push(Account {
            id: id.clone(),
            account_type: AccountType::Offline,
            username: def_nick.clone(),
            uuid: launch::offline_uuid(&def_nick),
            access_token: None,
            refresh_token: None,
            client_token: None,
            expires_at: None,
            skin_url: None,
        });
        store.active_id = Some(id);
        changed = true;
    }

    // Гарантуємо валідний active_id
    let active_valid = store
        .active_id
        .as_ref()
        .map(|aid| store.accounts.iter().any(|a| &a.id == aid))
        .unwrap_or(false);
    if !active_valid {
        let matched = store
            .accounts
            .iter()
            .find(|a| a.username == cfg.active_account)
            .or_else(|| store.accounts.first());
        store.active_id = matched.map(|a| a.id.clone());
        changed = true;
    }

    (store, changed)
}

fn save_store_to_path(path: &Path, store: &AccountStore) -> Result<(), String> {
    let mut sealed = store.clone();
    for acc in &mut sealed.accounts {
        if let Some(ref tok) = acc.access_token {
            acc.access_token = Some(encrypt_secret(tok)?);
        }
        if let Some(ref tok) = acc.refresh_token {
            acc.refresh_token = Some(encrypt_secret(tok)?);
        }
    }
    let text = serde_json::to_string_pretty(&sealed).map_err(|e| e.to_string())?;
    write_atomic(path, &text)
}

/// Завантажує `accounts.json` та синхронізує легасі офлайн-акаунти з `config.json`.
pub fn load_store() -> AccountStore {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = config::load();
    let p = accounts_path();
    let (store, changed) = load_store_from_path(&p, &cfg);
    if changed {
        let _ = save_store_to_path(&p, &store);
    }
    store
}

pub fn save_store(store: &AccountStore) -> Result<(), String> {
    let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    save_store_to_path(&accounts_path(), store)
}

/// Синхронізує активний акаунт та список нікнеймів у `config.json` для сумісності.
fn sync_to_config(store: &AccountStore) {
    let mut cfg = config::load();
    let mut nicks: Vec<String> = Vec::new();
    for a in &store.accounts {
        if !nicks.iter().any(|n| n == &a.username) {
            nicks.push(a.username.clone());
        }
    }
    if nicks.is_empty() {
        nicks.push("Player".into());
    }
    cfg.accounts = nicks;
    if let Some(active) = store
        .active_id
        .as_ref()
        .and_then(|aid| store.accounts.iter().find(|a| &a.id == aid))
        .or_else(|| store.accounts.first())
    {
        cfg.active_account = active.username.clone();
    }
    let _ = config::save(&cfg);
}

fn to_public_list(store: &AccountStore) -> Vec<AccountPublic> {
    let active_id = store.active_id.as_deref();
    store
        .accounts
        .iter()
        .map(|a| AccountPublic {
            id: a.id.clone(),
            account_type: a.account_type.clone(),
            username: a.username.clone(),
            uuid: a.uuid.clone(),
            expires_at: a.expires_at,
            skin_url: a.skin_url.clone(),
            active: active_id == Some(a.id.as_str()),
        })
        .collect()
}

pub fn list_public() -> Vec<AccountPublic> {
    let store = load_store();
    to_public_list(&store)
}

/// Повертає активний акаунт (з `accounts.json`), гарантуючи фолбек на офлайн-профіль.
pub fn resolve_active(cfg: &config::Config) -> Account {
    let store = load_store();
    if let Some(aid) = &store.active_id {
        if let Some(acc) = store.accounts.iter().find(|a| &a.id == aid) {
            return acc.clone();
        }
    }
    if let Some(acc) = store.accounts.iter().find(|a| a.username == cfg.active_account) {
        return acc.clone();
    }
    let nick = if cfg.active_account.trim().is_empty() {
        "Player".to_string()
    } else {
        cfg.active_account.clone()
    };
    Account {
        id: generate_uuid(),
        account_type: AccountType::Offline,
        username: nick.clone(),
        uuid: launch::offline_uuid(&nick),
        access_token: None,
        refresh_token: None,
        client_token: None,
        expires_at: None,
        skin_url: None,
    }
}

pub fn add_offline(username: &str) -> Result<AccountPublic, String> {
    let nick = username.trim();
    if nick.len() < 3 || nick.len() > 16 || !nick.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("INVALID_USERNAME".into());
    }
    let cfg = config::load();
    let (store, acc) = {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = accounts_path();
        let (mut store, _) = load_store_from_path(&p, &cfg);
        if store
            .accounts
            .iter()
            .any(|a| a.account_type == AccountType::Offline && a.username.eq_ignore_ascii_case(nick))
        {
            return Err("ACCOUNT_EXISTS".into());
        }
        let acc = Account {
            id: generate_uuid(),
            account_type: AccountType::Offline,
            username: nick.to_string(),
            uuid: launch::offline_uuid(nick),
            access_token: None,
            refresh_token: None,
            client_token: None,
            expires_at: None,
            skin_url: None,
        };
        store.active_id = Some(acc.id.clone());
        store.accounts.push(acc.clone());
        save_store_to_path(&p, &store)?;
        (store, acc)
    };
    sync_to_config(&store);
    Ok(AccountPublic {
        id: acc.id,
        account_type: acc.account_type,
        username: acc.username,
        uuid: acc.uuid,
        expires_at: acc.expires_at,
        skin_url: acc.skin_url,
        active: true,
    })
}

pub fn select_account(id: &str) -> Result<AccountPublic, String> {
    let cfg = config::load();
    let (store, acc) = {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = accounts_path();
        let (mut store, _) = load_store_from_path(&p, &cfg);
        let acc = store
            .accounts
            .iter()
            .find(|a| a.id == id || a.username == id)
            .cloned()
            .ok_or_else(|| "ACCOUNT_NOT_FOUND".to_string())?;
        store.active_id = Some(acc.id.clone());
        save_store_to_path(&p, &store)?;
        (store, acc)
    };
    sync_to_config(&store);
    Ok(AccountPublic {
        id: acc.id,
        account_type: acc.account_type,
        username: acc.username,
        uuid: acc.uuid,
        expires_at: acc.expires_at,
        skin_url: acc.skin_url,
        active: true,
    })
}

fn remove_from_store(store: &mut AccountStore, id: &str) -> Result<(), String> {
    if store.accounts.len() <= 1 {
        return Err("CANNOT_DELETE_LAST_ACCOUNT".into());
    }
    let before = store.accounts.len();
    store.accounts.retain(|a| a.id != id);
    if store.accounts.len() == before {
        return Err("ACCOUNT_NOT_FOUND".into());
    }
    if store.active_id.as_deref() == Some(id) {
        store.active_id = store.accounts.first().map(|a| a.id.clone());
    }
    Ok(())
}

pub fn remove_account(id: &str) -> Result<Vec<AccountPublic>, String> {
    let cfg = config::load();
    let store = {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = accounts_path();
        let (mut store, _) = load_store_from_path(&p, &cfg);
        remove_from_store(&mut store, id)?;
        save_store_to_path(&p, &store)?;
        store
    };
    sync_to_config(&store);
    Ok(to_public_list(&store))
}

fn upsert_account(acc: Account) -> Result<Account, String> {
    let cfg = config::load();
    let (store, saved) = {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = accounts_path();
        let (mut store, _) = load_store_from_path(&p, &cfg);
        let saved = if let Some(existing) = store
            .accounts
            .iter_mut()
            .find(|a| a.account_type == acc.account_type && a.uuid == acc.uuid)
        {
            let keep_id = existing.id.clone();
            *existing = acc.clone();
            existing.id = keep_id.clone();
            store.active_id = Some(keep_id);
            existing.clone()
        } else {
            store.active_id = Some(acc.id.clone());
            store.accounts.push(acc.clone());
            acc
        };
        save_store_to_path(&p, &store)?;
        (store, saved)
    };
    sync_to_config(&store);
    Ok(saved)
}

/// Best-effort кешування PNG текстури (скіна або плаща) локально для 3D/2D прев'ю без CORS та офлайн.
fn cache_remote_png(dest: PathBuf, url: &str) {
    if url.trim().is_empty() {
        return;
    }
    let Ok(resp) = downloader::client().get(url).timeout(Duration::from_secs(10)).send() else {
        return;
    };
    if !resp.status().is_success() {
        return;
    }
    let Ok(bytes) = resp.bytes() else {
        return;
    };
    if bytes.len() < 64 || !bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return;
    }
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(dest, &bytes);
}

fn cache_remote_skin(username: &str, url: &str) {
    cache_remote_png(config::account_skin_path(username), url);
}

fn cache_remote_cape(username: &str, url: &str) {
    cache_remote_png(config::account_cape_path(username), url);
}

// ------------------------------------------------------------------ Ely.by

fn fetch_elyby_textures(username: &str) -> (Option<String>, Option<String>) {
    let safe_name: String = username
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if safe_name.is_empty() {
        return (None, None);
    }
    let url = format!("{ELYBY_SKINS_BASE}/{safe_name}");
    let Ok(resp) = downloader::client().get(&url).timeout(Duration::from_secs(10)).send() else {
        return (None, None);
    };
    if !resp.status().is_success() {
        return (None, None);
    }
    let Ok(json) = resp.json::<serde_json::Value>() else {
        return (None, None);
    };
    let skin = json["SKIN"]["url"].as_str().map(String::from);
    let cape = json["CAPE"]["url"].as_str().map(String::from);
    (skin, cape)
}

pub fn elyby_login(login: &str, password: &str, totp_token: Option<&str>) -> Result<AccountPublic, String> {
    let login = login.trim();
    if login.is_empty() || password.is_empty() {
        return Err("ELYBY_EMPTY_CREDENTIALS".into());
    }
    let client_token = generate_uuid();
    let effective_pass = match totp_token.map(str::trim).filter(|s| !s.is_empty()) {
        Some(code) => format!("{password}:{code}"),
        None => password.to_string(),
    };
    let payload = serde_json::json!({
        "username": login,
        "password": effective_pass,
        "clientToken": client_token,
        "requestUser": true,
    });

    let resp = downloader::client()
        .post(format!("{ELYBY_AUTH_BASE}/authenticate"))
        .timeout(AUTH_HTTP_TIMEOUT)
        .json(&payload)
        .send()
        .map_err(|_| "ELYBY_NETWORK".to_string())?;

    let status = resp.status();
    let body: serde_json::Value = resp.json().unwrap_or_else(|_| serde_json::json!({}));

    if !status.is_success() {
        let err_msg = body["errorMessage"].as_str().unwrap_or("");
        let err_lower = err_msg.to_lowercase();
        if err_lower.contains("two factor") || err_lower.contains("totp") || err_lower.contains("2fa") {
            return Err("ELYBY_2FA_REQUIRED".into());
        }
        if !err_msg.is_empty() {
            return Err(format!("Ely.by: {err_msg}"));
        }
        return Err(format!("Ely.by: HTTP {status}"));
    }

    let access_token = body["accessToken"]
        .as_str()
        .ok_or_else(|| "Ely.by: missing accessToken".to_string())?
        .to_string();
    let resp_client_token = body["clientToken"]
        .as_str()
        .unwrap_or(&client_token)
        .to_string();
    let profile = &body["selectedProfile"];
    let raw_uuid = profile["id"]
        .as_str()
        .ok_or_else(|| "Ely.by: missing selectedProfile.id".to_string())?;
    let username = profile["name"]
        .as_str()
        .ok_or_else(|| "Ely.by: missing selectedProfile.name".to_string())?
        .to_string();
    let uuid = format_uuid(raw_uuid);

    let (skin_url, cape_url) = fetch_elyby_textures(&username);
    if let Some(ref su) = skin_url {
        cache_remote_skin(&username, su);
    }
    if let Some(ref cu) = cape_url {
        cache_remote_cape(&username, cu);
    }

    let saved = upsert_account(Account {
        id: generate_uuid(),
        account_type: AccountType::Elyby,
        username,
        uuid,
        access_token: Some(access_token),
        refresh_token: None,
        client_token: Some(resp_client_token),
        expires_at: None,
        skin_url,
    })?;

    Ok(AccountPublic {
        id: saved.id,
        account_type: saved.account_type,
        username: saved.username,
        uuid: saved.uuid,
        expires_at: saved.expires_at,
        skin_url: saved.skin_url,
        active: true,
    })
}

pub fn elyby_refresh(account_id: &str) -> Result<Account, String> {
    let acc = {
        let store = load_store();
        store
            .accounts
            .into_iter()
            .find(|a| a.id == account_id)
            .ok_or_else(|| "ACCOUNT_NOT_FOUND".to_string())?
    };
    if acc.account_type != AccountType::Elyby {
        return Ok(acc);
    }
    let token = acc
        .access_token
        .clone()
        .ok_or_else(|| "ELYBY_NO_TOKEN".to_string())?;
    let ctoken = acc.client_token.clone().unwrap_or_else(generate_uuid);

    // 1. Validate current token
    let val_payload = serde_json::json!({
        "accessToken": token,
        "clientToken": ctoken,
    });
    if let Ok(resp) = downloader::client()
        .post(format!("{ELYBY_AUTH_BASE}/validate"))
        .timeout(AUTH_HTTP_TIMEOUT)
        .json(&val_payload)
        .send()
    {
        if resp.status().is_success() {
            return Ok(acc);
        }
    }

    // 2. Refresh token
    let ref_payload = serde_json::json!({
        "accessToken": token,
        "clientToken": ctoken,
        "requestUser": true,
    });
    let resp = downloader::client()
        .post(format!("{ELYBY_AUTH_BASE}/refresh"))
        .timeout(AUTH_HTTP_TIMEOUT)
        .json(&ref_payload)
        .send()
        .map_err(|_| "ELYBY_NETWORK".to_string())?;
    if !resp.status().is_success() {
        return Err("ELYBY_SESSION_EXPIRED".into());
    }
    let body: serde_json::Value = resp.json().map_err(|_| "ELYBY_NETWORK".to_string())?;
    let new_token = body["accessToken"]
        .as_str()
        .ok_or_else(|| "ELYBY_SESSION_EXPIRED".to_string())?
        .to_string();
    let new_client = body["clientToken"]
        .as_str()
        .map(String::from)
        .unwrap_or(ctoken);

    let mut updated = acc.clone();
    updated.access_token = Some(new_token);
    updated.client_token = Some(new_client);
    if let Some(name) = body["selectedProfile"]["name"].as_str() {
        updated.username = name.to_string();
    }
    if let Some(raw_id) = body["selectedProfile"]["id"].as_str() {
        updated.uuid = format_uuid(raw_id);
    }
    let (skin_url, cape_url) = fetch_elyby_textures(&updated.username);
    if let Some(ref su) = skin_url {
        cache_remote_skin(&updated.username, su);
        updated.skin_url = Some(su.clone());
    }
    if let Some(ref cu) = cape_url {
        cache_remote_cape(&updated.username, cu);
    }

    let cfg = config::load();
    let store_opt = {
        let _guard = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let p = accounts_path();
        let (mut store, _) = load_store_from_path(&p, &cfg);
        if let Some(slot) = store.accounts.iter_mut().find(|a| a.id == account_id) {
            *slot = updated.clone();
            save_store_to_path(&p, &store)?;
            Some(store)
        } else {
            None
        }
    };
    if let Some(store) = store_opt {
        sync_to_config(&store);
    }
    Ok(updated)
}

// ------------------------------------------------------------------ Microsoft (Device Code Flow)

fn ms_client_id() -> Result<String, String> {
    let cfg = config::load();
    let custom = cfg.microsoft_client_id.trim();
    if !custom.is_empty() && !custom.eq_ignore_ascii_case(LEGACY_LIVE_SDK_CLIENT_ID) {
        return Ok(custom.to_string());
    }
    if let Some(env_id) = option_env!("VOXEL_MS_CLIENT_ID") {
        let eid = env_id.trim();
        if !eid.is_empty() && !eid.eq_ignore_ascii_case(LEGACY_LIVE_SDK_CLIENT_ID) {
            return Ok(eid.to_string());
        }
    }
    Err("MS_CLIENT_ID_REQUIRED".into())
}

pub fn microsoft_cancel_poll() {
    MS_POLL_GEN.fetch_add(1, Ordering::SeqCst);
}

pub fn microsoft_start() -> Result<MsDeviceCode, String> {
    // Інвалідуємо будь-який попередній polling перед стартом нового
    MS_POLL_GEN.fetch_add(1, Ordering::SeqCst);
    let cid = ms_client_id()?;
    let resp = downloader::client()
        .post(MS_DEVICECODE_URL)
        .timeout(AUTH_HTTP_TIMEOUT)
        .form(&[("client_id", cid.as_str()), ("scope", "XboxLive.signin offline_access")])
        .send()
        .map_err(|_| "MS_NETWORK".to_string())?;
    let status = resp.status();
    let body: serde_json::Value = resp.json().unwrap_or_else(|_| serde_json::json!({}));
    if !status.is_success() {
        let desc = body["error_description"]
            .as_str()
            .or_else(|| body["error"].as_str())
            .unwrap_or("Unknown Microsoft OAuth error");
        return Err(format!("Microsoft: {desc}"));
    }
    let user_code = body["user_code"]
        .as_str()
        .ok_or("Microsoft: missing user_code")?
        .to_string();
    let verification_uri = body["verification_uri"]
        .as_str()
        .unwrap_or("https://www.microsoft.com/link")
        .to_string();
    let device_code = body["device_code"]
        .as_str()
        .ok_or("Microsoft: missing device_code")?
        .to_string();
    let interval = body["interval"].as_u64().unwrap_or(5).clamp(2, 30);
    let expires_in = body["expires_in"].as_u64().unwrap_or(900);

    Ok(MsDeviceCode {
        user_code,
        verification_uri,
        device_code,
        interval,
        expires_in,
    })
}

/// Завершує ланцюжок: MSA access_token → Xbox Live → XSTS → Minecraft Services → Профіль.
fn complete_microsoft_chain(msa_access_token: &str, msa_refresh_token: Option<String>) -> Result<Account, String> {
    let http = downloader::client();

    // 1. Xbox Live
    let xbl_payload = serde_json::json!({
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={msa_access_token}"),
        },
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT",
    });
    let xbl_resp = http
        .post(XBL_AUTH_URL)
        .timeout(AUTH_HTTP_TIMEOUT)
        .header("Accept", "application/json")
        .json(&xbl_payload)
        .send()
        .map_err(|_| "XBL_NETWORK".to_string())?;
    if !xbl_resp.status().is_success() {
        return Err(format!("Xbox Live: HTTP {}", xbl_resp.status()));
    }
    let xbl: serde_json::Value = xbl_resp.json().map_err(|_| "XBL_NETWORK".to_string())?;
    let xbl_token = xbl["Token"]
        .as_str()
        .ok_or("Xbox Live: missing Token")?;
    let uhs = xbl["DisplayClaims"]["xui"][0]["uhs"]
        .as_str()
        .ok_or("Xbox Live: missing uhs")?;

    // 2. XSTS
    let xsts_payload = serde_json::json!({
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl_token],
        },
        "RelyingParty": "rp://api.minecraftservices.com/",
        "TokenType": "JWT",
    });
    let xsts_resp = http
        .post(XSTS_AUTH_URL)
        .timeout(AUTH_HTTP_TIMEOUT)
        .header("Accept", "application/json")
        .json(&xsts_payload)
        .send()
        .map_err(|_| "XSTS_NETWORK".to_string())?;
    let xsts_status = xsts_resp.status();
    let xsts: serde_json::Value = xsts_resp.json().unwrap_or_else(|_| serde_json::json!({}));
    if !xsts_status.is_success() {
        let xerr = xsts["XErr"].as_u64().unwrap_or(0);
        return match xerr {
            2148916233 => Err("MS_NO_XBOX".into()),
            2148916238 => Err("MS_CHILD_ACCOUNT".into()),
            _ => Err(format!("XSTS: HTTP {xsts_status} (XErr {xerr})")),
        };
    }
    let xsts_token = xsts["Token"]
        .as_str()
        .ok_or("XSTS: missing Token")?;

    // 3. Minecraft Services login_with_xbox
    let mc_payload = serde_json::json!({
        "identityToken": format!("XBL3.0 x={uhs};{xsts_token}"),
    });
    let mc_resp = http
        .post(MC_LOGIN_XBOX_URL)
        .timeout(AUTH_HTTP_TIMEOUT)
        .header("Accept", "application/json")
        .json(&mc_payload)
        .send()
        .map_err(|_| "MC_AUTH_NETWORK".to_string())?;
    let mc_status = mc_resp.status();
    if mc_status.as_u16() == 403 {
        return Err("MS_APP_NOT_APPROVED".into());
    }
    if !mc_status.is_success() {
        return Err(format!("Minecraft Auth: HTTP {mc_status}"));
    }
    let mc_auth: serde_json::Value = mc_resp.json().map_err(|_| "MC_AUTH_NETWORK".to_string())?;
    let mc_token = mc_auth["access_token"]
        .as_str()
        .ok_or("Minecraft Auth: missing access_token")?
        .to_string();
    let mc_expires_in = mc_auth["expires_in"].as_u64().unwrap_or(86400);
    let expires_at = now_secs().saturating_add(mc_expires_in);

    // 4. Minecraft Profile & license check
    let prof_resp = http
        .get(MC_PROFILE_URL)
        .timeout(AUTH_HTTP_TIMEOUT)
        .bearer_auth(&mc_token)
        .send()
        .map_err(|_| "MC_PROFILE_NETWORK".to_string())?;
    let prof_status = prof_resp.status();
    if prof_status.as_u16() == 404 {
        return Err("MS_NO_MINECRAFT".into());
    }
    if !prof_status.is_success() {
        return Err(format!("Minecraft Profile: HTTP {prof_status}"));
    }
    let prof: serde_json::Value = prof_resp.json().map_err(|_| "MC_PROFILE_NETWORK".to_string())?;
    let raw_uuid = prof["id"]
        .as_str()
        .ok_or("Minecraft Profile: missing id")?;
    let username = prof["name"]
        .as_str()
        .ok_or("Minecraft Profile: missing name")?
        .to_string();
    let uuid = format_uuid(raw_uuid);
    let skin_url = prof["skins"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|s| s["state"].as_str() == Some("ACTIVE"))
                .or_else(|| arr.first())
        })
        .and_then(|s| s["url"].as_str())
        .map(String::from);
    let cape_url = prof["capes"]
        .as_array()
        .and_then(|arr| arr.iter().find(|c| c["state"].as_str() == Some("ACTIVE")))
        .and_then(|c| c["url"].as_str())
        .map(String::from);

    if let Some(ref su) = skin_url {
        cache_remote_skin(&username, su);
    }
    if let Some(ref cu) = cape_url {
        cache_remote_cape(&username, cu);
    }

    upsert_account(Account {
        id: generate_uuid(),
        account_type: AccountType::Microsoft,
        username,
        uuid,
        access_token: Some(mc_token),
        refresh_token: msa_refresh_token,
        client_token: None,
        expires_at: Some(expires_at),
        skin_url,
    })
}

/// Чистий мапінг помилок Microsoft Device Code polling (RFC 8628) для зручного тестування.
pub fn classify_ms_poll_error(err: &str) -> Result<Option<u64>, &'static str> {
    match err {
        "authorization_pending" => Ok(None),
        "slow_down" => Ok(Some(5)),
        "expired_token" => Err("MS_EXPIRED"),
        "authorization_declined" | "access_denied" => Err("MS_DECLINED"),
        _ => Err("MS_UNKNOWN"),
    }
}

pub fn microsoft_poll(device_code: &str, interval: u64, expires_in: u64) -> Result<AccountPublic, String> {
    let my_gen = MS_POLL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let cid = ms_client_id()?;
    let deadline = now_secs().saturating_add(expires_in.min(900));
    let mut wait_secs = interval.clamp(2, 30);

    loop {
        if MS_POLL_GEN.load(Ordering::SeqCst) != my_gen {
            return Err("MS_CANCELLED".into());
        }
        if now_secs() >= deadline {
            return Err("MS_EXPIRED".into());
        }

        // Sleep in 250ms increments so cancel responds near-instantly
        let ticks = wait_secs * 4;
        for _ in 0..ticks {
            if MS_POLL_GEN.load(Ordering::SeqCst) != my_gen {
                return Err("MS_CANCELLED".into());
            }
            thread::sleep(Duration::from_millis(250));
        }

        if MS_POLL_GEN.load(Ordering::SeqCst) != my_gen {
            return Err("MS_CANCELLED".into());
        }

        let resp = downloader::client()
            .post(MS_TOKEN_URL)
            .timeout(AUTH_HTTP_TIMEOUT)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", cid.as_str()),
                ("device_code", device_code),
            ])
            .send()
            .map_err(|_| "MS_NETWORK".to_string())?;

        let status = resp.status();
        let body: serde_json::Value = resp.json().unwrap_or_else(|_| serde_json::json!({}));

        if status.is_success() {
            if MS_POLL_GEN.load(Ordering::SeqCst) != my_gen {
                return Err("MS_CANCELLED".into());
            }
            let msa_token = body["access_token"]
                .as_str()
                .ok_or("Microsoft: missing access_token")?;
            let msa_refresh = body["refresh_token"].as_str().map(String::from);
            let saved = complete_microsoft_chain(msa_token, msa_refresh)?;
            return Ok(AccountPublic {
                id: saved.id,
                account_type: saved.account_type,
                username: saved.username,
                uuid: saved.uuid,
                expires_at: saved.expires_at,
                skin_url: saved.skin_url,
                active: true,
            });
        }

        let err_code = body["error"].as_str().unwrap_or("");
        match classify_ms_poll_error(err_code) {
            Ok(None) => continue,
            Ok(Some(bump)) => {
                wait_secs = (wait_secs + bump).min(30);
                continue;
            }
            Err("MS_UNKNOWN") => {
                let desc = body["error_description"].as_str().unwrap_or(err_code);
                return Err(format!("Microsoft: {desc}"));
            }
            Err(code) => return Err(code.into()),
        }
    }
}

pub fn microsoft_refresh(account_id: &str) -> Result<Account, String> {
    let store = load_store();
    let acc = store
        .accounts
        .iter()
        .find(|a| a.id == account_id)
        .cloned()
        .ok_or_else(|| "ACCOUNT_NOT_FOUND".to_string())?;
    if acc.account_type != AccountType::Microsoft {
        return Ok(acc);
    }
    // Якщо токен ще дійсний понад 5 хвилин — оновлення не потрібне
    if let (Some(exp), Some(_)) = (acc.expires_at, &acc.access_token) {
        if exp > now_secs().saturating_add(300) {
            return Ok(acc);
        }
    }
    let refresh_token = acc
        .refresh_token
        .clone()
        .ok_or_else(|| "MS_SESSION_EXPIRED".to_string())?;
    let cid = ms_client_id()?;
    let resp = downloader::client()
        .post(MS_TOKEN_URL)
        .timeout(AUTH_HTTP_TIMEOUT)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", cid.as_str()),
            ("refresh_token", refresh_token.as_str()),
            ("scope", "XboxLive.signin offline_access"),
        ])
        .send()
        .map_err(|_| "MS_NETWORK".to_string())?;
    let status = resp.status();
    if !status.is_success() {
        if status.is_server_error() || status.as_u16() == 429 {
            return Err("MS_NETWORK".into());
        }
        return Err("MS_SESSION_EXPIRED".into());
    }
    let body: serde_json::Value = resp.json().map_err(|_| "MS_NETWORK".to_string())?;
    let msa_token = body["access_token"]
        .as_str()
        .ok_or("MS_SESSION_EXPIRED")?;
    let next_refresh = body["refresh_token"]
        .as_str()
        .map(String::from)
        .or(Some(refresh_token));
    complete_microsoft_chain(msa_token, next_refresh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_undash_uuid() {
        assert_eq!(
            format_uuid("069a79f444e94726a5befca90e38aaf5"),
            "069a79f4-44e9-4726-a5be-fca90e38aaf5"
        );
        assert_eq!(
            format_uuid("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
            "069a79f4-44e9-4726-a5be-fca90e38aaf5"
        );
        assert_eq!(
            undashed_uuid("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
            "069a79f444e94726a5befca90e38aaf5"
        );
    }

    #[test]
    fn generate_uuid_is_v4_and_unique() {
        let a = generate_uuid();
        let b = generate_uuid();
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
        assert_ne!(a, b);
    }

    #[test]
    fn account_all_types_roundtrip_and_redacted_debug() {
        let store = AccountStore {
            active_id: Some("id-ms".into()),
            accounts: vec![
                Account {
                    id: "id-off".into(),
                    account_type: AccountType::Offline,
                    username: "Steve".into(),
                    uuid: launch::offline_uuid("Steve"),
                    access_token: None,
                    refresh_token: None,
                    client_token: None,
                    expires_at: None,
                    skin_url: None,
                },
                Account {
                    id: "id-ely".into(),
                    account_type: AccountType::Elyby,
                    username: "ElyPlayer".into(),
                    uuid: "11111111-2222-3333-4444-555555555555".into(),
                    access_token: Some("SECRET_ELY_ACCESS".into()),
                    refresh_token: None,
                    client_token: Some("SECRET_ELY_CLIENT".into()),
                    expires_at: None,
                    skin_url: Some("https://skinsystem.ely.by/skins/ElyPlayer.png".into()),
                },
                Account {
                    id: "id-ms".into(),
                    account_type: AccountType::Microsoft,
                    username: "Notch".into(),
                    uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
                    access_token: Some("SECRET_MS_ACCESS".into()),
                    refresh_token: Some("SECRET_MS_REFRESH".into()),
                    client_token: None,
                    expires_at: Some(1_900_000_000),
                    skin_url: Some("https://textures.minecraft.net/texture/abc".into()),
                },
            ],
        };

        // Verify Debug NEVER prints secrets
        let dbg_str = format!("{store:?}");
        assert!(!dbg_str.contains("SECRET_ELY_ACCESS"));
        assert!(!dbg_str.contains("SECRET_ELY_CLIENT"));
        assert!(!dbg_str.contains("SECRET_MS_ACCESS"));
        assert!(!dbg_str.contains("SECRET_MS_REFRESH"));
        assert!(dbg_str.contains("<redacted>"));

        // Verify JSON serialization + deserialization roundtrip for all 3 types
        let json = serde_json::to_string_pretty(&store).unwrap();
        let parsed: AccountStore = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.accounts.len(), 3);
        assert_eq!(parsed.accounts[0].account_type, AccountType::Offline);
        assert_eq!(parsed.accounts[1].account_type, AccountType::Elyby);
        assert_eq!(parsed.accounts[2].account_type, AccountType::Microsoft);
        assert_eq!(parsed.active_id.as_deref(), Some("id-ms"));
    }

    #[test]
    fn atomic_save_and_corrupted_file_recovery() {
        let dir = std::env::temp_dir().join(format!("voxel-acc-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("accounts.json");

        // 1. Corrupted JSON recovers cleanly using legacy config.accounts
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "{broken json!!!").unwrap();
        let mut cfg = config::Config::default();
        cfg.accounts = vec!["Alpha".into(), "Beta".into()];
        cfg.active_account = "Beta".into();

        let (mut store, changed) = load_store_from_path(&path, &cfg);
        assert!(changed);
        assert_eq!(store.accounts.len(), 2);
        let active = store.accounts.iter().find(|a| Some(&a.id) == store.active_id.as_ref()).unwrap();
        assert_eq!(active.username, "Beta");

        // 2. Atomic save & reload
        save_store_to_path(&path, &store).unwrap();
        let (reloaded, _) = load_store_from_path(&path, &cfg);
        assert_eq!(reloaded.accounts.len(), 2);

        // 3. Deleting active account falls back cleanly to remaining account (never empty/None)
        let active_id = store.active_id.clone().unwrap();
        remove_from_store(&mut store, &active_id).unwrap();
        assert_eq!(store.accounts.len(), 1);
        assert_eq!(store.active_id.as_deref(), Some(store.accounts[0].id.as_str()));

        // 4. Cannot delete last remaining account
        let last_id = store.accounts[0].id.clone();
        assert_eq!(remove_from_store(&mut store, &last_id).unwrap_err(), "CANNOT_DELETE_LAST_ACCOUNT");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ms_poll_error_classification_covers_rfc8628() {
        assert_eq!(classify_ms_poll_error("authorization_pending"), Ok(None));
        assert_eq!(classify_ms_poll_error("slow_down"), Ok(Some(5)));
        assert_eq!(classify_ms_poll_error("expired_token"), Err("MS_EXPIRED"));
        assert_eq!(classify_ms_poll_error("authorization_declined"), Err("MS_DECLINED"));
        assert_eq!(classify_ms_poll_error("access_denied"), Err("MS_DECLINED"));
        assert_eq!(classify_ms_poll_error("something_else"), Err("MS_UNKNOWN"));
    }

    #[test]
    fn ms_device_code_debug_redacts_device_code() {
        let dc = MsDeviceCode {
            user_code: "ABCD-1234".into(),
            verification_uri: "https://www.microsoft.com/link".into(),
            device_code: "SUPER_SECRET_DEVICE_CODE".into(),
            interval: 5,
            expires_in: 900,
        };
        let s = format!("{dc:?}");
        assert!(s.contains("ABCD-1234"));
        assert!(!s.contains("SUPER_SECRET_DEVICE_CODE"));
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_roundtrip_and_plaintext_migration() {
        let dir = std::env::temp_dir().join(format!("voxel-dpapi-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("accounts.json");

        // 1. Легасі plaintext JSON читається коректно і сигналізує changed = true для міграції
        let legacy = serde_json::json!({
            "active_id": "a1",
            "accounts": [{
                "id": "a1",
                "account_type": "microsoft",
                "username": "Steve",
                "uuid": "00000000-0000-4000-8000-000000000001",
                "access_token": "PLAIN_ACCESS_SECRET",
                "refresh_token": "PLAIN_REFRESH_SECRET"
            }]
        });
        fs::write(&path, serde_json::to_string(&legacy).unwrap()).unwrap();
        let mut cfg = config::Config::default();
        cfg.accounts = vec!["Steve".into()];
        cfg.active_account = "Steve".into();

        let (loaded, changed) = load_store_from_path(&path, &cfg);
        assert!(changed, "відкритий токен має помічатись до міграції");
        assert_eq!(loaded.accounts[0].access_token.as_deref(), Some("PLAIN_ACCESS_SECRET"));
        assert_eq!(loaded.accounts[0].refresh_token.as_deref(), Some("PLAIN_REFRESH_SECRET"));

        // 2. Повторне збереження шифрує токени через DPAPI (не містить plaintext на диску)
        save_store_to_path(&path, &loaded).unwrap();
        let raw_saved = fs::read_to_string(&path).unwrap();
        assert!(!raw_saved.contains("PLAIN_ACCESS_SECRET"));
        assert!(!raw_saved.contains("PLAIN_REFRESH_SECRET"));
        assert!(raw_saved.contains("\"dpapi:"));

        // 3. Повторне читання розшифровує назад і більше не потребує міграції
        let (reloaded, changed2) = load_store_from_path(&path, &cfg);
        assert!(!changed2);
        assert_eq!(reloaded.accounts[0].access_token.as_deref(), Some("PLAIN_ACCESS_SECRET"));
        assert_eq!(reloaded.accounts[0].refresh_token.as_deref(), Some("PLAIN_REFRESH_SECRET"));

        let _ = fs::remove_dir_all(&dir);
    }
}
