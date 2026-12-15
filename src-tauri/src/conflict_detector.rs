//! Pre-flight сканер модів: до запуска Java читає метадані .jar
//! (fabric.mod.json / quilt.mod.json / META-INF/mods.toml / neoforge.mods.toml)
//! і виявляє лише ТІ проблеми, які гарантовано не дадуть Minecraft запуститись:
//! дублікати id, жорстко відсутні обов'язкові залежності та реальні несумісності.
//!
//! Принципи, щоб не було хибних спрацювань (на відміну від досвіду Legacy Launcher):
//! 1. М'які/опціональні поля (`recommends`, `suggests`, `conflicts` у Fabric) ігноруються —
//!    вони НЕ ламають запуск.
//! 2. Вкладені (вбудовані) бібліотеки — `jars` у fabric.mod.json та META-INF/jarjar —
//!    зараховуються як встановлені залежності.
//! 3. Завантажувальні/середовищні залежності (forge, neoforge, minecraft, java,
//!    fabricloader, quilt_loader, javafml) ніколи не рахуються відсутніми.
//! 4. `provides` (альтернативні id мода) та SemVer-діапазони (`>=`, `<=`, `>`, `<`,
//!    `^`, `~`, `*`, `1.21.x`, Maven-діапазони) обробляються коректно.
//! 5. `environment` та інша некритична метадата середовища не блокують запуск.

use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::{BufReader, Cursor, Read},
    path::Path,
};
use zip::read::ZipArchive;

#[derive(Serialize, Clone, Debug)]
pub struct ModMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    pub file: String,
    pub loader: String,
    /// (mod_id, вимога версії) — лише ЖОРСТКІ обов'язкові залежності (`depends`)
    pub depends: Vec<(String, String)>,
    /// (mod_id, діапазон зламаних версій) — реальні несумісності (`breaks`)
    pub breaks: Vec<(String, String)>,
    /// Альтернативні id мода (поле `provides` у fabric.mod.json)
    pub provides: Vec<String>,
    /// Id модів, вбудованих у цей jar (META-INF/jars/*)
    pub nested: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Conflict {
    /// duplicate | missing_dep | incompatible
    pub kind: String,
    pub mod_id: String,
    pub files: Vec<String>,
    pub message: String,
}

type JarArchive = ZipArchive<BufReader<fs::File>>;

/// Читає текстовий член архіву (мітадані мода).
fn read_zip_text(arch: &mut JarArchive, name: &str) -> Option<String> {
    let mut f = arch.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

/// Витягує метадані з одного .jar. Повертає None, якщо це не мод-джар.
fn read_meta(jar: &Path) -> Option<ModMeta> {
    let file = fs::File::open(jar).ok()?;
    let mut arch = ZipArchive::new(BufReader::new(file)).ok()?;
    let fname = jar.file_name()?.to_str()?.to_string();

    // Fabric / Quilt
    for (member, loader) in [("fabric.mod.json", "fabric"), ("quilt.mod.json", "quilt")] {
        let Some(s) = read_zip_text(&mut arch, member) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&s) else { continue };
        let obj = v.as_object()?;
        // quilt.mod.json тримає все в квіті «quilt_loader»
        let obj = if member == "quilt.mod.json" {
            obj.get("quilt_loader")?.as_object()?
        } else {
            obj
        };
        let get = |k: &str| obj.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let id = get("id");
        let is_quilt = member == "quilt.mod.json";
        // Назва quilt-мода живе в metadata.name
        let name = if is_quilt {
            obj.get("metadata")
                .and_then(|m| m.get("name"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            get("name")
        };
        let depends = if is_quilt { list_reqs(obj.get("depends")) } else { reqs(obj.get("depends")) };
        // УВАГА: м'який розділ `conflicts` у fabric.mod.json НЕ блокує запуск —
        // читаємо лише жорсткий `breaks`.
        let breaks = if is_quilt { list_reqs(obj.get("breaks")) } else { reqs(obj.get("breaks")) };
        // provides: у fabric — масив рядків, у quilt — рядки або об'єкти {id}
        let provides = list_reqs(obj.get("provides")).into_iter().map(|(id, _)| id).collect();
        let nested = nested_ids(&mut arch);
        return Some(ModMeta {
            id,
            name,
            version: get("version"),
            file: fname,
            loader: loader.into(),
            depends,
            breaks,
            provides,
            nested,
        });
    }

    // Forge / NeoForge: META-INF/mods.toml або neoforge.mods.toml (наївний парсинг TOML)
    for member in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        let Some(s) = read_zip_text(&mut arch, member) else { continue };
        let mut meta = parse_toml_meta(&s, &fname);
        meta.nested = nested_ids(&mut arch);
        return Some(meta);
    }
    None
}

/// Карта вимог версій (fabric.mod.json): mod_id → рядок або масив рядків.
fn reqs(v: Option<&Value>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(Value::Object(map)) = v {
        for (k, val) in map {
            let req = match val {
                Value::String(s) => s.clone(),
                // масив версій — складений діапазон, усі частини мають виконуватись
                Value::Array(a) => a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<&str>>()
                    .join(" "),
                _ => "*".into(),
            };
            out.push((k.clone(), req));
        }
    }
    out
}

/// Список залежностей quilt.mod.json: рядки ("fabric-api") або об'єкти {id, versions}.
fn list_reqs(v: Option<&Value>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(Value::Array(a)) = v {
        for x in a {
            match x {
                Value::String(s) => out.push((s.clone(), "*".into())),
                Value::Object(o) => {
                    let id = o.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
                    if !id.is_empty() {
                        let ver = o
                            .get("versions")
                            .and_then(|i| i.as_str())
                            .unwrap_or("*")
                            .to_string();
                        out.push((id, ver));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Мінімальний читач mods.toml: [[mods]] modId/version/displayName + [[dependencies.*]].
/// Залежності можуть задаватись через mandatory=true (Forge 1.16–1.20.1)
/// або type="required"/"incompatible" (NeoForge). versionRange теж парсимо.
fn parse_toml_meta(text: &str, file: &str) -> ModMeta {
    let mut id = String::new();
    let mut name = String::new();
    let mut version = String::new();
    let mut depends: Vec<(String, String)> = Vec::new();
    let mut breaks: Vec<(String, String)> = Vec::new();
    let mut section = String::new();

    // Поточний запис залежності: modId, вимога версії, mandatory, incompatible
    struct Dep {
        id: String,
        req: String,
        mandatory: bool,
        incompatible: bool,
    }
    let flush_dep = |dep: &mut Option<Dep>, depends: &mut Vec<(String, String)>, breaks: &mut Vec<(String, String)>| {
        if let Some(d) = dep.take() {
            if d.id.is_empty() {
                return;
            }
            if d.mandatory {
                depends.push((d.id.clone(), d.req.clone()));
            }
            if d.incompatible {
                breaks.push((d.id, d.req));
            }
        }
    };
    let mut cur_dep: Option<Dep> = None;

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            flush_dep(&mut cur_dep, &mut depends, &mut breaks);
            section = line.trim_matches(['[', ']', ' ', '"']).to_string();
            if section.starts_with("dependencies.") {
                let dep_id = section.trim_start_matches("dependencies.").trim_matches(['"', '\'']).to_string();
                cur_dep = Some(Dep { id: dep_id, req: "*".into(), mandatory: false, incompatible: false });
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let key = k.trim();
        let mut val = v.trim().trim_matches(['"', '\'']).to_string();
        if let Some(h) = val.find("# ") {
            val = val[..h].trim().trim_matches(['"', '\'']).to_string();
        }
        match (section.as_str(), key) {
            ("mods", "modId") if id.is_empty() => id = val.clone(),
            ("mods", "displayName") if name.is_empty() => name = val.clone(),
            ("mods", "version") if version.is_empty() => version = val,
            (s, _) if s.starts_with("dependencies.") => {
                let Some(dep) = cur_dep.as_mut() else { continue };
                match key {
                    "modId" => dep.id = val,
                    "versionRange" | "version" => dep.req = val,
                    "mandatory" => {
                        if val == "true" {
                            dep.mandatory = true;
                        }
                    }
                    "type" => match val.as_str() {
                        "required" => dep.mandatory = true,
                        "incompatible" => dep.incompatible = true,
                        // optional / embedded / discouraged / решта — м'які, не блокують
                        _ => {}
                    },
                    _ => {}
                }
            }
            _ => {}
        }
    }
    flush_dep(&mut cur_dep, &mut depends, &mut breaks);
    ModMeta {
        id: id.clone(),
        name: if name.is_empty() { id } else { name },
        version,
        file: file.to_string(),
        loader: "forge".into(),
        depends,
        breaks,
        provides: Vec::new(),
        nested: Vec::new(),
    }
}

/// mod id першого [[mods]] у toml (для вкладених jar).
fn parse_toml_id(text: &str) -> Option<String> {
    let mut in_mods = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_mods = line.trim_matches(['[', ']', ' ']) == "mods";
            continue;
        }
        if !in_mods {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "modId" {
                return Some(v.trim().trim_matches(['"', '\'']).to_string());
            }
        }
    }
    None
}

/// Id модів, вбудованих у jar: усі файли в META-INF/jars/* (JiJ у Fabric/Quilt
/// та jarJar у Forge/NeoForge) — читаємо fabric.mod.json / quilt.mod.json / mods.toml.
fn nested_ids(arch: &mut JarArchive) -> Vec<String> {
    let mut out = Vec::new();
    let names: Vec<String> = arch
        .file_names()
        .filter(|n| n.starts_with("META-INF/jars/") && n.ends_with(".jar"))
        .map(|s| s.to_string())
        .collect();
    for n in names {
        let Ok(mut f) = arch.by_name(&n) else { continue };
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_err() {
            continue;
        }
        let Ok(mut inner) = ZipArchive::new(Cursor::new(buf)) else { continue };
        for member in ["fabric.mod.json", "quilt.mod.json", "META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            if let Ok(mut mf) = inner.by_name(member) {
                let mut s = String::new();
                if mf.read_to_string(&mut s).is_err() {
                    continue;
                }
                let id = if member.ends_with(".json") {
                    (|| {
                        let v: Value = serde_json::from_str(&s).ok()?;
                        let obj = if member == "quilt.mod.json" {
                            v.get("quilt_loader")?.get("id")?.as_str()?.to_string()
                        } else {
                            v.get("id")?.as_str()?.to_string()
                        };
                        Some(obj)
                    })()
                } else {
                    parse_toml_id(&s)
                };
                if let Some(id) = id {
                    if !id.is_empty() {
                        out.push(id);
                    }
                }
                break;
            }
        }
    }
    out
}

/// Завантажувальні/середовищні залежності: вони надаються самим лаунчером/лоадером,
/// а не jar'ами у mods/, тому їх неможливо «відсутні» у нашому розумінні.
fn is_loader_dep(id: &str) -> bool {
    matches!(
        id,
        "minecraft" | "java" | "fabricloader" | "quilt_loader" | "forge" | "neoforge" | "javafml" | "fml" | "forgejavafml"
    )
}

// ---------------------------------------------------------------------------
// Порівняння версій
// ---------------------------------------------------------------------------

/// Числове ядро версії: "1.21.1+build.2" → [1,21,1], "2.0.1-beta.1" → [2,0,1].
/// Порожній вектор — версію не вдалося розібрати (у таких випадках не судимо).
fn parse_ver(s: &str) -> Vec<u64> {
    let core = s.trim().trim_start_matches('v');
    let core = core.split(['+', '-']).next().unwrap_or(core);
    core.split('.').filter_map(|p| p.trim().parse::<u64>().ok()).collect()
}

/// Лексикографічне порівняння "a >= b" з добиранням нулів до однакової довжини.
fn ver_ge(a: &[u64], b: &[u64]) -> bool {
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    true
}

/// Maven-діапазон: "[1.20,)", "(1.20,1.21.4]", "[1.21]", "[,1.21)".
fn maven_range(cl: &str, vnum: &[u64]) -> bool {
    let bytes = cl.as_bytes();
    let Some((&lo_ch, _)) = bytes.split_first() else { return true };
    let Some((&hi_ch, _)) = bytes.split_last() else { return true };
    let lo_inc = match lo_ch {
        b'[' => true,
        b'(' => false,
        _ => return true,
    };
    let hi_inc = match hi_ch {
        b']' => true,
        b')' => false,
        _ => return true,
    };
    let body = &cl[1..cl.len().saturating_sub(1)];
    let mut it = body.splitn(2, ',');
    let lo = it.next().unwrap_or("").trim();
    let hi = it.next().unwrap_or("").trim();

    if !lo.is_empty() {
        let lv = parse_ver(lo);
        if lv.is_empty() {
            return true; // нижню межу не розібрали — не судимо
        }
        if !ver_ge(vnum, &lv) || (!lo_inc && vnum == lv.as_slice()) {
            return false;
        }
    }
    if !hi.is_empty() {
        let hv = parse_ver(hi);
        if hv.is_empty() {
            return true;
        }
        if !ver_ge(&hv, vnum) || (!hi_inc && vnum == hv.as_slice()) {
            return false;
        }
    }
    true
}

/// Точна версія (можливо, з wildcards): "1.21", "1.21.x", "2.*".
/// Порівнюємо лише ті компоненти, що вказані у вимозі — так "1.21" не ламає "1.21.4".
fn exact_matches(cl: &str, vnum: &[u64]) -> bool {
    let cl = cl.trim().trim_start_matches('=');
    for (i, part) in cl.split('.').enumerate() {
        let part = part.trim();
        if matches!(part, "*" | "x" | "X") {
            return true; // wildcard — решта компонентів будь-яка
        }
        match part.parse::<u64>() {
            Ok(n) => {
                if vnum.get(i).copied().unwrap_or(0) != n {
                    return false;
                }
            }
            // нечисловий компонент (пре-реліз тощо) — не можемо надійно судити
            Err(_) => return true,
        }
    }
    true
}

/// Одна умова діапазону: ">=1.21", "~1.21.1", "^1.8", "[1.20,)", "1.21.x", "*".
fn clause_matches(cl: &str, vnum: &[u64]) -> bool {
    let cl = cl.trim();
    if cl.is_empty() || cl == "*" {
        return true;
    }
    if cl.starts_with('[') || cl.starts_with('(') {
        return maven_range(cl, vnum);
    }
    if let Some(rest) = cl.strip_prefix(">=") {
        let r = parse_ver(rest);
        return r.is_empty() || ver_ge(vnum, &r);
    }
    if let Some(rest) = cl.strip_prefix("<=") {
        let r = parse_ver(rest);
        return r.is_empty() || ver_ge(&r, vnum);
    }
    if let Some(rest) = cl.strip_prefix('>') {
        let r = parse_ver(rest);
        return r.is_empty() || (ver_ge(vnum, &r) && vnum != r.as_slice());
    }
    if let Some(rest) = cl.strip_prefix('<') {
        let r = parse_ver(rest);
        return r.is_empty() || (ver_ge(&r, vnum) && vnum != r.as_slice());
    }
    if let Some(rest) = cl.strip_prefix('^') {
        // ^1.21.1 → >=1.21.1, <2.0.0
        let r = parse_ver(rest);
        return r.is_empty() || (ver_ge(vnum, &r) && vnum[0] == r[0]);
    }
    if let Some(rest) = cl.strip_prefix('~') {
        // ~1.21.1 → >=1.21.1, <1.22.0 (однакові major і minor)
        let r = parse_ver(rest);
        return r.is_empty()
            || (ver_ge(vnum, &r) && vnum[0] == r[0] && vnum.get(1).copied().unwrap_or(0) == r.get(1).copied().unwrap_or(0));
    }
    // "точна" версія з wildcards (бережна семантика: лише вказані компоненти мають збігатись)
    exact_matches(cl, vnum)
}

/// Чи задовольняє версія `ver` вимогу `req`.
/// Підтримує: "*", порожнє, точні версії, wildcards ("1.21.x"), "^", "~",
/// ">=", "<=", ">", "<", Maven-діапазони та складені діапазони ("1.19 && <1.21").
/// Якщо вимогу або версію не вдалося розібрати — повертає true (не блокуємо запуск).
fn req_matches(req: &str, ver: &str) -> bool {
    let req = req.trim();
    let req = req.split('\u{0}').next().unwrap_or(req);
    let ver = ver.trim();
    if req == "*" || req.is_empty() {
        return true;
    }
    let vnum = parse_ver(ver);
    if vnum.is_empty() {
        return true; // версію встановленого мода не розібрали — не судимо
    }
    for token in req
        .split(|c: char| c.is_whitespace() || c == ';' || c == '&')
        .map(|c| c.trim())
        .filter(|c| !c.is_empty() && *c != "&&")
    {
        // Maven-діапазон "[1.20,1.21.4]" містить кому всередині — не ріжемо його
        if token.contains('[') || token.contains('(') {
            if !clause_matches(token, &vnum) {
                return false;
            }
        } else {
            for clause in token.split(',').map(|c| c.trim()).filter(|c| !c.is_empty()) {
                if !clause_matches(clause, &vnum) {
                    return false;
                }
            }
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Скан теки mods/
// ---------------------------------------------------------------------------

/// Головний скан теки mods/. Повертає знайдені конфлікти (0 — усе чисто).
pub fn scan(mods_dir: &Path) -> Vec<Conflict> {
    let mut metas: Vec<ModMeta> = Vec::new();
    let Ok(rd) = fs::read_dir(mods_dir) else { return Vec::new() };
    for e in rd.flatten() {
        let p = e.path();
        let is_jar = p.extension().and_then(|x| x.to_str()).map(|x| x == "jar").unwrap_or(false);
        if is_jar {
            if let Some(m) = read_meta(&p) {
                if !m.id.is_empty() {
                    metas.push(m);
                }
            }
        }
    }
    if metas.is_empty() {
        return Vec::new();
    }

    let mut out: Vec<Conflict> = Vec::new();

    // 1. Дублікати mod id (лише серед верхньорівневих jar: вкладені не рахуємо дублікатами)
    let mut by_id: HashMap<&str, Vec<&ModMeta>> = HashMap::new();
    for m in &metas {
        by_id.entry(m.id.as_str()).or_default().push(m);
    }
    for (id, group) in &by_id {
        if group.len() > 1 {
            out.push(Conflict {
                kind: "duplicate".into(),
                mod_id: (*id).into(),
                files: group.iter().map(|m| m.file.clone()).collect(),
                message: format!(
                    "Мод «{id}» зустрічається {} рази. Залиш один файл (найновішу версію) і видали решту.",
                    group.len()
                ),
            });
        }
    }

    // 2. Індекс встановлених модів: верхньорівневі id + provides + вбудовані (nested) id
    let mut installed: Vec<String> = Vec::new();
    for m in &metas {
        installed.push(m.id.clone());
        installed.extend(m.provides.iter().filter(|p| !p.is_empty()).cloned());
        installed.extend(m.nested.iter().filter(|p| !p.is_empty()).cloned());
    }
    let is_installed = |dep: &str| installed.iter().any(|i| i == dep);

    for m in &metas {
        // 2a. Відсутні ЖОРСТКІ залежності (`depends`)
        for (dep, req) in &m.depends {
            if dep.is_empty() || is_loader_dep(dep) || dep == &m.id {
                continue;
            }
            if !is_installed(dep) {
                out.push(Conflict {
                    kind: "missing_dep".into(),
                    mod_id: dep.clone(),
                    files: vec![m.file.clone()],
                    message: format!(
                        "«{}» потребує мод «{dep}», але його немає в mods/. Встанови залежність або прибери мод.",
                        m.name
                    ),
                });
                continue;
            }
            // Версію перевіряємо лише тоді, коли dep — це окремий верхньорівневий jar
            // з розібраною версією. Вбудовані/викликані через provides не судимо.
            let Some(group) = by_id.get(dep.as_str()) else { continue };
            let ver_ok = group.iter().any(|g| req_matches(req, &g.version));
            if !ver_ok {
                out.push(Conflict {
                    kind: "missing_dep".into(),
                    mod_id: dep.clone(),
                    files: vec![m.file.clone()],
                    message: format!(
                        "«{}» потребує «{dep}» версії {req}, а встановлено іншу. Онови залежність.",
                        m.name
                    ),
                });
            }
        }
        // 2b. Реальні несумісності (`breaks`): зламає запуск, ТІЛЬКИ якщо встановлена
        // версія потрапляє у зламаний діапазон.
        for (dep, req) in &m.breaks {
            if dep.is_empty() || is_loader_dep(dep) || dep == &m.id || !is_installed(dep) {
                continue;
            }
            let confirmed = match by_id.get(dep.as_str()) {
                Some(group) => group.iter().any(|g| req_matches(req, &g.version)),
                // версію визначити не можна — блокуємо лише за явного "*" (зламано все)
                None => matches!(req.trim(), "*" | ""),
            };
            if confirmed {
                out.push(Conflict {
                    kind: "incompatible".into(),
                    mod_id: dep.clone(),
                    files: vec![m.file.clone()],
                    message: format!(
                        "«{}» несумісний із «{dep}» ({req}). Прибери один із модів, інакше гра не завантажиться.",
                        m.name
                    ),
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Тести
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write as _;
    use zip::{CompressionMethod, write::SimpleFileOptions};

    fn temp_mods_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("voxeler-conflict-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_jar(dir: &Path, file: &str, members: &[(&str, Vec<u8>)]) {
        let f = fs::File::create(dir.join(file)).unwrap();
        let mut w = zip::ZipWriter::new(f);
        for (name, content) in members {
            w.start_file(*name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated))
                .unwrap();
            w.write_all(content).unwrap();
        }
        w.finish().unwrap();
    }

    /// fabric.mod.json: базовий мод + довільні додаткові поля
    fn fj(id: &str, version: &str, mut extra: Value) -> Vec<u8> {
        let mut obj = json!({ "id": id, "version": version });
        if let (Some(a), Some(b)) = (obj.as_object_mut(), extra.as_object_mut()) {
            for (k, v) in b {
                a.insert(k.clone(), v.clone());
            }
        }
        obj.to_string().into_bytes()
    }

    /// Байти вбудованого jar з fabric.mod.json (для `jars` / META-INF/jars)
    fn nested_fabric_bytes(id: &str, version: &str) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            w.start_file("fabric.mod.json", SimpleFileOptions::default()).unwrap();
            w.write_all(&fj(id, version, json!({}))).unwrap();
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    fn mods_toml(mod_id: &str, deps: &[(&str, &str, bool)]) -> String {
        let mut s = format!("[[mods]]\nmodId=\"{mod_id}\"\nversion=\"1.0\"\ndisplayName=\"{mod_id}\"\n\n");
        for (dep, range, mandatory) in deps {
            s.push_str(&format!(
                "[[dependencies.{mod_id}]]\nmodId=\"{dep}\"\nmandatory={mandatory}\nversionRange=\"{range}\"\n\n"
            ));
        }
        s
    }

    // ------------------------- одиничні тести matcher'а -------------------------

    #[test]
    fn ranges_match_semver() {
        // ">=1.21" vs 1.21.4 — сумісно
        assert!(req_matches(">=1.21", "1.21.4"));
        // "^1.21.1" — сумісні 1.21.x, несумісні 2.0.0 та 1.20.9
        assert!(req_matches("^1.21.1", "1.21.9"));
        assert!(req_matches("^1.21.1", "1.21.1"));
        assert!(!req_matches("^1.21.1", "2.0.0"));
        assert!(!req_matches("^1.21.1", "1.20.9"));
        // "~1.21.1" — патчі 1.21.x, але не 1.22.0
        assert!(req_matches("~1.21.1", "1.21.5"));
        assert!(!req_matches("~1.21.1", "1.22.0"));
        // wildcard-діапазон
        assert!(req_matches("1.21.x", "1.21.4"));
        assert!(!req_matches("1.21.x", "1.20.1"));
        // складений діапазон (AND)
        assert!(req_matches(">=1.19 <1.21", "1.20.4"));
        assert!(!req_matches(">=1.19 <1.21", "1.21.1"));
        // "*" і порожнє — усе сумісно
        assert!(req_matches("*", "0.0.1"));
        assert!(req_matches("", "1.2.3"));
        // build/prerelease-суфікси не ламають порівняння
        assert!(req_matches(">=0.100.0", "0.100.4+1.21.1"));
        assert!(req_matches("1.21.1", "1.21.1+build.1"));
        // Maven-діапазон
        assert!(req_matches("[1.20,)", "1.21"));
        assert!(req_matches("(1.20,1.21.4]", "1.21.4"));
        assert!(!req_matches("(1.20,1.21.4]", "1.21.5"));
        assert!(req_matches("[1.21]", "1.21"));
        // нерозібрана версія не блокує
        assert!(req_matches(">=1.0", "some-weird-version"));
    }

    // ------------------------- валідна збірка — 0 конфліктів -------------------------

    #[test]
    fn valid_pack_with_nested_libs_and_ranges_has_no_conflicts() {
        let dir = temp_mods_dir("valid");

        // мод із складними залежностями: вбудований cloth-config, provides-залежність
        // "fabric", діапазони версій, а також М'ЯКІ recommends/suggests/conflicts —
        // які не мають викликати конфліктів
        let moda = fj(
            "moda",
            "1.2.0",
            json!({
                "name": "Mod A",
                "depends": {
                    "fabric-api": ">=0.92.0",
                    "cloth-config": "^11.0.0",
                    "fabric": "*",
                    "minecraft": "1.21.x",
                    "java": ">=17",
                    "fabricloader": ">=0.15.0"
                },
                "recommends": { "sodium": ">=0.5" },
                "suggests": { "iris": "*" },
                "conflicts": { "optifine": "*" }
            }),
        );
        write_jar(
            &dir,
            "moda.jar",
            &[
                ("fabric.mod.json", moda),
                ("META-INF/jars/cloth-config-11.1.1.jar", nested_fabric_bytes("cloth-config", "11.1.1")),
            ],
        );

        // fabric-api: provides "fabric" (залежність "fabric" має вирішитись)
        write_jar(
            &dir,
            "fabric-api.jar",
            &[(
                "fabric.mod.json",
                fj("fabric-api", "0.100.4+1.21.1", json!({ "provides": ["fabric"] })),
            )],
        );

        let conflicts = scan(&dir);
        assert!(
            conflicts.is_empty(),
            "валідна збірка не має мати конфліктів, знайдено: {conflicts:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn soft_conflicts_section_does_not_block() {
        let dir = temp_mods_dir("soft");
        write_jar(
            &dir,
            "a.jar",
            &[(
                "fabric.mod.json",
                fj("moda", "1.0.0", json!({ "conflicts": { "modb": "*" } })),
            )],
        );
        write_jar(&dir, "b.jar", &[("fabric.mod.json", fj("modb", "2.0.0", json!({})))]);
        // Fabric `conflicts` — м'який розділ: гра запускається з попередженням
        assert!(scan(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn breaks_outside_version_range_does_not_block() {
        let dir = temp_mods_dir("breaks-ok");
        write_jar(
            &dir,
            "a.jar",
            &[("fabric.mod.json", fj("moda", "1.0.0", json!({ "breaks": { "sodium": "<0.5.0" } })))],
        );
        write_jar(&dir, "sodium.jar", &[("fabric.mod.json", fj("sodium", "0.5.4", json!({})))]);
        assert!(scan(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn forge_loader_deps_not_flagged() {
        let dir = temp_mods_dir("forge");
        // типова Forge-збірка: mandatory-залежності від forge/minecraft/java
        write_jar(
            &dir,
            "fmod.jar",
            &[(
                "META-INF/mods.toml",
                mods_toml("fmod", &[("forge", "[47,)", true), ("minecraft", "[1.20.1,1.21)", true), ("java", "[17,)", true)])
                    .into_bytes(),
            )],
        );
        assert!(scan(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn forge_jarjar_nested_dep_satisfies_dependency() {
        let dir = temp_mods_dir("jarjar");
        let toml = mods_toml("fmod", &[("forge", "[47,)", true)]);
        write_jar(
            &dir,
            "fmod.jar",
            &[
                ("META-INF/mods.toml", toml.into_bytes()),
                ("META-INF/jars/deplib-1.2.5.jar", nested_fabric_bytes("deplib", "1.2.5")),
            ],
        );
        write_jar(
            &dir,
            "other.jar",
            &[(
                "META-INF/mods.toml",
                mods_toml("other", &[("deplib", "[1.2,1.3)", true)]).into_bytes(),
            )],
        );
        // deplib вбудований у fmod → залежність задоволена
        assert!(scan(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn quilt_deps_and_provides_resolved() {
        let dir = temp_mods_dir("quilt");
        let quilt = json!({
            "quilt_loader": {
                "id": "qmod",
                "version": "1.0.0",
                "metadata": { "name": "Quilt Mod" },
                "depends": [
                    "fabric-api",
                    { "id": "qdep", "versions": ">=1.0" }
                ],
                "provides": [{ "id": "qmod-alias", "versions": "*" }]
            }
        });
        write_jar(&dir, "qmod.jar", &[("quilt.mod.json", quilt.to_string().into_bytes())]);
        write_jar(
            &dir,
            "fabric-api.jar",
            &[("fabric.mod.json", fj("fabric-api", "0.100.4", json!({})))],
        );
        // qdep відсутній → має бути рівно один missing_dep
        let conflicts = scan(&dir);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].kind, "missing_dep");
        assert_eq!(conflicts[0].mod_id, "qdep");
        let _ = fs::remove_dir_all(&dir);
    }

    // ------------------------- критичні випадки виявляються -------------------------

    #[test]
    fn hard_missing_dependency_detected() {
        let dir = temp_mods_dir("missing");
        write_jar(
            &dir,
            "moda.jar",
            &[("fabric.mod.json", fj("moda", "1.0.0", json!({ "depends": { "sodium": "*" } })))],
        );
        let conflicts = scan(&dir);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].kind, "missing_dep");
        assert_eq!(conflicts[0].mod_id, "sodium");
        assert_eq!(conflicts[0].files, vec!["moda.jar"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incompatible_version_requirement_detected() {
        let dir = temp_mods_dir("ver-mismatch");
        write_jar(
            &dir,
            "moda.jar",
            &[(
                "fabric.mod.json",
                fj("moda", "1.0.0", json!({ "depends": { "cloth-config": "^11.0.0" } })),
            )],
        );
        write_jar(
            &dir,
            "cloth-config.jar",
            &[("fabric.mod.json", fj("cloth-config", "10.0.0", json!({})))],
        );
        let conflicts = scan(&dir);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].kind, "missing_dep");
        assert_eq!(conflicts[0].mod_id, "cloth-config");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn breaks_with_matching_version_detected() {
        let dir = temp_mods_dir("breaks-hit");
        write_jar(
            &dir,
            "a.jar",
            &[("fabric.mod.json", fj("moda", "1.0.0", json!({ "breaks": { "sodium": "<0.5.0" } })))],
        );
        write_jar(&dir, "sodium.jar", &[("fabric.mod.json", fj("sodium", "0.4.9", json!({})))]);
        let conflicts = scan(&dir);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].kind, "incompatible");
        assert_eq!(conflicts[0].mod_id, "sodium");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_ids_detected() {
        let dir = temp_mods_dir("dup");
        write_jar(&dir, "a.jar", &[("fabric.mod.json", fj("dupmod", "1.0.0", json!({})))]);
        write_jar(&dir, "b.jar", &[("fabric.mod.json", fj("dupmod", "1.1.0", json!({})))]);
        let conflicts = scan(&dir);
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].kind, "duplicate");
        assert_eq!(conflicts[0].mod_id, "dupmod");
        assert_eq!(conflicts[0].files.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
