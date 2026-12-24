//! CurseForge API v1: пошук модів, категорії, встановлення файлів і модпаків.
//! Ключ API береться з конфігу (`curseforge_api_key`) або змінної середовища
//! компіляції `CURSEFORGE_API_KEY`. У відкритому коді ключ не зберігається.

use crate::downloader::{self, client};
use crate::versions::mc_for_modrinth;
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path};

const API: &str = "https://api.curseforge.com/v1";
/// Максимальна глибина рекурсивного встановлення залежностей CurseForge.
const MAX_DEP_DEPTH: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModLoaderType(pub u32);
impl ModLoaderType {
    pub const ANY: ModLoaderType = ModLoaderType(0);
    pub const FORGE: ModLoaderType = ModLoaderType(1);
    pub const FABRIC: ModLoaderType = ModLoaderType(4);
    pub const QUILT: ModLoaderType = ModLoaderType(5);
    pub const NEOFORGE: ModLoaderType = ModLoaderType(6);
}

/// Мапінг нашого лоадера → CurseForge modLoaderType.
pub fn loader_type(loader: &str) -> ModLoaderType {
    match loader {
        "forge" => ModLoaderType::FORGE,
        "fabric" => ModLoaderType::FABRIC,
        "quilt" => ModLoaderType::QUILT,
        "neoforge" => ModLoaderType::NEOFORGE,
        _ => ModLoaderType::ANY,
    }
}

/// classId CurseForge для типу контенту: моди 6, ресурспаки 12, шейдери 6552.
pub fn class_id_for(kind: &str) -> u32 {
    match kind {
        "resourcepack" => 12,
        "shader" => 6552,
        _ => 6,
    }
}

/// Мапінг сортування (Modrinth-стилю) на числовий sortField CurseForge:
/// relevance → без sortField (власна релевантність CF), downloads → TotalDownloads (6),
/// newest → ReleasedDate (11), updated → LastUpdated (3).
/// Повертає None для relevance (параметр не надсилається).
pub fn sort_field(sort: &str) -> Option<u32> {
    match sort {
        "downloads" => Some(6),
        "newest" => Some(11),
        "updated" => Some(3),
        _ => None,
    }
}

fn api_key() -> Result<String, String> {
    let cfg = crate::config::load();
    let k = cfg.curseforge_api_key.trim();
    if !k.is_empty() {
        return Ok(k.to_string());
    }
    if let Some(env_key) = option_env!("CURSEFORGE_API_KEY") {
        let ek = env_key.trim();
        if !ek.is_empty() {
            return Ok(ek.to_string());
        }
    }
    Err("CURSEFORGE_KEY_REQUIRED".into())
}

/// Перевіряє безпеку імені файлу від path-traversal (`../`, слеші, керуючі символи).
pub fn safe_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return Err(format!("Небезпечне ім'я файлу CurseForge: «{raw}»"));
    }
    Ok(trimmed.to_string())
}

fn cf_get(path: &str, query: &[(&str, &str)]) -> Result<Value, String> {
    let key = api_key()?;
    let url = format!("{API}{path}");
    let mut last = String::new();
    for attempt in 0..3u64 {
        let mut req = client()
            .get(&url)
            .header("Accept", "application/json")
            .header("x-api-key", &key)
            // каталог має відповідати швидко (глобальний таймаут клієнта — 300 с)
            .timeout(std::time::Duration::from_secs(30));
        if !query.is_empty() {
            req = req.query(query);
        }
        match req.send() {
            Ok(resp) => {
                let code = resp.status();
                if code.is_success() {
                    return resp.json::<Value>().map_err(|e| format!("CurseForge: {e}"));
                }
                if code.as_u16() == 403 {
                    return Err("CurseForge: відхилено запит (403) — перевір ключ API у налаштуваннях".into());
                }
                last = format!("CurseForge: HTTP {code}");
                if !downloader::is_retryable_http_status(code.as_u16()) || attempt == 2 {
                    return Err(last);
                }
                std::thread::sleep(std::time::Duration::from_millis(downloader::backoff_delay_ms(attempt)));
            }
            Err(e) => {
                last = format!("CurseForge: {e}");
                if attempt == 2 {
                    return Err(last);
                }
                std::thread::sleep(std::time::Duration::from_millis(downloader::backoff_delay_ms(attempt)));
            }
        }
    }
    Err(last)
}

/// Категорії модів для UI (id + ім'я).
pub fn categories() -> Result<Vec<(u32, String)>, String> {
    categories_class(6)
}

/// Категорії за classId (6 — моди, 12 — ресурспаки).
pub fn categories_class(class_id: u32) -> Result<Vec<(u32, String)>, String> {
    let v = cf_get("/categories", &[("gameId", "432"), ("classId", &class_id.to_string())])?;
    let mut out: Vec<(u32, String)> = v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    let id = c["id"].as_u64()?;
                    let name = c["name"].as_str()?.to_string();
                    Some((id as u32, name))
                })
                .collect()
    })
    .unwrap_or_default();
    out.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    Ok(out)
}

/// Уніфікований пошук каталогу за типом контенту (mod/resourcepack/shader),
/// сортуванням та розміром сторінки. Повертає хіти + загальну кількість (pagination.total).
pub fn search_kind(
    kind: &str,
    query: &str,
    mc: &str,
    loader: &str,
    category_id: u32,
    sort: &str,
    page_size: u32,
    offset: u32,
    client_filter: &str,
    server_filter: &str,
) -> Result<crate::modrinth::SearchResult, String> {
    let class = class_id_for(kind);
    let mc_norm = crate::modrinth::clean_mc_filter(mc);
    let page_size = page_size.clamp(1, 50);
    let lt = loader_type(if kind == "mod" { loader } else { "" });
    let lt_s = lt.0.to_string();
    let off = offset.to_string();
    let ps = page_size.to_string();
    let cat = category_id.to_string();
    let class_s = class.to_string();
    let sort_s = sort_field(sort).map(|s| s.to_string());
    let sort_default = "2".to_string(); // Popularity — фолбек для relevance
    let sort_ref = sort_s.as_deref().unwrap_or(sort_default.as_str());
    let mut q: Vec<(&str, &str)> = vec![
        ("gameId", "432"),
        ("classId", class_s.as_str()),
        ("searchFilter", query),
        ("sortField", sort_ref),
        ("sortOrder", "desc"),
        ("index", &off),
        ("pageSize", &ps),
    ];
    // для модів і ресурспаків фільтруємо версію лише якщо вона явно вказана
    if kind != "shader" {
        if let Some(ref v) = mc_norm {
            q.push(("gameVersion", v.as_str()));
        }
    }
    if kind == "mod" && lt != ModLoaderType::ANY {
        q.push(("modLoaderType", &lt_s));
    }
    if category_id > 0 {
        q.push(("categoryId", &cat));
    }
    // client/server side filters (CurseForge: 1=Required, 2=Optional, 3=Unsupported)
    let cf_side = |v: &str| -> Option<&'static str> {
        match v {
            "required" => Some("1"),
            "optional" => Some("2"),
            "unsupported" => Some("3"),
            _ => None,
        }
    };
    let client_cf = cf_side(client_filter);
    let server_cf = cf_side(server_filter);
    if let Some(v) = client_cf { q.push(("clientSide", v)); }
    if let Some(v) = server_cf { q.push(("serverSide", v)); }
    let v = cf_get("/mods/search", &q)?;
    let mut res = crate::modrinth::SearchResult {
        hits: parse_hits(&v, "curseforge"),
        total: v["pagination"]["totalCount"]
            .as_u64()
            .or_else(|| v["pagination"]["total"].as_u64())
            .unwrap_or(0),
    };
    // ретрай без фільтра версії, якщо шейдери/паки не мають файлів під цю версію
    if res.total == 0 && kind != "mod" {
        let mut q2 = q.clone();
        q2.retain(|(k, _)| *k != "gameVersion");
        if let Ok(v2) = cf_get("/mods/search", &q2) {
            let res2 = crate::modrinth::SearchResult {
                hits: parse_hits(&v2, "curseforge"),
                total: v2["pagination"]["totalCount"]
                    .as_u64()
                    .or_else(|| v2["pagination"]["total"].as_u64())
                    .unwrap_or(0),
            };
            if res2.total > 0 {
                res = res2;
            }
        }
    }
    Ok(res)
}

/// Популярні модпаки (сортування за популярністю/завантаженнями).
pub fn popular_modpacks(mc: &str, offset: u32) -> Result<Vec<crate::modrinth::Hit>, String> {
    popular_modpacks_page(mc, 36, offset, "", "", "downloads").map(|r| r.hits)
}

/// Посторінковий каталог модпаків CurseForge (pageSize 1..=50, index + pageSize <= 10000)
/// із підтримкою searchFilter, числового categoryId (без categoryIds) і sortField.
pub fn popular_modpacks_page(
    mc: &str,
    page_size: u32,
    offset: u32,
    query: &str,
    category: &str,
    sort: &str,
) -> Result<crate::modrinth::SearchResult, String> {
    if offset >= 10_000 {
        return Ok(crate::modrinth::SearchResult { hits: Vec::new(), total: 10_000 });
    }
    let effective_size = page_size.clamp(1, 50).min(10_000 - offset);
    let mc_norm = crate::modrinth::clean_mc_filter(mc);
    let q_trim = query.trim();
    let category_id: u32 = category.trim().parse().unwrap_or(0);
    let off = offset.to_string();
    let ps = effective_size.to_string();
    let cat_s = category_id.to_string();
    let sort_s = sort_field(sort).map(|s| s.to_string());
    let sort_default = "2".to_string(); // Popularity — фолбек для relevance/follows
    let sort_ref = sort_s.as_deref().unwrap_or(sort_default.as_str());
    let mut q: Vec<(&str, &str)> = vec![
        ("gameId", "432"),
        ("classId", "4471"),
        ("sortField", sort_ref),
        ("sortOrder", "desc"),
        ("index", &off),
        ("pageSize", &ps),
    ];
    if !q_trim.is_empty() {
        q.push(("searchFilter", q_trim));
    }
    if let Some(ref v) = mc_norm {
        q.push(("gameVersion", v.as_str()));
    }
    if category_id > 0 {
        q.push(("categoryId", &cat_s));
    }
    let v = cf_get("/mods/search", &q)?;
    let hits = parse_hits(&v, "curseforge");
    let total = v["pagination"]["totalCount"]
        .as_u64()
        .or_else(|| v["pagination"]["total"].as_u64())
        .unwrap_or(hits.len() as u64)
        .min(10_000);
    Ok(crate::modrinth::SearchResult { hits, total })
}

fn parse_hits(v: &Value, source: &str) -> Vec<crate::modrinth::Hit> {
    v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|h| crate::modrinth::Hit {
                    id: h["id"].as_u64().unwrap_or(0).to_string(),
                    slug: h["slug"].as_str().unwrap_or("").to_string(),
                    title: h["name"].as_str().unwrap_or("").to_string(),
                    description: h["summary"].as_str().unwrap_or("").to_string(),
                    icon_url: h["logo"]["thumbnailUrl"]
                        .as_str()
                        .filter(|u| !u.is_empty())
                        .map(String::from),
                    downloads: h["downloadCount"].as_u64().unwrap_or(0),
                    author: h["authors"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|a| a["name"].as_str())
                        .unwrap_or("")
                        .to_string(),
                    source: source.into(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Список файлів мода, сумісних із версією та лоадером.
pub fn files_for(mod_id: &str, mc: &str, loader: &str) -> Result<Value, String> {
    let mc = mc_for_modrinth(mc)?;
    let lt = loader_type(loader);
    let lt_s = lt.0.to_string();
    let v = cf_get(
        &format!("/mods/{mod_id}/files"),
        &[
            ("gameVersion", &mc),
            ("modLoaderType", &lt_s),
            ("sortField", "3"), // LastUpdated
            ("sortOrder", "desc"),
            ("pageSize", "20"),
        ],
    )?;
    let has_data = v["data"].as_array().map(|a| !a.is_empty()).unwrap_or(false);
    if !has_data {
        return Err(format!("Немає сумісного файлу CurseForge для Minecraft {mc}"));
    }
    Ok(v)
}

/// Встановлення одного мода CurseForge разом із залежностями (рекомендованими).
pub fn install(mod_id: &str, mc: &str, loader: &str, mods_dir: &Path) -> Result<Vec<String>, String> {
    install_with_progress(mod_id, mc, loader, mods_dir, &mut |_, _| {})
}

pub fn install_with_progress(
    mod_id: &str,
    mc: &str,
    loader: &str,
    mods_dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<String>, String> {
    fs::create_dir_all(mods_dir).map_err(|e| e.to_string())?;
    let v = files_for(mod_id, mc, loader)?;
    let file = v["data"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or("Немає сумісного файлу CurseForge")?;
    let mut seen = HashSet::new();
    seen.insert(mod_id.to_string());
    install_file_obj(file, mods_dir, mc, loader, &mut seen, 0, on_progress)
}

fn install_file_obj(
    file: &Value,
    mods_dir: &Path,
    mc: &str,
    loader: &str,
    seen: &mut HashSet<String>,
    depth: u8,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<String>, String> {
    let raw_name = file["fileName"]
        .as_str()
        .or_else(|| file["displayName"].as_str())
        .ok_or("Немає імені файлу CurseForge")?;
    let name = safe_name(raw_name)?;
    let name = if name.ends_with(".jar") { name } else { format!("{name}.jar") };
    let dest = mods_dir.join(&name);
    if dest.exists() {
        return Ok(Vec::new());
    }
    let url = file["downloadUrl"]
        .as_str()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| format!("Файл «{name}» не має публічного URL завантаження"))?
        .to_string();
    let sha1 = file["hashes"]
        .as_array()
        .and_then(|hs| {
            hs.iter()
                .find(|h| h["algo"].as_u64() == Some(1))
                .and_then(|h| h["value"].as_str())
        })
        .map(String::from);
    downloader::download_with_progress(&url, &dest, sha1.as_deref(), on_progress)?;

    // рекомендовані залежності: "/mods/{id}/files/{fid}" → metadata.dependencies
    let mut out = vec![name];
    if depth >= MAX_DEP_DEPTH {
        return Ok(out);
    }
    if let Some(deps) = file["dependencies"].as_array() {
        for d in deps {
            if d["relationType"].as_u64() == Some(3) {
                // 3 = Required
                let dep_mod = d["modId"].as_u64().unwrap_or(0).to_string();
                if dep_mod == "0" || dep_mod.is_empty() || !seen.insert(dep_mod.clone()) {
                    continue;
                }
                if let Ok(dv) = files_for(&dep_mod, mc, loader) {
                    if let Some(df) = dv["data"].as_array().and_then(|a| a.first()) {
                        let dep_raw = df["fileName"].as_str().unwrap_or("");
                        let Ok(dep_name) = safe_name(dep_raw) else {
                            continue;
                        };
                        if !mods_dir.join(&dep_name).exists() {
                            match install_file_obj(df, mods_dir, mc, loader, seen, depth + 1, on_progress) {
                                Ok(mut o) => out.append(&mut o),
                                Err(_) => continue, // залежність необов'язкова до успіху встановлення головного мода
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Інформація про конкретний файл мода/модпака: /mods/{pid}/files/{fid}.
/// API повертає об'єкт у "data" — нормалізуємо: якщо data-об'єкт, беремо його.
pub fn cf_file_info(project_id: u64, file_id: u64) -> Result<Value, String> {
    let v = cf_get(&format!("/mods/{project_id}/files/{file_id}"), &[])?;
    if v["data"].is_object() {
        Ok(v["data"].clone())
    } else {
        Ok(v)
    }
}

/// Завантаження .zip-модпака CurseForge у тимчасовий файл, повертає шлях.
pub fn download_modpack_zip(mod_id: &str, mc: &str) -> Result<std::path::PathBuf, String> {
    download_modpack_zip_with_progress(mod_id, mc, &mut |_, _| {})
}

/// Завантаження .zip-модпака CurseForge із колбеком прогресу в байтах.
pub fn download_modpack_zip_with_progress(
    mod_id: &str,
    mc: &str,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<std::path::PathBuf, String> {
    let v = files_for(mod_id, mc, "")?;
    let file = v["data"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or("Немає сумісного модпака CurseForge")?;
    let url = file["downloadUrl"]
        .as_str()
        .filter(|u| !u.is_empty())
        .ok_or("Модпак не має публічного URL завантаження")?;
    let name = safe_name(file["fileName"].as_str().unwrap_or("modpack.zip"))
        .unwrap_or_else(|_| "modpack.zip".into());
    let tmp = std::env::temp_dir().join(format!("voxel-cf-{name}"));
    downloader::download_with_progress(url, &tmp, None, on_progress)?;
    Ok(tmp)
}

/// Список файлів пака (ресурспак/шейдер) без фільтра лоадера: спершу за версією гри,
/// потім — будь-які файли (паки часто версіонезалежні).
fn files_for_pack(mod_id: &str, mc: &str) -> Result<Value, String> {
    let mc = mc_for_modrinth(mc)?;
    let v = cf_get(
        &format!("/mods/{mod_id}/files"),
        &[("gameVersion", &mc), ("pageSize", "20")],
    )?;
    let has = v["data"].as_array().map(|a| !a.is_empty()).unwrap_or(false);
    if has {
        return Ok(v);
    }
    cf_get(&format!("/mods/{mod_id}/files"), &[("pageSize", "20")])
}

/// Встановлення ресурспака/шейдера CurseForge у цільову теку (без залежностей).
pub fn install_pack(_kind: &str, mod_id: &str, mc: &str, dest_dir: &Path) -> Result<Vec<String>, String> {
    install_pack_with_progress(_kind, mod_id, mc, dest_dir, &mut |_, _| {})
}

pub fn install_pack_with_progress(
    _kind: &str,
    mod_id: &str,
    mc: &str,
    dest_dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<String>, String> {
    let v = files_for_pack(mod_id, mc)?;
    let file = v["data"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or("Немає сумісного файлу CurseForge")?;
    let raw_name = file["fileName"]
        .as_str()
        .or_else(|| file["displayName"].as_str())
        .ok_or("Немає імені файлу CurseForge")?;
    let name = safe_name(raw_name)?;
    let url = file["downloadUrl"]
        .as_str()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| format!("Файл «{name}» не має публічного URL завантаження"))?;
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let dest = dest_dir.join(&name);
    if dest.exists() {
        return Ok(Vec::new());
    }
    let sha1 = file["hashes"]
        .as_array()
        .and_then(|hs| hs.iter().find(|h| h["algo"].as_u64() == Some(1)).and_then(|h| h["value"].as_str()))
        .map(String::from);
    downloader::download_with_progress(url, &dest, sha1.as_deref(), on_progress)?;
    Ok(vec![name])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_field_mapping() {
        // relevance → без sortField (None)
        assert_eq!(sort_field("relevance"), None);
        assert_eq!(sort_field(""), None);
        assert_eq!(sort_field("downloads"), Some(6)); // TotalDownloads
        assert_eq!(sort_field("newest"), Some(11)); // ReleasedDate
        assert_eq!(sort_field("updated"), Some(3)); // LastUpdated
    }

    #[test]
    fn class_id_mapping() {
        assert_eq!(class_id_for("mod"), 6);
        assert_eq!(class_id_for("resourcepack"), 12);
        assert_eq!(class_id_for("shader"), 6552);
        assert_eq!(class_id_for("unknown"), 6);
    }

    #[test]
    fn loader_type_mapping() {
        assert_eq!(loader_type("forge"), ModLoaderType::FORGE);
        assert_eq!(loader_type("fabric"), ModLoaderType::FABRIC);
        assert_eq!(loader_type("vanilla"), ModLoaderType::ANY);
        assert_eq!(loader_type(""), ModLoaderType::ANY);
    }

    #[test]
    fn clean_mc_filter_handles_empty_and_compound_ids() {
        assert_eq!(crate::modrinth::clean_mc_filter(""), None);
        assert_eq!(crate::modrinth::clean_mc_filter("1.21.1").as_deref(), Some("1.21.1"));
        assert_eq!(crate::modrinth::clean_mc_filter("fabric-loader-0.20.1-26.2").as_deref(), Some("26.2"));
        assert_eq!(crate::modrinth::clean_mc_filter("Forge 1.20.1").as_deref(), Some("1.20.1"));
    }

    #[test]
    fn safe_name_blocks_path_traversal() {
        assert!(safe_name("sodium-fabric-0.6.0.jar").is_ok());
        assert!(safe_name("../evil.jar").is_err());
        assert!(safe_name("dir/mod.jar").is_err());
        assert!(safe_name("dir\\mod.jar").is_err());
        assert!(safe_name("").is_err());
    }

    #[test]
    fn sort_field_follows_returns_none() {
        assert_eq!(sort_field("follows"), None);
    }

    #[test]
    fn popular_modpacks_page_clamps_offset_at_10000() {
        let res = popular_modpacks_page("1.20.1", 50, 10_000, "", "", "downloads").unwrap();
        assert!(res.hits.is_empty());
        assert_eq!(res.total, 10_000);

        let res2 = popular_modpacks_page("", 50, 15_000, "", "", "follows").unwrap();
        assert!(res2.hits.is_empty());
        assert_eq!(res2.total, 10_000);
    }
}
