pub mod accounts;
pub mod cleaner;
pub mod conflict_detector;
pub mod config;
pub mod curseforge;
pub mod discord;
pub mod donations;
pub mod downloader;
pub mod friends;
pub mod gallery;
pub mod gpu;
pub mod heartbeat;
pub mod host;
pub mod installer;
pub mod java;
pub mod launch;
pub mod mcserver;
pub mod modpack_exporter;
pub mod modrinth;
pub mod monitor;
pub mod news;
pub mod saves;
pub mod skinsrv;
pub mod social;
pub mod updater;
pub mod versions;

use base64::{engine::general_purpose::STANDARD, Engine};
use config::{Config, Instance};
use serde::Serialize;
use std::{fs, path::{Path, PathBuf}};
use tauri::{AppHandle, Manager, State};

fn slug(s: &str) -> String {
    let t: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    t.trim_matches('-').to_string()
}

#[tauri::command]
fn get_config() -> Config {
    let mut cfg = config::load();
    config::ensure_root(&cfg);
    // перший запуск після оновлення: кожна вже встановлена версія стає інстанцією
    if cfg.instances.is_empty() {
        let mut used = std::collections::HashSet::new();
        for (idx, v) in versions::scan(Path::new(&cfg.root_dir)).versions.into_iter().enumerate() {
            let base = {
                let s = slug(&v.id);
                if s.is_empty() { format!("inst-{}", idx + 1) } else { s }
            };
            let mut id = base.clone();
            let mut n = 2usize;
            while !used.insert(id.clone()) {
                id = format!("{base}-{n}");
                n += 1;
            }
            cfg.instances.push(Instance {
                id,
                name: v.id.clone(),
                mc_version: v.mc_version,
                loader: v.loader,
                loader_version: String::new(),
                version_id: v.id,
            });
        }
        cfg.active_instance = cfg.instances.first().map(|i| i.id.clone()).unwrap_or_default();
        let _ = config::save(&cfg);
    } else {
        // одинична міграція: mc_version на кшталт «Forge 1.20.1» ламає фасет
        // Modrinth у mod store — замінюємо на чисту версію
        let mut migrated = false;
        for i in &mut cfg.instances {
            if i.mc_version.is_empty() {
                continue;
            }
            if let Some(mc) = versions::normalize_mc(&i.mc_version) {
                i.mc_version = mc;
                migrated = true;
            }
        }
        if migrated {
            let _ = config::save(&cfg);
        }
    }
    cfg
}

#[tauri::command]
fn save_config(cfg: Config) -> Result<(), String> {
    let res = config::save(&cfg);
    if res.is_ok() {
        friends::notify_social_changed();
        if cfg.drp_enabled {
            discord::init();
            discord::launcher_idle();
        } else {
            discord::clear();
        }
    }
    res
}

#[tauri::command]
fn scan_versions() -> versions::ScanResult {
    let cfg = config::load();
    config::ensure_root(&cfg);
    versions::scan(Path::new(&cfg.root_dir))
}

#[tauri::command]
async fn check_java_installation() -> Vec<java::JavaInfo> {
    java::detect()
}

#[tauri::command]
fn java_required_major(mc_version: String) -> u32 {
    mcserver::java_major_for_mc(&mc_version)
}

#[tauri::command]
async fn install_java_runtime(app: AppHandle, major: u32) -> Result<String, String> {
    use tauri::Emitter;
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let root = std::path::PathBuf::from(&cfg.root_dir);
        let java_path = downloader::ensure_java(&root, major, &|percent, message| {
            let _ = app.emit(
                "launch-progress",
                serde_json::json!({ "stage": "checking", "percent": percent, "message": message }),
            );
        });
        match java_path {
            Ok(p) => {
                let _ = app.emit(
                    "launch-progress",
                    serde_json::json!({ "stage": "checking", "percent": 100, "message": format!("Java {major} встановлено") }),
                );
                // НЕ перезаписуємо глобальний cfg.java_path — автопідбір сам вибере Java 8/17/21 під кожну версію MC
                Ok(p.to_string_lossy().into_owned())
            }
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn launch_game(app: AppHandle, instance_id: String) -> Result<(), String> {
    // завантаження блокуючі — виносимо з async-runtime
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<launch::GameState>();
        launch::start(&app, state.inner(), &instance_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn mc_versions() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(downloader::mc_release_versions)
        .await
        .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
struct HardwareProfileResult {
    profile: String,
    ram_min_mb: u32,
    ram_max_mb: u32,
    jvm_args: String,
    options_updated: bool,
    cpu_threads: usize,
    total_ram_mb: u64,
    summary: String,
}

fn patch_mc_options_txt(path: &Path, pairs: &[(&str, &str)]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(String::from).collect();
    for (k, v) in pairs {
        let prefix = format!("{k}:");
        let entry = format!("{k}:{v}");
        if let Some(line) = lines.iter_mut().find(|l| l.starts_with(&prefix)) {
            *line = entry;
        } else {
            lines.push(entry);
        }
    }
    let mut out = lines.join("\n");
    if !out.ends_with('\n') {
        out.push('\n');
    }
    fs::write(path, out).map_err(|e| format!("Не вдалося оновити options.txt: {e}"))
}

/// Конвертує фізичний розмір вікна у логічні пікселі для збереження (захист від HiDPI-розростання).
pub(crate) fn physical_to_logical_saved_size(width: u32, height: u32, scale_factor: f64) -> Option<(u32, u32)> {
    let scale = if scale_factor.is_finite() && scale_factor > 0.25 {
        scale_factor
    } else {
        1.0
    };
    let lw = (width as f64 / scale).round() as u32;
    let lh = (height as f64 / scale).round() as u32;
    if lw >= 980 && lh >= 620 {
        Some((lw.min(3840), lh.min(2160)))
    } else {
        None
    }
}

/// Чи використовує версія Minecraft булевий `ao:true/false` (1.19.4+ та нові річні версії 26.x).
pub(crate) fn mc_uses_boolean_ao(mc_version: &str) -> bool {
    let clean = versions::normalize_mc(mc_version).unwrap_or_else(|| mc_version.trim().to_string());
    let nums: Vec<u32> = clean
        .split('.')
        .take(3)
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    let major = *nums.first().unwrap_or(&1);
    if major >= 2 {
        return true;
    }
    let minor = *nums.get(1).unwrap_or(&20);
    let patch = *nums.get(2).unwrap_or(&0);
    minor > 19 || (minor == 19 && patch >= 4)
}

/// Безпечний розрахунок RAM для профілю оптимізації із гарантованим запасом для Windows.
pub(crate) fn calc_profile_ram(profile: &str, total_ram_mb: u64) -> Result<(u32, u32), String> {
    let round_512 = |mb: u64| -> u32 { ((mb / 512) * 512).max(1024) as u32 };
    // Завжди залишаємо мінімум 1.5 ГБ (для ≤6 ГБ ПК) або 2 ГБ (для >6 ГБ ПК) для ОС
    let os_reserve = if total_ram_mb <= 6144 { 1536 } else { 2048 };
    let safe_ceiling = total_ram_mb.saturating_sub(os_reserve).max(1024);

    let (target_pct, floor_mb, cap_mb, min_target) = match profile {
        "potato" => (45u64, 1536u64, 4096u64, 1024u32),
        "balance" => (55u64, 2048u64, 6144u64, 1536u32),
        "ultra" => (65u64, 3072u64, 12288u64, 2048u32),
        _ => return Err("Невідомий профіль оптимізації (очікується potato | balance | ultra)".into()),
    };

    let desired = (total_ram_mb * target_pct / 100).clamp(floor_mb, cap_mb);
    let max_mb = round_512(desired.min(safe_ceiling));
    let min_mb = min_target.min(max_mb);
    Ok((min_mb, max_mb))
}

/// Профіль оптимізації під залізо (potato | balance | ultra):
/// розраховує RAM + JVM-аргументи під залізо ПК та підкручує options.txt активної інстанції.
#[tauri::command]
fn apply_hardware_profile(instance_id: String, profile: String) -> Result<HardwareProfileResult, String> {
    let total_ram = sysmem::total_mb();
    let cpu_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let (ram_min_mb, ram_max_mb) = calc_profile_ram(&profile, total_ram)?;

    let mut cfg = config::load();
    let inst_mc = cfg
        .instances
        .iter()
        .find(|i| i.id == instance_id)
        .map(|i| i.mc_version.clone())
        .unwrap_or_default();
    let bool_ao = if inst_mc.is_empty() { true } else { mc_uses_boolean_ao(&inst_mc) };
    let ao_off = if bool_ao { "false" } else { "0" };
    let ao_on = if bool_ao { "true" } else { "1" };

    let (jvm_args, opts, summary): (String, Vec<(&str, &str)>, String) =
        match profile.as_str() {
            "potato" => {
                let jvm = "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=20 -XX:G1ReservePercent=15 -XX:MaxGCPauseMillis=50 -XX:G1HeapRegionSize=16M -XX:+ParallelRefProcEnabled".to_string();
                let opts = vec![
                    ("renderDistance", "6"),
                    ("simulationDistance", "5"),
                    ("particles", "2"),
                    ("graphicsMode", "0"),
                    ("fancyGraphics", "false"),
                    ("renderClouds", "\"false\""),
                    ("ao", ao_off),
                    ("entityShadows", "false"),
                    ("entityDistanceScaling", "0.5"),
                    ("mipmapLevels", "0"),
                    ("biomeBlendRadius", "0"),
                    ("maxFps", "60"),
                ];
                let s = format!("Картопля: {} МБ RAM, G1GC, промальовка 6 чанків, мін. частинки", ram_max_mb);
                (jvm, opts, s)
            }
            "balance" => {
                let jvm = "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=20 -XX:G1ReservePercent=20 -XX:MaxGCPauseMillis=50 -XX:G1HeapRegionSize=32M -XX:+ParallelRefProcEnabled".to_string();
                let opts = vec![
                    ("renderDistance", "12"),
                    ("simulationDistance", "8"),
                    ("particles", "1"),
                    ("graphicsMode", "1"),
                    ("fancyGraphics", "true"),
                    ("renderClouds", "\"fast\""),
                    ("ao", ao_on),
                    ("entityShadows", "true"),
                    ("entityDistanceScaling", "1.0"),
                    ("mipmapLevels", "2"),
                    ("biomeBlendRadius", "2"),
                    ("maxFps", "120"),
                ];
                let s = format!("Баланс: {} МБ RAM, G1GC, промальовка 12 чанків, збалансована графіка", ram_max_mb);
                (jvm, opts, s)
            }
            "ultra" => {
                let jvm = if total_ram >= 16384 && cpu_threads >= 6 {
                    "-XX:+UseZGC -XX:+ZGenerational -XX:+AlwaysPreTouch".to_string()
                } else {
                    "-XX:+UseG1GC -XX:+AlwaysPreTouch -XX:G1NewSizePercent=30 -XX:G1ReservePercent=20 -XX:MaxGCPauseMillis=35 -XX:G1HeapRegionSize=32M -XX:+ParallelRefProcEnabled".to_string()
                };
                let gc_label = if jvm.contains("UseZGC") { "ZGC" } else { "G1GC+" };
                let opts = vec![
                    ("renderDistance", "20"),
                    ("simulationDistance", "12"),
                    ("particles", "0"),
                    ("graphicsMode", "1"),
                    ("fancyGraphics", "true"),
                    ("renderClouds", "\"true\""),
                    ("ao", ao_on),
                    ("entityShadows", "true"),
                    ("entityDistanceScaling", "1.5"),
                    ("mipmapLevels", "4"),
                    ("biomeBlendRadius", "5"),
                    ("maxFps", "260"),
                ];
                let s = format!("Ультра: {} МБ RAM, {gc_label}, промальовка 20 чанків, макс. деталізація", ram_max_mb);
                (jvm, opts, s)
            }
            _ => return Err("Невідомий профіль оптимізації (очікується potato | balance | ultra)".into()),
        };

    cfg.ram_min_mb = ram_min_mb;
    cfg.ram_max_mb = ram_max_mb;
    cfg.jvm_args = jvm_args.clone();
    cfg.performance_profile = profile.clone();
    config::save(&cfg)?;

    let mut options_updated = false;
    if !instance_id.trim().is_empty() && valid_id(&instance_id).is_ok() {
        let opt_path = instance_path(&instance_id).join("options.txt");
        patch_mc_options_txt(&opt_path, &opts)?;
        options_updated = true;
    }

    Ok(HardwareProfileResult {
        profile,
        ram_min_mb,
        ram_max_mb,
        jvm_args,
        options_updated,
        cpu_threads,
        total_ram_mb: total_ram,
        summary,
    })
}

/// Авто-лікування крашів: знаходить і вимикає дублікати JAR-модів у mods/ інстанції.
#[tauri::command]
fn crash_dedupe_mods(instance_id: String) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let mods_dir = instance_path(&instance_id).join("mods");
    if !mods_dir.exists() {
        return Ok(Vec::new());
    }
    // 1. Спроба знайти дублікати через метадані conflict_detector (точні mod_id)
    let mut groups: std::collections::HashMap<String, Vec<PathBuf>> = std::collections::HashMap::new();
    let rd = fs::read_dir(&mods_dir).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else { continue };
        if !name.to_lowercase().ends_with(".jar") {
            continue;
        }
        // нормалізований ключ: ім'я до першої цифри версії (-1.20, _v2 тощо)
        let lower = name.trim_end_matches(".jar").to_lowercase();
        let key = lower
            .split(|c: char| c == '-' || c == '_' || c == '+')
            .take_while(|seg| !seg.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
            .collect::<Vec<_>>()
            .join("-");
        let norm_key = if key.len() >= 3 { key } else { lower };
        groups.entry(norm_key).or_default().push(p);
    }

    let mut disabled = Vec::new();
    for (_, mut files) in groups {
        if files.len() <= 1 {
            continue;
        }
        // залишаємо найновіший за датою модифікації, решту вимикаємо (.jar.disabled)
        files.sort_by_key(|p| {
            fs::metadata(p)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        });
        for old in &files[..files.len() - 1] {
            let Some(fname) = old.file_name().and_then(|s| s.to_str()) else { continue };
            let target = mods_dir.join(format!("{fname}.disabled"));
            if fs::rename(old, &target).is_ok() {
                disabled.push(fname.to_string());
            }
        }
    }
    Ok(disabled)
}

/// Авто-лікування крашів: вимикає конфліктний мод у mods/ за підказкою (напр. optifine, rubidium, iris).
#[tauri::command]
fn crash_disable_conflicting_mod(instance_id: String, hint: String) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let needle = hint.trim().to_lowercase();
    if needle.is_empty() {
        return Err("Не вказано назву конфліктного мода".into());
    }
    let mods_dir = instance_path(&instance_id).join("mods");
    if !mods_dir.exists() {
        return Ok(Vec::new());
    }
    let mut disabled = Vec::new();
    let rd = fs::read_dir(&mods_dir).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else { continue };
        let lower = fname.to_lowercase();
        if lower.ends_with(".jar") && lower.contains(&needle) {
            let target = mods_dir.join(format!("{fname}.disabled"));
            if fs::rename(&p, &target).is_ok() {
                disabled.push(fname.to_string());
            }
        }
    }
    Ok(disabled)
}

#[tauri::command]
fn system_ram_mb() -> u64 {
    sysmem::total_mb()
}

fn instance_path(id: &str) -> PathBuf {
    config::instance_dir(Path::new(&config::load().root_dir), id)
}

fn valid_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return Err("Некоректний id інстанції".into());
    }
    Ok(())
}

/// Останні ~400 КБ logs/latest-game.log інстанції (через seek з кінця файлу без читання всього логу в RAM).
#[tauri::command]
fn read_game_log(instance_id: String) -> String {
    use std::io::{Read, Seek, SeekFrom};
    if valid_id(&instance_id).is_err() {
        return String::new();
    }
    let Ok(mut f) = fs::File::open(instance_path(&instance_id).join("logs").join("latest-game.log")) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let max_bytes: u64 = 400_000;
    if len > max_bytes {
        let _ = f.seek(SeekFrom::Start(len - max_bytes));
    }
    let mut buf = Vec::with_capacity(len.min(max_bytes) as usize);
    let _ = f.take(max_bytes).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

#[tauri::command]
fn list_mods(instance_id: String) -> Result<Vec<modrinth::ModFile>, String> {
    valid_id(&instance_id)?;
    Ok(modrinth::list_mods(&instance_path(&instance_id).join("mods")))
}

#[tauri::command]
fn toggle_mod(instance_id: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    modrinth::toggle_mod(&instance_path(&instance_id).join("mods"), &name)
}

#[tauri::command]
fn remove_mod(instance_id: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    modrinth::remove_mod(&instance_path(&instance_id).join("mods"), &name)
}

#[tauri::command]
async fn modrinth_install(instance_id: String, project_id: String, mc: String, loader: String) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join("mods");
    // авто-бакап світів перед зміною набору модів
    let inst_dir = instance_path(&instance_id);
    if inst_dir.join("saves").exists() {
        let n = saves::backup_all(&inst_dir);
        if n > 0 {
            let _ = fs::write(inst_dir.join("logs").join(".last-autobackup"), format!("{}\n", chrono_stamp()));
        }
    }
    tauri::async_runtime::spawn_blocking(move || modrinth::install(&project_id, &mc, &loader, &dir))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn curseforge_install(instance_id: String, mod_id: String, mc: String, loader: String) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join("mods");
    tauri::async_runtime::spawn_blocking(move || curseforge::install(&mod_id, &mc, &loader, &dir))
        .await
        .map_err(|e| e.to_string())?
}

fn chrono_stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

// ------------------------------------------------------------------ GPU

#[tauri::command]
fn list_gpus() -> Vec<gpu::GpuInfo> {
    gpu::list()
}

#[tauri::command]
fn cpu_name() -> String {
    gpu::cpu_name()
}

#[tauri::command]
fn set_gpu_preference(java_path: String, mode: String) -> Result<(), String> {
    gpu::set_gpu_preference(&java_path, &mode)
}

// ------------------------------------------------------------------ cleaner

#[tauri::command]
async fn cleaner_scan(app: tauri::AppHandle) -> Vec<cleaner::UsageItem> {
    let cache = app.path().app_cache_dir().ok();
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        cleaner::scan(&cfg, cache)
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
async fn cleaner_run(app: tauri::AppHandle) -> f64 {
    let cache = app.path().app_cache_dir().ok();
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        cleaner::run(&cfg, cache) as f64 / 1_048_576.0
    })
    .await
    .unwrap_or(0.0)
}

#[tauri::command]
async fn cleaner_delete_item(app: tauri::AppHandle, path: String) -> Result<f64, String> {
    let cache = app.path().app_cache_dir().ok();
    tauri::async_runtime::spawn_blocking(move || cleaner::delete_path(&path, cache).map(|b| b as f64 / 1_048_576.0))
        .await
        .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ saves

#[tauri::command]
fn list_worlds(instance_id: String) -> Vec<saves::World> {
    if valid_id(&instance_id).is_err() {
        return Vec::new();
    }
    saves::list(&instance_path(&instance_id))
}

#[tauri::command]
fn backup_world(instance_id: String, folder: String) -> Result<String, String> {
    valid_id(&instance_id)?;
    saves::backup_world(&instance_path(&instance_id), &folder)
}

#[tauri::command]
fn list_world_backups(instance_id: String) -> Vec<saves::BackupInfo> {
    if valid_id(&instance_id).is_err() {
        return Vec::new();
    }
    saves::list_backups(&instance_path(&instance_id))
}

#[tauri::command]
fn restore_world_backup(instance_id: String, zip_path: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    saves::restore(&instance_path(&instance_id), &zip_path)
}

#[tauri::command]
fn delete_world_backup(zip_path: String) -> Result<(), String> {
    let p = Path::new(&zip_path);
    if p.extension().and_then(|e| e.to_str()) != Some("zip") {
        return Err("Дозволено видаляти лише .zip бекапи".into());
    }
    let canon = fs::canonicalize(p).map_err(|e| e.to_string())?;
    let instances_root = fs::canonicalize(Path::new(&config::load().root_dir).join("instances"))
        .map_err(|e| e.to_string())?;
    let in_backups = canon.starts_with(&instances_root)
        && canon
            .parent()
            .and_then(|par| par.file_name())
            .and_then(|n| n.to_str())
            == Some("backups");
    if !in_backups {
        return Err("Шлях бекапу поза текою instances/*/backups".into());
    }
    fs::remove_file(&canon).map_err(|e| e.to_string())
}

#[tauri::command]
fn backup_all_worlds(instance_id: String) -> usize {
    if valid_id(&instance_id).is_err() {
        return 0;
    }
    saves::backup_all(&instance_path(&instance_id))
}

// ------------------------------------------------------------------ конфлікти модів

#[tauri::command]
fn detect_conflicts(instance_id: String) -> Vec<conflict_detector::Conflict> {
    if valid_id(&instance_id).is_err() {
        return Vec::new();
    }
    conflict_detector::scan(&instance_path(&instance_id).join("mods"))
}

// ------------------------------------------------------------- каталог контенту (моди/ресурспаки/шейдери)

/// Уніфікований пошук каталогу: kind = mod | resourcepack | shader,
/// source = modrinth | curseforge, sort = relevance | downloads | newest | updated,
/// page_size = 10 | 20 | 50, offset — початок сторінки. Повертає хіти + total для пагінації.
#[tauri::command]
async fn store_search(
    kind: String,
    source: String,
    query: String,
    mc: String,
    loader: String,
    category: String,
    sort: String,
    page_size: u32,
    offset: u32,
    client_filter: String,
    server_filter: String,
) -> Result<modrinth::SearchResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if source == "curseforge" {
            let cat: u32 = category.parse().unwrap_or(0);
            curseforge::search_kind(&kind, &query, &mc, &loader, cat, &sort, page_size, offset, &client_filter, &server_filter)
        } else {
            modrinth::search_ex(&kind, &query, &mc, &loader, &category, &sort, page_size, offset, &client_filter, &server_filter)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Цільова тека встановлення для типу контенту.
fn content_dir_name(kind: &str) -> Result<&'static str, String> {
    match kind {
        "mod" => Ok("mods"),
        "resourcepack" => Ok("resourcepacks"),
        "shader" => Ok("shaderpacks"),
        _ => Err(format!("Невідомий тип контенту: {kind}")),
    }
}

/// Встановлення контенту з каталогу в цільову теку інстанції
/// (mods/ — моди, resourcepacks/ — ресурспаки, shaderpacks/ — шейдери).
#[tauri::command]
async fn store_install(
    instance_id: String,
    kind: String,
    source: String,
    project_id: String,
    mc: String,
    loader: String,
) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let dir_name = content_dir_name(&kind)?;
    let dir = instance_path(&instance_id).join(dir_name);
    tauri::async_runtime::spawn_blocking(move || {
        match (kind.as_str(), source.as_str()) {
            ("mod", "curseforge") => curseforge::install(&project_id, &mc, &loader, &dir),
            ("mod", _) => modrinth::install(&project_id, &mc, &loader, &dir),
            (_, "curseforge") => curseforge::install_pack(&kind, &project_id, &mc, &dir),
            (_, _) => modrinth::install_pack(&kind, &project_id, &mc, &dir),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Деталі проєкту з каталогу (опис, галерея, версії) — для сторінки «як на Modrinth».
#[tauri::command]
async fn store_project_details(source: String, id: String) -> Result<modrinth::ProjectDetails, String> {
    tauri::async_runtime::spawn_blocking(move || match source.as_str() {
        "modrinth" => modrinth::project_details(&id),
        _ => Err("Деталі доступні лише для Modrinth".into()),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Встановлення конкретної версії контенту з каталогу.
#[tauri::command]
async fn store_install_version(
    instance_id: String,
    kind: String,
    source: String,
    project_id: String,
    version_id: String,
    mc: String,
    loader: String,
) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let dir_name = content_dir_name(&kind)?;
    let dir = instance_path(&instance_id).join(dir_name);
    tauri::async_runtime::spawn_blocking(move || {
        if source == "modrinth" {
            modrinth::install_version(&project_id, &version_id, &mc, &loader, &dir)
        } else {
            Err("Встановлення конкретної версії доступне лише для Modrinth".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn store_list_installed(instance_id: String, kind: String) -> Result<Vec<modrinth::ModFile>, String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join(content_dir_name(&kind)?);
    Ok(if kind == "mod" { modrinth::list_mods(&dir) } else { modrinth::list_packs(&dir) })
}

/// Увімкнення/вимкнення контенту (перейменування на .disabled).
#[tauri::command]
fn store_toggle(instance_id: String, kind: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join(content_dir_name(&kind)?);
    modrinth::toggle_mod(&dir, &name)
}

/// Видалення контенту інстанції.
#[tauri::command]
fn store_remove(instance_id: String, kind: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join(content_dir_name(&kind)?);
    modrinth::remove_mod(&dir, &name)
}

/// Категорії CurseForge за classId (6 — моди, 12 — ресурспаки, 6552 — шейдери).
#[tauri::command]
async fn curseforge_categories(class_id: u32) -> Result<Vec<serde_json::Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        curseforge::categories_class(class_id)
            .map(|list| list.iter().map(|(id, name)| serde_json::json!({ "id": id, "name": name })).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Каталог популярних збірок: "modrinth" | "curseforge", сортування за завантаженнями.
#[tauri::command]
async fn catalog_modpacks(source: String, mc: String, offset: u32) -> Result<Vec<modrinth::Hit>, String> {
    tauri::async_runtime::spawn_blocking(move || match source.as_str() {
        "curseforge" => curseforge::popular_modpacks(&mc, offset),
        _ => modrinth::popular_modpacks(&mc, offset),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Встановлення модпака з каталогу в один клік (створює нову інстанцію).
#[tauri::command]
async fn install_modpack(
    source: String,
    project_id: String,
    mc: String,
    loader: String,
    name: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (inst, ok, failed) = modpack_exporter::install_modpack(&source, &project_id, &mc, &loader, &name)?;
        Ok(serde_json::json!({ "instance": inst, "installed": ok, "failed": failed }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Імпорт збірки з файлу (.mrpack або .zip модпака CurseForge) з авто-детектом формату.
#[tauri::command]
async fn import_modpack_file(path: String, name: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let lower = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let res = if lower == "mrpack" {
            modpack_exporter::import_mrpack(p, &name)
        } else {
            // .zip: спершу пробуємо CurseForge-модпак, потім .mrpack-всередині-zip
            match modpack_exporter::import_curseforge_zip(p, &name) {
                Ok(r) => Ok(r),
                Err(cf_err) => modpack_exporter::import_mrpack(p, &name).map_err(|_| cf_err),
            }
        };
        let (inst, ok, failed) = res?;
        Ok(serde_json::json!({ "instance": inst, "installed": ok, "failed": failed }))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ монітор

#[tauri::command]
fn monitor_resolution(app: AppHandle) -> (u32, u32) {
    monitor::detect(&app).as_tuple()
}

// ------------------------------------------------------------------ друзі (5-значний ID)

// Друзі ходять на сервер релею (таймаут 5 с) — теж поза головним потоком.

#[tauri::command]
fn friend_my_id() -> u32 {
    friends::my_id()
}

#[tauri::command]
async fn friends_list() -> Vec<config::Friend> {
    tauri::async_runtime::spawn_blocking(friends::list)
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn friend_add(id: u32) -> Result<config::Friend, String> {
    tauri::async_runtime::spawn_blocking(move || friends::add(id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_remove(id: u32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::remove(id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_requests() -> serde_json::Value {
    tauri::async_runtime::spawn_blocking(friends::requests)
        .await
        .unwrap_or(serde_json::json!({ "incoming": [], "outgoing": [] }))
}

#[tauri::command]
async fn friend_respond(from: u32, accept: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::respond(from, accept))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_register() -> Result<friends::DeviceIdentity, String> {
    tauri::async_runtime::spawn_blocking(friends::register_device)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_search(code: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || friends::search_by_code(&code))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_request(code: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || friends::request_by_code(&code))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_respond_code(code: String, accept: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::respond_by_code(&code, accept))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_delete_code(code: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || friends::delete_by_code(&code))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn friend_heartbeat_now(app: AppHandle) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || friends::heartbeat_once(Some(&app)))
        .await
        .map_err(|e| e.to_string())?
}

/// Фронтенд готовий → показати головне вікно і знищити сплеш (звільнити WebView2).
#[tauri::command]
async fn frontend_ready(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
    if let Some(w) = app.get_webview_window("splash") {
        let _ = w.destroy();
    }
}

/// Відкриває сторінку проєкту (Modrinth/CurseForge) у вбудованому вікні.
#[tauri::command]
async fn get_donations_leaderboard() -> donations::DonationsState {
    tauri::async_runtime::spawn_blocking(donations::fetch_leaderboard)
        .await
        .unwrap_or_else(|_| donations::parse_leaderboard_json(&serde_json::Value::Null, donations::DEFAULT_MONOBANK_JAR_URL))
}

#[tauri::command]
fn build_monobank_pay_url(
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
async fn open_external_url(url: String) -> Result<(), String> {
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
fn online_count() -> u64 {
    heartbeat::last_count()
}

#[tauri::command]
fn relaunch_app(app: AppHandle) {
    app.restart();
}

// ------------------------------------------------------------------ самооновлення (GitHub Releases)

#[tauri::command]
async fn check_github_update() -> Result<updater::UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(updater::check_github_update)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_self_update(app: AppHandle, download_url: String, expected_size: u64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || updater::install_self_update(&app, download_url, expected_size))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_modpack(
    instance_id: String,
    mode: String,
    out_path: String,
) -> Result<modpack_exporter::ExportResult, String> {
    valid_id(&instance_id)?;
    let cfg = config::load();
    let root = PathBuf::from(&cfg.root_dir);
    let inst = cfg
        .instances
        .iter()
        .find(|i| i.id == instance_id)
        .cloned()
        .ok_or("Інстанцію не знайдено")?;
    tauri::async_runtime::spawn_blocking(move || {
        if mode == "zip" {
            modpack_exporter::export_zip(&root, &inst, Path::new(&out_path))
        } else {
            modpack_exporter::export_mrpack(&root, &inst, Path::new(&out_path))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn create_share_code(instance_id: String) -> Result<String, String> {
    valid_id(&instance_id)?;
    let cfg = config::load();
    let root = PathBuf::from(&cfg.root_dir);
    let inst = cfg
        .instances
        .iter()
        .find(|i| i.id == instance_id)
        .cloned()
        .ok_or("Інстанцію не знайдено")?;
    tauri::async_runtime::spawn_blocking(move || modpack_exporter::create_share_code(&root, &inst))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn import_share_code(code: String, name: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (inst, ok, failed) = modpack_exporter::import_share_code(&code, &name)?;
        Ok(serde_json::json!({ "instance": inst, "installed": ok, "failed": failed }))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ галерея

#[tauri::command]
fn list_screenshots(instance_id: String) -> Vec<gallery::Shot> {
    if valid_id(&instance_id).is_err() {
        return Vec::new();
    }
    gallery::list(&instance_path(&instance_id))
}

#[tauri::command]
fn read_image_b64(path: String) -> Result<String, String> {
    gallery::image_b64(&path)
}

#[tauri::command]
fn copy_image_clipboard(path: String) -> Result<(), String> {
    gallery::copy_clipboard(&path)
}

// ------------------------------------------------------------------ новини

#[tauri::command]
async fn fetch_news(url: Option<String>) -> Result<Vec<news::NewsItem>, String> {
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
fn social_start(app: tauri::AppHandle, name: String, status: String, state: State<'_, social::SocialHandle>) -> Result<(), String> {
    social::start(app, &state.0, &name, &status)
}

#[tauri::command]
fn social_stop(state: State<'_, social::SocialHandle>) {
    social::stop(&state.0)
}

#[tauri::command]
fn social_send(peer_addr: String, text: String, state: State<'_, social::SocialHandle>) -> Result<(), String> {
    let g = state.0.lock().map_err(|_| "lock")?;
    let Some(st) = g.as_ref() else { return Err("Соціальну панель не ввімкнено".into()) };
    social::send_to(&peer_addr, &st.id, &st.name, &text)
}

// ------------------------------------------------------------------ host-a-world

// Мережеві UPnP-виклики з таймаутами по 5+ с — тільки поза головним потоком.

#[tauri::command]
async fn host_world_start(app: AppHandle, port: u16) -> Result<host::HostInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<host::HostHandle>();
        host::start(&state.inner().0, port)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn host_world_stop(app: AppHandle, port: u16) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<host::HostHandle>();
        host::stop(&state.inner().0, port);
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn parse_invite_code(code: String) -> Result<serde_json::Value, String> {
    let (ip, port) = host::parse_invite(&code)?;
    Ok(serde_json::json!({ "ip": ip, "port": port }))
}

// ------------------------------------------------------------------ локальні Minecraft-сервери

/// Список підтримуваних релізних версій Minecraft для вибраного серверного ядра.
#[tauri::command]
async fn server_core_versions(core: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || mcserver::core_versions(&core))
        .await
        .map_err(|e| e.to_string())?
}

/// Quick Create: завантажує jar ядра, створює eula.txt і server.properties, додає в конфіг.
#[tauri::command]
async fn server_quick_create(name: String, mc_version: String, core: String, ram_mb: u32, port: u16) -> Result<config::McServer, String> {
    tauri::async_runtime::spawn_blocking(move || mcserver::create(&name, &mc_version, &core, ram_mb, port))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn server_list() -> Vec<config::McServer> {
    config::load().servers
}

#[tauri::command]
async fn server_start(app: AppHandle, id: String) -> Result<(), String> {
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
async fn server_stop(app: AppHandle, id: String) -> Result<(), String> {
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
async fn server_restart(app: AppHandle, id: String) -> Result<(), String> {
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
async fn server_install_store_item(server_id: String, source: String, project_id: String) -> Result<Vec<String>, String> {
    valid_id(&server_id)?;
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
        if source == "curseforge" && matches!(srv.core.as_str(), "fabric" | "forge") {
            curseforge::install(&project_id, &srv.mc_version, &srv.core, &dir)
        } else {
            modrinth::install(&project_id, &srv.mc_version, &srv.core, &dir)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Увімкнення/вимкнення мода або плагіна локального сервера (.jar ↔ .jar.disabled).
#[tauri::command]
fn server_toggle_file(id: String, name: String) -> Result<(), String> {
    valid_id(&id)?;
    let cfg = config::load();
    let srv = cfg.servers.iter().find(|s| s.id == id).ok_or("Сервер не знайдено")?;
    let dir = mcserver::server_dir(Path::new(&cfg.root_dir), &srv.id);
    mcserver::toggle_file_in(&srv.core, &dir, &name)
}

/// Видалення сервера (конфіг + тека).
#[tauri::command]
async fn server_remove(app: AppHandle, id: String) -> Result<(), String> {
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
async fn server_send(app: AppHandle, id: String, line: String) -> Result<(), String> {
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
fn server_running(app: AppHandle, id: String) -> bool {
    if valid_id(&id).is_err() {
        return false;
    }
    let state = app.state::<mcserver::ServerState>();
    mcserver::is_running(state.inner(), &id)
}

/// RAM (МБ) та CPU (%) процесу сервера.
#[tauri::command]
async fn server_stats(app: AppHandle, id: String) -> Result<(f64, f64), String> {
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
fn server_logs(app: AppHandle, id: String) -> String {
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
    let start = bytes.len().saturating_sub(100_000);
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

/// server.properties інстанції сервера (key=value).
#[tauri::command]
fn server_properties_get(id: String) -> Vec<(String, String)> {
    if valid_id(&id).is_err() {
        return Vec::new();
    }
    let cfg = config::load();
    mcserver::properties_get(&mcserver::server_dir(Path::new(&cfg.root_dir), &id))
}

/// Збереження server.properties (key=value, з збереженням коментарів).
#[tauri::command]
async fn server_properties_save(id: String, props: Vec<(String, String)>) -> Result<(), String> {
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
fn server_list_files(id: String) -> Vec<modrinth::ModFile> {
    let cfg = config::load();
    let root = Path::new(&cfg.root_dir);
    match cfg.servers.iter().find(|s| s.id == id) {
        Some(srv) => mcserver::list_files(&srv.core, &mcserver::server_dir(root, &id)),
        None => Vec::new(),
    }
}

/// Додавання мода/плагіна копіюванням з обраного файлу.
#[tauri::command]
async fn server_add_file(id: String, src: String) -> Result<String, String> {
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
async fn server_delete_file(id: String, name: String) -> Result<(), String> {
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
fn server_open_folder(id: String) -> Result<(), String> {
    valid_id(&id)?;
    let cfg = config::load();
    let dir = mcserver::server_dir(Path::new(&cfg.root_dir), &id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    reveal(&dir)
}

/// Локальна IP-адреса ПК для підключення друзів.
#[tauri::command]
fn server_local_ip() -> Option<String> {
    mcserver::local_ip()
}

mod sysmem {
    #[cfg(windows)]
    pub fn total_mb() -> u64 {
        #[repr(C)]
        struct MemStatus {
            length: u32,
            load: u32,
            total_phys: u64,
            avail_phys: u64,
            total_page: u64,
            avail_page: u64,
            total_virtual: u64,
            avail_virtual: u64,
            avail_ext: u64,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(buf: *mut MemStatus) -> i32;
        }
        let mut m = MemStatus {
            length: std::mem::size_of::<MemStatus>() as u32,
            load: 0,
            total_phys: 0,
            avail_phys: 0,
            total_page: 0,
            avail_page: 0,
            total_virtual: 0,
            avail_virtual: 0,
            avail_ext: 0,
        };
        // SAFETY: структура відповідає MEMORYSTATUSEX, length заповнено
        if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
            m.total_phys / (1024 * 1024)
        } else {
            16384
        }
    }
    #[cfg(not(windows))]
    pub fn total_mb() -> u64 {
        16384
    }
}

#[tauri::command]
async fn stop_game(app: AppHandle) -> Result<(), String> {
    // taskkill + watchdog — блокуючі дії, уникаємо головного потоку
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<launch::GameState>();
        launch::stop(&app, state.inner());
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(windows)]
fn reveal(p: &Path) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(p)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
#[cfg(not(windows))]
fn reveal(p: &Path) -> Result<(), String> {
    Err(format!("Відкрий теку вручну: {}", p.display()))
}

#[tauri::command]
fn open_folder(path: Option<String>) -> Result<(), String> {
    let target = PathBuf::from(path.unwrap_or_else(|| config::load().root_dir));
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    reveal(&target)
}

// ------------------------------------------------------------------ скіни акаунтів (sync)

fn skin_b64(p: &Path) -> Option<String> {
    fs::read(p).ok().map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

#[derive(Serialize)]
struct SkinState {
    /// Увімкнено синхронізацію скінів між акаунтами
    sync: bool,
    /// Скін поточного контексту (sync ? спільний : активний акаунт)
    skin: Option<String>,
    /// Спільний синхронізований скін
    shared_skin: Option<String>,
    /// Індивідуальний скін кожного акаунта (data URL або null)
    account_skins: std::collections::HashMap<String, Option<String>>,
}

/// Повний стан скінів: спільний скін, скіни кожного акаунта та режим sync.
#[tauri::command]
fn get_skin_state() -> SkinState {
    let cfg = config::load();
    let shared = skin_b64(&config::shared_skin_path());
    let mut account_skins = std::collections::HashMap::new();
    for a in &cfg.accounts {
        account_skins.insert(a.clone(), skin_b64(&config::account_skin_path(a)));
    }
    let skin = skin_b64(&config::current_skin_path(&cfg));
    SkinState { sync: cfg.skin_sync, skin, shared_skin: shared, account_skins }
}

/// Перемикач «Синхронізувати скіни між аккаунтами».
#[tauri::command]
fn set_skin_sync(on: bool) -> Result<(), String> {
    let mut cfg = config::load();
    cfg.skin_sync = on;
    config::save(&cfg)
}

/// Перевірка PNG-скіну/плаща та запис у цільовий файл.
fn write_png_checked(src: &str, dest: &Path, cape: bool) -> Result<(), String> {
    let bytes = fs::read(src).map_err(|e| format!("Не вдалося прочитати файл: {e}"))?;
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[..8] != SIG {
        return Err("Файл не є PNG".into());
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
    fs::create_dir_all(config::skins_dir()).map_err(|e| e.to_string())?;
    fs::write(dest, &bytes).map_err(|e| e.to_string())
}

/// Імпорт скіну: sync ON → спільний скін (для всіх акаунтів), sync OFF → скін активного акаунта.
#[tauri::command]
fn import_skin(src: String) -> Result<String, String> {
    let cfg = config::load();
    let dest = config::current_skin_path(&cfg);
    write_png_checked(&src, &dest, false)?;
    skin_b64(&dest).ok_or_else(|| "Не вдалося прочитати скін".into())
}

/// Скидання скіну до стандартного: за вибраною моделлю (Classic → Стів, Slim → Алекс)
/// вбудований стандартний скін записується в поточний слот (sync → спільний, інакше акаунт).
/// Кастомні скіни інших акаунтів не чіпаються. Повертає data URL нового скіну.
#[tauri::command]
fn reset_skin(model: Option<String>) -> Result<String, String> {
    let cfg = config::load();
    let model = model.unwrap_or_else(|| config::current_model(&cfg).to_string());
    let dest = config::current_skin_path(&cfg);
    fs::create_dir_all(config::skins_dir()).map_err(|e| e.to_string())?;
    fs::write(&dest, config::default_skin_png(&model)).map_err(|e| e.to_string())?;
    skin_b64(&dest).ok_or_else(|| "Не вдалося прочитати скін".into())
}

/// Плащ поточного контексту (sync ? спільний : активний акаунт).
#[tauri::command]
fn get_cape() -> Option<String> {
    let cfg = config::load();
    skin_b64(&config::current_cape_path(&cfg))
}

#[tauri::command]
fn import_cape(src: String) -> Result<String, String> {
    let cfg = config::load();
    let dest = config::current_cape_path(&cfg);
    write_png_checked(&src, &dest, true)?;
    skin_b64(&dest).ok_or_else(|| "Не вдалося прочитати плащ".into())
}

#[tauri::command]
fn reset_cape() -> Result<(), String> {
    let cfg = config::load();
    let p = config::current_cape_path(&cfg);
    if p.exists() {
        fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ------------------------------------------------------------------ мультиакаунтна авторизація

#[tauri::command]
fn accounts_list() -> Vec<accounts::AccountPublic> {
    accounts::list_public()
}

#[tauri::command]
fn accounts_add_offline(username: String) -> Result<accounts::AccountPublic, String> {
    accounts::add_offline(&username)
}

#[tauri::command]
fn accounts_select(account_id: String) -> Result<accounts::AccountPublic, String> {
    accounts::select_account(&account_id)
}

#[tauri::command]
fn accounts_remove(account_id: String) -> Result<Vec<accounts::AccountPublic>, String> {
    accounts::remove_account(&account_id)
}

#[tauri::command]
async fn auth_elyby_login(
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
async fn auth_elyby_refresh(account_id: String) -> Result<accounts::AccountPublic, String> {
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
async fn auth_microsoft_start() -> Result<accounts::MsDeviceCode, String> {
    tauri::async_runtime::spawn_blocking(accounts::microsoft_start)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn auth_microsoft_poll(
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
fn auth_microsoft_cancel() {
    accounts::microsoft_cancel_poll();
}

#[tauri::command]
async fn auth_microsoft_refresh(account_id: String) -> Result<accounts::AccountPublic, String> {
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(launch::GameState::default())
        .manage(social::SocialHandle::default())
        .manage(host::HostHandle(Default::default()))
        .manage(mcserver::ServerState::default())
        .setup(|app| {
            // Сплеш-вікно + головне вікно створюємо програмно, щоб спочатку
            // показати чорний екран з «Запуск лаунчера» замість білого спалаху.
            use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
            // Очистити старий бінарник після оновлення
            updater::cleanup_old_update();
            let cfg = config::load();
            let oled = cfg.oled;
            let oled_q = if oled { "1" } else { "0" };
            let splash_url = format!("splash.html?oled={oled_q}");
            let bg = if oled {
                tauri::utils::config::Color(0, 0, 0, 255)
            } else {
                tauri::utils::config::Color(9, 9, 11, 255)
            };
            let _ = WebviewWindowBuilder::new(app, "splash", WebviewUrl::App(splash_url.into()))
                .title("Voxel Launcher")
                .inner_size(420.0, 220.0)
                .center()
                .decorations(false)
                .background_color(bg)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .focused(false)
                .build();
            let _ = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Voxel Launcher")
                .inner_size(1380.0, 820.0)
                .min_inner_size(1180.0, 700.0)
                .center()
                .decorations(false)
                .background_color(bg)
                .visible(false)
                .build();
            // відновити розмір/стан вікна з минулого запуску (у логічних пікселях, без блокування min_size)
            if let Some(w) = app.get_webview_window("main") {
                if cfg.launcher_maximized {
                    let _ = w.maximize();
                } else if cfg.launcher_width >= 980 && cfg.launcher_height >= 620 {
                    let lw = cfg.launcher_width.clamp(1180, 3840) as f64;
                    let lh = cfg.launcher_height.clamp(700, 2160) as f64;
                    let _ = w.set_size(tauri::Size::Logical(tauri::LogicalSize::new(lw, lh)));
                    let _ = w.center();
                }
            }
            // зберігати розмір/стан вікна при закритті у логічних пікселях (з урахуванням scale_factor)
            if let Some(w) = app.get_webview_window("main") {
                let w2 = w.clone();
                w.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { .. } = event {
                        let mut cfg = config::load();
                        let scale = w2.scale_factor().unwrap_or(1.0);
                        if let Ok(size) = w2.inner_size() {
                            if let Some((lw, lh)) = physical_to_logical_saved_size(size.width, size.height, scale) {
                                cfg.launcher_width = lw;
                                cfg.launcher_height = lh;
                            }
                        }
                        cfg.launcher_maximized = w2.is_maximized().unwrap_or(false);
                        let _ = config::save(&cfg);
                    }
                });
            }
            // Discord Rich Presence (лише якщо увімкнено в налаштуваннях)
            if cfg.drp_enabled {
                discord::init();
                discord::launcher_idle();
            }
            // анонімна телеметрія присутності (heartbeat 45 с)
            heartbeat::spawn(app.handle().clone());
            // живий статус друзів по HWID (heartbeat 20 с + миттєво при старті/виході гри)
            friends::spawn_heartbeat(app.handle().clone());
            // автоочистка за правилами користувача
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                cleaner::auto(&handle);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            scan_versions,
            check_java_installation,
            java_required_major,
            install_java_runtime,
            launch_game,
            mc_versions,
            system_ram_mb,
            read_game_log,
            list_mods,
            toggle_mod,
            remove_mod,
            modrinth_install,
            curseforge_install,
            store_search,
            store_install,
            store_project_details,
            store_install_version,
            store_list_installed,
            store_toggle,
            store_remove,
            curseforge_categories,
            catalog_modpacks,
            install_modpack,
            import_modpack_file,
            stop_game,
            open_folder,
            get_skin_state,
            set_skin_sync,
            import_skin,
            reset_skin,
            get_cape,
            import_cape,
            reset_cape,
            // екосистема 1.2
            list_gpus,
            cpu_name,
            set_gpu_preference,
            cleaner_scan,
            cleaner_run,
            cleaner_delete_item,
            list_worlds,
            backup_world,
            list_world_backups,
            restore_world_backup,
            delete_world_backup,
            backup_all_worlds,
            detect_conflicts,
            export_modpack,
            create_share_code,
            import_share_code,
            list_screenshots,
            read_image_b64,
            copy_image_clipboard,
            fetch_news,
            social_start,
            social_stop,
            social_send,
            host_world_start,
            host_world_stop,
            parse_invite_code,
            // екосистема 1.3
            monitor_resolution,
            friend_my_id,
            friends_list,
            friend_add,
            friend_remove,
            friend_requests,
            friend_respond,
            friend_register,
            friend_search,
            friend_request,
            friend_respond_code,
            friend_delete_code,
            friend_heartbeat_now,
            frontend_ready,
            get_donations_leaderboard,
            build_monobank_pay_url,
            open_external_url,
            online_count,
            relaunch_app,
            check_github_update,
            install_self_update,
            // екосистема 1.4
            server_core_versions,
            server_quick_create,
            server_list,
            server_start,
            server_stop,
            server_restart,
            server_remove,
            server_send,
            server_running,
            server_stats,
            server_logs,
            server_properties_get,
            server_properties_save,
            server_list_files,
            server_add_file,
            server_delete_file,
            server_open_folder,
            server_local_ip,
            server_install_store_item,
            server_toggle_file,
            apply_hardware_profile,
            crash_dedupe_mods,
            crash_disable_conflicting_mod,
            // мультиакаунтна авторизація
            accounts_list,
            accounts_add_offline,
            accounts_select,
            accounts_remove,
            auth_elyby_login,
            auth_elyby_refresh,
            auth_microsoft_start,
            auth_microsoft_poll,
            auth_microsoft_cancel,
            auth_microsoft_refresh
        ])
        .build(tauri::generate_context!())
        .expect("помилка запуску Voxel Launcher")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                let srv = app.state::<mcserver::ServerState>();
                mcserver::stop_all(srv.inner());
                let soc = app.state::<social::SocialHandle>();
                social::stop(&soc.0);
                let host_state = app.state::<host::HostHandle>();
                let ports: Vec<u16> = host_state.0.lock().map(|g| g.clone()).unwrap_or_default();
                for p in ports {
                    host::stop(&host_state.0, p);
                }
            }
        });
}

#[cfg(test)]
mod pure_tests {
    use super::*;

    #[test]
    fn slug_normalizes_names() {
        assert_eq!(slug("My Pack"), "my-pack");
        assert_eq!(slug("  Hello-World  "), "hello-world");
        assert_eq!(slug("Пак!!! 1.20"), "1-20", "нелатинські символи та знаки стають тире, крайні тире зрізаються");
        assert_eq!(slug(""), "", "порожній рядок — порожній slug");
        assert_eq!(slug("ABC"), "abc");
    }

    #[test]
    fn valid_id_rejects_path_tricks() {
        assert!(valid_id("normal-id").is_ok());
        assert!(valid_id("a/b").is_err(), "слеш — спроба виходу з теки");
        assert!(valid_id("a\\b").is_err(), "backslash — те саме на Windows");
        assert!(valid_id("a..b").is_err(), "крапки — підйом по дереву");
        assert!(valid_id("").is_err());
    }

    #[test]
    fn chrono_stamp_is_unix_seconds() {
        let s = chrono_stamp();
        let n: u64 = s.parse().unwrap_or(0);
        assert!(n > 1_600_000_000, "штамп має бути поточним unix-часом у секундах ({s})");
    }

    #[test]
    fn content_dir_name_maps_kinds() {
        // типи в однині — саме такими їх шле UI
        for kind in ["mod", "resourcepack", "shader"] {
            assert!(content_dir_name(kind).is_ok());
        }
        assert!(content_dir_name("../etc").is_err());
        assert!(content_dir_name("hax").is_err());
        assert!(content_dir_name("").is_err());
    }

    #[test]
    fn hidpi_physical_to_logical_saved_size() {
        // 100% DPI: 1380×820 лишається 1380×820
        assert_eq!(physical_to_logical_saved_size(1380, 820, 1.0), Some((1380, 820)));
        // 150% DPI: фізичні 2070×1230 → логічні 1380×820 (не розростається!)
        assert_eq!(physical_to_logical_saved_size(2070, 1230, 1.5), Some((1380, 820)));
        // 125% DPI: фізичні 1725×1025 → логічні 1380×820
        assert_eq!(physical_to_logical_saved_size(1725, 1025, 1.25), Some((1380, 820)));
        // Згорнуте/занадто мале вікно відхиляється
        assert_eq!(physical_to_logical_saved_size(400, 300, 1.0), None);
    }

    #[test]
    fn hardware_profile_ram_safe_on_4gb_and_16gb() {
        // На 4 ГБ ПК жоден профіль не забирає 100% RAM (залишається ≥1.5 ГБ для Windows)
        for profile in ["potato", "balance", "ultra"] {
            let (min_mb, max_mb) = calc_profile_ram(profile, 4096).unwrap();
            assert!(min_mb <= max_mb);
            assert!(max_mb <= 2560, "{profile} on 4GB exceeded safe ceiling: {max_mb}");
        }
        // На 16 ГБ ПК профілі масштабуються логічно
        let (_, p16) = calc_profile_ram("potato", 16384).unwrap();
        let (_, b16) = calc_profile_ram("balance", 16384).unwrap();
        let (_, u16) = calc_profile_ram("ultra", 16384).unwrap();
        assert!(p16 <= b16 && b16 <= u16);
        assert!(u16 <= 12288);
    }

    #[test]
    fn mc_boolean_ao_version_detection() {
        assert!(!mc_uses_boolean_ao("1.12.2"));
        assert!(!mc_uses_boolean_ao("1.19.3"));
        assert!(mc_uses_boolean_ao("1.19.4"));
        assert!(mc_uses_boolean_ao("1.20.1"));
        assert!(mc_uses_boolean_ao("1.21.4"));
        assert!(mc_uses_boolean_ao("26.2"));
    }
}
