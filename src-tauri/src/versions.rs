use crate::config::Config;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Clone, Debug)]
pub struct VersionInfo {
    pub id: String,
    pub loader: String,
    pub mc_version: String,
    pub has_jar: bool,
    pub has_natives: bool,
}

#[derive(Serialize, Debug)]
pub struct ScanResult {
    pub versions: Vec<VersionInfo>,
    pub mods_count: u32,
}

pub struct Plan {
    pub main_class: String,
    pub args: Vec<String>,
    pub warnings: Vec<String>,
    pub kind: LaunchKind,
}

pub fn read_json(p: &Path) -> Option<Value> {
    let s = fs::read_to_string(p).ok()?;
    serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()
}

pub fn version_dir(root: &Path, id: &str) -> PathBuf {
    root.join("versions").join(id)
}
pub fn version_json(root: &Path, id: &str) -> PathBuf {
    version_dir(root, id).join(format!("{id}.json"))
}
pub fn version_jar(root: &Path, id: &str) -> PathBuf {
    version_dir(root, id).join(format!("{id}.jar"))
}

fn detect_loader(id: &str, v: &Value) -> &'static str {
    let main = v["mainClass"].as_str().unwrap_or("");
    let libs = v["libraries"]
        .as_array()
        .map(|a| a.iter().filter_map(|l| l["name"].as_str()).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let hay = format!("{id} {main} {libs}").to_lowercase();
    if hay.contains("quilt") {
        "quilt"
    } else if hay.contains("fabric") {
        "fabric"
    } else if hay.contains("neoforge") {
        "neoforge"
    } else if hay.contains("forge") || hay.contains("cpw.mods") {
        "forge"
    } else {
        "vanilla"
    }
}

pub fn scan(root: &Path) -> ScanResult {
    let mut versions = Vec::new();
    if let Ok(rd) = fs::read_dir(root.join("versions")) {
        for e in rd.flatten() {
            let path = e.path();
            if !path.is_dir() {
                continue;
            }
            let id = e.file_name().to_string_lossy().into_owned();
            let Some(v) = read_json(&version_json(root, &id)) else { continue };
            let inherits = v["inheritsFrom"].as_str().map(String::from);
            let has_jar = version_jar(root, &id).exists()
                || inherits
                    .as_deref()
                    .map(|p| version_jar(root, p).exists())
                    .unwrap_or(false);
            let has_natives = path.join("natives").is_dir()
                || inherits
                    .as_deref()
                    .map(|p| version_dir(root, p).join("natives").is_dir())
                    .unwrap_or(false);
            let mc_raw = inherits.clone().unwrap_or_else(|| id.clone());
            versions.push(VersionInfo {
                loader: detect_loader(&id, &v).into(),
                // "Forge 1.20.1" (злиті json без inheritsFrom) → чисте "1.20.1",
                // щоб фасет Modrinth не був сміттєвим
                mc_version: normalize_mc(&mc_raw).unwrap_or(mc_raw),
                id,
                has_jar,
                has_natives,
            });
        }
    }
    versions.sort_by(|a, b| b.id.to_lowercase().cmp(&a.id.to_lowercase()));
    let mods_count = fs::read_dir(root.join("mods"))
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().map(|x| x == "jar").unwrap_or(false))
                .count() as u32
        })
        .unwrap_or(0);
    ScanResult { versions, mods_count }
}

/// Читає <id>.json і, якщо є inheritsFrom, зливає з батьківським (Fabric/Forge/Quilt).
pub fn load_merged(root: &Path, id: &str) -> Result<Value, String> {
    load_merged_depth(root, id, 0)
}

fn load_merged_depth(root: &Path, id: &str, depth: u8) -> Result<Value, String> {
    if depth > 5 {
        return Err("Занадто глибокий ланцюжок inheritsFrom".into());
    }
    let v = read_json(&version_json(root, id))
        .ok_or_else(|| format!("Не вдалося прочитати versions/{id}/{id}.json"))?;
    match v["inheritsFrom"].as_str() {
        Some(parent) => Ok(merge(load_merged_depth(root, parent, depth + 1)?, v)),
        None => Ok(v),
    }
}

fn merge(mut parent: Value, child: Value) -> Value {
    let Value::Object(child) = child else { return parent };
    let mut libs = child
        .get("libraries")
        .and_then(|l| l.as_array())
        .cloned()
        .unwrap_or_default();
    libs.extend(parent["libraries"].as_array().cloned().unwrap_or_default());
    for (k, val) in &child {
        match k.as_str() {
            "libraries" => {}
            "arguments" => {
                for kind in ["jvm", "game"] {
                    if let Some(arr) = val.get(kind).and_then(|a| a.as_array()) {
                        let slot = &mut parent["arguments"][kind];
                        if !slot.is_array() {
                            *slot = Value::Array(vec![]);
                        }
                        if let Some(slot_arr) = slot.as_array_mut() {
                            slot_arr.extend(arr.iter().cloned());
                        }
                    }
                }
            }
            _ => parent[k.as_str()] = val.clone(),
        }
    }
    parent["libraries"] = Value::Array(libs);
    parent
}

pub fn required_java(v: &Value) -> Option<u32> {
    v["javaVersion"]["majorVersion"].as_u64().map(|n| n as u32)
}

/// «1.20.1» / «26.2» — чи виглядає рядок як чиста версія Minecraft.
fn is_plain_mc(s: &str) -> bool {
    let segs: Vec<&str> = s.split('.').collect();
    segs.len() >= 2 && segs.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()))
}

/// Витягує номер версії з рядка типу «Forge 1.20.1», «OptiFine 1.12.2» або «fabric-loader-0.20.1-26.2».
/// Підтримує класичні версії 1.x та сучасні річні версії 20.x–99.x (наприклад 26.2).
/// `None` — якщо рядок сам є версією без «сміттєвого» префікса, або номер не знайдено.
pub fn normalize_mc(s: &str) -> Option<String> {
    let t = s.trim();
    if is_plain_mc(t) {
        return None; // уже нормальна версія
    }
    t.split([' ', '-', '_'])
        .rev()
        .find(|tok| {
            is_plain_mc(tok)
                && tok
                    .split('.')
                    .next()
                    .and_then(|m| m.parse::<u32>().ok())
                    .map(|m| m == 1 || (20..=99).contains(&m))
                    .unwrap_or(false)
        })
        .map(String::from)
}

/// mc для запиту в Modrinth: або сама версія, або чиста версія, витягнута з
/// «Forge 1.20.1» тощо.
pub fn mc_for_modrinth(s: &str) -> Result<String, String> {
    let t = s.trim();
    if is_plain_mc(t) {
        return Ok(t.to_string());
    }
    normalize_mc(t).ok_or_else(|| format!("Не вдалося визначити версію Minecraft з «{s}»"))
}

// ---------- правила, бібліотеки, аргументи ----------

pub fn rules_ok(rules: Option<&Value>, features: &HashMap<&str, bool>) -> bool {
    let Some(arr) = rules.and_then(|r| r.as_array()) else { return true };
    let mut allowed = false;
    for r in arr {
        let allow = r["action"].as_str() == Some("allow");
        let mut matches = true;
        if let Some(os) = r.get("os") {
            if let Some(name) = os.get("name").and_then(|n| n.as_str()) {
                if name != "windows" {
                    matches = false;
                }
            }
            if let Some(arch) = os.get("arch").and_then(|n| n.as_str()) {
                if arch != "x86_64" && arch != "amd64" {
                    matches = false;
                }
            }
        }
        if let Some(f) = r.get("features").and_then(|f| f.as_object()) {
            for (k, want) in f {
                let have = features.get(k.as_str()).copied().unwrap_or(false);
                if have != want.as_bool().unwrap_or(false) {
                    matches = false;
                }
            }
        }
        if matches {
            allowed = allow;
        }
    }
    allowed
}

pub fn maven_path(name: &str) -> Option<String> {
    let (coord, ext) = name.split_once('@').unwrap_or((name, "jar"));
    let p: Vec<&str> = coord.split(':').collect();
    if p.len() < 3 {
        return None;
    }
    let group = p[0].replace('.', "/");
    let classifier = p.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Some(format!("{group}/{a}/{v}/{a}-{v}{classifier}.{ext}", a = p[1], v = p[2]))
}

pub fn lib_path(lib: &Value) -> Option<String> {
    if let Some(p) = lib["downloads"]["artifact"]["path"].as_str() {
        return Some(p.to_string());
    }
    maven_path(lib["name"].as_str()?)
}

/// group:artifact:classifier — щоб при дублях (child/parent) лишалась перша версія.
fn lib_key(lib: &Value) -> Option<String> {
    let coord = lib["name"].as_str()?.split('@').next()?;
    let p: Vec<&str> = coord.split(':').collect();
    if p.len() < 3 {
        return None;
    }
    Some(format!("{}:{}:{}", p[0], p[1], p.get(3).copied().unwrap_or("")))
}

fn collect_args(arr: &[Value], features: &HashMap<&str, bool>) -> Vec<String> {
    let mut out = Vec::new();
    for a in arr {
        match a {
            Value::String(s) => out.push(s.clone()),
            Value::Object(_) => {
                if !rules_ok(a.get("rules"), features) {
                    continue;
                }
                match &a["value"] {
                    Value::String(s) => out.push(s.clone()),
                    Value::Array(vs) => out.extend(vs.iter().filter_map(|v| v.as_str().map(String::from))),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

fn subst(s: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = s.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("${{{k}}}"), v);
    }
    out
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}


/// id версії, чий <id>.jar є клієнтом: власний, "jar" з json, батьківський (inheritsFrom) або сам id.
pub fn client_jar_id(v: &Value, id: &str) -> String {
    v["jar"]
        .as_str()
        .map(String::from)
        .or_else(|| v["inheritsFrom"].as_str().map(String::from))
        .unwrap_or_else(|| id.to_string())
}

pub fn features(cfg: &Config) -> HashMap<&'static str, bool> {
    HashMap::from([
        ("has_custom_resolution", cfg.width > 0 && cfg.height > 0),
        ("is_demo_user", false),
        ("has_quick_plays_support", false),
        ("is_quick_play_singleplayer", false),
        ("is_quick_play_multiplayer", false),
        ("is_quick_play_realms", false),
    ])
}

/// Знаходить id теки версії для інстанції (без мережі).
pub fn resolve_version(root: &Path, inst: &crate::config::Instance) -> Option<String> {
    if !inst.version_id.is_empty() {
        return version_json(root, &inst.version_id).exists().then(|| inst.version_id.clone());
    }
    scan(root)
        .versions
        .into_iter()
        .find(|v| {
            v.loader == inst.loader
                && v.mc_version == inst.mc_version
                && (inst.loader_version.is_empty() || v.id.contains(&inst.loader_version))
        })
        .map(|v| v.id)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LaunchKind {
    /// Vanilla / Fabric / Quilt: бібліотеки + jar версії
    Standard,
    /// Forge <1.13 (LaunchWrapper + tweakClass)
    Legacy,
    /// Forge/NeoForge 1.17+ (BootstrapLauncher, JPMS)
    Modern,
}

pub fn launch_kind(v: &Value) -> LaunchKind {
    let main = v["mainClass"].as_str().unwrap_or("").to_lowercase();
    if main.contains("bootstraplauncher") {
        return LaunchKind::Modern;
    }
    let mc_args = v["minecraftArguments"].as_str().unwrap_or("");
    if main == "net.minecraft.launchwrapper.launch" && mc_args.contains("--tweakClass") {
        return LaunchKind::Legacy;
    }
    LaunchKind::Standard
}

/// client-<версія>-<kind>.jar (slim / srg / extra) у шляху бібліотеки?
fn is_client_variant(rel: &str, kind: &str) -> bool {
    let file = rel.rsplit('/').next().unwrap_or(rel);
    file.starts_with("client-") && file.ends_with(&format!("-{kind}.jar"))
}

/// Прибирає з -Xxx прапорів ті, які не підтримує ця версія Java (інакше JVM не стартує).
fn sanitize_jvm_args(args: Vec<String>, java_major: Option<u32>) -> Vec<String> {
    let Some(major) = java_major else { return args };
    args.into_iter()
        .filter(|a| {
            let zgc = a.contains("ZGC") || a.contains("ZGenerational") || a.contains("ZUncommit");
            let shen = a.contains("Shenandoah");
            !((zgc && major < 15) || (a.contains("ZGenerational") && major < 21) || (shen && major < 12))
        })
        .collect()
}

pub fn build_plan(
    root: &Path,
    game_dir: &Path,
    id: &str,
    v: &Value,
    cfg: &Config,
    nickname: &str,
    uuid: &str,
    access_token: &str,
    user_type: &str,
    java_major: Option<u32>,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<Plan, String> {
    let main_class = v["mainClass"]
        .as_str()
        .ok_or("У version.json немає mainClass")?
        .to_string();
    let mut warnings: Vec<String> = Vec::new();
    let kind = launch_kind(v);

    // клієнтський jar: власний, інакше "jar"/inheritsFrom
    let own_jar = version_jar(root, id);
    let jar = if own_jar.exists() {
        own_jar
    } else {
        let p = version_jar(root, &client_jar_id(v, id));
        if !p.exists() {
            return Err(format!("Не знайдено клієнтський jar для {id}"));
        }
        p
    };

    // natives: власна тека, інакше батьківська
    let own_nat = version_dir(root, id).join("natives");
    let natives = if own_nat.is_dir() {
        own_nat
    } else {
        match v["inheritsFrom"].as_str().map(|p| version_dir(root, p).join("natives")) {
            Some(pn) if pn.is_dir() => pn,
            _ => own_nat,
        }
    };

    let features = features(cfg);

    // classpath
    let libs_dir = root.join("libraries");
    let libs = v["libraries"].as_array().cloned().unwrap_or_default();
    let total = libs.len().max(1);
    let mut seen = HashSet::new();
    let mut cp: Vec<String> = Vec::new();
    let mut missing = 0usize;
    for (i, lib) in libs.iter().enumerate() {
        progress((80 + 8 * i / total) as u32, "Збираю classpath");
        if !rules_ok(lib.get("rules"), &features) {
            continue;
        }
        let has_artifact = lib["downloads"]["artifact"].is_object();
        if lib.get("natives").is_some() && !has_artifact {
            continue; // старий формат: natives вже розпаковані в natives/
        }
        let Some(rel) = lib_path(lib) else { continue };

        // JPMS: для Modern Forge (BootstrapLauncher) з classpath треба прибрати jar-и
        // клієнта/патчей: fmlloader знаходить їх САМ за шляхами всередині libraries/.
        // Якщо лишити їх у -cp, securejarhandler зробить з них окремий boot-модуль
        // ("client", ім'я виводиться з імені файлу), який конфліктує з union-модулем
        // "minecraft" → java.lang.module.ResolutionException "split package".
        // В офіційних версійних json (forge installer) цих записів у libraries немає взагалі.
        if kind == LaunchKind::Modern
            && (is_client_variant(&rel, "slim")
                || is_client_variant(&rel, "srg")
                || is_client_variant(&rel, "extra"))
        {
            continue;
        }
        if kind == LaunchKind::Modern {
            // net.minecraftforge:forge:<ver>:client — згенерований патчений клієнт
            let parts: Vec<&str> = lib["name"].as_str().unwrap_or("").split(':').collect();
            if parts.first() == Some(&"net.minecraftforge")
                && parts.get(1) == Some(&"forge")
                && parts.get(3) == Some(&"client")
            {
                continue;
            }
        }
        if !seen.insert(lib_key(lib).unwrap_or_else(|| rel.clone())) {
            continue;
        }
        let full = libs_dir.join(&rel);
        if full.exists() {
            cp.push(s(&full));
        } else {
            missing += 1;
            if missing <= 5 {
                warnings.push(format!("Відсутня бібліотека: {rel}"));
            }
        }
    }
    if missing > 5 {
        warnings.push(format!("…та ще {} відсутніх бібліотек", missing - 5));
    }
    match kind {
        // BootstrapLauncher сам збирає модулі з libraries/; vanilla jar у -cp спричиняє split-package
        LaunchKind::Modern => {}
        LaunchKind::Legacy => {
            // coremods/ лежать поряд з mods/ інстанції; LaunchWrapper підхоплює tweakClass з аргументів
            if let Ok(rd) = fs::read_dir(game_dir.join("coremods")) {
                let mut cores: Vec<String> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().map(|x| x == "jar").unwrap_or(false))
                    .map(|p| s(&p))
                    .collect();
                cores.sort();
                cp.extend(cores);
            }
            cp.push(s(&jar));
        }
        LaunchKind::Standard => cp.push(s(&jar)),
    }

    // assets
    let assets_root = root.join("assets");
    let index_name = v["assetIndex"]["id"]
        .as_str()
        .or_else(|| v["assets"].as_str())
        .unwrap_or("legacy")
        .to_string();
    if !assets_root.join("indexes").join(format!("{index_name}.json")).exists() {
        warnings.push(format!(
            "Немає assets/indexes/{index_name}.json — звуки та текстури можуть не завантажитись"
        ));
    }

    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", nickname.to_string());
    vars.insert("version_name", id.to_string());
    vars.insert("game_directory", s(game_dir));
    vars.insert("assets_root", s(&assets_root));
    vars.insert("game_assets", s(&assets_root.join("virtual").join(&index_name)));
    vars.insert("assets_index_name", index_name);
    vars.insert("auth_uuid", uuid.to_string());
    vars.insert("auth_access_token", access_token.to_string());
    vars.insert("auth_session", access_token.to_string());
    vars.insert("auth_xuid", "0".into());
    vars.insert("clientid", "0".into());
    vars.insert("user_type", user_type.to_string());
    vars.insert("user_properties", "{}".into());
    vars.insert("version_type", v["type"].as_str().unwrap_or("release").to_string());
    vars.insert("natives_directory", s(&natives));
    vars.insert("launcher_name", "Voxel".into());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").into());
    vars.insert("classpath", cp.join(";"));
    vars.insert("classpath_separator", ";".into());
    vars.insert("library_directory", s(&libs_dir));
    vars.insert("resolution_width", cfg.width.to_string());
    vars.insert("resolution_height", cfg.height.to_string());

    let mut jvm = match v["arguments"]["jvm"].as_array() {
        Some(a) => collect_args(a, &features),
        None => vec![
            "-Djava.library.path=${natives_directory}".into(),
            "-Dminecraft.launcher.brand=${launcher_name}".into(),
            "-Dminecraft.launcher.version=${launcher_version}".into(),
        ],
    };
    if !jvm.iter().any(|a| a == "-cp" || a == "-classpath") {
        jvm.push("-cp".into());
        jvm.push("${classpath}".into());
    }
    if !jvm.iter().any(|a| a.starts_with("-Djava.library.path")) {
        jvm.push("-Djava.library.path=${natives_directory}".into());
    }
    if kind == LaunchKind::Legacy {
        jvm.push("-Dfml.ignoreInvalidMinecraftCertificates=true".into());
        jvm.push("-Dfml.ignorePatchDiscrepancies=true".into());
    }
    let game: Vec<String> = if let Some(a) = v["arguments"]["game"].as_array() {
        collect_args(a, &features)
    } else if let Some(m) = v["minecraftArguments"].as_str() {
        m.split_whitespace().map(String::from).collect()
    } else {
        Vec::new()
    };

    let user_jvm = sanitize_jvm_args(
        cfg.jvm_args.split_whitespace().map(String::from).collect(),
        java_major,
    );
    let mut args = vec![format!("-Xms{}M", cfg.ram_min_mb), format!("-Xmx{}M", cfg.ram_max_mb)];
    args.extend(user_jvm);
    args.extend(jvm.iter().map(|a| subst(a, &vars)));
    args.push(main_class.clone());
    args.extend(game.iter().map(|a| subst(a, &vars)));

    Ok(Plan { main_class, args, warnings, kind })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, content: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    #[test]
    fn fabric_over_vanilla() {
        let root = std::env::temp_dir().join(format!("voxeler-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        write(
            &root.join("versions/1.21.1/1.21.1.json"),
            r#"{"id":"1.21.1","mainClass":"net.minecraft.client.main.Main","type":"release",
            "assetIndex":{"id":"17"},"javaVersion":{"majorVersion":21},
            "libraries":[
              {"name":"org.lwjgl:lwjgl:3.3.3","downloads":{"artifact":{"path":"org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar"}}},
              {"name":"org.lwjgl:lwjgl:3.3.3:natives-windows","downloads":{"artifact":{"path":"org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"}},"rules":[{"action":"allow","os":{"name":"windows"}}]},
              {"name":"org.lwjgl:lwjgl:3.3.3:natives-macos","downloads":{"artifact":{"path":"org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-macos.jar"}},"rules":[{"action":"allow","os":{"name":"osx"}}]}
            ],
            "arguments":{"jvm":["-Djava.library.path=${natives_directory}","-cp","${classpath}"],
              "game":["--username","${auth_player_name}","--version","${version_name}",
                {"rules":[{"action":"allow","features":{"has_custom_resolution":true}}],"value":["--width","${resolution_width}"]}]}}"#,
        );
        write(&root.join("versions/1.21.1/1.21.1.jar"), "x");
        write(&root.join("versions/1.21.1/natives/dummy.dll"), "x");
        write(
            &root.join("versions/fabric-1.21.1/fabric-1.21.1.json"),
            r#"{"id":"fabric-1.21.1","inheritsFrom":"1.21.1",
            "mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient",
            "libraries":[{"name":"net.fabricmc:fabric-loader:0.16.5","url":"https://maven.fabricmc.net/"}],
            "arguments":{"jvm":["-DFabricMcEmu=x"],"game":[]}}"#,
        );
        write(&root.join("libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar"), "x");
        write(&root.join("libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"), "x");
        write(&root.join("libraries/net/fabricmc/fabric-loader/0.16.5/fabric-loader-0.16.5.jar"), "x");
        write(&root.join("assets/indexes/17.json"), "{}");
        write(&root.join("mods/a.jar"), "x");

        let scan = scan(&root);
        assert_eq!(scan.mods_count, 1);
        let f = scan.versions.iter().find(|v| v.id == "fabric-1.21.1").unwrap();
        assert_eq!(f.loader, "fabric");
        assert!(f.has_jar && f.has_natives);

        let merged = load_merged(&root, "fabric-1.21.1").unwrap();
        assert_eq!(required_java(&merged), Some(21));

        let cfg = Config::default();
        let plan = build_plan(&root, &root, "fabric-1.21.1", &merged, &cfg, "Barbos", "uuid", "0", "legacy", Some(21), &mut |_, _| {}).unwrap();
        assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
        assert_eq!(plan.main_class, "net.fabricmc.loader.impl.launch.knot.KnotClient");

        let cp_idx = plan.args.iter().position(|a| a == "-cp").unwrap();
        let cp = &plan.args[cp_idx + 1];
        assert!(cp.contains("fabric-loader-0.16.5.jar"));
        assert!(cp.contains("lwjgl-3.3.3-natives-windows.jar"));
        assert!(!cp.contains("macos"));
        assert!(cp.contains("1.21.1.jar"));

        let main_idx = plan.args.iter().position(|a| a == &plan.main_class).unwrap();
        assert!(main_idx > cp_idx);
        let tail = &plan.args[main_idx + 1..];
        assert_eq!(&tail[..2], ["--username", "Barbos"]);
        assert!(!tail.iter().any(|a| a == "--width"));
        assert!(plan.args.iter().any(|a| a == "-Xmx4096M"));

        let mut cfg2 = Config::default();
        cfg2.width = 1280;
        cfg2.height = 720;
        let plan2 = build_plan(&root, &root, "fabric-1.21.1", &merged, &cfg2, "Barbos", "uuid", "0", "legacy", Some(21), &mut |_, _| {}).unwrap();
        assert!(plan2.args.iter().any(|a| a == "--width"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn modern_forge_drops_vanilla_jar_and_client_variants() {
        let root = std::env::temp_dir().join(format!("voxeler-test-modern-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write(
            &root.join("versions/1.20.1/1.20.1.json"),
            r#"{"id":"1.20.1","mainClass":"net.minecraft.client.main.Main","assetIndex":{"id":"5"},
            "javaVersion":{"majorVersion":17},"libraries":[],"arguments":{"jvm":[],"game":[]}}"#,
        );
        write(&root.join("versions/1.20.1/1.20.1.jar"), "x");
        write(
            &root.join("versions/forge-47/forge-47.json"),
            r#"{"id":"forge-47","inheritsFrom":"1.20.1","mainClass":"cpw.mods.bootstraplauncher.BootstrapLauncher",
            "libraries":[
              {"name":"net.minecraft:client:1.20.1-2023:slim","downloads":{"artifact":{"path":"net/minecraft/client/1.20.1-2023/client-1.20.1-2023-slim.jar"}}},
              {"name":"net.minecraft:client:1.20.1-2023:srg","downloads":{"artifact":{"path":"net/minecraft/client/1.20.1-2023/client-1.20.1-2023-srg.jar"}}},
              {"name":"net.minecraft:client:1.20.1-2023:extra","downloads":{"artifact":{"path":"net/minecraft/client/1.20.1-2023/client-1.20.1-2023-extra.jar"}}},
              {"name":"net.minecraftforge:forge:1.20.1-2023:client","downloads":{"artifact":{"path":"net/minecraftforge/forge/1.20.1-2023/forge-1.20.1-2023-client.jar"}}},
              {"name":"net.minecraftforge:forge:1.20.1-2023:universal","downloads":{"artifact":{"path":"net/minecraftforge/forge/1.20.1-2023/forge-1.20.1-2023-universal.jar"}}}
            ],
            "arguments":{"jvm":["-cp","${classpath}"],"game":[]}}"#,
        );
        for f in ["slim", "srg", "extra"] {
            write(&root.join(format!("libraries/net/minecraft/client/1.20.1-2023/client-1.20.1-2023-{f}.jar")), "x");
        }
        write(&root.join("libraries/net/minecraftforge/forge/1.20.1-2023/forge-1.20.1-2023-client.jar"), "x");
        write(&root.join("libraries/net/minecraftforge/forge/1.20.1-2023/forge-1.20.1-2023-universal.jar"), "x");
        let merged = load_merged(&root, "forge-47").unwrap();
        assert_eq!(launch_kind(&merged), LaunchKind::Modern);
        let cfg = Config::default();
        let plan = build_plan(&root, &root, "forge-47", &merged, &cfg, "N", "u", "0", "legacy", Some(17), &mut |_, _| {}).unwrap();
        let cp = &plan.args[plan.args.iter().position(|a| a == "-cp").unwrap() + 1];
        // slim/srg/extra та forge-*-client мають бути виключені з -cp повністю:
        // офіційний json інсталятора їх не містить, fmlloader знаходить їх за шляхом.
        assert!(!cp.contains("-slim.jar"));
        assert!(!cp.contains("-srg.jar"));
        assert!(!cp.contains("-extra.jar"));
        assert!(!cp.contains("forge-1.20.1-2023-client.jar"));
        // universal лишають: BootstrapLauncher через ignoreList ("forge-") кладе його
        // у platform classloader замість модульного шару, і fml коректно проходить аптек.
        assert!(cp.contains("forge-1.20.1-2023-universal.jar"));
        assert!(!cp.contains("1.20.1.jar"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn zgc_dropped_on_java8() {
        let a = sanitize_jvm_args(vec!["-XX:+UseZGC".into(), "-XX:+UseG1GC".into()], Some(8));
        assert_eq!(a, vec!["-XX:+UseG1GC".to_string()]);
        let b = sanitize_jvm_args(vec!["-XX:+ZGenerational".into()], Some(17));
        assert!(b.is_empty());
    }

    #[test]
    fn normalize_mc_extracts_version() {
        assert_eq!(normalize_mc("Forge 1.20.1").as_deref(), Some("1.20.1"));
        assert_eq!(normalize_mc("OptiFine 1.12.2").as_deref(), Some("1.12.2"));
        assert_eq!(normalize_mc("1.20.1"), None); // вже чиста
        assert_eq!(normalize_mc("26.2"), None); // чужі формати не чіпаємо
        assert_eq!(mc_for_modrinth("Forge 1.20.1").unwrap(), "1.20.1");
        assert_eq!(mc_for_modrinth("1.20.1").unwrap(), "1.20.1");
        assert_eq!(mc_for_modrinth("Forge 26.2").as_deref(), Ok("26.2"));
    }

    #[test]
    fn normalize_mc_1x_and_26x() {
        assert_eq!(normalize_mc("fabric-loader-0.16.5-1.21.1").as_deref(), Some("1.21.1"));
        assert_eq!(normalize_mc("mc_1.8.9").as_deref(), Some("1.8.9"));
        assert_eq!(normalize_mc("Forge 26.2").as_deref(), Some("26.2"));
        assert_eq!(normalize_mc("fabric-loader-0.20.1-26.2").as_deref(), Some("26.2"));
        assert_eq!(normalize_mc("Quilt_26.1").as_deref(), Some("26.1"));
        assert_eq!(normalize_mc("26.2"), None);
        assert_eq!(mc_for_modrinth("Forge 26.2").unwrap(), "26.2");
        assert_eq!(normalize_mc("Forge 2.0"), None);
        assert_eq!(normalize_mc("custom-loader"), None);
        assert!(mc_for_modrinth("custom-loader").is_err());
    }
}
