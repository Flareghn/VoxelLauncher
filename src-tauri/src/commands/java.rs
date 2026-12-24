use super::{
    emit_dl, emit_dl_result, instance_path, is_within_allowed_dirs, reveal, slug, sysmem,
    utf8_tail, valid_id,
};
use crate::{
    cleaner,
    config::{self, Config, Instance},
    discord, downloader, friends, gallery, gpu, java, launch, mcserver, saves, versions,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, Manager};

#[tauri::command]
pub fn get_config() -> Config {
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
pub fn save_config(cfg: Config) -> Result<(), String> {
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
pub fn scan_versions() -> versions::ScanResult {
    let cfg = config::load();
    config::ensure_root(&cfg);
    versions::scan(Path::new(&cfg.root_dir))
}

#[tauri::command]
pub async fn check_java_installation() -> Vec<java::JavaInfo> {
    tauri::async_runtime::spawn_blocking(|| {
        let cfg = config::load();
        let root = std::path::PathBuf::from(&cfg.root_dir);
        java::detect_all(&root)
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub fn java_required_major(mc_version: String) -> u32 {
    let cfg = config::load();
    let manifest = Path::new(&cfg.root_dir)
        .join("versions")
        .join(&mc_version)
        .join(format!("{mc_version}.json"));
    if let Ok(raw) = fs::read_to_string(manifest) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(major) = versions::required_java(&v) {
                return major;
            }
        }
    }
    mcserver::java_major_for_mc(&mc_version)
}

#[tauri::command]
pub async fn install_java_runtime(app: AppHandle, major: u32, force: Option<bool>) -> Result<String, String> {
    let force = force.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        let root = std::path::PathBuf::from(&cfg.root_dir);
        let task_id = format!("java-{major}");
        let label = format!("Java {major}");
        let _cancel = downloader::CancelGuard::register(&task_id);
        let mut throttle = downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
        emit_dl(&app, &mut throttle, &task_id, &label, "java", "downloading", 0, 0, None);
        let java_path = downloader::ensure_java_force(&root, major, force, &|percent, message| {
            let _ = app.emit(
                "launch-progress",
                serde_json::json!({ "stage": "checking", "percent": percent, "message": message }),
            );
            let _ = app.emit(
                "download-progress",
                downloader::DownloadProgress {
                    id: task_id.clone(),
                    name: label.clone(),
                    item_type: "java".into(),
                    status: "downloading".into(),
                    downloaded_bytes: percent as u64,
                    total_bytes: 100,
                    percent: percent.min(100),
                    error: None,
                },
            );
        });
        match java_path {
            Ok(p) => {
                let path_str = p.to_string_lossy().into_owned();
                let mut updated_cfg = config::load();
                updated_cfg.java_runtimes.insert(major.to_string(), path_str.clone());
                if let Err(e) = config::save(&updated_cfg) {
                    eprintln!("[java] Не вдалося зберегти шлях Java {major} у config.json: {e}");
                }
                let _ = app.emit(
                    "launch-progress",
                    serde_json::json!({ "stage": "checking", "percent": 100, "message": format!("Java {major} встановлено") }),
                );
                emit_dl(&app, &mut throttle, &task_id, &label, "java", "done", 100, 100, None);
                let _ = app.emit("java-updated", java::detect_all(&root));
                // НЕ перезаписуємо глобальний cfg.java_path — автопідбір сам вибере Java 8/17/21/25 під кожну версію MC
                Ok(path_str)
            }
            Err(e) => {
                emit_dl_result(&app, &mut throttle, &task_id, &label, "java", (0, 0), &Err::<(), String>(e.clone()));
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn launch_game(app: AppHandle, instance_id: String) -> Result<(), String> {
    // завантаження блокуючі — виносимо з async-runtime
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<launch::GameState>();
        launch::start(&app, state.inner(), &instance_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn stop_game(app: AppHandle) -> Result<(), String> {
    // taskkill + watchdog — блокуючі дії, уникаємо головного потоку
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<launch::GameState>();
        launch::stop(&app, state.inner());
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn mc_versions() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(downloader::mc_release_versions)
        .await
        .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
pub struct HardwareProfileResult {
    pub profile: String,
    pub ram_min_mb: u32,
    pub ram_max_mb: u32,
    pub jvm_args: String,
    pub options_updated: bool,
    pub cpu_threads: usize,
    pub total_ram_mb: u64,
    pub summary: String,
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
pub fn apply_hardware_profile(instance_id: String, profile: String) -> Result<HardwareProfileResult, String> {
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
pub fn crash_dedupe_mods(instance_id: String) -> Result<Vec<String>, String> {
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
        let lower_full = name.to_lowercase();
        let lower = lower_full.strip_suffix(".jar").unwrap_or(&lower_full).to_string();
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
pub fn crash_disable_conflicting_mod(instance_id: String, hint: String) -> Result<Vec<String>, String> {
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
pub fn system_ram_mb() -> u64 {
    sysmem::total_mb()
}

/// Останні ~400 КБ logs/latest-game.log інстанції (через seek з кінця файлу без читання всього логу в RAM).
#[tauri::command]
pub fn read_game_log(instance_id: String) -> String {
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
    utf8_tail(&buf, max_bytes as usize)
}

// ------------------------------------------------------------------ GPU

#[tauri::command]
pub fn list_gpus() -> Vec<gpu::GpuInfo> {
    gpu::list()
}

#[tauri::command]
pub fn cpu_name() -> String {
    gpu::cpu_name()
}

#[tauri::command]
pub fn set_gpu_preference(java_path: String, mode: String) -> Result<(), String> {
    gpu::set_gpu_preference(&java_path, &mode)
}

// ------------------------------------------------------------------ cleaner

#[tauri::command]
pub async fn cleaner_scan(app: AppHandle) -> Vec<cleaner::UsageItem> {
    let cache = app.path().app_cache_dir().ok();
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        cleaner::scan(&cfg, cache)
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn cleaner_run(app: AppHandle) -> f64 {
    let cache = app.path().app_cache_dir().ok();
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load();
        cleaner::run(&cfg, cache) as f64 / 1_048_576.0
    })
    .await
    .unwrap_or(0.0)
}

#[tauri::command]
pub async fn cleaner_delete_item(app: AppHandle, path: String) -> Result<f64, String> {
    let cache = app.path().app_cache_dir().ok();
    tauri::async_runtime::spawn_blocking(move || cleaner::delete_path(&path, cache).map(|b| b as f64 / 1_048_576.0))
        .await
        .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ saves

#[tauri::command]
pub fn list_worlds(instance_id: String) -> Vec<saves::World> {
    if valid_id(&instance_id).is_err() {
        return Vec::new();
    }
    saves::list(&instance_path(&instance_id))
}

#[tauri::command]
pub fn backup_world(instance_id: String, folder: String) -> Result<String, String> {
    valid_id(&instance_id)?;
    saves::backup_world(&instance_path(&instance_id), &folder)
}

#[tauri::command]
pub fn list_world_backups(instance_id: String) -> Vec<saves::BackupInfo> {
    if valid_id(&instance_id).is_err() {
        return Vec::new();
    }
    saves::list_backups(&instance_path(&instance_id))
}

#[tauri::command]
pub fn restore_world_backup(instance_id: String, zip_path: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    let p = Path::new(&zip_path);
    if p.extension().and_then(|e| e.to_str()) != Some("zip") {
        return Err("Дозволено відновлювати лише .zip бекапи".into());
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
    saves::restore(&instance_path(&instance_id), &canon.to_string_lossy())
}

#[tauri::command]
pub fn delete_world_backup(zip_path: String) -> Result<(), String> {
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
pub fn backup_all_worlds(instance_id: String) -> usize {
    if valid_id(&instance_id).is_err() {
        return 0;
    }
    saves::backup_all(&instance_path(&instance_id))
}

#[tauri::command]
pub fn world_backups_dir(instance_id: String) -> Result<String, String> {
    valid_id(&instance_id)?;
    Ok(saves::backups_dir(&instance_path(&instance_id)).to_string_lossy().into_owned())
}

#[tauri::command]
pub fn open_world_backups_folder(instance_id: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    let dir = saves::backups_dir(&instance_path(&instance_id));
    fs::create_dir_all(&dir).map_err(|e| format!("Не вдалося створити теку бекапів: {e}"))?;
    reveal(&dir)
}

// ------------------------------------------------------------------ галерея

#[tauri::command]
pub fn list_screenshots(instance_id: String) -> Vec<gallery::Shot> {
    if valid_id(&instance_id).is_err() {
        return Vec::new();
    }
    gallery::list(&instance_path(&instance_id))
}

#[tauri::command]
pub fn read_image_b64(path: String) -> Result<String, String> {
    gallery::image_b64(&path)
}

#[tauri::command]
pub fn copy_image_clipboard(path: String) -> Result<(), String> {
    gallery::copy_clipboard(&path)
}

#[tauri::command]
pub fn open_folder(path: Option<String>) -> Result<(), String> {
    let cfg = config::load();
    let root_dir = PathBuf::from(&cfg.root_dir);
    let data_dir = config::voxeler_dir();
    let target = match path {
        Some(p) if !p.trim().is_empty() => {
            let candidate = PathBuf::from(p);
            let allowed = [root_dir.clone(), data_dir.clone()];
            if !is_within_allowed_dirs(&candidate, &allowed) {
                return Err("Дозволено відкривати лише теки всередині каталогу лаунчера".into());
            }
            candidate
        }
        _ => root_dir,
    };
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    reveal(&target)
}
