//! Локальний Minecraft-сервер на ПК користувача:
//! створення в 1 клік (Vanilla/Paper/Purpur/Fabric/Forge), повний життєвий цикл
//! процесу (start/stop через `stop` у stdin/restart), жива консоль, редактор
//! `server.properties`, моди/плагіни та моніторинг RAM/CPU.

use crate::config::{self, McServer};
use crate::downloader;
use crate::java;
use crate::modrinth;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const PAPER_FILL_API: &str = "https://fill.papermc.io/v3";
const FILL_USER_AGENT: &str = "VoxelLauncher/0.1.9";
const PURPUR_API: &str = "https://api.purpurmc.org/v2";
const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
const MOJANG_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FORGE_PROMOS: &str = "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const MAX_LOG_LINES: usize = 500;

// ------------------------------------------------------------------ стани

/// Запущений процес сервера: керований stdin для консольних команд.
pub struct ServerProc {
    pub child: Child,
    pub stdin: ChildStdin,
    pub pid: u32,
}

#[derive(Serialize, Clone)]
pub struct BufferedLog {
    pub line: String,
    pub stream: &'static str,
}

/// Глобальний стан усіх запущених серверів (+ кеш sysinfo для RAM/CPU + буфер логів).
pub struct ServerState {
    pub procs: Mutex<HashMap<String, ServerProc>>,
    pub starting: Mutex<HashSet<String>>,
    pub logs: Mutex<HashMap<String, VecDeque<BufferedLog>>>,
    pub sys: Mutex<sysinfo::System>,
}

impl Default for ServerState {
    fn default() -> Self {
        Self {
            procs: Mutex::new(HashMap::new()),
            starting: Mutex::new(HashSet::new()),
            logs: Mutex::new(HashMap::new()),
            sys: Mutex::new(sysinfo::System::new()),
        }
    }
}

#[derive(Serialize, Clone)]
struct ServerLog {
    id: String,
    line: String,
    stream: &'static str,
}

#[derive(Serialize, Clone)]
struct ServerStatusEvt {
    id: String,
    /// offline | starting | online
    status: &'static str,
}

fn emit_status(app: &AppHandle, id: &str, status: &'static str) {
    let _ = app.emit("server-status", ServerStatusEvt { id: id.to_string(), status });
}

// ------------------------------------------------------------------ теки

pub fn servers_dir(root: &Path) -> PathBuf {
    root.join("servers")
}

pub fn server_dir(root: &Path, id: &str) -> PathBuf {
    servers_dir(root).join(id)
}

/// Тека модів/плагінів за ядром: mods/ (Fabric/Forge) або plugins/ (Paper/Purpur).
pub fn files_dir(core: &str, dir: &Path) -> PathBuf {
    dir.join(match core {
        "paper" | "purpur" => "plugins",
        _ => "mods",
    })
}

// ------------------------------------------------------------------ конфігурація

fn slug(s: &str) -> String {
    let t: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let t = t.trim_matches('-').to_string();
    // кирилиця/емодзі дають порожній slug — фолбек
    if t.is_empty() {
        "server".into()
    } else {
        t
    }
}

fn unique_slug(cfg: &config::Config, name: &str) -> String {
    let base = slug(name);
    let mut candidate = base.clone();
    let mut n = 2;
    while cfg.servers.iter().any(|s| s.id == candidate)
        || server_dir(Path::new(&cfg.root_dir), &candidate).exists()
    {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

/// Вміст eula.txt, який приймає EULA автоматично.
pub fn eula_text() -> String {
    "# Приймаю Minecraft EULA: https://aka.ms/MinecraftEULA\n# Створено Voxel Launcher\neula=true\n".into()
}

/// Базовий server.properties для нового сервера (піратський лаунчер → online-mode=false).
pub fn default_properties(name: &str, port: u16) -> String {
    format!(
        "#Minecraft server properties\n#Створено Voxel Launcher\n\
         motd=Вітаю на сервері {name}!\n\
         server-port={port}\n\
         online-mode=false\n\
         gamemode=survival\n\
         difficulty=normal\n\
         max-players=20\n\
         pvp=true\n\
         white-list=false\n\
         allow-flight=false\n\
         view-distance=10\n\
         spawn-protection=16\n\
         level-seed=\n"
    )
}

/// Парсинг key=value рядків server.properties (без коментарів).
pub fn parse_properties(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') || !t.contains('=') {
                return None;
            }
            t.split_once('=').map(|(k, v)| (k.trim().to_string(), v.to_string()))
        })
        .collect()
}

pub fn properties_get(dir: &Path) -> Vec<(String, String)> {
    fs::read_to_string(dir.join("server.properties"))
        .map(|t| parse_properties(&t))
        .unwrap_or_default()
}

/// Оновлює значення ключів, зберігаючи порядок рядків і коментарі; нові ключі дописує в кінець.
pub fn properties_set(dir: &Path, updates: &[(String, String)]) -> Result<(), String> {
    let path = dir.join("server.properties");
    let text = fs::read_to_string(&path).unwrap_or_else(|_| default_properties("Server", 25565));
    let mut remaining: Vec<(String, String)> = updates.to_vec();
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || !t.contains('=') {
            out.push(line.to_string());
            continue;
        }
        let key = t.split('=').next().unwrap_or("").trim().to_string();
        if let Some(pos) = remaining.iter().position(|(k, _)| *k == key) {
            let (_, v) = remaining.remove(pos);
            out.push(format!("{key}={v}"));
        } else {
            out.push(line.to_string());
        }
    }
    for (k, v) in &remaining {
        out.push(format!("{k}={v}"));
    }
    let mut final_text = out.join("\n");
    if !final_text.ends_with('\n') {
        final_text.push('\n');
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fs::write(path, final_text).map_err(|e| e.to_string())
}

/// Аргументи пам'яті Java: стабільний -Xms = -Xmx = виділений RAM.
pub fn memory_args(ram_mb: u32) -> Vec<String> {
    let ram = ram_mb.max(512);
    vec![format!("-Xms{ram}M"), format!("-Xmx{ram}M")]
}

/// Потрібний мажор Java для версії MC: 26.x+ → 25, 1.20.5+ → 21, 1.18+ → 17, 1.17 → 16, ≤1.16 → 8.
pub fn java_major_for_mc(mc: &str) -> u32 {
    let nums: Vec<u32> = mc
        .split('.')
        .filter_map(|p| p.split('-').next().unwrap_or("").trim().parse().ok())
        .collect();
    if let Some(&first) = nums.first() {
        if first >= 26 {
            return 25;
        }
    }
    if nums.len() < 2 || nums[0] != 1 {
        return 21;
    }
    let minor = nums[1];
    let patch = *nums.get(2).unwrap_or(&0);
    if minor > 20 || (minor == 20 && patch >= 5) {
        21
    } else if minor >= 18 {
        17
    } else if minor == 17 {
        16
    } else {
        8
    }
}

/// Пошук Java потрібної версії: система → runtimes лаунчера → ручний шлях (якщо сумісний) → автозавантаження.
pub fn resolve_java(root: &Path, major: u32) -> Result<String, String> {
    let list = java::detect_all(root);
    if let Some(j) = java::pick(&list, Some(major)) {
        return Ok(j.path.clone());
    }
    let cfg = config::load();
    if !cfg.java_path.trim().is_empty() {
        let p = cfg.java_path.trim().to_string();
        if Path::new(&p).exists() {
            let compatible = java::probe(Path::new(&p))
                .map(|j| if major <= 8 { j.major == 8 } else { j.major >= major })
                .unwrap_or(false);
            if compatible {
                return Ok(p);
            }
        }
    }
    // Автоматично завантажуємо потрібну версію Temurin JRE у runtimes/
    if let Ok(downloaded) = downloader::ensure_java(root, major, &|_, _| {}) {
        return Ok(downloaded.to_string_lossy().into_owned());
    }
    Err(format!(
        "Не знайдено сумісну Java {major}+ для сервера — встановіть Java {major} у налаштуваннях"
    ))
}

// ------------------------------------------------------------------ завантаження jar та версій ядер

fn get_json_with_ua(url: &str, ua: &str) -> Result<Value, String> {
    let resp = downloader::client()
        .get(url)
        .timeout(Duration::from_secs(20))
        .header(reqwest::header::USER_AGENT, ua)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .map_err(|e| format!("{url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{url}: HTTP {}", resp.status()));
    }
    resp.json::<Value>().map_err(|e| format!("{url}: {e}"))
}

fn sha256_file(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(format!("{:x}", h.finalize()))
}

fn mc_version_sort_key(v: &str) -> Vec<u32> {
    v.split('.')
        .map(|p| p.split('-').next().unwrap_or("").parse::<u32>().unwrap_or(0))
        .collect()
}

fn sort_versions_desc(versions: &mut Vec<String>) {
    versions.sort_by(|a, b| mc_version_sort_key(b).cmp(&mc_version_sort_key(a)).then_with(|| b.cmp(a)));
    versions.dedup();
}

/// Список підтримуваних релізних версій Minecraft для вибраного ядра (кешується в RAM на час сесії).
pub fn core_versions(core: &str) -> Result<Vec<String>, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(core).cloned() {
        return Ok(hit);
    }

    let mut list: Vec<String> = match core {
        "vanilla" => {
            let m = downloader::get_json(MOJANG_MANIFEST)?;
            m["versions"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter(|v| v["type"].as_str() == Some("release"))
                        .filter_map(|v| v["id"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        }
        "paper" => {
            let v = get_json_with_ua(&format!("{PAPER_FILL_API}/projects/paper"), FILL_USER_AGENT)?;
            let mut out = Vec::new();
            if let Some(obj) = v["versions"].as_object() {
                for arr in obj.values() {
                    if let Some(a) = arr.as_array() {
                        for item in a {
                            if let Some(s) = item.as_str() {
                                out.push(s.to_string());
                            }
                        }
                    }
                }
            } else if let Some(arr) = v["versions"].as_array() {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        out.push(s.to_string());
                    }
                }
            }
            sort_versions_desc(&mut out);
            out
        }
        "purpur" => {
            let v = downloader::get_json(&format!("{PURPUR_API}/purpur"))?;
            let mut out: Vec<String> = v["versions"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            out.reverse();
            out
        }
        "fabric" => {
            let v = downloader::get_json(&format!("{FABRIC_META}/versions/game"))?;
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter(|x| x["stable"].as_bool() == Some(true))
                        .filter_map(|x| x["version"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        }
        "forge" => {
            let v = downloader::get_json(FORGE_PROMOS)?;
            let mut set = HashSet::new();
            if let Some(promos) = v["promos"].as_object() {
                for key in promos.keys() {
                    if let Some(mc) = key.strip_suffix("-recommended").or_else(|| key.strip_suffix("-latest")) {
                        if !mc.is_empty() {
                            set.insert(mc.to_string());
                        }
                    }
                }
            }
            let mut out: Vec<String> = set.into_iter().collect();
            sort_versions_desc(&mut out);
            out
        }
        _ => return Err(format!("Невідоме ядро: {core}")),
    };

    list.retain(|s| !s.trim().is_empty());
    if !list.is_empty() {
        cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(core.to_string(), list.clone());
    }
    Ok(list)
}

fn download_to(url: &str, dest: &Path) -> Result<(), String> {
    downloader::download(url, dest, None)
}

fn vanilla_jar(mc: &str, dir: &Path) -> Result<(), String> {
    let manifest: Value = downloader::get_json(MOJANG_MANIFEST)?;
    let url = manifest["versions"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["id"].as_str() == Some(mc)))
        .and_then(|v| v["url"].as_str())
        .ok_or_else(|| format!("Версію {mc} не знайдено в Mojang"))?;
    let vjson: Value = downloader::get_json(url)?;
    let jar = vjson["downloads"]["server"]["url"]
        .as_str()
        .ok_or("Mojang не надає server.jar для цієї версії")?;
    download_to(jar, &dir.join("server.jar"))
}

fn paper_jar(project: &str, mc: &str, dir: &Path) -> Result<(), String> {
    let url = format!("{PAPER_FILL_API}/projects/{project}/versions/{mc}/builds");
    let v: Value = get_json_with_ua(&url, FILL_USER_AGENT)?;
    let builds = v.as_array().ok_or("PaperMC Fill v3: некоректна відповідь білдів")?;
    let build = builds
        .iter()
        .find(|b| b["channel"].as_str() == Some("STABLE"))
        .or_else(|| builds.first())
        .ok_or("PaperMC: немає білдів для цієї версії")?;
    let dl = &build["downloads"]["server:default"];
    let jar_url = dl["url"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("PaperMC Fill v3: немає URL server:default")?;
    let expected_sha256 = dl["checksums"]["sha256"].as_str().filter(|s| !s.is_empty());
    let dest = dir.join("server.jar");
    download_to(jar_url, &dest)?;
    if let Some(want) = expected_sha256 {
        let got = sha256_file(&dest).unwrap_or_default();
        if !got.eq_ignore_ascii_case(want) {
            let _ = fs::remove_file(&dest);
            return Err(format!("PaperMC: не збігається SHA-256 для {mc}"));
        }
    }
    Ok(())
}

fn purpur_jar(mc: &str, dir: &Path) -> Result<(), String> {
    let v: Value = downloader::get_json(&format!("{PURPUR_API}/purpur/{mc}"))?;
    let build = v["builds"]["latest"]["build"]
        .as_str()
        .or_else(|| {
            v["builds"]["all"]
                .as_array()
                .and_then(|a| a.last())
                .and_then(|b| b.as_str())
        })
        .ok_or("Purpur: немає білдів для цієї версії")?;
    let url = format!("{PURPUR_API}/purpur/{mc}/{build}/download");
    download_to(&url, &dir.join("server.jar"))
}

fn fabric_jar(mc: &str, dir: &Path) -> Result<(), String> {
    let loaders: Value = downloader::get_json(&format!("{FABRIC_META}/versions/loader/{mc}"))?;
    let lv = loaders
        .as_array()
        .and_then(|a| a.first())
        .and_then(|e| e["loader"]["version"].as_str())
        .ok_or("Fabric: немає лоадера для цієї версії")?;
    let inst: Value = downloader::get_json(&format!("{FABRIC_META}/versions/installer"))?;
    let iv = inst
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|i| i["stable"].as_bool() == Some(true))
                .or_else(|| a.first())
        })
        .and_then(|i| i["version"].as_str())
        .ok_or("Fabric: немає інсталятора")?;
    let url = format!("{FABRIC_META}/versions/loader/{mc}/{lv}/{iv}/server/jar");
    download_to(&url, &dir.join("server.jar"))
}

fn forge_jar(mc: &str, dir: &Path, root: &Path) -> Result<(), String> {
    let promo: Value = downloader::get_json(FORGE_PROMOS)?;
    let key_latest = format!("{mc}-latest");
    let key_rec = format!("{mc}-recommended");
    let build = promo["promos"][key_latest.as_str()]
        .as_str()
        .or_else(|| promo["promos"][key_rec.as_str()].as_str())
        .ok_or_else(|| format!("Forge: немає білда для {mc}"))?;
    let url =
        format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{build}/forge-{mc}-{build}-installer.jar");
    let installer = dir.join("forge-installer.jar");
    download_to(&url, &installer)?;
    let major = java_major_for_mc(mc).max(8);
    let java_path = resolve_java(root, major)?;
    let mut cmd = Command::new(&java_path);
    cmd.arg("-jar")
        .arg(&installer)
        .arg("--installServer")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Forge installer: {e}"))?;
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let t_out = out_pipe.map(|o| {
        thread::spawn(move || {
            let mut r = BufReader::new(o);
            let mut buf = Vec::new();
            while matches!(r.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                buf.clear();
            }
        })
    });
    let t_err = err_pipe.map(|e| {
        thread::spawn(move || {
            let mut r = BufReader::new(e);
            let mut buf = Vec::new();
            while matches!(r.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                buf.clear();
            }
        })
    });
    let status = child.wait().map_err(|e| format!("Forge installer: {e}"))?;
    if let Some(t) = t_out {
        let _ = t.join();
    }
    if let Some(t) = t_err {
        let _ = t.join();
    }
    let _ = fs::remove_file(&installer);
    if !status.success() {
        return Err(format!("Forge installer завершився з кодом {:?}", status.code()));
    }
    Ok(())
}

pub fn download_jar(core: &str, mc: &str, dir: &Path, root: &Path) -> Result<(), String> {
    match core {
        "vanilla" => vanilla_jar(mc, dir),
        "paper" => paper_jar("paper", mc, dir),
        "purpur" => purpur_jar(mc, dir),
        "fabric" => fabric_jar(mc, dir),
        "forge" => forge_jar(mc, dir, root),
        _ => Err(format!("Невідоме ядро: {core}")),
    }
}

// ------------------------------------------------------------------ створення

/// Quick Create: тека + jar + eula.txt + server.properties + запис у конфіг.
pub fn create(name: &str, mc_version: &str, core: &str, ram_mb: u32, port: u16) -> Result<McServer, String> {
    let name = name.trim();
    if name.chars().count() < 2 {
        return Err("Назва сервера: мінімум 2 символи".into());
    }
    if !config::valid_core(core) {
        return Err(format!("Невідоме ядро: {core}"));
    }
    if mc_version.trim().is_empty() {
        return Err("Вкажи версію Minecraft".into());
    }
    if port < 1024 {
        return Err("Порт сервера має бути в діапазоні 1024–65535".into());
    }
    let ram = ram_mb.clamp(512, 65536);
    let mut cfg = config::load();
    if cfg.servers.iter().any(|s| s.port == port) {
        return Err(format!("Порт {port} уже використовується іншим локальним сервером"));
    }
    let id = unique_slug(&cfg, name);
    let srv = McServer {
        id: id.clone(),
        name: name.to_string(),
        mc_version: mc_version.trim().to_string(),
        core: core.into(),
        ram_mb: ram,
        port,
    };
    let root = PathBuf::from(&cfg.root_dir);
    let dir = server_dir(&root, &id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    download_jar(core, &srv.mc_version, &dir, &root)?;
    fs::write(dir.join("eula.txt"), eula_text()).map_err(|e| e.to_string())?;
    if !dir.join("server.properties").exists() {
        fs::write(dir.join("server.properties"), default_properties(name, port)).map_err(|e| e.to_string())?;
    }
    if core == "forge" {
        ensure_forge_jvm_args(&dir, ram);
    }
    cfg.servers.push(srv.clone());
    config::save(&cfg)?;
    Ok(srv)
}

/// Видалення сервера: з конфігу й з диска (зупиняє процес і чекає/вбиває дерево перед видаленням).
pub fn remove(app: &AppHandle, state: &ServerState, id: &str) -> Result<(), String> {
    force_stop(state, id, Duration::from_secs(5));
    if let Ok(mut logs) = state.logs.lock() {
        logs.remove(id);
    }
    let mut cfg = config::load();
    let root = PathBuf::from(&cfg.root_dir);
    let dir = server_dir(&root, id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Не вдалося видалити теку сервера: {e}"))?;
    }
    cfg.servers.retain(|s| s.id != id);
    config::save(&cfg)?;
    emit_status(app, id, "offline");
    Ok(())
}

fn ensure_forge_jvm_args(dir: &Path, ram_mb: u32) {
    let path = dir.join("user_jvm_args.txt");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let filtered: Vec<&str> = existing
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.starts_with("-Xms") && !t.starts_with("-Xmx")
        })
        .collect();
    let mut text = filtered.join("\n");
    text.push_str(&format!("\n# Voxel Launcher\n-Xms{ram_mb}M\n-Xmx{ram_mb}M\n"));
    let _ = fs::write(path, text);
}

// ------------------------------------------------------------------ запуск

/// Команда запуску для Forge: прямий виклик java з @win_args.txt (без cmd.exe/pause) → universal.jar.
fn forge_start(dir: &Path, java_path: &str, ram_mb: u32) -> Result<(String, Vec<String>), String> {
    ensure_forge_jvm_args(dir, ram_mb);
    let libraries = dir.join("libraries").join("net").join("minecraftforge").join("forge");
    if let Ok(rd) = fs::read_dir(&libraries) {
        for e in rd.flatten() {
            let win_args = e.path().join("win_args.txt");
            if win_args.exists() {
                let rel = win_args
                    .strip_prefix(dir)
                    .unwrap_or(&win_args)
                    .to_string_lossy()
                    .into_owned();
                return Ok((
                    java_path.to_string(),
                    vec![
                        "@user_jvm_args.txt".into(),
                        format!("@{rel}"),
                        "nogui".into(),
                    ],
                ));
            }
        }
    }
    if dir.join("run.bat").exists() {
        return Ok(("cmd".into(), vec!["/C".into(), "run.bat".into(), "nogui".into()]));
    }
    if dir.join("run.sh").exists() {
        return Ok(("bash".into(), vec!["run.sh".into(), "nogui".into()]));
    }
    let universal = fs::read_dir(dir)
        .ok()
        .and_then(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .find(|p| {
                    let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                    n.contains("forge") && n.contains("universal") && n.ends_with(".jar")
                })
        })
        .ok_or("Forge: не знайдено універсальний jar — встановлення не завершилось")?;
    let mut a = memory_args(ram_mb);
    a.push("-jar".into());
    let fname = universal
        .file_name()
        .ok_or("Forge: некоректне ім'я універсального jar")?
        .to_string_lossy()
        .into_owned();
    a.push(fname);
    a.push("nogui".into());
    Ok((java_path.to_string(), a))
}

fn push_log(app: &AppHandle, state: &ServerState, id: &str, line: String, stream: &'static str) {
    if let Ok(mut logs) = state.logs.lock() {
        let q = logs.entry(id.to_string()).or_insert_with(|| VecDeque::with_capacity(MAX_LOG_LINES));
        if q.len() >= MAX_LOG_LINES {
            q.pop_front();
        }
        q.push_back(BufferedLog { line: line.clone(), stream });
    }
    let _ = app.emit("server-log", ServerLog { id: id.to_string(), line, stream });
}

pub fn buffered_logs(state: &ServerState, id: &str) -> Vec<BufferedLog> {
    state
        .logs
        .lock()
        .ok()
        .and_then(|g| g.get(id).map(|q| q.iter().cloned().collect()))
        .unwrap_or_default()
}

fn pump_server(app: AppHandle, id: String, r: impl Read + Send + 'static, mut file: Option<fs::File>, stream: &'static str) {
    thread::spawn(move || {
        let mut reader = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                    // vanilla/paper/purpur/fabric/forge сигналізують готовність рядком «Done (…)!»
                    if line.contains("Done (") {
                        emit_status(&app, &id, "online");
                    }
                    if let Some(f) = file.as_mut() {
                        let _ = writeln!(f, "{line}");
                    }
                    let state = app.state::<ServerState>();
                    push_log(&app, state.inner(), &id, line, stream);
                }
            }
        }
    });
}

/// Запуск сервера: Java → piped stdin/stdout → watcher статусу.
pub fn start(app: &AppHandle, state: &ServerState, srv: &McServer) -> Result<(), String> {
    {
        let g = state.procs.lock().map_err(|_| "lock")?;
        let mut st = state.starting.lock().map_err(|_| "lock")?;
        if g.contains_key(&srv.id) || !st.insert(srv.id.clone()) {
            return Err("Сервер уже запущено".into());
        }
    }
    struct StartingGuard<'a>(&'a ServerState, String);
    impl<'a> Drop for StartingGuard<'a> {
        fn drop(&mut self) {
            if let Ok(mut st) = self.0.starting.lock() {
                st.remove(&self.1);
            }
        }
    }
    let _guard = StartingGuard(state, srv.id.clone());
    let cfg = config::load();
    let root = PathBuf::from(&cfg.root_dir);
    let dir = server_dir(&root, &srv.id);
    if !dir.exists() {
        return Err("Теку сервера не знайдено — створи сервер заново".into());
    }
    let _ = fs::create_dir_all(dir.join("logs"));
    let major = java_major_for_mc(&srv.mc_version);
    let java_path = resolve_java(&root, major)?;

    let (program, args): (String, Vec<String>) = if srv.core == "forge" {
        forge_start(&dir, &java_path, srv.ram_mb)?
    } else {
        let mut a = memory_args(srv.ram_mb);
        a.push("-jar".into());
        a.push("server.jar".into());
        a.push("nogui".into());
        (java_path, a)
    };

    let mut cmd = Command::new(&program);
    cmd.args(&args)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    java::no_window(&mut cmd);

    let mut child = cmd.spawn().map_err(|e| format!("Не вдалося запустити сервер: {e}"))?;
    let stdin = child.stdin.take().ok_or("Немає stdin у процесу")?;
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    emit_status(app, &srv.id, "starting");
    {
        let mut g = state.procs.lock().map_err(|_| "lock")?;
        g.insert(srv.id.clone(), ServerProc { child, stdin, pid });
    }

    let log_path = dir.join("logs").join("launcher-console.log");
    let file_out = fs::OpenOptions::new().create(true).append(true).open(&log_path).ok();
    let file_err = fs::OpenOptions::new().create(true).append(true).open(&log_path).ok();
    if let Some(o) = stdout {
        pump_server(app.clone(), srv.id.clone(), o, file_out, "stdout");
    }
    if let Some(e) = stderr {
        pump_server(app.clone(), srv.id.clone(), e, file_err, "stderr");
    }

    // watcher: процес завершився → прибрати зі стану та перевести статус в offline
    let app2 = app.clone();
    let id2 = srv.id.clone();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(700));
        let state = app2.state::<ServerState>();
        let mut g = match state.procs.lock() {
            Ok(g) => g,
            Err(_) => break,
        };
        let (done, code) = match g.get_mut(&id2) {
            Some(p) => match p.child.try_wait() {
                Ok(Some(st)) => (true, st.code()),
                Ok(None) => (false, None),
                Err(_) => (true, None),
            },
            None => (true, None),
        };
        if done {
            g.remove(&id2);
            drop(g);
            emit_status(&app2, &id2, "offline");
            let _ = app2.emit(
                "server-log",
                ServerLog { id: id2.clone(), line: format!("Сервер зупинено (код {code:?})"), stream: "launcher" },
            );
            break;
        }
    });
    Ok(())
}

/// Коректна зупинка: `stop\n` у stdin + очікування до 12 с + примусове завершення при таймауті.
pub fn stop(app: &AppHandle, state: &ServerState, id: &str) -> Result<(), String> {
    {
        let g = state.procs.lock().map_err(|_| "lock")?;
        if !g.contains_key(id) {
            emit_status(app, id, "offline");
            return Err("Сервер не запущено".into());
        }
    }
    emit_status(app, id, "stopping");
    push_log(app, state, id, "Зупиняю сервер…".into(), "launcher");
    force_stop(state, id, Duration::from_secs(12));
    emit_status(app, id, "offline");
    Ok(())
}

/// Граційна зупинка з очікуванням до `wait` та примусовим завершенням дерева процесів.
pub fn force_stop(state: &ServerState, id: &str, wait: Duration) {
    if let Ok(mut g) = state.procs.lock() {
        if let Some(p) = g.get_mut(id) {
            if writeln!(p.stdin, "stop").is_err() || p.stdin.flush().is_err() {
                crate::launch::terminate(&mut p.child);
                let _ = p.child.kill();
                g.remove(id);
                return;
            }
        } else {
            return;
        }
    }
    let steps = (wait.as_millis() / 200).max(1);
    for _ in 0..steps {
        let alive = match state.procs.lock() {
            Ok(mut g) => match g.get_mut(id) {
                Some(p) => match p.child.try_wait() {
                    Ok(Some(_)) | Err(_) => {
                        g.remove(id);
                        false
                    }
                    Ok(None) => true,
                },
                None => false,
            },
            Err(_) => false,
        };
        if !alive {
            return;
        }
        thread::sleep(Duration::from_millis(200));
    }
    if let Ok(mut g) = state.procs.lock() {
        if let Some(mut p) = g.remove(id) {
            crate::launch::terminate(&mut p.child);
            let _ = p.child.kill();
        }
    }
}

/// Зупиняє всі активні Minecraft-сервери (викликається при виході з лаунчера).
pub fn stop_all(state: &ServerState) {
    let ids: Vec<String> = state
        .procs
        .lock()
        .map(|g| g.keys().cloned().collect())
        .unwrap_or_default();
    for id in ids {
        force_stop(state, &id, Duration::from_secs(4));
    }
}

/// Рестарт: повна зупинка (до звільнення session.lock і порту) → пауза 500 мс → start.
pub fn restart(app: &AppHandle, state: &ServerState, srv: &McServer) -> Result<(), String> {
    emit_status(app, &srv.id, "restarting");
    push_log(app, state, &srv.id, "Перезапускаю сервер…".into(), "launcher");
    force_stop(state, &srv.id, Duration::from_secs(12));
    thread::sleep(Duration::from_millis(500));
    start(app, state, srv)
}

/// Відправка довільної консольної команди у stdin процесу сервера + дублювання в лог.
pub fn send_command(app: &AppHandle, state: &ServerState, id: &str, line: &str) -> Result<(), String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    {
        let mut g = state.procs.lock().map_err(|_| "lock")?;
        let p = g.get_mut(id).ok_or("Сервер не запущено")?;
        writeln!(p.stdin, "{trimmed}").map_err(|e| format!("Не вдалося записати команду: {e}"))?;
        p.stdin.flush().map_err(|e| format!("Не вдалося відправити команду: {e}"))?;
    }
    push_log(app, state, id, format!("> {trimmed}"), "launcher");
    Ok(())
}

pub fn is_running(state: &ServerState, id: &str) -> bool {
    state.procs.lock().map(|g| g.contains_key(id)).unwrap_or(false)
}

/// RAM (МБ) та CPU (%) процесу сервера через sysinfo.
pub fn stats(state: &ServerState, id: &str) -> Option<(f64, f64)> {
    let pid = { state.procs.lock().ok()?.get(id)?.pid };
    let mut sys = state.sys.lock().ok()?;
    let pid = sysinfo::Pid::from_u32(pid);
    let _ = sys.refresh_process(pid);
    thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    let _ = sys.refresh_process(pid);
    let p = sys.process(pid)?;
    Some((p.memory() as f64 / 1_048_576.0, p.cpu_usage() as f64))
}

// ------------------------------------------------------------------ файли

pub fn list_files(core: &str, dir: &Path) -> Vec<modrinth::ModFile> {
    modrinth::list_packs(&files_dir(core, dir))
}

pub fn add_file(core: &str, dir: &Path, src: &Path) -> Result<String, String> {
    let name = src
        .file_name()
        .ok_or("Немає імені файлу")?
        .to_string_lossy()
        .into_owned();
    let dest_dir = files_dir(core, dir);
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let target = dest_dir.join(&name);
    fs::copy(src, &target).map_err(|e| e.to_string())?;
    Ok(name)
}

pub fn remove_file_in(core: &str, dir: &Path, name: &str) -> Result<(), String> {
    modrinth::remove_mod(&files_dir(core, dir), name)
}

pub fn toggle_file_in(core: &str, dir: &Path, name: &str) -> Result<(), String> {
    modrinth::toggle_mod(&files_dir(core, dir), name)
}

/// Локальна IP-адреса ПК (для підключення друзів у LAN).
pub fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    let ip = s.local_addr().ok()?.ip();
    Some(ip.to_string())
}

// ------------------------------------------------------------------ тести

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eula_accepts() {
        let t = eula_text();
        assert!(t.contains("eula=true"));
        assert!(t.contains("aka.ms/MinecraftEULA"));
    }

    #[test]
    fn default_properties_basics() {
        let p = default_properties("Тест", 25565);
        let props = parse_properties(&p);
        let get = |k: &str| props.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).unwrap();
        assert_eq!(get("server-port"), "25565");
        assert_eq!(get("online-mode"), "false");
        assert_eq!(get("gamemode"), "survival");
        assert_eq!(get("difficulty"), "normal");
        assert_eq!(get("max-players"), "20");
        assert_eq!(get("pvp"), "true");
        assert_eq!(get("white-list"), "false");
        assert_eq!(get("allow-flight"), "false");
        assert!(get("motd").contains("Тест"));
    }

    #[test]
    fn parse_properties_skips_comments() {
        let props = parse_properties("# comment\nmotd=Hi\n\nempty=\n#x=1\nport=25565\n");
        assert_eq!(props.len(), 3);
        assert_eq!(props[0], ("motd".into(), "Hi".into()));
        assert_eq!(props[2], ("port".into(), "25565".into()));
    }

    #[test]
    fn properties_set_replaces_and_appends() {
        let tmp = std::env::temp_dir().join(format!("voxel-test-props-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        fs::write(tmp.join("server.properties"), "# header\nmotd=Old\nonline-mode=true\n").unwrap();

        properties_set(
            &tmp,
            &[
                ("motd".to_string(), "Новий MOTD".to_string()),
                ("white-list".to_string(), "true".to_string()),
            ],
        )
        .unwrap();

        let text = fs::read_to_string(tmp.join("server.properties")).unwrap();
        let props = parse_properties(&text);
        let get = |k: &str| props.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).unwrap();
        assert_eq!(get("motd"), "Новий MOTD");
        assert_eq!(get("online-mode"), "true");
        assert_eq!(get("white-list"), "true");
        // коментар заголовка збережено, порядок: motd перед online-mode
        assert!(text.starts_with("# header"));
        let motd_pos = text.find("motd=").unwrap();
        let om_pos = text.find("online-mode=").unwrap();
        assert!(motd_pos < om_pos);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn memory_args_clamp_and_format() {
        assert_eq!(memory_args(2048), vec!["-Xms2048M".to_string(), "-Xmx2048M".to_string()]);
        // мінімум 512 МБ
        assert_eq!(memory_args(100)[1], "-Xmx512M");
    }

    #[test]
    fn java_major_rules() {
        assert_eq!(java_major_for_mc("26.4"), 25);
        assert_eq!(java_major_for_mc("26.1"), 25);
        assert_eq!(java_major_for_mc("1.21.1"), 21);
        assert_eq!(java_major_for_mc("1.20.6"), 21);
        assert_eq!(java_major_for_mc("1.20.5"), 21);
        assert_eq!(java_major_for_mc("1.20.4"), 17);
        assert_eq!(java_major_for_mc("1.20.1"), 17);
        assert_eq!(java_major_for_mc("1.18.2"), 17);
        assert_eq!(java_major_for_mc("1.17.1"), 16);
        assert_eq!(java_major_for_mc("1.16.5"), 8);
        assert_eq!(java_major_for_mc("1.12.2"), 8);
        assert_eq!(java_major_for_mc("1.8.9"), 8);
    }

    #[test]
    fn files_dir_by_core() {
        assert!(files_dir("paper", Path::new("/s")).ends_with("plugins"));
        assert!(files_dir("purpur", Path::new("/s")).ends_with("plugins"));
        assert!(files_dir("fabric", Path::new("/s")).ends_with("mods"));
        assert!(files_dir("forge", Path::new("/s")).ends_with("mods"));
        assert!(files_dir("vanilla", Path::new("/s")).ends_with("mods"));
    }

    #[test]
    fn slug_sanitized() {
        assert_eq!(slug("My Server!"), "my-server");
        assert_eq!(slug("--a b--"), "a-b");
        // кирилиця → фолбек "server"
        assert_eq!(slug("Мій Сервер!"), "server");
        assert_eq!(slug("!!!"), "server");
    }

    #[test]
    fn create_validates_port_range() {
        for bad_port in [0u16, 80, 1023] {
            let err = create("Test", "1.21.1", "vanilla", 1024, bad_port).unwrap_err();
            assert!(err.contains("1024") && err.contains("65535"), "{bad_port}: {err}");
        }
        assert_eq!(parse_properties(&default_properties("S", 1024)).iter().find(|(k, _)| k == "server-port").unwrap().1, "1024");
        assert_eq!(parse_properties(&default_properties("S", 65535)).iter().find(|(k, _)| k == "server-port").unwrap().1, "65535");
    }

    #[test]
    fn unique_slug_deduplicates_ids() {
        let mut cfg = config::Config::default();
        cfg.root_dir = std::env::temp_dir()
            .join(format!("voxel-nonexistent-{}", std::process::id()))
            .to_string_lossy()
            .into_owned();
        let make = |id: &str| McServer {
            id: id.into(),
            name: "My Server".into(),
            mc_version: "1.21.1".into(),
            core: "vanilla".into(),
            ram_mb: 1024,
            port: 25565,
        };
        assert_eq!(unique_slug(&cfg, "My Server"), "my-server");
        cfg.servers.push(make("my-server"));
        assert_eq!(unique_slug(&cfg, "My Server"), "my-server-2");
        cfg.servers.push(make("my-server-2"));
        assert_eq!(unique_slug(&cfg, "My Server"), "my-server-3");
    }

    #[test]
    fn properties_set_creates_missing_and_preserves_equals() {
        let tmp = std::env::temp_dir().join(format!("voxel-test-props-new-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        properties_set(
            &tmp,
            &[
                ("server-port".into(), "25566".into()),
                ("motd".into(), "a=b".into()),
            ],
        )
        .unwrap();
        let props = properties_get(&tmp);
        let get = |k: &str| props.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str()).unwrap();
        assert_eq!(get("server-port"), "25566");
        assert_eq!(get("motd"), "a=b");
        assert_eq!(get("online-mode"), "false");
        let _ = fs::remove_dir_all(&tmp);
    }
}
