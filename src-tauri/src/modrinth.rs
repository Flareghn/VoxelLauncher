//! Modstore на базі Modrinth API v2 (без ключа) + керування модами інстанції.
//! Розв'язувач залежностей: рекурсивно ставить усі `required`-залежності сумісної версії.

use crate::downloader::{self, client};
use crate::versions::mc_for_modrinth;
use serde::Serialize;
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path, time::Duration};

const API: &str = "https://api.modrinth.com/v2";

#[derive(Serialize)]
pub struct Hit {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub author: String,
    /// Джерело: "modrinth" | "curseforge" — для бейджа в UI
    pub source: String,
}

#[derive(Serialize)]
pub struct ModFile {
    pub name: String,
    pub size: u64,
    pub enabled: bool,
}

/// Результат пошуку: хіти + загальна кількість (для пагінації).
#[derive(Serialize)]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    pub total: u64,
}

/// Мапінг сортування Modrinth-стилю на параметр `index`:
/// relevance — тільки при активному запиті, інакше безглуздий → downloads.
pub fn index_for(sort: &str, has_query: bool) -> &'static str {
    match sort {
        "downloads" => "downloads",
        "follows" => "follows",
        "newest" => "newest",
        "updated" => "updated",
        _ => {
            if has_query {
                "relevance"
            } else {
                "downloads"
            }
        }
    }
}

/// Тип контенту в фасеті Modrinth.
fn project_type_for(kind: &str) -> Result<&'static str, String> {
    match kind {
        "mod" => Ok("mod"),
        "resourcepack" => Ok("resourcepack"),
        "shader" => Ok("shader"),
        _ => Err(format!("Невідомий тип контенту: {kind}")),
    }
}

fn parse_search(v: &Value) -> SearchResult {
    SearchResult {
        hits: v["hits"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|h| Hit {
                        id: h["project_id"].as_str().unwrap_or("").to_string(),
                        slug: h["slug"].as_str().unwrap_or("").to_string(),
                        title: h["title"].as_str().unwrap_or("").to_string(),
                        description: h["description"].as_str().unwrap_or("").to_string(),
                        icon_url: h["icon_url"].as_str().filter(|u| !u.is_empty()).map(String::from),
                        downloads: h["downloads"].as_u64().unwrap_or(0),
                        author: h["author"].as_str().unwrap_or("").to_string(),
                        source: "modrinth".into(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        total: v["total_hits"].as_u64().unwrap_or(0),
    }
}

fn loaders_for(loader: &str) -> Vec<&'static str> {
    match loader {
        "fabric" => vec!["fabric"],
        "quilt" => vec!["quilt", "fabric"], // Quilt запускає і Fabric-моди
        "forge" => vec!["forge"],
        "neoforge" => vec!["neoforge"],
        "paper" => vec!["paper", "spigot", "bukkit"],
        "purpur" => vec!["purpur", "paper", "spigot", "bukkit"],
        "spigot" => vec!["spigot", "bukkit"],
        _ => vec![],
    }
}

fn safe_name(name: &str) -> Result<(), String> {
    if name.contains('/') || name.contains('\\') || name.contains("..") || name.is_empty() {
        return Err("Некоректне ім'я файлу".into());
    }
    Ok(())
}

/// Безпечно витягує чисту версію Minecraft для фільтрації каталогу (підтримує 1.x та 26.x,
/// а також сирі ID на кшталт `fabric-loader-0.20.1-26.2`). Повертає `None`, якщо версія порожня
/// або нестандартна — тоді пошук іде без жорсткого фільтра версії.
pub fn clean_mc_filter(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(norm) = mc_for_modrinth(t) {
        return Some(norm);
    }
    // Підтримка сучасних річних версій у складених ID (напр. fabric-loader-0.20.1-26.2 або Forge 26.1.1)
    t.split([' ', '-', '_'])
        .rev()
        .find(|tok| {
            let segs: Vec<&str> = tok.split('.').collect();
            segs.len() >= 2
                && segs.len() <= 3
                && segs.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()))
                && segs[0].parse::<u32>().map(|m| m == 1 || (20..=99).contains(&m)).unwrap_or(false)
        })
        .map(String::from)
}

/// Уніфікований пошук каталогу: тип контенту (mod/resourcepack/shader),
/// сортування (relevance/downloads/newest/updated), розмір сторінки 10/20/50 та offset.
pub fn search_ex(
    kind: &str,
    query: &str,
    mc: &str,
    loader: &str,
    category: &str,
    sort: &str,
    limit: u32,
    offset: u32,
    client_filter: &str,
    server_filter: &str,
) -> Result<SearchResult, String> {
    let ptype = project_type_for(kind)?;
    let limit = limit.clamp(1, 50);

    // Будуємо facets через serde_json::to_string (без ручного конкатенування JSON і подвійного кодування)
    let mut facets: Vec<Vec<String>> = vec![vec![format!("project_type:{ptype}")]];
    if kind == "mod" {
        let ls = loaders_for(loader);
        if !ls.is_empty() {
            facets.push(ls.iter().map(|l| format!("categories:{l}")).collect());
        }
        if let Some(mc_norm) = clean_mc_filter(mc) {
            facets.push(vec![format!("versions:{mc_norm}")]);
        }
    } else if kind == "resourcepack" {
        // ресурспаки зазвичай прив'язані до версії гри
        if let Some(mc_norm) = clean_mc_filter(mc) {
            facets.push(vec![format!("versions:{mc_norm}")]);
        }
    }
    // фільтр за категорією (optimization, magic, realistic, fantasy…)
    let category = category.trim();
    if !category.is_empty() && category != "all" {
        facets.push(vec![format!("categories:{category}")]);
    }
    // фільтр за стороною (client/server): required/optional/unsupported
    let side_facet = |key: &str, val: &str| -> Option<Vec<String>> {
        match val {
            "required" => Some(vec![format!("{key}:required")]),
            "optional" => Some(vec![format!("{key}:optional")]),
            "unsupported" => Some(vec![format!("{key}:unsupported")]),
            _ => None,
        }
    };
    if let Some(f) = side_facet("client_side", client_filter) {
        facets.push(f);
    }
    if let Some(f) = side_facet("server_side", server_filter) {
        facets.push(f);
    }
    let off = offset.to_string();
    let lim = limit.to_string();
    let index = index_for(sort, !query.trim().is_empty());

    let send = |groups: &[Vec<String>]| -> Result<Value, String> {
        let facets_json = serde_json::to_string(groups).map_err(|e| format!("Modrinth: {e}"))?;
        let resp = client()
            .get(format!("{API}/search"))
            .query(&[
                ("query", query),
                ("facets", facets_json.as_str()),
                ("limit", lim.as_str()),
                ("offset", off.as_str()),
                ("index", index),
            ])
            // каталог має відповідати швидко: пер-запитний таймаут замість
            // глобальних 900 с клієнта, інакше зависла мережа «вішає» сторінку
            .timeout(Duration::from_secs(30))
            .send()
            .map_err(|e| format!("Modrinth: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Modrinth: HTTP {}", resp.status()));
        }
        resp.json().map_err(|e| format!("Modrinth: {e}"))
    };

    let v = send(&facets)?;
    let mut res = parse_search(&v);
    if res.total == 0 && (kind == "shader" || kind == "resourcepack") {
        // шейдери/паки часто версіонезалежні — пробуємо без фільтра версії
        let loose: Vec<Vec<String>> = facets
            .iter()
            .filter(|g| !g.iter().any(|s| s.starts_with("versions:")))
            .cloned()
            .collect();
        if loose.len() != facets.len() {
            if let Ok(v2) = send(&loose) {
                let res2 = parse_search(&v2);
                if res2.total > 0 {
                    res = res2;
                }
            }
        }
    }
    Ok(res)
}

/// Популярні модпаки Modrinth (сортування за завантаженнями).
pub fn popular_modpacks(mc: &str, offset: u32) -> Result<Vec<Hit>, String> {
    popular_modpacks_page(mc, 36, offset, "", "", "downloads").map(|r| r.hits)
}

/// Посторінковий каталог модпаків Modrinth (limit 1..=100) із підтримкою query, category, sort і total_hits.
pub fn popular_modpacks_page(
    mc: &str,
    limit: u32,
    offset: u32,
    query: &str,
    category: &str,
    sort: &str,
) -> Result<SearchResult, String> {
    let q = query.trim();
    let cat = category.trim();
    let has_cat = !cat.is_empty() && cat != "all";
    let mut groups: Vec<Vec<String>> = vec![vec!["project_type:modpack".into()]];
    if let Some(mc_norm) = clean_mc_filter(mc) {
        groups.push(vec![format!("versions:{mc_norm}")]);
    }
    if has_cat {
        groups.push(vec![format!("categories:{cat}")]);
    }
    let lim = limit.clamp(1, 100).to_string();
    let off = offset.to_string();
    let index = index_for(sort, !q.is_empty());
    let send = |g: &[Vec<String>]| -> Result<Value, String> {
        let facets = serde_json::to_string(g).map_err(|e| format!("Modrinth: {e}"))?;
        let mut params = vec![
            ("facets", facets.as_str()),
            ("limit", lim.as_str()),
            ("offset", off.as_str()),
            ("index", index),
        ];
        if !q.is_empty() {
            params.push(("query", q));
        }
        let resp = client()
            .get(format!("{API}/search"))
            .query(&params)
            .timeout(Duration::from_secs(30))
            .send()
            .map_err(|e| format!("Modrinth: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Modrinth: HTTP {}", resp.status()));
        }
        resp.json().map_err(|e| format!("Modrinth: {e}"))
    };
    let v = send(&groups)?;
    Ok(parse_search(&v))
}

/// Завантажує головний файл (зазвичай .mrpack) модпака Modrinth у тимчасову теку.
/// Повертає шлях до завантаженого файлу.
pub fn download_modpack_file(project: &str, mc: &str, loader: &str) -> Result<std::path::PathBuf, String> {
    download_modpack_file_with_progress(project, mc, loader, &mut |_, _| {})
}

/// Завантажує головний файл (.mrpack) модпака Modrinth із колбеком прогресу в байтах.
pub fn download_modpack_file_with_progress(
    project: &str,
    mc: &str,
    loader: &str,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<std::path::PathBuf, String> {
    let ver = pick_version(project, None, mc, loader)?;
    let files = ver["files"].as_array().ok_or("У модпаку немає файлів")?;
    let file = files
        .iter()
        .find(|f| f["primary"].as_bool() == Some(true))
        .or_else(|| files.first())
        .ok_or("У модпаку немає файлів")?;
    let url = file["url"].as_str().ok_or("Немає url файлу")?;
    let name = file["filename"].as_str().unwrap_or("modpack.mrpack");
    let tmp = std::env::temp_dir().join(format!("voxel-mr-{}", name));
    downloader::download_with_progress(url, &tmp, file["hashes"]["sha1"].as_str(), on_progress)?;
    Ok(tmp)
}

fn pick_version(project: &str, version_id: Option<&str>, mc: &str, loader: &str) -> Result<Value, String> {
    if let Some(vid) = version_id {
        return downloader::get_json(&format!("{API}/version/{vid}"));
    }
    let loaders = serde_json::to_string(&loaders_for(loader)).map_err(|e| e.to_string())?;
    let gv = serde_json::to_string(&[mc]).map_err(|e| e.to_string())?;
    let list = downloader::get_json_with_query(
        &format!("{API}/project/{project}/version"),
        &[("loaders", loaders.as_str()), ("game_versions", gv.as_str())],
        Duration::from_secs(30),
    )
    .map_err(|e| format!("Modrinth: {e}"))?;
    list.as_array()
        .and_then(|a| a.first())
        .cloned()
        .ok_or_else(|| format!("Немає сумісної версії для Minecraft {mc} / {loader}"))
}

fn install_one(
    project: &str,
    version_id: Option<&str>,
    mc: &str,
    loader: &str,
    mods_dir: &Path,
    seen: &mut HashSet<String>,
    out: &mut Vec<String>,
    depth: u8,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    if depth > 6 {
        return Err("Занадто глибокий ланцюжок залежностей".into());
    }
    let ver = pick_version(project, version_id, mc, loader)?;
    let pid = ver["project_id"].as_str().unwrap_or(project).to_string();
    if !seen.insert(pid) {
        return Ok(());
    }

    // спочатку залежності, щоб при збої не лишати мод без потрібних бібліотек
    for dep in ver["dependencies"].as_array().into_iter().flatten() {
        if dep["dependency_type"].as_str() != Some("required") {
            continue;
        }
        let dep_project = dep["project_id"].as_str();
        let dep_version = dep["version_id"].as_str();
        match (dep_project, dep_version) {
            (Some(p), v) => install_one(p, v, mc, loader, mods_dir, seen, out, depth + 1, on_progress)?,
            (None, Some(v)) => {
                let dv = downloader::get_json(&format!("{API}/version/{v}"))?;
                if let Some(p) = dv["project_id"].as_str() {
                    install_one(p, Some(v), mc, loader, mods_dir, seen, out, depth + 1, on_progress)?;
                }
            }
            (None, None) => {}
        }
    }

    let files = ver["files"].as_array().ok_or("У версії немає файлів")?;
    let file = files
        .iter()
        .find(|f| f["primary"].as_bool() == Some(true))
        .or_else(|| files.first())
        .ok_or("У версії немає файлів")?;
    let name = file["filename"].as_str().ok_or("Немає імені файлу")?;
    safe_name(name)?;
    let url = file["url"].as_str().ok_or("Немає url файлу")?;
    let dest = mods_dir.join(name);
    let disabled = mods_dir.join(format!("{name}.disabled"));
    if dest.exists() || disabled.exists() {
        return Ok(());
    }
    downloader::download_with_progress(url, &dest, file["hashes"]["sha1"].as_str(), on_progress)?;
    out.push(name.to_string());
    Ok(())
}

#[derive(Serialize, Clone)]
pub struct ProjectVersion {
    pub id: String,
    pub name: String,
    pub version_number: String,
    pub date_published: String,
    pub downloads: u64,
}

#[derive(Serialize, Clone)]
pub struct ProjectDetails {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub body: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub followers: u64,
    pub author: String,
    pub categories: Vec<String>,
    pub gallery: Vec<String>,
    pub versions: Vec<ProjectVersion>,
    pub source_url: Option<String>,
    pub issues_url: Option<String>,
    pub wiki_url: Option<String>,
    pub discord_url: Option<String>,
}

/// Деталі проєкту Modrinth + список версій (для сторінки «як на Modrinth»).
pub fn project_details(project_id: &str) -> Result<ProjectDetails, String> {
    let v: Value = downloader::get_json(&format!("{API}/project/{project_id}"))?;
    let title = v["title"].as_str().unwrap_or("").to_string();
    let slug = v["slug"].as_str().unwrap_or(project_id).to_string();
    let description = v["description"].as_str().unwrap_or("").to_string();
    let body = v["body"].as_str().unwrap_or("").to_string();
    let icon_url = v["icon_url"].as_str().filter(|u| !u.is_empty()).map(String::from);
    let downloads = v["downloads"].as_u64().unwrap_or(0);
    let followers = v["followers"].as_u64().unwrap_or(0);
    let categories: Vec<String> = v["categories"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let gallery: Vec<String> = v["gallery"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|g| g["url"].as_str().filter(|u| !u.is_empty()).map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let source_url = v["source_url"].as_str().filter(|u| !u.is_empty()).map(String::from);
    let issues_url = v["issues_url"].as_str().filter(|u| !u.is_empty()).map(String::from);
    let wiki_url = v["wiki_url"].as_str().filter(|u| !u.is_empty()).map(String::from);
    let discord_url = v["discord_url"].as_str().filter(|u| !u.is_empty()).map(String::from);

    // автор (власник команди)
    let mut author = String::new();
    if let Some(team) = v["team"].as_str() {
        if let Ok(members) = downloader::get_json(&format!("{API}/team/{team}/members")) {
            if let Some(arr) = members.as_array() {
                // шукаємо власника, інакше першого
                let owner = arr.iter().find(|m| m["role"].as_str() == Some("owner")).or_else(|| arr.first());
                if let Some(m) = owner {
                    author = m["user"]["username"].as_str().unwrap_or("").to_string();
                    if author.is_empty() {
                        author = m["user"]["name"].as_str().unwrap_or("").to_string();
                    }
                }
            }
        }
    }

    // версії
    let ver_resp = client()
        .get(format!("{API}/project/{project_id}/version"))
        .send()
        .map_err(|e| format!("Modrinth: {e}"))?;
    let mut versions = Vec::new();
    if ver_resp.status().is_success() {
        if let Ok(list) = ver_resp.json::<Value>() {
            if let Some(arr) = list.as_array() {
                for ver in arr.iter().take(60) {
                    versions.push(ProjectVersion {
                        id: ver["id"].as_str().unwrap_or("").to_string(),
                        name: ver["name"].as_str().unwrap_or("").to_string(),
                        version_number: ver["version_number"].as_str().unwrap_or("").to_string(),
                        date_published: ver["date_published"].as_str().unwrap_or("").to_string(),
                        downloads: ver["downloads"].as_u64().unwrap_or(0),
                    });
                }
            }
        }
    }

    Ok(ProjectDetails {
        id: project_id.to_string(),
        slug,
        title,
        description,
        body,
        icon_url,
        downloads,
        followers,
        author,
        categories,
        gallery,
        versions,
        source_url,
        issues_url,
        wiki_url,
        discord_url,
    })
}

/// Ставить мод разом з обов'язковими залежностями. Повертає імена нових файлів.
pub fn install(project_id: &str, mc: &str, loader: &str, mods_dir: &Path) -> Result<Vec<String>, String> {
    install_with_progress(project_id, mc, loader, mods_dir, &mut |_, _| {})
}

pub fn install_with_progress(
    project_id: &str,
    mc: &str,
    loader: &str,
    mods_dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<String>, String> {
    if loaders_for(loader).is_empty() {
        return Err("Для Vanilla моди недоступні".into());
    }
    let mc = &mc_for_modrinth(mc)?;
    fs::create_dir_all(mods_dir).map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    install_one(project_id, None, mc, loader, mods_dir, &mut seen, &mut out, 0, on_progress)?;
    Ok(out)
}

pub fn install_version(project_id: &str, version_id: &str, mc: &str, loader: &str, mods_dir: &Path) -> Result<Vec<String>, String> {
    install_version_with_progress(project_id, version_id, mc, loader, mods_dir, &mut |_, _| {})
}

pub fn install_version_with_progress(
    project_id: &str,
    version_id: &str,
    mc: &str,
    loader: &str,
    mods_dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<String>, String> {
    fs::create_dir_all(mods_dir).map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    install_one(project_id, Some(version_id), mc, loader, mods_dir, &mut seen, &mut out, 0, on_progress)?;
    Ok(out)
}
pub fn list_mods(mods_dir: &Path) -> Vec<ModFile> {
    let mut v: Vec<ModFile> = fs::read_dir(mods_dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let enabled = name.ends_with(".jar");
                    if !enabled && !name.ends_with(".jar.disabled") {
                        return None;
                    }
                    Some(ModFile { size: e.metadata().map(|m| m.len()).unwrap_or(0), name, enabled })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}

pub fn toggle_mod(mods_dir: &Path, name: &str) -> Result<(), String> {
    safe_name(name)?;
    let from = mods_dir.join(name);
    let to = match name.strip_suffix(".disabled") {
        Some(base) => mods_dir.join(base),
        None => mods_dir.join(format!("{name}.disabled")),
    };
    fs::rename(from, to).map_err(|e| e.to_string())
}

pub fn remove_mod(mods_dir: &Path, name: &str) -> Result<(), String> {
    safe_name(name)?;
    fs::remove_file(mods_dir.join(name)).map_err(|e| e.to_string())
}

// ------------------------------------------------------------ ресурспаки та шейдери

/// Список паків (ресурспаки .zip/.jar, шейдери .zip) у теці, з підтримкою .disabled.
pub fn list_packs(packs_dir: &Path) -> Vec<ModFile> {
    let mut v: Vec<ModFile> = fs::read_dir(packs_dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let base = name.strip_suffix(".disabled").unwrap_or(&name);
                    let enabled = name == base;
                    if !base.ends_with(".zip") && !base.ends_with(".jar") && !base.ends_with(".litemod") {
                        return None;
                    }
                    Some(ModFile { size: e.metadata().map(|m| m.len()).unwrap_or(0), name, enabled })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}

/// Вибір сумісної версії пака (ресурспак/шейдер): спершу із фільтром версії,
/// потім — будь-яка остання (паки часто версіонезалежні).
fn pick_pack_version(project: &str, mc: Option<&str>) -> Result<Value, String> {
    let mut last_err: Option<String> = None;
    if let Some(mc) = mc {
        let gv = serde_json::to_string(&[mc]).unwrap_or_else(|_| "[]".into());
        match downloader::get_json_with_query(
            &format!("{API}/project/{project}/version"),
            &[("game_versions", gv.as_str())],
            Duration::from_secs(30),
        ) {
            Ok(list) => {
                if let Some(first) = list.as_array().and_then(|a| a.first()) {
                    return Ok(first.clone());
                }
                last_err = Some("Немає версії під цю гру".into());
            }
            Err(e) => {
                last_err = Some(format!("Modrinth: {e}"));
            }
        }
    }
    let list = downloader::get_json_with_query(
        &format!("{API}/project/{project}/version"),
        &[],
        Duration::from_secs(30),
    )
    .map_err(|e| format!("Modrinth: {e}"))?;
    list.as_array()
        .and_then(|a| a.first())
        .cloned()
        .ok_or_else(|| last_err.unwrap_or_else(|| "У пака немає версій".into()))
}

/// Встановлення ресурспака або шейдера (без залежностей і лоадер-фільтрів) у цільову теку.
pub fn install_pack(kind: &str, project_id: &str, mc: &str, dest_dir: &Path) -> Result<Vec<String>, String> {
    install_pack_with_progress(kind, project_id, mc, dest_dir, &mut |_, _| {})
}

pub fn install_pack_with_progress(
    kind: &str,
    project_id: &str,
    mc: &str,
    dest_dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Vec<String>, String> {
    let mc_clean = mc_for_modrinth(mc).ok();
    let ver = pick_pack_version(project_id, mc_clean.as_deref())?;
    let files = ver["files"].as_array().ok_or("У версії немає файлів")?;
    let file = files
        .iter()
        .find(|f| f["primary"].as_bool() == Some(true))
        .or_else(|| files.first())
        .ok_or("У версії немає файлів")?;
    let name = file["filename"].as_str().ok_or("Немає імені файлу")?;
    safe_name(name)?;
    let url = file["url"].as_str().ok_or("Немає url файлу")?;
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let dest = dest_dir.join(name);
    if dest.exists() {
        return Ok(Vec::new());
    }
    downloader::download_with_progress(url, &dest, file["hashes"]["sha1"].as_str(), on_progress)?;
    let _ = kind;
    Ok(vec![name.to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_for_maps_sorts() {
        assert_eq!(index_for("relevance", true), "relevance");
        // без запиту relevance безглуздий → сортуємо за завантаженнями
        assert_eq!(index_for("relevance", false), "downloads");
        assert_eq!(index_for("downloads", true), "downloads");
        assert_eq!(index_for("downloads", false), "downloads");
        assert_eq!(index_for("newest", false), "newest");
        assert_eq!(index_for("updated", false), "updated");
        assert_eq!(index_for("unknown", true), "relevance");
    }

    #[test]
    fn parse_search_extracts_total() {
        let v: Value = serde_json::json!({
            "total_hits": 79485,
            "hits": [
                { "project_id": "abc", "title": "T", "description": "D", "downloads": 5,
                  "author": "A", "icon_url": "" }
            ]
        });
        let r = parse_search(&v);
        assert_eq!(r.total, 79485);
        assert_eq!(r.hits.len(), 1);
        assert_eq!(r.hits[0].id, "abc");
        assert_eq!(r.hits[0].icon_url, None);
        assert_eq!(r.hits[0].source, "modrinth");
    }

    #[test]
    fn project_type_validated() {
        assert!(project_type_for("mod").is_ok());
        assert!(project_type_for("resourcepack").is_ok());
        assert!(project_type_for("shader").is_ok());
        assert!(project_type_for("modpack").is_err());
    }

    #[test]
    fn list_packs_filters_zip_and_disabled() {
        let tmp = std::env::temp_dir().join(format!("voxel-test-packs-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        fs::write(tmp.join("pack_a.zip"), b"x").unwrap();
        fs::write(tmp.join("pack_b.zip.disabled"), b"x").unwrap();
        fs::write(tmp.join("readme.txt"), b"x").unwrap();
        let list = list_packs(&tmp);
        let names: Vec<&str> = list.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"pack_a.zip"));
        assert!(names.contains(&"pack_b.zip.disabled"));
        assert!(!names.contains(&"readme.txt"));
        let a = list.iter().find(|f| f.name == "pack_a.zip").unwrap();
        assert!(a.enabled);
        let b = list.iter().find(|f| f.name == "pack_b.zip.disabled").unwrap();
        assert!(!b.enabled);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn index_for_supports_follows() {
        assert_eq!(index_for("follows", true), "follows");
        assert_eq!(index_for("follows", false), "follows");
    }

    #[test]
    fn clean_mc_filter_rejects_empty_and_all() {
        assert_eq!(clean_mc_filter(""), None);
        assert_eq!(clean_mc_filter("   "), None);
        assert_eq!(clean_mc_filter("all"), None);
        assert_eq!(clean_mc_filter("1.21.1").as_deref(), Some("1.21.1"));
        assert_eq!(clean_mc_filter("fabric-loader-0.20.1-26.2").as_deref(), Some("26.2"));
    }

    #[test]
    fn safe_name_rejects_traversal() {
        assert!(safe_name("sodium.jar").is_ok());
        assert!(safe_name("").is_err());
        assert!(safe_name("../evil.jar").is_err());
        assert!(safe_name("a/b.jar").is_err());
        assert!(safe_name("a\\b.jar").is_err());
    }
}
