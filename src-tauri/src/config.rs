use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf};

fn default_true() -> bool { true }
fn default_one() -> f64 { 1.0 }
fn default_launcher_width() -> u32 { 1380 }
fn default_launcher_height() -> u32 { 820 }
fn default_weather_mode() -> String { "snow".into() }
fn default_weather_density() -> u32 { 55 }
fn default_weather_wind() -> f64 { 0.15 }
fn default_weather_opacity() -> f64 { 0.85 }
fn default_weather_fps() -> u32 { 30 }
fn default_sidebar_position() -> String { "left".into() }
fn default_friends_position() -> String { "right".into() }
fn default_accent_color() -> String { "#7d29c2".into() }
fn default_card_opacity() -> f32 { 0.78 }
fn default_glass_blur() -> u32 { 10 }
fn default_border_radius() -> u32 { 16 }
fn default_language() -> String { "uk".into() }

pub fn default_dashboard_blocks() -> Vec<DashboardBlockConfig> {
    vec![
        DashboardBlockConfig { id: "hero".into(), visible: true },
        DashboardBlockConfig { id: "quick_launch".into(), visible: true },
        DashboardBlockConfig { id: "news".into(), visible: true },
    ]
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DashboardBlockConfig {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub instances: Vec<Instance>,
    pub active_instance: String,
    pub root_dir: String,
    pub java_path: String,
    /// Зареєстровані шляхи до автозавантажених/знайдених Java за мажорною версією ("8", "17", "21", "25").
    #[serde(default)]
    pub java_runtimes: HashMap<String, String>,
    pub ram_min_mb: u32,
    pub ram_max_mb: u32,
    pub jvm_args: String,
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_launcher_width")]
    pub launcher_width: u32,
    #[serde(default = "default_launcher_height")]
    pub launcher_height: u32,
    #[serde(default)]
    pub launcher_maximized: bool,
    pub accounts: Vec<String>,
    pub active_account: String,
    pub last_version: String,
    pub accent: String,
    #[serde(default = "default_true")]
    pub oled: bool,
    /// Новорічна/зимова тема (акценти, палітра)
    #[serde(default = "default_true")]
    pub winter_theme: bool,
    // --- просте ручне перемикання погоди та кастомізація UI ---
    /// off | snow | blizzard | rain | thunderstorm
    #[serde(default = "default_weather_mode")]
    pub weather_mode: String,
    /// Кількість частинок погоди (10..=200)
    #[serde(default = "default_weather_density")]
    pub weather_density: u32,
    /// Швидкість падіння частинок (0.3..=2.5)
    #[serde(default = "default_one")]
    pub weather_speed: f64,
    /// Сила та напрям вітру (-1.0..=1.0)
    #[serde(default = "default_weather_wind")]
    pub weather_wind: f64,
    /// Прозорість шару погоди (0.15..=1.0)
    #[serde(default = "default_weather_opacity")]
    pub weather_opacity: f64,
    /// Обмеження FPS рендерингу погоди (30 або 60)
    #[serde(default = "default_weather_fps")]
    pub weather_fps: u32,
    /// Позиція меню навігації: left | right | bottom
    #[serde(default = "default_sidebar_position")]
    pub sidebar_position: String,
    /// Компактний режим меню (лише іконки)
    #[serde(default)]
    pub sidebar_compact: bool,
    /// Позиція панелі друзів: right | left | hidden
    #[serde(default = "default_friends_position")]
    pub friends_position: String,
    /// HEX-колір акценту інтерфейсу
    #[serde(default = "default_accent_color")]
    pub accent_color: String,
    /// Прозорість карток (0.4..=1.0)
    #[serde(default = "default_card_opacity")]
    pub card_opacity: f32,
    /// Розмиття скла у пікселях (0..=16)
    #[serde(default = "default_glass_blur")]
    pub glass_blur: u32,
    /// Радіус скруглення карток у пікселях (6..=22)
    #[serde(default = "default_border_radius")]
    pub border_radius: u32,
    /// Порядок і видимість блоків головної сторінки
    #[serde(default = "default_dashboard_blocks")]
    pub dashboard_blocks: Vec<DashboardBlockConfig>,
    /// Активний профіль оптимізації під залізо: potato | balance | ultra (або порожньо)
    #[serde(default)]
    pub performance_profile: String,
    /// Мова інтерфейсу: "uk" | "en"
    #[serde(default = "default_language")]
    pub language: String,
    // --- екосистема Voxel 1.2 ---
    /// auto | integrated | discrete — примусовий вибір GPU для Java
    pub gpu_mode: String,
    /// Discord Rich Presence
    pub drp_enabled: bool,
    /// Соцпанель (друзі в LAN + чат)
    pub social_enabled: bool,
    /// URL JSON/RSS-фіду новин (порожньо — вбудований дефолт)
    pub news_url: String,
    /// Автоочистка логів/кешу
    pub cleaner_auto: bool,
    /// Видаляти логи й звіти про збої старші за N днів
    pub cleaner_logs_days: u32,
    /// Тримати кеш вебперегляду в межах N МБ
    pub cleaner_cache_max_mb: u64,
    // --- екосистема Voxel 1.3 ---
    /// 5-значний ID профілю для системи друзів (10000..=99999)
    pub friend_id: u32,
    /// Підтверджені друзі (за 5-значним ID)
    pub friends: Vec<Friend>,
    /// Ключ CurseForge API (порожньо — вбудований публічний ключ)
    pub curseforge_api_key: String,
    /// Azure Client ID для Microsoft Device Code Flow (порожньо — дефолтний публічний ID)
    #[serde(default)]
    pub microsoft_client_id: String,
    /// URL сервера анонімної телеметрії онлайну (порожньо — вбудований)
    pub online_url: String,
    // --- екосистема Voxel 1.4 ---
    /// Синхронізація скіну між усіма акаунтами (false — кожен акаунт має свій скін)
    pub skin_sync: bool,
    /// Модель скіну (default | slim) на кожен акаунт
    pub account_models: HashMap<String, String>,
    /// Локальні Minecraft-сервери користувача
    pub servers: Vec<McServer>,
}

/// Локальний Minecraft-сервер: назва, версія, ядро, RAM і порт.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct McServer {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    /// vanilla | paper | purpur | fabric | forge
    pub core: String,
    pub ram_mb: u32,
    pub port: u16,
}

/// Валідне ядро сервера.
pub fn valid_core(core: &str) -> bool {
    matches!(core, "vanilla" | "paper" | "purpur" | "fabric" | "forge")
}

/// Друг у системі друзів: 5-значний ID + довільне ім'я
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Friend {
    pub id: u32,
    pub name: String,
    /// Відображуваний статус (online/offline/unknown)
    pub status: String,
}

/// Валідація 5-значного ID друзів: 10000..=99999
pub fn valid_friend_id(id: u32) -> bool {
    (10000..=99999).contains(&id)
}

/// Генерація випадкового 5-значного ID (10000..=99999) із часу + pid + робочих циклів
pub fn generate_friend_id() -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as u64
        ^ (std::process::id() as u64) << 17
        ^ std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .wrapping_mul(0x9E3779B9);
    10000 + (nanos % 90000) as u32
}

/// Ізольована інстанція: власні mods/, saves/, config/, logs/ у `<root>/instances/<id>/`.
/// libraries/, assets/, versions/ та runtimes/ спільні для всіх інстанцій.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    /// vanilla | fabric | quilt | forge | neoforge
    pub loader: String,
    /// Порожньо — останній стабільний
    pub loader_version: String,
    /// Якщо не порожньо — точний id теки в versions/ (для вже встановлених вручну)
    pub version_id: String,
}

pub fn instance_dir(root: &std::path::Path, id: &str) -> PathBuf {
    root.join("instances").join(id)
}

pub const DEFAULT_JVM_ARGS: &str = "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=20 -XX:G1ReservePercent=20 -XX:MaxGCPauseMillis=50 -XX:G1HeapRegionSize=32M";

impl Default for Config {
    fn default() -> Self {
        Self {
            instances: Vec::new(),
            active_instance: String::new(),
            root_dir: voxeler_dir().to_string_lossy().into_owned(),
            java_path: String::new(),
            java_runtimes: HashMap::new(),
            ram_min_mb: 2048,
            ram_max_mb: 4096,
            jvm_args: DEFAULT_JVM_ARGS.into(),
            width: 0,
            height: 0,
            launcher_width: 1380,
            launcher_height: 820,
            launcher_maximized: false,
            accounts: vec!["Player".into()],
            active_account: "Player".into(),
            last_version: String::new(),
            accent: "#7d29c2".into(),
            oled: true,
            winter_theme: true,
            weather_mode: default_weather_mode(),
            weather_density: default_weather_density(),
            weather_speed: 1.0,
            weather_wind: default_weather_wind(),
            weather_opacity: default_weather_opacity(),
            weather_fps: default_weather_fps(),
            sidebar_position: default_sidebar_position(),
            sidebar_compact: false,
            friends_position: default_friends_position(),
            accent_color: default_accent_color(),
            card_opacity: default_card_opacity(),
            glass_blur: default_glass_blur(),
            border_radius: default_border_radius(),
            dashboard_blocks: default_dashboard_blocks(),
            performance_profile: String::new(),
            language: default_language(),
            gpu_mode: "auto".into(),
            drp_enabled: true,
            social_enabled: false,
            news_url: String::new(),
            cleaner_auto: false,
            cleaner_logs_days: 7,
            cleaner_cache_max_mb: 1024,
            friend_id: 0,
            friends: Vec::new(),
            curseforge_api_key: String::new(),
            microsoft_client_id: String::new(),
            online_url: String::new(),
            skin_sync: false,
            account_models: HashMap::new(),
            servers: Vec::new(),
        }
    }
}

/// %APPDATA%\Voxeler — тека даних лаунчера (конфіг, скін) і тека гри за замовчуванням.
/// (Назву теки лишено «Voxeler» для сумісності з існуючими інстанціями та світами.)
pub fn voxeler_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("Voxeler"))
        .unwrap_or_else(|| PathBuf::from("Voxeler"))
}

pub fn config_path() -> PathBuf {
    voxeler_dir().join("launcher.json")
}

pub fn skin_path() -> PathBuf {
    voxeler_dir().join("skin.png")
}

/// Тека окремих скінів акаунтів: `%APPDATA%\Voxeler\skins\<нік>.png`,
/// спільний синхронізований скін — `__sync.png`, плащі — `*_cape.png`.
pub fn skins_dir() -> PathBuf {
    voxeler_dir().join("skins")
}

/// Безпечне ім'я файлу для акаунта: дозволяємо [A-Za-z0-9_-], решта → `_`.
fn safe_account(name: &str) -> String {
    let t: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if t.is_empty() { "Player".into() } else { t }
}

pub fn account_skin_path(name: &str) -> PathBuf {
    skins_dir().join(format!("{}.png", safe_account(name)))
}

pub fn shared_skin_path() -> PathBuf {
    skins_dir().join("__sync.png")
}

pub fn account_cape_path(name: &str) -> PathBuf {
    skins_dir().join(format!("{}_cape.png", safe_account(name)))
}

pub fn shared_cape_path() -> PathBuf {
    skins_dir().join("__sync_cape.png")
}

/// Шлях «поточного» скіну: sync увімкнено — спільний файл, інакше — файл активного акаунта.
pub fn current_skin_path(cfg: &Config) -> PathBuf {
    if cfg.skin_sync {
        shared_skin_path()
    } else {
        account_skin_path(&cfg.active_account)
    }
}

pub fn current_cape_path(cfg: &Config) -> PathBuf {
    if cfg.skin_sync {
        shared_cape_path()
    } else {
        account_cape_path(&cfg.active_account)
    }
}

/// Модель скіну активного контексту (дзеркало фронтендової currentModel у src/lib/skins.ts):
/// sync → ключ __shared (фолбек на модель акаунта), інакше — модель акаунта.
/// "slim" → Slim (Алекс), будь-що інше → default (Classic, Стів).
pub fn current_model(cfg: &Config) -> &'static str {
    let m = if cfg.skin_sync {
        cfg.account_models
            .get("__shared")
            .or_else(|| cfg.account_models.get(&cfg.active_account))
    } else {
        cfg.account_models.get(&cfg.active_account)
    };
    if m.map(|s| s == "slim").unwrap_or(false) { "slim" } else { "default" }
}

/// Вбудовані стандартні скіни, витягнуті з клієнтського jar
/// (`assets/minecraft/textures/entity/player/wide/steve.png`, `slim/alex.png`).
const DEFAULT_STEVE_PNG: &[u8] = include_bytes!("../assets/steve.png");
const DEFAULT_ALEX_PNG: &[u8] = include_bytes!("../assets/alex.png");

/// Стандартний скін за моделлю: default (Classic) → Стів, slim → Алекс.
pub fn default_skin_png(model: &str) -> &'static [u8] {
    if model == "slim" {
        DEFAULT_ALEX_PNG
    } else {
        DEFAULT_STEVE_PNG
    }
}

/// Одноразова міграція: старий глобальний `skin.png` → спільний скін
/// + початковий скін кожного акаунта (далі вони редагуються незалежно).
fn migrate_legacy_skin(cfg: &Config) {
    let legacy = skin_path();
    if !legacy.exists() {
        return;
    }
    let _ = fs::create_dir_all(skins_dir());
    let shared = shared_skin_path();
    if !shared.exists() {
        let _ = fs::copy(&legacy, &shared);
    }
    for a in &cfg.accounts {
        let p = account_skin_path(a);
        if !p.exists() {
            let _ = fs::copy(&legacy, &p);
        }
    }
    let _ = fs::remove_file(&legacy);
}

fn normalize(cfg: &mut Config) {
    if cfg.root_dir.trim().is_empty() {
        cfg.root_dir = voxeler_dir().to_string_lossy().into_owned();
    }
    if cfg.accounts.is_empty() {
        cfg.accounts.push("Player".into());
    }
    if !cfg.accounts.contains(&cfg.active_account) {
        cfg.active_account = cfg.accounts[0].clone();
    }
    if !cfg.instances.iter().any(|i| i.id == cfg.active_instance) {
        cfg.active_instance = cfg.instances.first().map(|i| i.id.clone()).unwrap_or_default();
    }
    if cfg.ram_min_mb == 0 {
        cfg.ram_min_mb = 1024;
    }
    if cfg.ram_max_mb < cfg.ram_min_mb {
        cfg.ram_max_mb = cfg.ram_min_mb;
    }
    // перший запуск: генеруємо 5-значний ID для системи друзів
    if !valid_friend_id(cfg.friend_id) {
        cfg.friend_id = generate_friend_id();
    }
    // видаляємо друзів із некоректними ID та дублікати
    cfg.friends.retain(|f| valid_friend_id(f.id));
    cfg.friends.dedup_by(|a, b| a.id == b.id);
    // скіни акаунтів: міграція легаси-скіну + модель за замовчуванням
    migrate_legacy_skin(cfg);
    for a in &cfg.accounts {
        cfg.account_models
            .entry(a.clone())
            .or_insert_with(|| "default".into());
    }
    cfg.account_models.retain(|k, _| k == "__shared" || cfg.accounts.contains(k));
    // сервери: унікальні id, валідні ядро/порт
    let mut seen = std::collections::HashSet::new();
    cfg.servers.retain(|s| {
        valid_core(&s.core)
            && s.ram_mb >= 512
            && s.port > 0
            && !s.id.is_empty()
            && seen.insert(s.id.clone())
    });
    // кастомізація погоди та інтерфейсу: безпечне обрізання в межах діапазонів
    match cfg.weather_mode.as_str() {
        "off" | "snow" | "blizzard" | "rain" | "thunderstorm" => {}
        "storm" => cfg.weather_mode = "thunderstorm".into(),
        "auto" => cfg.weather_mode = "off".into(),
        _ => cfg.weather_mode = default_weather_mode(),
    }
    cfg.weather_density = cfg.weather_density.clamp(10, 200);
    cfg.weather_speed = cfg.weather_speed.clamp(0.3, 2.5);
    cfg.weather_wind = cfg.weather_wind.clamp(-1.0, 1.0);
    cfg.weather_opacity = cfg.weather_opacity.clamp(0.15, 1.0);
    cfg.weather_fps = if cfg.weather_fps >= 60 { 60 } else { 30 };
    if !matches!(cfg.sidebar_position.as_str(), "left" | "right" | "bottom") {
        cfg.sidebar_position = default_sidebar_position();
    }
    if !matches!(cfg.friends_position.as_str(), "right" | "left" | "hidden") {
        cfg.friends_position = default_friends_position();
    }
    if cfg.accent_color.trim().is_empty() {
        cfg.accent_color = if !cfg.accent.trim().is_empty() {
            cfg.accent.clone()
        } else {
            default_accent_color()
        };
    }
    cfg.card_opacity = cfg.card_opacity.clamp(0.4, 1.0);
    cfg.glass_blur = cfg.glass_blur.clamp(0, 16);
    cfg.border_radius = cfg.border_radius.clamp(6, 22);
    if !matches!(cfg.language.as_str(), "uk" | "en") {
        cfg.language = default_language();
    }
    if cfg.dashboard_blocks.is_empty() {
        cfg.dashboard_blocks = default_dashboard_blocks();
    } else {
        let mut seen_blocks = std::collections::HashSet::new();
        cfg.dashboard_blocks.retain(|b| {
            matches!(b.id.as_str(), "hero" | "quick_launch" | "news") && seen_blocks.insert(b.id.clone())
        });
        for def in default_dashboard_blocks() {
            if !cfg.dashboard_blocks.iter().any(|b| b.id == def.id) {
                cfg.dashboard_blocks.push(def);
            }
        }
    }
}

static CONFIG_IO_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load() -> Config {
    let _guard = CONFIG_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg: Config = fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    normalize(&mut cfg);
    cfg
}

pub fn save(cfg: &Config) -> Result<(), String> {
    let _guard = CONFIG_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(voxeler_dir()).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let path = config_path();
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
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

/// Створює спільні теки (versions/, libraries/, assets/, instances/, runtimes/).
pub fn ensure_root(cfg: &Config) {
    let root = PathBuf::from(&cfg.root_dir);
    for sub in ["versions", "libraries", "assets", "instances", "runtimes"] {
        let _ = fs::create_dir_all(root.join(sub));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friend_id_range() {
        for _ in 0..200 {
            let id = generate_friend_id();
            assert!(valid_friend_id(id), "ID {id} поза діапазоном 10000..99999");
        }
    }

    #[test]
    fn friend_id_validation() {
        assert!(valid_friend_id(10000));
        assert!(valid_friend_id(99999));
        assert!(!valid_friend_id(9999));
        assert!(!valid_friend_id(100000));
        assert!(!valid_friend_id(0));
    }

    #[test]
    fn normalize_generates_id() {
        let mut cfg = Config::default();
        cfg.friend_id = 0;
        normalize(&mut cfg);
        assert!(valid_friend_id(cfg.friend_id));
    }

    #[test]
    fn valid_core_values() {
        for c in ["vanilla", "paper", "purpur", "fabric", "forge"] {
            assert!(valid_core(c));
        }
        for c in ["spigot", "", "Vanilla", "neoforge"] {
            assert!(!valid_core(c));
        }
    }

    #[test]
    fn skin_paths_are_context_dependent() {
        let mut cfg = Config::default();
        cfg.accounts = vec!["Steve".into(), "Alex_2".into()];
        cfg.active_account = "Steve".into();

        // sync OFF — скін активного акаунта
        cfg.skin_sync = false;
        assert!(current_skin_path(&cfg).ends_with(r"skins\Steve.png"));
        assert!(current_cape_path(&cfg).ends_with(r"skins\Steve_cape.png"));

        // sync ON — спільний скін
        cfg.skin_sync = true;
        assert!(current_skin_path(&cfg).ends_with(r"skins\__sync.png"));
        assert!(current_cape_path(&cfg).ends_with(r"skins\__sync_cape.png"));

        // перемикання активного акаунта міняє цільовий файл
        cfg.skin_sync = false;
        cfg.active_account = "Alex_2".into();
        assert!(current_skin_path(&cfg).ends_with(r"skins\Alex_2.png"));

        // небезпечні символи нізуються
        cfg.active_account = "a/b\\c..d".into();
        let p = current_skin_path(&cfg);
        assert!(!p.to_string_lossy().contains("..\\") && !p.to_string_lossy().contains("../"));
    }

    #[test]
    fn current_model_mirrors_frontend() {
        let mut cfg = Config::default();
        cfg.active_account = "Steve".into();

        // sync OFF: модель акаунта, сміття → default, порожньо → default
        cfg.skin_sync = false;
        assert_eq!(current_model(&cfg), "default");
        cfg.account_models.insert("Steve".into(), "slim".into());
        assert_eq!(current_model(&cfg), "slim");
        cfg.account_models.insert("Steve".into(), "garbage".into());
        assert_eq!(current_model(&cfg), "default");

        // sync ON: береться __shared, фолбек на модель акаунта
        cfg.skin_sync = true;
        assert_eq!(current_model(&cfg), "default");
        cfg.account_models.insert("__shared".into(), "slim".into());
        assert_eq!(current_model(&cfg), "slim");
        cfg.account_models.remove("__shared");
        cfg.account_models.insert("Steve".into(), "slim".into());
        assert_eq!(current_model(&cfg), "slim");
    }

    #[test]
    fn default_skin_png_picks_steve_or_alex() {
        // обидва вбудовані PNG валідні (64×64) і різні
        assert_ne!(default_skin_png("default"), default_skin_png("slim"));
        let dims = |b: &[u8]| u32::from_be_bytes([b[16], b[17], b[18], b[19]]) as usize * u32::from_be_bytes([b[20], b[21], b[22], b[23]]) as usize;
        assert_eq!(dims(default_skin_png("default")), 64 * 64);
        assert_eq!(dims(default_skin_png("slim")), 64 * 64);
        // невідома модель → фолбек на Classic (Стів)
        assert_eq!(default_skin_png("garbage"), default_skin_png("default"));
    }

    #[test]
    fn normalize_servers_validated() {
        let mut cfg = Config::default();
        cfg.servers = vec![
            McServer { id: "ok".into(), name: "Ok".into(), mc_version: "1.21.1".into(), core: "paper".into(), ram_mb: 4096, port: 25565 },
            McServer { id: "bad".into(), name: "Bad".into(), mc_version: "1.21.1".into(), core: "spigot".into(), ram_mb: 4096, port: 25565 },
            McServer { id: "ok".into(), name: "Dup".into(), mc_version: "1.21.1".into(), core: "paper".into(), ram_mb: 4096, port: 25566 },
            McServer { id: "low".into(), name: "Low".into(), mc_version: "1.21.1".into(), core: "vanilla".into(), ram_mb: 100, port: 25567 },
        ];
        normalize(&mut cfg);
        assert_eq!(cfg.servers.len(), 1);
        assert_eq!(cfg.servers[0].id, "ok");
    }

    #[test]
    fn legacy_minimal_config_preserves_defaults() {
        let cfg: Config = serde_json::from_str(r#"{ "active_account": "Steve" }"#).unwrap();
        assert_eq!(cfg.active_account, "Steve");
        assert_eq!(cfg.launcher_width, 1380);
        assert_eq!(cfg.launcher_height, 820);
        assert!(cfg.oled);
        assert!(cfg.winter_theme);
    }
}
