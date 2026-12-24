//! Докачування відсутніх файлів: version.json, клієнтський jar, бібліотеки (+ natives),
//! assets (index + objects) та Java-рантайм (Adoptium). Усе, що вже лежить на диску
//! й пройшло перевірку, не чіпається — лаунчер працює local-first.

use crate::versions;
use serde::Serialize;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

/// Повідомлення про скасоване завантаження.
pub const CANCELLED_ERR: &str = "DOWNLOAD_CANCELLED";

fn cancel_registry() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static REG: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

thread_local! {
    static CURRENT_CANCEL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// RAII-обгортка токена скасування для поточного потоку завантаження.
/// При виході з області видимості прибирає токен із реєстру й відновлює попередній стан потоку.
pub struct CancelGuard {
    id: String,
    token: Arc<AtomicBool>,
    prev: Option<Arc<AtomicBool>>,
}

impl CancelGuard {
    pub fn register(id: impl Into<String>) -> Self {
        let id = id.into();
        let token = Arc::new(AtomicBool::new(false));
        {
            let mut reg = cancel_registry().lock().unwrap_or_else(|e| e.into_inner());
            reg.insert(id.clone(), Arc::clone(&token));
        }
        let prev = CURRENT_CANCEL.with(|c| c.borrow_mut().replace(Arc::clone(&token)));
        Self { id, token, prev }
    }

    pub fn is_cancelled(&self) -> bool {
        self.token.load(Ordering::Relaxed)
    }
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        CURRENT_CANCEL.with(|c| {
            *c.borrow_mut() = self.prev.take();
        });
        let mut reg = cancel_registry().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = reg.get(&self.id) {
            if Arc::ptr_eq(existing, &self.token) {
                reg.remove(&self.id);
            }
        }
    }
}

/// Сигналізує активному завантаженню з ідентифікатором `id` про скасування.
pub fn cancel_download(id: &str) -> bool {
    let reg = cancel_registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(flag) = reg.get(id) {
        flag.store(true, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// Перевіряє, чи скасовано поточне завантаження в цьому потоці.
pub fn is_current_cancelled() -> bool {
    CURRENT_CANCEL.with(|c| {
        c.borrow()
            .as_ref()
            .map(|f| f.load(Ordering::Relaxed))
            .unwrap_or(false)
    })
}

/// Колбек прогресу: (відсотки 0..100, повідомлення).
pub type Prog<'a> = &'a (dyn Fn(u32, &str) + Sync);

/// Уніфікована подія прогресу завантаження (`download-progress`).
#[derive(Serialize, Clone, Debug)]
pub struct DownloadProgress {
    pub id: String,
    pub name: String,
    /// mod | resourcepack | shader | modpack | java
    #[serde(rename = "type")]
    pub item_type: String,
    /// queued | downloading | done | error
    pub status: String,
    #[serde(rename = "downloadedBytes")]
    pub downloaded_bytes: u64,
    #[serde(rename = "totalBytes")]
    pub total_bytes: u64,
    /// Гарантовано 0..=100
    pub percent: u32,
    pub error: Option<String>,
}

/// Безпечний розрахунок відсотка 0..=100 без NaN чи ділення на нуль.
pub fn calc_percent(downloaded: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    ((downloaded.saturating_mul(100)) / total).min(100) as u32
}

/// Тротлер подій прогресу: надсилає не частіше ~10 разів/с (або при зміні статусу/термінальному стані).
pub struct ProgressThrottle {
    last_emit: Option<Instant>,
    last_status: String,
    last_percent: Option<u32>,
    min_interval: Duration,
}

impl ProgressThrottle {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            last_emit: None,
            last_status: String::new(),
            last_percent: None,
            min_interval,
        }
    }

    pub fn should_emit(&mut self, status: &str, percent: u32) -> bool {
        let terminal = matches!(status, "done" | "error" | "cancelled");
        let now = Instant::now();
        if terminal
            || self.last_emit.is_none()
            || self.last_status != status
            || percent == 100 && self.last_percent != Some(100)
            || self.last_emit.map(|t| now.duration_since(t) >= self.min_interval).unwrap_or(true)
        {
            self.last_emit = Some(now);
            self.last_status = status.to_string();
            self.last_percent = Some(percent);
            return true;
        }
        false
    }
}

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const RESOURCES_URL: &str = "https://resources.download.minecraft.net";
const LIBRARIES_URL: &str = "https://libraries.minecraft.net/";

// ---------- HTTP ----------

pub fn client() -> &'static reqwest::blocking::Client {
    static C: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent(concat!("VoxelerLauncher/", env!("CARGO_PKG_VERSION"), " (https://voxeler.app)"))
            .connect_timeout(Duration::from_secs(12))
            .timeout(Duration::from_secs(300))
            .tcp_keepalive(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(8)
            .build()
            .expect("HTTP-клієнт")
    })
}

/// Чи варто повторювати HTTP-відповідь із таким кодом статусу (тимчасові збої мережі/сервера/rate limit).
pub fn is_retryable_http_status(code: u16) -> bool {
    code == 408 || code == 429 || (500..=599).contains(&code)
}

/// Експоненційний backoff (мс) для спроби `attempt` (0, 1, 2, ...), обмежений 8 с.
pub fn backoff_delay_ms(attempt: u64) -> u64 {
    500u64.saturating_mul(1u64 << attempt.min(4)).min(8000)
}

fn retry_after_delay(resp: &reqwest::blocking::Response, attempt: u64) -> Duration {
    if let Some(secs) = resp
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        return Duration::from_secs(secs.clamp(1, 15));
    }
    Duration::from_millis(backoff_delay_ms(attempt))
}

fn is_retryable_reqwest_err(e: &reqwest::Error) -> bool {
    e.is_timeout() || e.is_connect() || e.is_body() || e.is_request()
}

/// Заголовок Accept-Language відповідно до обраної мови лаунчера (uk | en).
pub fn accept_language_header() -> &'static str {
    if crate::config::load().language == "en" {
        "en-US,en;q=0.9"
    } else {
        "uk-UA,uk;q=0.9,en;q=0.5"
    }
}

pub fn get_json_with_query(url: &str, query: &[(&str, &str)], timeout: Duration) -> Result<Value, String> {
    let mut last = String::new();
    for attempt in 0..3u64 {
        let mut req = client()
            .get(url)
            .header(reqwest::header::ACCEPT_LANGUAGE, accept_language_header())
            .timeout(timeout);
        if !query.is_empty() {
            req = req.query(query);
        }
        match req.send() {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return resp.json::<Value>().map_err(|e| format!("{url}: {e}"));
                }
                let code = status.as_u16();
                last = format!("{url}: HTTP {status}");
                if !is_retryable_http_status(code) || attempt == 2 {
                    return Err(last);
                }
                let wait = retry_after_delay(&resp, attempt);
                thread::sleep(wait);
            }
            Err(e) => {
                let retryable = is_retryable_reqwest_err(&e);
                last = format!("{url}: {e}");
                if !retryable || attempt == 2 {
                    return Err(last);
                }
                thread::sleep(Duration::from_millis(backoff_delay_ms(attempt)));
            }
        }
    }
    Err(last)
}

pub fn get_json(url: &str) -> Result<Value, String> {
    get_json_with_query(url, &[], Duration::from_secs(30))
}

pub fn sha1_file(p: &Path) -> Option<String> {
    let mut f = fs::File::open(p).ok()?;
    let mut h = Sha1::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

enum DlErr {
    Fatal(String),
    Retryable(String, Option<Duration>),
}

fn replace_file_atomic(tmp: &Path, dest: &Path) -> Result<(), String> {
    match fs::rename(tmp, dest) {
        Ok(()) => Ok(()),
        Err(first_err) => {
            if dest.exists() {
                let _ = fs::remove_file(dest);
                fs::rename(tmp, dest).map_err(|e| e.to_string())
            } else {
                Err(first_err.to_string())
            }
        }
    }
}

fn try_download_with_progress(
    url: &str,
    tmp: &Path,
    attempt: u64,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<(), DlErr> {
    use std::io::Write;
    if is_current_cancelled() {
        return Err(DlErr::Fatal(CANCELLED_ERR.into()));
    }
    let mut resp = client().get(url).send().map_err(|e| {
        let msg = format!("{url}: {e}");
        if is_retryable_reqwest_err(&e) {
            DlErr::Retryable(msg, None)
        } else {
            DlErr::Fatal(msg)
        }
    })?;
    let status = resp.status();
    if !status.is_success() {
        let msg = format!("{url}: HTTP {status}");
        if is_retryable_http_status(status.as_u16()) {
            return Err(DlErr::Retryable(msg, Some(retry_after_delay(&resp, attempt))));
        }
        return Err(DlErr::Fatal(msg));
    }
    let total = resp.content_length().unwrap_or(0);
    let mut f = fs::File::create(tmp).map_err(|e| DlErr::Fatal(format!("{}: {e}", tmp.display())))?;
    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    on_progress(0, total);
    loop {
        if is_current_cancelled() {
            drop(f);
            let _ = fs::remove_file(tmp);
            return Err(DlErr::Fatal(CANCELLED_ERR.into()));
        }
        let n = resp.read(&mut buf).map_err(|e| DlErr::Retryable(format!("{url}: {e}"), None))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n])
            .map_err(|e| DlErr::Fatal(format!("{}: {e}", tmp.display())))?;
        downloaded += n as u64;
        on_progress(downloaded, total);
    }
    f.flush().map_err(|e| DlErr::Fatal(format!("{}: {e}", tmp.display())))?;
    Ok(())
}

/// Качає у `<dest>.part`, перевіряє SHA-1 (якщо задано), потім атомарно перейменовує. До 3 спроб з backoff.
/// Повертає байти через `on_progress(downloaded, total)` (`total == 0`, якщо Content-Length відсутній).
pub fn download_with_progress(
    url: &str,
    dest: &Path,
    sha1: Option<&str>,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    let tmp = dest.with_file_name(name);
    let mut last = String::new();
    for attempt in 0..3u64 {
        match try_download_with_progress(url, &tmp, attempt, on_progress) {
            Ok(()) => {
                let ok = match sha1 {
                    Some(want) if !want.is_empty() => sha1_file(&tmp)
                        .map(|h| h.eq_ignore_ascii_case(want))
                        .unwrap_or(false),
                    _ => true,
                };
                if ok {
                    return replace_file_atomic(&tmp, dest);
                }
                last = format!("Не збігається SHA-1: {url}");
                let _ = fs::remove_file(&tmp);
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(backoff_delay_ms(attempt)));
                }
            }
            Err(DlErr::Fatal(e)) => {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            Err(DlErr::Retryable(e, delay)) => {
                last = e;
                let _ = fs::remove_file(&tmp);
                if attempt < 2 {
                    thread::sleep(delay.unwrap_or_else(|| Duration::from_millis(backoff_delay_ms(attempt))));
                }
            }
        }
    }
    Err(last)
}

/// Качає у `<dest>.part`, перевіряє SHA-1 (якщо задано), потім атомарно перейменовує. До 3 спроб з backoff.
pub fn download(url: &str, dest: &Path, sha1: Option<&str>) -> Result<(), String> {
    download_with_progress(url, dest, sha1, &mut |_, _| {})
}

struct Job {
    url: String,
    dest: PathBuf,
    sha1: Option<String>,
}

/// Швидка перевірка наявності мережі (<800 мс) для Instant Offline Mode:
/// уникає 15–30 с HTTP-таймаутів, коли інтернет відсутній.
pub fn is_online_fast() -> bool {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
    let targets = [
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 443),
    ];
    let timeout = Duration::from_millis(750);
    for addr in targets {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

/// Паралельне завантаження (8 потоків). Повертає список помилок.
/// `strict` — зупинитись на першій помилці.
/// Включає Instant Offline Mode (миттєвий пропуск без мережі) та circuit-breaker після 3 підряд збоїв.
fn run_jobs(jobs: Vec<Job>, label: &str, from: u32, to: u32, strict: bool, prog: Prog) -> Vec<String> {
    let total = jobs.len();
    if total == 0 {
        return Vec::new();
    }
    if !is_online_fast() {
        return vec![format!("{label}: офлайн-режим — пропущено {total} мережевих файлів")];
    }
    let queue = Mutex::new(jobs.into_iter());
    let done = AtomicUsize::new(0);
    let consecutive_err = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
    thread::scope(|sc| {
        for _ in 0..8.min(total) {
            sc.spawn(|| loop {
                if strict && !errors.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                    break;
                }
                if consecutive_err.load(Ordering::Relaxed) >= 3 {
                    break;
                }
                let job = match queue.lock().unwrap_or_else(|e| e.into_inner()).next() {
                    Some(j) => j,
                    None => break,
                };
                if let Err(e) = download(&job.url, &job.dest, job.sha1.as_deref()) {
                    consecutive_err.fetch_add(1, Ordering::Relaxed);
                    errors.lock().unwrap_or_else(|e| e.into_inner()).push(e);
                } else {
                    consecutive_err.store(0, Ordering::Relaxed);
                }
                let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                let pct = from + ((to - from) as usize * n / total) as u32;
                prog(pct, &format!("{label}: {n}/{total}"));
            });
        }
    });
    errors.into_inner().unwrap_or_else(|e| e.into_inner())
}

// ---------- маніфест Mojang ----------

pub fn mc_release_versions() -> Result<Vec<String>, String> {
    let m = get_json(MANIFEST_URL)?;
    Ok(m["versions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|v| v["type"].as_str() == Some("release"))
                .filter_map(|v| v["id"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default())
}

/// Якщо versions/<id>/<id>.json немає — бере його з маніфесту Mojang (для vanilla-ідентифікаторів).
pub fn ensure_vanilla_json(root: &Path, id: &str) -> Result<(), String> {
    let p = versions::version_json(root, id);
    if p.exists() {
        return Ok(());
    }
    let m = get_json(MANIFEST_URL)?;
    let entry = m["versions"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["id"].as_str() == Some(id)))
        .ok_or_else(|| format!("Версії {id} немає в маніфесті Mojang"))?;
    let url = entry["url"].as_str().ok_or("У маніфесті немає url версії")?;
    download(url, &p, entry["sha1"].as_str())
}

// ---------- клієнтський jar ----------

pub fn ensure_client(root: &Path, v: &Value, id: &str, prog: Prog) -> Result<(), String> {
    if versions::version_jar(root, id).exists() {
        return Ok(());
    }
    let jid = versions::client_jar_id(v, id);
    let jar = versions::version_jar(root, &jid);
    if jar.exists() {
        return Ok(());
    }
    let c = &v["downloads"]["client"];
    let url = c["url"]
        .as_str()
        .ok_or_else(|| format!("Немає versions/{jid}/{jid}.jar і в json немає downloads.client"))?;
    prog(8, "Завантажую клієнт Minecraft");
    download(url, &jar, c["sha1"].as_str())
}

// ---------- бібліотеки ----------

fn lib_url(lib: &Value, rel: &str) -> Option<String> {
    let art = &lib["downloads"]["artifact"];
    if art.is_object() {
        // Порожній url — файл генерує інсталятор Forge, качати нічого
        return art["url"].as_str().filter(|u| !u.is_empty()).map(String::from);
    }
    let base = lib["url"].as_str().unwrap_or(LIBRARIES_URL);
    let sep = if base.ends_with('/') { "" } else { "/" };
    Some(format!("{base}{sep}{rel}"))
}

const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TOTAL_EXTRACT_BYTES: u64 = 1024 * 1024 * 1024;

fn extract_natives(jar: &Path, dest: &Path, exclude: &[String]) -> Result<(), String> {
    let f = fs::File::open(jar).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("{}: {e}", jar.display()))?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut total_written: u64 = 0;
    for i in 0..zip.len() {
        let e = zip.by_index(i).map_err(|e| e.to_string())?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().to_string();
        if name.starts_with("META-INF") || exclude.iter().any(|x| name.starts_with(x.as_str())) {
            continue;
        }
        let Some(file) = Path::new(&name).file_name() else { continue };
        let out = dest.join(file);
        if out.exists() {
            continue;
        }
        let mut o = fs::File::create(&out).map_err(|e| e.to_string())?;
        let n = std::io::copy(&mut e.take(MAX_ENTRY_BYTES), &mut o).map_err(|e| e.to_string())?;
        total_written = total_written.saturating_add(n);
        if total_written > MAX_TOTAL_EXTRACT_BYTES {
            let _ = fs::remove_file(&out);
            return Err("Перевищено ліміт розпакування архіву".into());
        }
    }
    Ok(())
}

/// Докачує відсутні бібліотеки та розпаковує natives старого формату (classifiers).
/// Повертає список бібліотек, які не вдалось завантажити (не критично до самого запуску).
pub fn ensure_libraries(
    root: &Path,
    v: &Value,
    features: &HashMap<&str, bool>,
    natives: &Path,
    prog: Prog,
) -> Vec<String> {
    let libs_dir = root.join("libraries");
    let mut jobs: Vec<Job> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut native_jars: Vec<(PathBuf, Vec<String>)> = Vec::new();

    for lib in v["libraries"].as_array().into_iter().flatten() {
        if !versions::rules_ok(lib.get("rules"), features) {
            continue;
        }
        let legacy_natives = lib.get("natives").is_some() && !lib["downloads"]["artifact"].is_object();
        if !legacy_natives {
            if let Some(rel) = versions::lib_path(lib) {
                let dest = libs_dir.join(&rel);
                if !dest.exists() && seen.insert(rel.clone()) {
                    if let Some(url) = lib_url(lib, &rel) {
                        jobs.push(Job {
                            url,
                            dest,
                            sha1: lib["downloads"]["artifact"]["sha1"].as_str().map(String::from),
                        });
                    }
                }
            }
        }
        if let Some(cls) = lib["natives"]["windows"].as_str() {
            let cls = cls.replace("${arch}", "64");
            let a = &lib["downloads"]["classifiers"][cls.as_str()];
            if let (Some(path), Some(url)) = (a["path"].as_str(), a["url"].as_str()) {
                let dest = libs_dir.join(path);
                if !dest.exists() && seen.insert(path.to_string()) {
                    jobs.push(Job {
                        url: url.to_string(),
                        dest: dest.clone(),
                        sha1: a["sha1"].as_str().map(String::from),
                    });
                }
                let exclude = lib["extract"]["exclude"]
                    .as_array()
                    .map(|x| x.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                native_jars.push((dest, exclude));
            }
        }
    }

    let mut failed = run_jobs(jobs, "Бібліотеки", 10, 55, false, prog);
    for (jar, exclude) in native_jars {
        if jar.exists() {
            if let Err(e) = extract_natives(&jar, natives, &exclude) {
                failed.push(e);
            }
        }
    }
    failed
}

// ---------- assets ----------

pub struct AssetsReport {
    pub index_id: String,
    pub failed: usize,
}

/// Перевіряє assets/indexes/<id>.json та assets/objects/ (наявність + розмір), докачує відсутнє.
/// Для legacy-індексів (`virtual` / `map_to_resources`) розкладає файли за іменами.
pub fn ensure_assets(root: &Path, game_dir: &Path, v: &Value, prog: Prog) -> Result<AssetsReport, String> {
    let id = v["assetIndex"]["id"]
        .as_str()
        .or_else(|| v["assets"].as_str())
        .unwrap_or("legacy")
        .to_string();
    let assets = root.join("assets");
    let idx_path = assets.join("indexes").join(format!("{id}.json"));
    if !idx_path.exists() {
        if !is_online_fast() {
            return Ok(AssetsReport { index_id: id, failed: 0 });
        }
        let url = v["assetIndex"]["url"]
            .as_str()
            .ok_or_else(|| format!("Немає assets/indexes/{id}.json і assetIndex.url у version.json"))?;
        prog(56, "Завантажую індекс assets");
        download(url, &idx_path, v["assetIndex"]["sha1"].as_str())?;
    }
    let idx = versions::read_json(&idx_path).ok_or_else(|| format!("Пошкоджений assets/indexes/{id}.json"))?;
    let objects = idx["objects"].as_object().cloned().unwrap_or_default();

    let is_valid_hash = |h: &str| h.len() >= 2 && h.chars().all(|c| c.is_ascii_hexdigit());
    let mut jobs: Vec<Job> = Vec::new();
    for obj in objects.values() {
        let (Some(hash), Some(size)) = (obj["hash"].as_str(), obj["size"].as_u64()) else { continue };
        if !is_valid_hash(hash) {
            continue;
        }
        let dest = assets.join("objects").join(&hash[..2]).join(hash);
        let ok = fs::metadata(&dest).map(|m| m.len() == size).unwrap_or(false);
        if !ok {
            jobs.push(Job {
                url: format!("{RESOURCES_URL}/{}/{hash}", &hash[..2]),
                dest,
                sha1: Some(hash.to_string()),
            });
        }
    }
    let failed = run_jobs(jobs, "Assets", 58, 78, false, prog).len();

    let virt = idx["virtual"].as_bool() == Some(true);
    let map = idx["map_to_resources"].as_bool() == Some(true);
    if virt || map {
        for (name, obj) in &objects {
            let Some(hash) = obj["hash"].as_str().filter(|h| is_valid_hash(h)) else { continue };
            let src = assets.join("objects").join(&hash[..2]).join(hash);
            let dst = if virt {
                assets.join("virtual").join(&id).join(name)
            } else {
                game_dir.join("resources").join(name)
            };
            if src.exists() && !dst.exists() {
                if let Some(p) = dst.parent() {
                    let _ = fs::create_dir_all(p);
                }
                let _ = fs::copy(&src, &dst);
            }
        }
    }
    Ok(AssetsReport { index_id: id, failed })
}

// ---------- Java ----------

pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    let mut total_written: u64 = 0;
    for i in 0..zip.len() {
        let e = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = e.enclosed_name() else { continue };
        let out = dest.join(rel);
        if e.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = out.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut o = fs::File::create(&out).map_err(|e| e.to_string())?;
            let n = std::io::copy(&mut e.take(MAX_ENTRY_BYTES), &mut o).map_err(|e| e.to_string())?;
            total_written = total_written.saturating_add(n);
            if total_written > MAX_TOTAL_EXTRACT_BYTES {
                let _ = fs::remove_file(&out);
                return Err("Перевищено ліміт розпакування архіву".into());
            }
        }
    }
    Ok(())
}

/// Знаходить або завантажує JRE потрібної мажорної версії (Eclipse Temurin) у `<root>/runtimes/java-<N>/`.
/// Використовує спільні хелпери `java::managed_java_dir` і `java::find_java_exe`.
pub fn ensure_java(root: &Path, major: u32, prog: Prog) -> Result<PathBuf, String> {
    ensure_java_force(root, major, false, prog)
}

/// Як `ensure_java`, але при `force = true` примусово перевстановлює managed Java `<major>`.
pub fn ensure_java_force(root: &Path, major: u32, force: bool, prog: Prog) -> Result<PathBuf, String> {
    let dir = crate::java::managed_java_dir(root, major);
    if force {
        let _ = fs::remove_dir_all(&dir);
    } else if let Some(p) = crate::java::find_java_exe(&dir) {
        if crate::java::probe(&p).is_some() {
            return Ok(p);
        }
        // Пошкоджена або неповна інсталяція — чистимо перед перекачуванням
        let _ = fs::remove_dir_all(&dir);
    }
    let url = format!("https://api.adoptium.net/v3/binary/latest/{major}/ga/windows/x64/jre/hotspot/normal/eclipse");
    let zip = crate::java::managed_runtimes_dir(root).join(format!("java-{major}.zip"));
    prog(4, &format!("Завантажую Java {major} (Temurin)…"));
    if let Err(e) = download(&url, &zip, None) {
        let _ = fs::remove_file(&zip);
        return Err(e);
    }
    prog(7, &format!("Розпаковую Java {major}"));
    if let Err(e) = extract_zip(&zip, &dir) {
        let _ = fs::remove_file(&zip);
        let _ = fs::remove_dir_all(&dir);
        return Err(format!("Не вдалося розпакувати Java {major}: {e}"));
    }
    let _ = fs::remove_file(&zip);
    let Some(exe) = crate::java::find_java_exe(&dir) else {
        let _ = fs::remove_dir_all(&dir);
        return Err(format!("Після розпакування не знайдено bin/java.exe у {}", dir.display()));
    };
    if crate::java::probe(&exe).is_none() {
        let _ = fs::remove_dir_all(&dir);
        return Err(format!("Розпакована Java {major} пошкоджена або не запускається: {}", exe.display()));
    }
    Ok(exe)
}

// ---------- authlib-injector ----------

const AUTHLIB_LATEST: &str = "https://authlib-injector.yushi.moe/artifact/latest.json";
const AUTHLIB_GITHUB_LATEST: &str = "https://api.github.com/repos/yushijinhun/authlib-injector/releases/latest";

/// Перевіряє цілісність JAR-файлу (мінімальний розмір + валідний ZIP-архів із `META-INF/MANIFEST.MF`),
/// щоб недокачаний чи пошкоджений файл не ламав усі наступні запуски гри.
pub fn is_valid_jar(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() < 50_000 {
        return false;
    }
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return false;
    };
    let ok = archive.by_name("META-INF/MANIFEST.MF").is_ok();
    ok
}

/// Гарантує наявність `authlib-injector.jar` у `%APPDATA%\Voxeler\runtime\authlib-injector.jar`
/// (для авторизації Ely.by). Завантажує з GitHub releases `yushijinhun/authlib-injector`
/// із фолбеком на `authlib-injector.yushi.moe`, перевіряє цілісність ZIP/JAR.
pub fn ensure_runtime_authlib_injector(root: &Path, prog: Prog) -> Result<PathBuf, String> {
    let runtime_dir = crate::config::voxeler_dir().join("runtime");
    let dest = runtime_dir.join("authlib-injector.jar");
    if dest.exists() {
        if is_valid_jar(&dest) {
            return Ok(dest);
        }
        // Пошкоджений або недокачаний файл — прибираємо перед повторним завантаженням
        let _ = fs::remove_file(&dest);
    }
    // Якщо в <root>/authlib-injector/ вже є валідний кешований jar — перевикористовуємо його (працює й офлайн!)
    if let Some(cached) = find_cached_authlib_injector(root) {
        if fs::create_dir_all(&runtime_dir).is_ok() && fs::copy(&cached, &dest).is_ok() && is_valid_jar(&dest) {
            return Ok(dest);
        }
    }
    if !is_online_fast() {
        return Err("офлайн-режим (authlib-injector.jar ще не кешовано)".into());
    }
    fs::create_dir_all(&runtime_dir).map_err(|e| e.to_string())?;
    prog(88, "Завантажую authlib-injector (Ely.by)…");

    // 1. Спроба через GitHub Releases API (yushijinhun/authlib-injector)
    if let Ok(rel) = get_json(AUTHLIB_GITHUB_LATEST) {
        if let Some(url) = rel["assets"]
            .as_array()
            .and_then(|arr| {
                arr.iter().find(|a| {
                    a["name"]
                        .as_str()
                        .map(|n| n.ends_with(".jar") && n.starts_with("authlib-injector"))
                        .unwrap_or(false)
                })
            })
            .and_then(|a| a["browser_download_url"].as_str())
        {
            if download(url, &dest, None).is_ok() {
                if is_valid_jar(&dest) {
                    return Ok(dest);
                }
                let _ = fs::remove_file(&dest);
            }
        }
    }

    // 2. Фолбек на офіційне дзеркало authlib-injector.yushi.moe
    let info = get_json(AUTHLIB_LATEST)?;
    let url = info["url"].as_str().ok_or("authlib-injector: у latest.json немає url")?;
    let sha256 = info["checksums"]["sha256"].as_str().unwrap_or("").to_string();
    download(url, &dest, None)?;
    if !sha256.is_empty() {
        let bytes = fs::read(&dest).map_err(|e| e.to_string())?;
        let mut h = sha2::Sha256::new();
        sha2::Digest::update(&mut h, &bytes);
        let got = format!("{:x}", sha2::Digest::finalize(h));
        if got != sha256 {
            let _ = fs::remove_file(&dest);
            return Err(format!("authlib-injector: SHA-256 не збігся ({got} != {sha256})"));
        }
    }
    if !is_valid_jar(&dest) {
        let _ = fs::remove_file(&dest);
        return Err("authlib-injector: завантажений файл пошкоджено".into());
    }
    Ok(dest)
}

/// Повертає локально кешований валідний authlib-injector без жодного мережевого запиту.
pub fn find_cached_authlib_injector(root: &Path) -> Option<PathBuf> {
    let dir = root.join("authlib-injector");
    let rd = fs::read_dir(&dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().map(|x| x == "jar").unwrap_or(false) && is_valid_jar(&p) {
            return Some(p);
        }
    }
    None
}

/// Знаходить або завантажує authlib-injector у `<root>/authlib-injector/`.
/// Це офіційний javaagent (yushijinhun/authlib-injector), який переписує запити
/// Mojang sessionserver на локальний Yggdrasil-сервер скінів (skinsrv).
/// Кеш перевіряється лише наявністю jar у теці (суму перевірено при першому скачуванні).
pub fn ensure_authlib_injector(root: &Path, prog: Prog) -> Result<PathBuf, String> {
    if let Some(cached) = find_cached_authlib_injector(root) {
        return Ok(cached);
    }
    if !is_online_fast() {
        return Err("офлайн-режим (authlib-injector ще не кешовано)".into());
    }
    let dir = root.join("authlib-injector");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    prog(88, "Завантажую authlib-injector (скін у грі)…");

    let mut errors: Vec<String> = Vec::new();

    // 1. Спроба через GitHub Releases API (yushijinhun/authlib-injector)
    match get_json(AUTHLIB_GITHUB_LATEST) {
        Ok(rel) => {
            if let Some(asset) = rel["assets"].as_array().and_then(|arr| {
                arr.iter().find(|a| {
                    a["name"]
                        .as_str()
                        .map(|n| n.ends_with(".jar") && n.starts_with("authlib-injector"))
                        .unwrap_or(false)
                })
            }) {
                let name = asset["name"].as_str().unwrap_or("authlib-injector-latest.jar");
                let safe_name: String = name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
                    .collect();
                if let Some(url) = asset["browser_download_url"].as_str() {
                    let dest = dir.join(safe_name);
                    match download(url, &dest, None) {
                        Ok(()) if is_valid_jar(&dest) => return Ok(dest),
                        Ok(()) => {
                            let _ = fs::remove_file(&dest);
                            errors.push("github: завантажений jar пошкоджено".into());
                        }
                        Err(e) => {
                            let _ = fs::remove_file(&dest);
                            errors.push(format!("github: {e}"));
                        }
                    }
                }
            } else {
                errors.push("github: у релізі не знайдено authlib-injector*.jar".into());
            }
        }
        Err(e) => errors.push(format!("github api: {e}")),
    }

    // 2. Фолбек на офіційне дзеркало authlib-injector.yushi.moe
    match get_json(AUTHLIB_LATEST) {
        Ok(info) => {
            let url = info["download_url"]
                .as_str()
                .or_else(|| info["url"].as_str())
                .ok_or_else(|| "authlib-injector: у latest.json немає url".to_string());
            match url {
                Ok(url) => {
                    let sha256 = info["checksums"]["sha256"].as_str().unwrap_or("").to_string();
                    let version = info["version"].as_str().unwrap_or("").trim();
                    let safe_version: String = version
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
                        .collect();
                    let dest = dir.join(format!(
                        "authlib-injector-{}.jar",
                        if safe_version.is_empty() { "latest" } else { &safe_version }
                    ));
                    match download(url, &dest, None) {
                        Ok(()) => {
                            if !sha256.is_empty() {
                                let bytes = fs::read(&dest).map_err(|e| e.to_string())?;
                                let mut h = sha2::Sha256::new();
                                sha2::Digest::update(&mut h, &bytes);
                                let got = format!("{:x}", sha2::Digest::finalize(h));
                                if got != sha256 {
                                    let _ = fs::remove_file(&dest);
                                    return Err(format!("authlib-injector: SHA-256 не збігся ({got} != {sha256})"));
                                }
                            }
                            if is_valid_jar(&dest) {
                                return Ok(dest);
                            }
                            let _ = fs::remove_file(&dest);
                            errors.push("yushi.moe: завантажений jar пошкоджено".into());
                        }
                        Err(e) => {
                            let _ = fs::remove_file(&dest);
                            errors.push(format!("yushi.moe download: {e}"));
                        }
                    }
                }
                Err(e) => errors.push(e),
            }
        }
        Err(e) => errors.push(format!("yushi.moe api: {e}")),
    }

    Err(format!("authlib-injector: {}", errors.join(" | ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_file_known_vector() {
        let d = std::env::temp_dir().join(format!("voxel-sha1-{}.tmp", std::process::id()));
        fs::write(&d, b"hello").unwrap();
        // відомий SHA-1 рядка "hello"
        assert_eq!(sha1_file(&d).as_deref(), Some("aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d"));
        fs::write(&d, b"").unwrap();
        // SHA-1 порожнього файлу
        assert_eq!(sha1_file(&d).as_deref(), Some("da39a3ee5e6b4b0d3255bfef95601890afd80709"));
        let _ = fs::remove_file(&d);
    }

    #[test]
    fn sha1_file_missing_is_none() {
        assert_eq!(sha1_file(Path::new("C:\\no-such-voxel-file.bin")), None);
    }

    #[test]
    fn is_valid_jar_rejects_corrupted_and_small_files() {
        let d = std::env::temp_dir().join(format!("voxel-jar-test-{}.jar", std::process::id()));
        // Too small / HTML error page
        fs::write(&d, b"<html>502 Bad Gateway</html>").unwrap();
        assert!(!is_valid_jar(&d));
        // Large garbage (not a valid ZIP)
        fs::write(&d, vec![b'X'; 60_000]).unwrap();
        assert!(!is_valid_jar(&d));
        let _ = fs::remove_file(&d);
    }

    #[test]
    fn calc_percent_clamps_and_handles_zero_total() {
        assert_eq!(calc_percent(0, 0), 0);
        assert_eq!(calc_percent(50, 0), 0);
        assert_eq!(calc_percent(0, 200), 0);
        assert_eq!(calc_percent(50, 200), 25);
        assert_eq!(calc_percent(200, 200), 100);
        assert_eq!(calc_percent(500, 200), 100);
    }

    #[test]
    fn retry_helpers_classify_statuses_and_backoff() {
        assert!(is_retryable_http_status(408));
        assert!(is_retryable_http_status(429));
        assert!(is_retryable_http_status(500));
        assert!(is_retryable_http_status(502));
        assert!(is_retryable_http_status(503));
        assert!(!is_retryable_http_status(400));
        assert!(!is_retryable_http_status(403));
        assert!(!is_retryable_http_status(404));
        assert_eq!(backoff_delay_ms(0), 500);
        assert_eq!(backoff_delay_ms(1), 1000);
        assert_eq!(backoff_delay_ms(2), 2000);
        assert_eq!(backoff_delay_ms(10), 8000);
    }

    #[test]
    fn progress_throttle_limits_spam_and_allows_terminal() {
        let mut th = ProgressThrottle::new(Duration::from_millis(120));
        assert!(th.should_emit("downloading", 0));
        assert!(!th.should_emit("downloading", 10));
        assert!(th.should_emit("done", 100));
        assert!(th.should_emit("error", 50));
        assert!(th.should_emit("cancelled", 25));
    }

    #[test]
    fn cancel_guard_cancels_active_download_and_cleans_part() {
        let dir = std::env::temp_dir().join(format!("voxel-cancel-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dest = dir.join("mod.jar");
        {
            let guard = CancelGuard::register("test-cancel-id");
            assert!(!guard.is_cancelled());
            assert!(cancel_download("test-cancel-id"));
            assert!(guard.is_cancelled());
            assert!(is_current_cancelled());
            let err = download_with_progress("http://127.0.0.1:9/file.jar", &dest, None, &mut |_, _| {})
                .unwrap_err();
            assert_eq!(err, CANCELLED_ERR);
            assert!(!dest.with_file_name("mod.jar.part").exists());
        }
        // після drop guard реєстр очищено
        assert!(!is_current_cancelled());
        assert!(!cancel_download("test-cancel-id"));
        let _ = fs::remove_dir_all(&dir);
    }
}
