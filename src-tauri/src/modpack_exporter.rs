//! Експорт збірок: стандартний .mrpack (Modrinth з хешами та URL завантажень),
//! повний офлайн-.zip і легкі шеринг-коди для друзів (Base64 мод-листа).

use crate::config::Instance;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use sha2::Sha512;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
};
use zip::{read::ZipArchive, write::SimpleFileOptions, ZipWriter};

use crate::downloader;
use tauri::{AppHandle, Emitter};

/// Подія прогресу встановлення/імпорту модпака (`modpack-progress`).
#[derive(Serialize, Clone)]
pub struct ModpackProgress {
    pub id: String,
    /// downloading | installing | extracting | done | error
    pub stage: &'static str,
    /// Гарантовано у діапазоні 0..=100
    pub percent: u32,
    pub current: u64,
    pub total: u64,
    /// files | bytes
    pub unit: &'static str,
    pub message: String,
}

/// Тротлер подій: надсилає у фронтенд лише при зміні цілого відсотка або етапу.
pub struct ProgressEmitter<'a> {
    app: Option<&'a AppHandle>,
    id: String,
    last_stage: &'static str,
    last_percent: Option<u32>,
}

impl<'a> ProgressEmitter<'a> {
    pub fn new(app: Option<&'a AppHandle>, id: impl Into<String>) -> Self {
        Self { app, id: id.into(), last_stage: "", last_percent: None }
    }

    pub fn emit(
        &mut self,
        stage: &'static str,
        percent: u32,
        current: u64,
        total: u64,
        unit: &'static str,
        message: impl Into<String>,
    ) {
        let pct = percent.min(100);
        let terminal = matches!(stage, "done" | "error");
        if !terminal && self.last_stage == stage && self.last_percent == Some(pct) {
            return;
        }
        self.last_stage = stage;
        self.last_percent = Some(pct);
        if let Some(app) = self.app {
            let _ = app.emit(
                "modpack-progress",
                ModpackProgress {
                    id: self.id.clone(),
                    stage,
                    percent: pct,
                    current,
                    total,
                    unit,
                    message: message.into(),
                },
            );
        }
    }

    pub fn emit_error(&mut self, message: &str) {
        let pct = self.last_percent.unwrap_or(0).min(100);
        self.emit("error", pct, 0, 0, "files", message.to_string());
    }
}

fn lerp_pct(from: u32, to: u32, done: usize, total: usize) -> u32 {
    if total == 0 {
        return to.min(100);
    }
    let span = to.saturating_sub(from) as u64;
    let delta = span.saturating_mul(done as u64) / (total as u64);
    (from + delta as u32).min(to).min(100)
}

const API: &str = "https://api.modrinth.com/v2";

/// Теки й файли, які ніколи не потрапляють у збірку (кеші, персональні дані, секрети).
const EXCLUDE: &[&str] = &[
    "logs", "screenshots", "crash-reports", "backups", "webcache", "cache",
    ".cache", "options.txt", "servers.dat", "servers.dat_old", "usercache.json",
    "usernamecache.json", "realms_persistence.json", "profile_keys", "debug.log", "latest.log",
];

fn excluded(rel: &str) -> bool {
    let first = rel.split(['/', '\\']).next().unwrap_or(rel).to_lowercase();
    EXCLUDE.contains(&first.as_str()) || rel.ends_with(".log")
}

fn hash_file(p: &Path) -> (String, String) {
    let bytes = fs::read(p).unwrap_or_default();
    let mut s1 = Sha1::new();
    s1.update(&bytes);
    let mut s5 = Sha512::new();
    s5.update(&bytes);
    let hex = |d: Vec<u8>| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    (hex(s1.finalize().to_vec()), hex(s5.finalize().to_vec()))
}

/// Дані мода для index.json. Якщо Modrinth знає джар за sha1 — додаємо URL завантаження.
fn modrinth_lookup(sha1: &str, size: u64) -> Option<(String, String)> {
    // → (project_id, download_url)
    let resp = crate::downloader::client()
        .get(format!("{API}/version_file/{sha1}"))
        .query(&[("algorithm", "sha1")])
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().ok()?;
    let pid = v["project_id"].as_str()?.to_string();
    let url = v["files"]
        .as_array()?
        .iter()
        .find(|f| f["primary"].as_bool().unwrap_or(false))
        .or_else(|| v["files"].as_array()?.first())?
        ["url"]
        .as_str()?
        .to_string();
    let _ = size;
    Some((pid, url))
}

fn loader_dep(inst: &Instance) -> Value {
    let mut deps = json!({ "minecraft": inst.mc_version });
    let key = match inst.loader.as_str() {
        "fabric" => Some("fabric-loader"),
        "quilt" => Some("quilt-loader"),
        "forge" => Some("forge"),
        "neoforge" => Some("neoforge"),
        _ => None,
    };
    if let Some(k) = key {
        deps[k] = json!(if inst.loader_version.is_empty() { "" } else { inst.loader_version.as_str() });
    }
    deps
}

#[derive(Serialize)]
pub struct ExportResult {
    pub files: usize,
    pub warnings: Vec<String>,
    pub path: String,
}

/// .mrpack: modrinth.index.json + overrides/ (config/, ресурси). Моди — як завантаження з хешами.
pub fn export_mrpack(root: &Path, inst: &Instance, out_path: &Path) -> Result<ExportResult, String> {
    let inst_dir = crate::config::instance_dir(root, &inst.id);
    let mods_dir = inst_dir.join("mods");
    let mut files = Vec::new();
    let mut warnings = Vec::new();

    if let Ok(rd) = fs::read_dir(&mods_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jar") {
                continue;
            }
            if let Ok(md) = e.metadata() {
                let (s1, s5) = hash_file(&p);
                let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                match modrinth_lookup(&s1, md.len()) {
                    Some((_pid, url)) => files.push(json!({
                        "path": format!("mods/{fname}"),
                        "hashes": { "sha1": s1, "sha512": s5 },
                        "env": { "client": "required", "server": "required" },
                        "downloads": [url],
                        "fileSize": md.len(),
                    })),
                    None => warnings.push(format!("«{fname}» не знайдено на Modrinth — друга зможе перебрати його вручну")),
                }
            }
        }
    }

    let index = json!({
        "formatVersion": 1,
        "game": "minecraft",
        "versionId": format!("{}-{}", inst.mc_version, inst.id),
        "name": inst.name,
        "summary": format!("Збірка з Voxel Launcher · {} · {}", inst.loader, inst.mc_version),
        "files": files,
        "dependencies": loader_dep(inst),
    });

    let file = File::create(out_path).map_err(|e| e.to_string())?;
    let mut w = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();
    w.start_file("modrinth.index.json", opts.clone()).map_err(|e| e.to_string())?;
    w.write_all(serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?.as_bytes())
        .map_err(|e| e.to_string())?;

    // overrides: config/ та кореневі файли інстанції
    let mut count = 0usize;
    for sub in ["config", "kubejs", "openloader", "defaultconfigs"] {
        let dir = inst_dir.join(sub);
        if dir.exists() {
            count += copy_into_zip(&dir, &format!("overrides/{sub}"), &mut w)?;
        }
    }
    if let Ok(rd) = fs::read_dir(&inst_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
                if !name.ends_with(".log") && !excluded(&name) {
                    w.start_file(format!("overrides/{name}"), opts.clone()).map_err(|e| e.to_string())?;
                    w.write_all(&fs::read(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                    count += 1;
                }
            }
        }
    }
    w.finish().map_err(|e| e.to_string())?;
    Ok(ExportResult {
        path: out_path.to_string_lossy().into_owned(),
        warnings,
        files: count,
    })
}

/// Офлайн .zip: уся інстанція, окрім кешів і персональних даних (моди — файлами).
pub fn export_zip(root: &Path, inst: &Instance, out_path: &Path) -> Result<ExportResult, String> {
    let inst_dir = crate::config::instance_dir(root, &inst.id);
    let file = File::create(out_path).map_err(|e| e.to_string())?;
    let mut w = ZipWriter::new(file);
    let n = copy_into_zip_excluding(&inst_dir, "", &mut w)?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(ExportResult {
        path: out_path.to_string_lossy().into_owned(),
        warnings: Vec::new(),
        files: n,
    })
}

fn copy_into_zip(dir: &Path, prefix: &str, w: &mut ZipWriter<File>) -> Result<usize, String> {
    copy_into_zip_excluding(dir, prefix, w)
}

fn copy_into_zip_excluding(dir: &Path, prefix: &str, w: &mut ZipWriter<File>) -> Result<usize, String> {
    let opts = SimpleFileOptions::default();
    let mut count = 0usize;
    let mut stack = vec![(dir.to_path_buf(), prefix.to_string())];
    while let Some((cur, pre)) = stack.pop() {
        let rd = fs::read_dir(&cur).map_err(|e| e.to_string())?;
        for e in rd.flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
            let rel = if pre.is_empty() { name.clone() } else { format!("{pre}/{name}") };
            if p.is_dir() {
                if excluded(&rel) {
                    continue;
                }
                stack.push((p, rel));
            } else if !excluded(&rel) {
                w.start_file(&rel, opts.clone()).map_err(|e| e.to_string())?;
                w.write_all(&fs::read(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                count += 1;
            }
        }
    }
    Ok(count)
}

// ---------------------------------------------------------------- шеринг-коди

#[derive(Serialize, Clone, Deserialize)]
pub struct ShareMod {
    pub project_id: String,
    pub name: String,
}

#[derive(Serialize, Clone, Deserialize)]
pub struct SharePayload {
    pub v: u8,
    pub name: String,
    pub mc: String,
    pub loader: String,
    pub loader_version: String,
    pub mods: Vec<ShareMod>,
}

pub const CODE_PREFIX: &str = "VX1-";

/// Легкий код збірки: base64url(JSON) з project_id модів — друг миттєво відтворить збірку.
pub fn create_share_code(root: &Path, inst: &Instance) -> Result<String, String> {
    let mods_dir = crate::config::instance_dir(root, &inst.id).join("mods");
    let mut mods = Vec::new();
    let mut warnings = Vec::new();
    if let Ok(rd) = fs::read_dir(&mods_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jar") {
                continue;
            }
            let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
            let (s1, _) = hash_file(&p);
            match modrinth_lookup(&s1, 0) {
                Some((pid, _)) => mods.push(ShareMod { project_id: pid, name: fname }),
                None => warnings.push(fname),
            }
        }
    }
    if mods.is_empty() && !warnings.is_empty() {
        return Err("Жоден мод не вдалося зіставити з Modrinth (перевір інтернет)".into());
    }
    let payload = SharePayload {
        v: 1,
        name: inst.name.clone(),
        mc: inst.mc_version.clone(),
        loader: inst.loader.clone(),
        loader_version: inst.loader_version.clone(),
        mods,
    };
    let json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    Ok(format!("{CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(json)))
}

/// Уніфікований хід завантаження з ретраями та перевіркою хешів (sha1/sha512).
fn download_with_verify(
    urls: &[String],
    dest: &Path,
    sha1: Option<&str>,
    sha512: Option<&str>,
) -> Result<(), String> {
    let mut last_err = String::new();
    for url in urls {
        for attempt in 0..2 {
            match downloader::download(url, dest, sha1) {
                Ok(()) => {
                    // перевірка sha512, якщо задана (sha1 перевіряється в download())
                    if let Some(s5) = sha512 {
                        let bytes = fs::read(dest).map_err(|e| e.to_string())?;
                        let mut h = Sha512::new();
                        h.update(&bytes);
                        let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
                        if hex != s5.to_lowercase() {
                            let _ = fs::remove_file(dest);
                            last_err = format!("sha512 файлу не збігся ({url})");
                            continue;
                        }
                    }
                    return Ok(());
                }
                Err(e) => {
                    let _ = fs::remove_file(dest);
                    last_err = format!("{e}");
                    if attempt == 0 {
                        continue; // одна повторна спроба на URL
                    }
                }
            }
        }
    }
    Err(if last_err.is_empty() { "Немає доступних URL завантаження".into() } else { last_err })
}

/// Створення інстанції для імпорту: унікальний id, тека mods/, запис у конфіг.
fn stage_import_instance(
    name: &str,
    mc: &str,
    loader: &str,
    loader_version: &str,
) -> Result<(Instance, PathBuf), String> {
    let name = name.trim().to_string();
    let base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let base = base.trim_matches('-').replace("--", "-");
    let inst = Instance {
        id: format!(
            "{}-{}",
            if base.is_empty() { "instance" } else { &base },
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        ),
        name,
        mc_version: mc.to_string(),
        loader: loader.to_string(),
        loader_version: loader_version.to_string(),
        version_id: String::new(),
    };
    let cfg = crate::config::load();
    let root = PathBuf::from(&cfg.root_dir);
    let inst_dir = crate::config::instance_dir(&root, &inst.id);
    fs::create_dir_all(&inst_dir).map_err(|e| e.to_string())?;
    Ok((inst, inst_dir))
}

fn finish_import(cfg_instances: &mut Vec<Instance>, inst: &Instance) -> Result<(), String> {
    if !cfg_instances.iter().any(|i| i.id == inst.id) {
        cfg_instances.push(inst.clone());
    }
    Ok(())
}

/// Чистка теки mods/ інстанції: видаляє всі .jar та .jar.disabled.
pub fn wipe_mods(inst_dir: &Path) -> usize {
    let mods_dir = inst_dir.join("mods");
    let mut removed = 0usize;
    if let Ok(rd) = fs::read_dir(&mods_dir) {
        for e in rd.flatten() {
            let p = e.path();
            let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if n.ends_with(".jar") || n.ends_with(".jar.disabled") {
                if fs::remove_file(&p).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    removed
}

// ---------------------------------------------------------------- імпорт .mrpack

/// Повний імпорт .mrpack (Modrinth-формат): моди з index.json завантажуються з хешами,
/// overrides/ розпаковується в інстанцію. Усі поточні моди інстанції видаляються.
pub fn import_mrpack(mrpack_path: &Path, custom_name: &str) -> Result<(Instance, usize, Vec<String>), String> {
    let mut emitter = ProgressEmitter::new(None, "import-file");
    import_mrpack_with_progress(mrpack_path, custom_name, &mut emitter, 0, 92)
}

pub fn import_mrpack_with_progress(
    mrpack_path: &Path,
    custom_name: &str,
    emitter: &mut ProgressEmitter<'_>,
    from_pct: u32,
    to_pct: u32,
) -> Result<(Instance, usize, Vec<String>), String> {
    let index = read_mrpack_index_file(mrpack_path)?;
    let index_name = index["name"].as_str().unwrap_or("Модпак Modrinth").to_string();
    let name = if custom_name.trim().is_empty() { index_name } else { custom_name.trim().to_string() };
    let deps = &index["dependencies"];
    let mc = deps["minecraft"].as_str().unwrap_or("").to_string();
    if mc.is_empty() {
        return Err("У modrinth.index.json не вказана версія Minecraft".into());
    }
    let (loader, loader_version) = loader_from_deps(deps);
    let (inst, inst_dir) = stage_import_instance(&name, &mc, &loader, &loader_version)?;
    let mods_dir = inst_dir.join("mods");
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    let mut ok = 0usize;
    let mut failed = Vec::new();
    let mut installed: HashSet<String> = HashSet::new();

    let entries: Vec<(String, Value)> = index["files"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|f| {
            let rel = f["path"].as_str().unwrap_or("");
            let fname = rel.strip_prefix("mods/").unwrap_or("").to_string();
            if fname.is_empty() || fname.contains('/') || fname.contains('\\') || fname.contains("..") {
                return None;
            }
            let client_env = f["env"]["client"].as_str().unwrap_or("required");
            if client_env == "unsupported" {
                return None;
            }
            Some((fname, f))
        })
        .collect();
    let total_files = entries.len();
    emitter.emit("installing", from_pct, 0, total_files as u64, "files", "Завантаження модів…");

    for (idx, (fname, f)) in entries.iter().enumerate() {
        if downloader::is_current_cancelled() {
            return Err(downloader::CANCELLED_ERR.into());
        }
        let dest = mods_dir.join(fname);
        if dest.exists() {
            installed.insert(fname.clone());
            ok += 1;
        } else {
            let urls: Vec<String> = f["downloads"]
                .as_array()
                .map(|a| a.iter().filter_map(|u| u.as_str().map(String::from)).collect())
                .unwrap_or_default();
            if urls.is_empty() {
                failed.push(format!("{fname}: немає URL завантаження"));
            } else {
                let sha1 = f["hashes"]["sha1"].as_str().map(String::from);
                let sha512 = f["hashes"]["sha512"].as_str().map(String::from);
                match download_with_verify(&urls, &dest, sha1.as_deref(), sha512.as_deref()) {
                    Ok(()) => {
                        installed.insert(fname.clone());
                        ok += 1;
                    }
                    Err(e) => failed.push(format!("{fname}: {e}")),
                }
            }
        }
        let done = idx + 1;
        let pct = lerp_pct(from_pct, to_pct, done, total_files);
        emitter.emit("installing", pct, done as u64, total_files as u64, "files", fname.clone());
    }

    // overrides: усе крім модів, що вже встановлені
    emitter.emit("extracting", to_pct, total_files as u64, total_files as u64, "files", "Розпакування конфігів…");
    let file = File::open(mrpack_path).map_err(|e| e.to_string())?;
    let mut arch = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let _ = extract_overrides(&mut arch, &inst_dir, &installed, &["overrides", "client-overrides"]);

    let mut cfg = crate::config::load();
    finish_import(&mut cfg.instances, &inst)?;
    cfg.active_instance = inst.id.clone();
    crate::config::save(&cfg).map_err(|e| e.to_string())?;
    emitter.emit("done", 100, total_files as u64, total_files as u64, "files", "Готово");
    Ok((inst, ok, failed))
}

fn read_mrpack_index_file(path: &Path) -> Result<Value, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut arch = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let mut f = arch
        .by_name("modrinth.index.json")
        .map_err(|_| "Це не .mrpack-збірка (modrinth.index.json не знайдено)")?;
    let mut s = String::new();
    f.read_to_string(&mut s).map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| format!("Пошкоджений modrinth.index.json: {e}"))
}

fn loader_from_deps(deps: &Value) -> (String, String) {
    for (key, loader) in [
        ("fabric-loader", "fabric"),
        ("quilt-loader", "quilt"),
        ("forge", "forge"),
        ("neoforge", "neoforge"),
    ] {
        if let Some(v) = deps[key].as_str() {
            return (loader.to_string(), v.to_string());
        }
    }
    ("vanilla".into(), String::new())
}

/// Розпаковує вказані префікси overrides (напр. `overrides/`, `client-overrides/`, або кастомну
/// теку з CurseForge `manifest.json`) у теку інстанції. `skip_mods` — імена модів, уже встановлених індексом.
fn extract_overrides(
    arch: &mut ZipArchive<BufReader<File>>,
    inst_dir: &Path,
    skip_mods: &HashSet<String>,
    prefixes: &[&str],
) -> Result<usize, String> {
    let mut count = 0usize;
    for i in 0..arch.len() {
        let mut e = arch.by_index(i).map_err(|er| er.to_string())?;
        let Some(enclosed) = e.enclosed_name().map(|p| p.to_path_buf()) else { continue };
        let Some(rel) = prefixes.iter().find_map(|pfx| enclosed.strip_prefix(pfx).ok()) else {
            continue;
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let normalized = rel.to_string_lossy().replace('\\', "/");
        if normalized.starts_with("mods/") {
            let fname = normalized.strip_prefix("mods/").unwrap_or("").to_string();
            if fname.is_empty() || skip_mods.contains(&fname) || fname.contains("..") {
                continue;
            }
        }
        let dest = inst_dir.join(rel);
        if e.is_dir() {
            let _ = fs::create_dir_all(&dest);
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|er| er.to_string())?;
        }
        let mut out = File::create(&dest).map_err(|er| er.to_string())?;
        std::io::copy(&mut e, &mut out).map_err(|er| er.to_string())?;
        count += 1;
    }
    Ok(count)
}

// ---------------------------------------------------------------- імпорт CurseForge-модпака (.zip із manifest.json)

/// Імпорт модпака CurseForge: manifest.json → моди за projectID/fileID + overrides/.
pub fn import_curseforge_zip(zip_path: &Path, custom_name: &str) -> Result<(Instance, usize, Vec<String>), String> {
    let mut emitter = ProgressEmitter::new(None, "import-file");
    import_curseforge_zip_with_progress(zip_path, custom_name, &mut emitter, 0, 92)
}

pub fn import_curseforge_zip_with_progress(
    zip_path: &Path,
    custom_name: &str,
    emitter: &mut ProgressEmitter<'_>,
    from_pct: u32,
    to_pct: u32,
) -> Result<(Instance, usize, Vec<String>), String> {
    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut arch = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let manifest = read_zip_json(&mut arch, "manifest.json")?;
    if manifest["manifestType"].as_str() != Some("minecraftModpack") {
        return Err("Це не модпак CurseForge (manifestType != minecraftModpack)".into());
    }
    let mc = manifest["minecraft"]["version"]
        .as_str()
        .unwrap_or("")
        .to_string();
    if mc.is_empty() {
        return Err("У manifest.json не вказана версія Minecraft".into());
    }
    let (loader, loader_version) = parse_cf_loader(&manifest);
    let name = manifest["name"].as_str().unwrap_or("Модпак CurseForge").to_string();
    let display_name = if custom_name.trim().is_empty() { name.as_str() } else { custom_name.trim() };
    let (inst, inst_dir) = stage_import_instance(display_name, &mc, &loader, &loader_version)?;
    let mods_dir = inst_dir.join("mods");
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    let mut ok = 0usize;
    let mut failed = Vec::new();
    let mut installed: HashSet<String> = HashSet::new();
    let entries: Vec<(u64, u64)> = manifest["files"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|f| {
            let pid = f["projectID"].as_u64().unwrap_or(0);
            let fid = f["fileID"].as_u64().unwrap_or(0);
            if pid == 0 || fid == 0 { None } else { Some((pid, fid)) }
        })
        .collect();
    let total_files = entries.len();
    emitter.emit("installing", from_pct, 0, total_files as u64, "files", "Завантаження модів…");

    for (idx, &(pid, fid)) in entries.iter().enumerate() {
        if downloader::is_current_cancelled() {
            return Err(downloader::CANCELLED_ERR.into());
        }
        let mut label = format!("cf-{pid}-{fid}.jar");
        match crate::curseforge::cf_file_info(pid, fid) {
            Err(e) => {
                failed.push(format!(" CurseForge {pid}/{fid}: {e}"));
            }
            Ok(info) => {
                let raw_fname = info["fileName"]
                    .as_str()
                    .and_then(|s| Path::new(s).file_name())
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty() && !s.contains(".."))
                    .map(String::from)
                    .unwrap_or_else(|| format!("cf-{pid}-{fid}.jar"));
                let fname = if raw_fname.ends_with(".jar") { raw_fname } else { format!("{raw_fname}.jar") };
                label = fname.clone();
                let dest = mods_dir.join(&fname);
                if dest.exists() {
                    installed.insert(fname);
                    ok += 1;
                } else {
                    let url = info["downloadUrl"].as_str().unwrap_or("").to_string();
                    if url.is_empty() {
                        failed.push(format!("{fname}: немає публічного URL завантаження"));
                    } else {
                        let sha1 = info["hashes"]
                            .as_array()
                            .and_then(|hs| hs.iter().find(|h| h["algo"].as_u64() == Some(1)))
                            .and_then(|h| h["value"].as_str())
                            .map(String::from);
                        match download_with_verify(&[url], &dest, sha1.as_deref(), None) {
                            Ok(()) => {
                                installed.insert(fname);
                                ok += 1;
                            }
                            Err(e) => failed.push(format!("{fname}: {e}")),
                        }
                    }
                }
            }
        }
        let done = idx + 1;
        let pct = lerp_pct(from_pct, to_pct, done, total_files);
        emitter.emit("installing", pct, done as u64, total_files as u64, "files", label);
    }

    // перевід курсора архіву на початок для розпаковки overrides (враховуємо кастомний manifest["overrides"])
    let overrides_dir = manifest["overrides"]
        .as_str()
        .map(|s| s.trim().trim_matches(['/', '\\']))
        .filter(|s| !s.is_empty() && !s.contains("..") && !s.contains('/') && !s.contains('\\'))
        .unwrap_or("overrides")
        .to_string();
    emitter.emit("extracting", to_pct, total_files as u64, total_files as u64, "files", "Розпакування конфігів…");
    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut arch2 = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let _ = extract_overrides(&mut arch2, &inst_dir, &installed, &[overrides_dir.as_str()]);

    let mut cfg = crate::config::load();
    finish_import(&mut cfg.instances, &inst)?;
    cfg.active_instance = inst.id.clone();
    crate::config::save(&cfg).map_err(|e| e.to_string())?;
    emitter.emit("done", 100, total_files as u64, total_files as u64, "files", "Готово");
    Ok((inst, ok, failed))
}

fn read_zip_json(arch: &mut ZipArchive<BufReader<File>>, name: &str) -> Result<Value, String> {
    let mut f = arch.by_name(name).map_err(|_| format!("Файл {name} не знайдено в архіві"))?;
    let mut s = String::new();
    f.read_to_string(&mut s).map_err(|e| e.to_string())?;
    serde_json::from_str(&s).map_err(|e| format!("Пошкоджений {name}: {e}"))
}

/// «forge-47.2.0» → (forge, 47.2.0); «fabric-0.15.11» → (fabric, 0.15.11).
fn parse_cf_loader(manifest: &Value) -> (String, String) {
    let ml = &manifest["minecraft"]["modLoaders"];
    let primary = ml
        .as_array()
        .and_then(|a| a.iter().find(|l| l["primary"].as_bool() == Some(true)))
        .or_else(|| ml.as_array().and_then(|a| a.first()));
    let Some(id) = primary.and_then(|l| l["id"].as_str()) else {
        return ("vanilla".into(), String::new());
    };
    match id.split_once('-') {
        Some((name, ver)) => {
            let loader = match name {
                "fabric" => "fabric",
                "quilt" => "quilt",
                "neoforge" => "neoforge",
                "forge" => "forge",
                _ => name,
            };
            (loader.to_string(), ver.to_string())
        }
        None => (id.to_string(), String::new()),
    }
}

// ---------------------------------------------------------------- каталог збірок

/// Встановлення модпака з каталогу (Modrinth або CurseForge) в один виклик.
/// Modrinth: завантажує .mrpack → повний імпорт; CurseForge: .zip → manifest.json.
pub fn install_modpack(
    source: &str,
    project_id: &str,
    mc: &str,
    loader: &str,
    name: &str,
) -> Result<(Instance, usize, Vec<String>), String> {
    install_modpack_with_progress(None, source, project_id, mc, loader, name)
}

pub fn install_modpack_with_progress(
    app: Option<&AppHandle>,
    source: &str,
    project_id: &str,
    mc: &str,
    loader: &str,
    name: &str,
) -> Result<(Instance, usize, Vec<String>), String> {
    let _cancel = downloader::CancelGuard::register(project_id);
    let mut emitter = ProgressEmitter::new(app, project_id);
    emitter.emit("downloading", 0, 0, 0, "bytes", "Завантаження архіву збірки…");
    let res = if source == "curseforge" {
        let dl_res = {
            let mut on_dl = |downloaded: u64, total: u64| {
                let pct = if total > 0 {
                    ((downloaded.saturating_mul(15)) / total).min(15) as u32
                } else {
                    0
                };
                emitter.emit("downloading", pct, downloaded, total, "bytes", "Завантаження архіву збірки…");
            };
            crate::curseforge::download_modpack_zip_with_progress(project_id, mc, &mut on_dl)
        };
        let zip = match dl_res {
            Ok(p) => p,
            Err(e) => {
                emitter.emit_error(&e);
                return Err(e);
            }
        };
        let r = import_curseforge_zip_with_progress(&zip, name, &mut emitter, 15, 95);
        let _ = fs::remove_file(&zip);
        r
    } else {
        let dl_res = {
            let mut on_dl = |downloaded: u64, total: u64| {
                let pct = if total > 0 {
                    ((downloaded.saturating_mul(15)) / total).min(15) as u32
                } else {
                    0
                };
                emitter.emit("downloading", pct, downloaded, total, "bytes", "Завантаження архіву збірки…");
            };
            crate::modrinth::download_modpack_file_with_progress(project_id, mc, loader, &mut on_dl)
        };
        let file = match dl_res {
            Ok(p) => p,
            Err(e) => {
                emitter.emit_error(&e);
                return Err(e);
            }
        };
        let r = import_mrpack_with_progress(&file, name, &mut emitter, 15, 95);
        let _ = fs::remove_file(&file);
        r
    };
    if let Err(ref e) = res {
        emitter.emit_error(e);
    }
    res
}

pub fn parse_share_code(code: &str) -> Result<SharePayload, String> {
    let body = code
        .trim()
        .strip_prefix(CODE_PREFIX)
        .ok_or("Це не код Voxel (має починатися з VX1-)")?;
    let bytes = URL_SAFE_NO_PAD.decode(body.trim()).map_err(|e| format!("Пошкоджений код: {e}"))?;
    let p: SharePayload = serde_json::from_slice(&bytes).map_err(|e| format!("Пошкоджений код: {e}"))?;
    if p.v != 1 {
        return Err(format!("Непідтримувана версія коду збірки: v{}", p.v));
    }
    if p.mc.trim().is_empty() {
        return Err("У коді збірки відсутня версія Minecraft".into());
    }
    let loader = p.loader.trim().to_ascii_lowercase();
    if !matches!(loader.as_str(), "vanilla" | "fabric" | "quilt" | "forge" | "neoforge") {
        return Err(format!("Невідомий лоадер у коді збірки: «{}»", p.loader));
    }
    for m in &p.mods {
        let pid = m.project_id.trim();
        if pid.is_empty()
            || pid.len() > 64
            || !pid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!("Некоректний ідентифікатор мода у коді збірки: «{}»", m.project_id));
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_code_round_trip() {
        let payload = SharePayload {
            v: 1,
            name: "Тестова збірка".into(),
            mc: "1.20.1".into(),
            loader: "fabric".into(),
            loader_version: "".into(),
            mods: vec![ShareMod { project_id: "abc".into(), name: "mod.jar".into() }],
        };
        let json = serde_json::to_string(&payload).unwrap();
        let code = format!("{CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(json.as_bytes()));
        let parsed = parse_share_code(&code).unwrap();
        assert_eq!(parsed.mc, "1.20.1");
        assert_eq!(parsed.loader, "fabric");
        assert_eq!(parsed.mods.len(), 1);
        assert_eq!(parsed.mods[0].project_id, "abc");
    }

    #[test]
    fn share_code_rejects_garbage() {
        assert!(parse_share_code("not-a-code").is_err());
        assert!(parse_share_code("VX1-bad-base64!!!").is_err());
    }

    #[test]
    fn cf_loader_parsing() {
        let manifest = serde_json::json!({
            "minecraft": {
                "version": "1.20.1",
                "modLoaders": [{ "id": "forge-47.2.0", "primary": true }]
            }
        });
        let (loader, ver) = parse_cf_loader(&manifest);
        assert_eq!(loader, "forge");
        assert_eq!(ver, "47.2.0");

        let manifest2 = serde_json::json!({
            "minecraft": {
                "version": "1.20.4",
                "modLoaders": [{ "id": "neoforge-20.4.237", "primary": true }]
            }
        });
        let (loader2, _) = parse_cf_loader(&manifest2);
        assert_eq!(loader2, "neoforge");
    }

    #[test]
    fn loader_from_deps_test() {
        let deps = serde_json::json!({ "minecraft": "1.21.1", "fabric-loader": "0.16.5" });
        let (loader, ver) = loader_from_deps(&deps);
        assert_eq!(loader, "fabric");
        assert_eq!(ver, "0.16.5");

        let deps2 = serde_json::json!({ "minecraft": "1.20.1", "forge": "47.2.0" });
        let (loader2, ver2) = loader_from_deps(&deps2);
        assert_eq!(loader2, "forge");
        assert_eq!(ver2, "47.2.0");
    }

    #[test]
    fn progress_emitter_clamps_throttles_and_terminals() {
        let mut em = ProgressEmitter::new(None, "test-pack");
        // початковий стан
        assert_eq!(em.last_stage, "");
        assert_eq!(em.last_percent, None);

        // clamp > 100 → 100
        em.emit("downloading", 150, 10, 10, "bytes", "over");
        assert_eq!(em.last_stage, "downloading");
        assert_eq!(em.last_percent, Some(100));

        // повторна подія з тим самим stage/percent тротлиться (стан не змінюється)
        em.emit("downloading", 100, 10, 10, "bytes", "dup");
        assert_eq!(em.last_stage, "downloading");
        assert_eq!(em.last_percent, Some(100));

        // total == 0: lerp_pct повертає верхню межу (з clamp до 100)
        assert_eq!(lerp_pct(15, 95, 0, 0), 95);
        assert_eq!(lerp_pct(0, 150, 5, 0), 100);
        // нормальний clamp при done > total
        assert_eq!(lerp_pct(15, 95, 200, 100), 95);

        // термінальні події done / error завжди проходять і clamp до 100
        em.emit("done", 120, 1, 1, "files", "done");
        assert_eq!(em.last_stage, "done");
        assert_eq!(em.last_percent, Some(100));

        em.emit_error("boom");
        assert_eq!(em.last_stage, "error");
        assert_eq!(em.last_percent, Some(100));

        // emit_error на свіжому emitter ставить 0%
        let mut em2 = ProgressEmitter::new(None, "test-pack-2");
        em2.emit_error("fail early");
        assert_eq!(em2.last_stage, "error");
        assert_eq!(em2.last_percent, Some(0));
    }

    #[test]
    fn extract_overrides_handles_prefixes_skip_and_zip_slip() {
        let root = std::env::temp_dir().join(format!("voxel-ov-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let inst_dir = root.join("inst");
        fs::create_dir_all(&inst_dir).unwrap();
        let zip_path = root.join("pack.zip");

        {
            let f = File::create(&zip_path).unwrap();
            let mut w = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            for (name, data) in [
                ("overrides/config/a.cfg", b"cfg=1".as_slice()),
                ("client-overrides/options.txt", b"fov:90".as_slice()),
                ("overrides/mods/already.jar", b"old".as_slice()),
                ("overrides/mods/extra.jar", b"new".as_slice()),
                ("other/ignored.txt", b"nope".as_slice()),
                // спроби zip-slip
                ("overrides/../../evil.txt", b"pwn".as_slice()),
                ("../escape.txt", b"pwn".as_slice()),
                ("overrides/mods/../evil.jar", b"pwn".as_slice()),
            ] {
                w.start_file(name, opts.clone()).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }

        let file = File::open(&zip_path).unwrap();
        let mut arch = ZipArchive::new(BufReader::new(file)).unwrap();
        let mut skip = HashSet::new();
        skip.insert("already.jar".to_string());

        let count = extract_overrides(&mut arch, &inst_dir, &skip, &["overrides", "client-overrides"]).unwrap();
        assert_eq!(count, 3, "має розпакувати a.cfg, options.txt, extra.jar");
        assert_eq!(fs::read_to_string(inst_dir.join("config/a.cfg")).unwrap(), "cfg=1");
        assert_eq!(fs::read_to_string(inst_dir.join("options.txt")).unwrap(), "fov:90");
        assert!(!inst_dir.join("mods/already.jar").exists());
        assert_eq!(fs::read_to_string(inst_dir.join("mods/extra.jar")).unwrap(), "new");
        assert!(!inst_dir.join("other/ignored.txt").exists());
        assert!(!root.join("evil.txt").exists());
        assert!(!root.join("escape.txt").exists());
        assert!(!inst_dir.join("evil.jar").exists());

        let _ = fs::remove_dir_all(&root);
    }
}

/// Імпорт коду: створює інстанцію та ставить моди з Modrinth. Повертає підсумок.
pub fn import_share_code(
    code: &str,
    custom_name: &str,
) -> Result<(Instance, usize, Vec<String>), String> {
    import_share_code_with_progress(None, code, custom_name)
}

pub fn import_share_code_with_progress(
    app: Option<&AppHandle>,
    code: &str,
    custom_name: &str,
) -> Result<(Instance, usize, Vec<String>), String> {
    let mut emitter = ProgressEmitter::new(app, "import-code");
    let res: Result<(Instance, usize, Vec<String>), String> = (|| {
        let payload = parse_share_code(code)?;
        let name = if custom_name.trim().is_empty() { payload.name.clone() } else { custom_name.trim().to_string() };
        // сумісність з версіями на кшталт «Forge 1.20.1» — Modrinth приймає лише чисті
        let mc = crate::versions::normalize_mc(&payload.mc).unwrap_or_else(|| payload.mc.clone());
        let loader = payload.loader.trim().to_lowercase();
        let (inst, inst_dir) = stage_import_instance(&name, &mc, &loader, &payload.loader_version)?;
        let root = PathBuf::from(crate::config::load().root_dir);
        let _ = root;
        let mods_dir = inst_dir.join("mods");
        fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

        // імпорт = заміна модів: чистимо теку mods() перед завантаженням
        wipe_mods(&inst_dir);

        let mut failed = Vec::new();
        let mut ok = 0usize;
        let total_files = payload.mods.len();
        emitter.emit("installing", 0, 0, total_files as u64, "files", "Завантаження модів…");

        for (idx, m) in payload.mods.iter().enumerate() {
            if loader == "vanilla" {
                failed.push(format!("{}: Vanilla не підтримує моди", m.name));
            } else {
                match crate::modrinth::install(&m.project_id, &mc, &loader, &mods_dir) {
                    Ok(files) => ok += files.len(),
                    Err(e) => failed.push(format!("{}: {e}", m.name)),
                }
            }
            let done = idx + 1;
            let pct = lerp_pct(0, 98, done, total_files);
            emitter.emit("installing", pct, done as u64, total_files as u64, "files", m.name.clone());
        }
        let mut cfg = crate::config::load();
        finish_import(&mut cfg.instances, &inst)?;
        cfg.active_instance = inst.id.clone();
        crate::config::save(&cfg).map_err(|e| e.to_string())?;
        emitter.emit("done", 100, total_files as u64, total_files as u64, "files", "Готово");
        Ok((inst, ok, failed))
    })();
    if let Err(ref e) = res {
        emitter.emit_error(e);
    }
    res
}
