use super::{chrono_stamp, emit_dl, emit_dl_result, instance_path, valid_id};
use crate::{config, conflict_detector, curseforge, downloader, modpack_exporter, modrinth, saves};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::AppHandle;

/// Скасовує активне завантаження за `id` (ставиться `AtomicBool`, перериває цикл і видаляє `.part`).
#[tauri::command]
pub fn cancel_download(id: String) -> bool {
    downloader::cancel_download(&id)
}

#[tauri::command]
pub fn list_mods(instance_id: String) -> Result<Vec<modrinth::ModFile>, String> {
    valid_id(&instance_id)?;
    Ok(modrinth::list_mods(&instance_path(&instance_id).join("mods")))
}

#[tauri::command]
pub fn toggle_mod(instance_id: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    modrinth::toggle_mod(&instance_path(&instance_id).join("mods"), &name)
}

#[tauri::command]
pub fn remove_mod(instance_id: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    modrinth::remove_mod(&instance_path(&instance_id).join("mods"), &name)
}

#[tauri::command]
pub async fn modrinth_install(
    app: AppHandle,
    instance_id: String,
    project_id: String,
    mc: String,
    loader: String,
) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let inst_dir = instance_path(&instance_id);
    let dir = inst_dir.join("mods");
    tauri::async_runtime::spawn_blocking(move || {
        // авто-бакап світів перед зміною набору модів (у blocking-потоці, щоб не блокувати async runtime)
        if inst_dir.join("saves").exists() {
            let n = saves::backup_all(&inst_dir);
            if n > 0 {
                let _ = fs::write(inst_dir.join("logs").join(".last-autobackup"), format!("{}\n", chrono_stamp()));
            }
        }
        let _cancel = downloader::CancelGuard::register(&project_id);
        let mut throttle = downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
        let mut last_bytes = (0u64, 0u64);
        emit_dl(&app, &mut throttle, &project_id, &project_id, "mod", "downloading", 0, 0, None);
        let res = {
            let mut on_p = |d: u64, t: u64| {
                last_bytes = (d, t);
                emit_dl(&app, &mut throttle, &project_id, &project_id, "mod", "downloading", d, t, None);
            };
            modrinth::install_with_progress(&project_id, &mc, &loader, &dir, &mut on_p)
        };
        emit_dl_result(&app, &mut throttle, &project_id, &project_id, "mod", last_bytes, &res);
        res
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn curseforge_install(
    app: AppHandle,
    instance_id: String,
    mod_id: String,
    mc: String,
    loader: String,
) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join("mods");
    tauri::async_runtime::spawn_blocking(move || {
        let _cancel = downloader::CancelGuard::register(&mod_id);
        let mut throttle = downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
        let mut last_bytes = (0u64, 0u64);
        emit_dl(&app, &mut throttle, &mod_id, &mod_id, "mod", "downloading", 0, 0, None);
        let res = {
            let mut on_p = |d: u64, t: u64| {
                last_bytes = (d, t);
                emit_dl(&app, &mut throttle, &mod_id, &mod_id, "mod", "downloading", d, t, None);
            };
            curseforge::install_with_progress(&mod_id, &mc, &loader, &dir, &mut on_p)
        };
        emit_dl_result(&app, &mut throttle, &mod_id, &mod_id, "mod", last_bytes, &res);
        res
    })
    .await
    .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ конфлікти модів

#[tauri::command]
pub fn detect_conflicts(instance_id: String) -> Vec<conflict_detector::Conflict> {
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
pub async fn store_search(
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
pub(crate) fn content_dir_name(kind: &str) -> Result<&'static str, String> {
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
pub async fn store_install(
    app: AppHandle,
    instance_id: String,
    kind: String,
    source: String,
    project_id: String,
    mc: String,
    loader: String,
    name: Option<String>,
) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let dir_name = content_dir_name(&kind)?;
    let dir = instance_path(&instance_id).join(dir_name);
    let label = name.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| project_id.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _cancel = downloader::CancelGuard::register(&project_id);
        let mut throttle = downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
        let mut last_bytes = (0u64, 0u64);
        emit_dl(&app, &mut throttle, &project_id, &label, &kind, "downloading", 0, 0, None);
        let res = {
            let mut on_p = |d: u64, t: u64| {
                last_bytes = (d, t);
                emit_dl(&app, &mut throttle, &project_id, &label, &kind, "downloading", d, t, None);
            };
            match (kind.as_str(), source.as_str()) {
                ("mod", "curseforge") => curseforge::install_with_progress(&project_id, &mc, &loader, &dir, &mut on_p),
                ("mod", _) => modrinth::install_with_progress(&project_id, &mc, &loader, &dir, &mut on_p),
                (_, "curseforge") => curseforge::install_pack_with_progress(&kind, &project_id, &mc, &dir, &mut on_p),
                (_, _) => modrinth::install_pack_with_progress(&kind, &project_id, &mc, &dir, &mut on_p),
            }
        };
        emit_dl_result(&app, &mut throttle, &project_id, &label, &kind, last_bytes, &res);
        res
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Деталі проєкту з каталогу (опис, галерея, версії) — для сторінки «як на Modrinth».
#[tauri::command]
pub async fn store_project_details(source: String, id: String) -> Result<modrinth::ProjectDetails, String> {
    tauri::async_runtime::spawn_blocking(move || match source.as_str() {
        "modrinth" => modrinth::project_details(&id),
        _ => Err("Деталі доступні лише для Modrinth".into()),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Встановлення конкретної версії контенту з каталогу.
#[tauri::command]
pub async fn store_install_version(
    app: AppHandle,
    instance_id: String,
    kind: String,
    source: String,
    project_id: String,
    version_id: String,
    mc: String,
    loader: String,
    name: Option<String>,
) -> Result<Vec<String>, String> {
    valid_id(&instance_id)?;
    let dir_name = content_dir_name(&kind)?;
    let dir = instance_path(&instance_id).join(dir_name);
    let label = name.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| project_id.clone());
    tauri::async_runtime::spawn_blocking(move || {
        if source == "modrinth" {
            let _cancel = downloader::CancelGuard::register(&project_id);
            let mut throttle = downloader::ProgressThrottle::new(std::time::Duration::from_millis(120));
            let mut last_bytes = (0u64, 0u64);
            emit_dl(&app, &mut throttle, &project_id, &label, &kind, "downloading", 0, 0, None);
            let res = {
                let mut on_p = |d: u64, t: u64| {
                    last_bytes = (d, t);
                    emit_dl(&app, &mut throttle, &project_id, &label, &kind, "downloading", d, t, None);
                };
                modrinth::install_version_with_progress(&project_id, &version_id, &mc, &loader, &dir, &mut on_p)
            };
            emit_dl_result(&app, &mut throttle, &project_id, &label, &kind, last_bytes, &res);
            res
        } else {
            Err("Встановлення конкретної версії доступне лише для Modrinth".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn store_list_installed(instance_id: String, kind: String) -> Result<Vec<modrinth::ModFile>, String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join(content_dir_name(&kind)?);
    Ok(if kind == "mod" { modrinth::list_mods(&dir) } else { modrinth::list_packs(&dir) })
}

/// Увімкнення/вимкнення контенту (перейменування на .disabled).
#[tauri::command]
pub fn store_toggle(instance_id: String, kind: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join(content_dir_name(&kind)?);
    modrinth::toggle_mod(&dir, &name)
}

/// Видалення контенту інстанції.
#[tauri::command]
pub fn store_remove(instance_id: String, kind: String, name: String) -> Result<(), String> {
    valid_id(&instance_id)?;
    let dir = instance_path(&instance_id).join(content_dir_name(&kind)?);
    modrinth::remove_mod(&dir, &name)
}

/// Категорії CurseForge за classId (6 — моди, 12 — ресурспаки, 6552 — шейдери).
#[tauri::command]
pub async fn curseforge_categories(class_id: u32) -> Result<Vec<serde_json::Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        curseforge::categories_class(class_id)
            .map(|list| list.iter().map(|(id, name)| serde_json::json!({ "id": id, "name": name })).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Каталог популярних збірок: "modrinth" | "curseforge", сортування за завантаженнями.
#[tauri::command]
pub async fn catalog_modpacks(source: String, mc: String, offset: u32) -> Result<Vec<modrinth::Hit>, String> {
    tauri::async_runtime::spawn_blocking(move || match source.as_str() {
        "curseforge" => curseforge::popular_modpacks(&mc, offset),
        _ => modrinth::popular_modpacks(&mc, offset),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Посторінковий каталог збірок із загальною кількістю (`hits` + `total`) для «Завантажити ще»,
/// із підтримкою пошуку, категорії та сортування.
#[tauri::command]
pub async fn catalog_modpacks_page(
    source: String,
    mc: String,
    limit: u32,
    offset: u32,
    query: Option<String>,
    category: Option<String>,
    sort: Option<String>,
) -> Result<modrinth::SearchResult, String> {
    let q = query.unwrap_or_default();
    let cat = category.unwrap_or_default();
    let s = sort.unwrap_or_else(|| "downloads".into());
    tauri::async_runtime::spawn_blocking(move || match source.as_str() {
        "curseforge" => curseforge::popular_modpacks_page(&mc, limit, offset, &q, &cat, &s),
        _ => modrinth::popular_modpacks_page(&mc, limit, offset, &q, &cat, &s),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Встановлення модпака з каталогу в один клік (створює нову інстанцію).
#[tauri::command]
pub async fn install_modpack(
    app: AppHandle,
    source: String,
    project_id: String,
    mc: String,
    loader: String,
    name: String,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (inst, ok, failed) =
            modpack_exporter::install_modpack_with_progress(Some(&app), &source, &project_id, &mc, &loader, &name)?;
        Ok(serde_json::json!({ "instance": inst, "installed": ok, "failed": failed }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Імпорт збірки з файлу (.mrpack або .zip модпака CurseForge) з авто-детектом формату.
#[tauri::command]
pub async fn import_modpack_file(app: AppHandle, path: String, name: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let lower = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let _cancel = downloader::CancelGuard::register("import-file");
        let mut emitter = modpack_exporter::ProgressEmitter::new(Some(&app), "import-file");
        let res = if lower == "mrpack" {
            modpack_exporter::import_mrpack_with_progress(p, &name, &mut emitter, 0, 92)
        } else {
            // .zip: спершу пробуємо CurseForge-модпак, потім .mrpack-всередині-zip
            match modpack_exporter::import_curseforge_zip_with_progress(p, &name, &mut emitter, 0, 92) {
                Ok(r) => Ok(r),
                Err(cf_err) => modpack_exporter::import_mrpack_with_progress(p, &name, &mut emitter, 0, 92)
                    .map_err(|_| cf_err),
            }
        };
        if let Err(ref e) = res {
            emitter.emit_error(e);
        }
        let (inst, ok, failed) = res?;
        Ok(serde_json::json!({ "instance": inst, "installed": ok, "failed": failed }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn export_modpack(
    instance_id: String,
    mode: String,
    out_path: String,
) -> Result<modpack_exporter::ExportResult, String> {
    valid_id(&instance_id)?;
    let out_p = PathBuf::from(&out_path);
    let ext = out_p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(), "mrpack" | "zip") {
        return Err("Дозволено експортувати лише у .mrpack або .zip".into());
    }
    let parent = out_p.parent().filter(|p| !p.as_os_str().is_empty()).ok_or("Некоректний шлях експорту")?;
    let parent_canon = fs::canonicalize(parent).map_err(|e| format!("Некоректна тека експорту: {e}"))?;
    let file_name = out_p.file_name().ok_or("Некоректне ім'я файлу експорту")?;
    let safe_out = parent_canon.join(file_name);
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
            modpack_exporter::export_zip(&root, &inst, &safe_out)
        } else {
            modpack_exporter::export_mrpack(&root, &inst, &safe_out)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn create_share_code(instance_id: String) -> Result<String, String> {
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
pub async fn import_share_code(app: AppHandle, code: String, name: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (inst, ok, failed) = modpack_exporter::import_share_code_with_progress(Some(&app), &code, &name)?;
        Ok(serde_json::json!({ "instance": inst, "installed": ok, "failed": failed }))
    })
    .await
    .map_err(|e| e.to_string())?
}
