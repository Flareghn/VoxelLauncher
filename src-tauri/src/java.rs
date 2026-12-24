use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Serialize, Clone, Debug)]
pub struct JavaInfo {
    pub path: String,
    pub version: String,
    pub major: u32,
}

/// Єдине джерело правди для теки managed Java-рантаймів (`<root>/runtimes`).
pub fn managed_runtimes_dir(root: &Path) -> PathBuf {
    root.join("runtimes")
}

/// Єдине джерело правди для конкретної мажорної версії managed Java (`<root>/runtimes/java-<N>`).
pub fn managed_java_dir(root: &Path, major: u32) -> PathBuf {
    managed_runtimes_dir(root).join(format!("java-{major}"))
}

#[cfg(windows)]
pub fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
pub fn no_window(_cmd: &mut Command) {}

fn parse_major(v: &str) -> Option<u32> {
    let mut it = v.split(|c| c == '.' || c == '_' || c == '-' || c == '+');
    let first: u32 = it.next()?.parse().ok()?;
    if first == 1 {
        it.next()?.parse().ok() // 1.8.0_xxx -> 8
    } else if first > 0 {
        Some(first)
    } else {
        None
    }
}

/// Витягує `(version, major)` із виводу `java -version` (передусім `stderr`, стійкий до локалізації).
pub fn parse_version_from_output(text: &str) -> Option<(String, u32)> {
    // 1. Пріоритет: значення в лапках одразу після слова "version" (напр. `openjdk version "21.0.5"`)
    let lower = text.to_ascii_lowercase();
    if let Some(vpos) = lower.find("version") {
        let after = &text[vpos + "version".len()..];
        if let Some(q1) = after.find('"') {
            let rest = &after[q1 + 1..];
            if let Some(q2) = rest.find('"') {
                let candidate = rest[..q2].trim();
                if let Some(major) = parse_major(candidate) {
                    return Some((candidate.to_string(), major));
                }
            }
        }
    }
    // 2. Будь-який сегмент у лапках, що парситься як версія Java
    let mut cursor = text;
    while let Some(q1) = cursor.find('"') {
        let rest = &cursor[q1 + 1..];
        let Some(q2) = rest.find('"') else { break };
        let candidate = rest[..q2].trim();
        if let Some(major) = parse_major(candidate) {
            return Some((candidate.to_string(), major));
        }
        cursor = &rest[q2 + 1..];
    }
    // 3. Фолбек без лапок: перший числовий токен після "version" / "openjdk" / "java"
    for kw in ["version", "openjdk", "java"] {
        if let Some(pos) = lower.find(kw) {
            let tail = &text[pos + kw.len()..];
            for tok in tail.split_whitespace().take(3) {
                let clean = tok.trim_matches(|c: char| c == '"' || c == '\'' || c == ',' || c == ';');
                if let Some(major) = parse_major(clean) {
                    return Some((clean.to_string(), major));
                }
            }
        }
    }
    None
}

pub fn probe(path: &Path) -> Option<JavaInfo> {
    let mut cmd = Command::new(path);
    cmd.arg("-version");
    no_window(&mut cmd);
    let out = cmd.output().ok()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    // `java -version` за стандартом пише у stderr; stdout — лише як фолбек
    let (version, major) = parse_version_from_output(&stderr)
        .or_else(|| parse_version_from_output(&stdout))?;
    Some(JavaInfo {
        path: path.to_string_lossy().into_owned(),
        version,
        major,
    })
}

/// Шукає `bin/java.exe` (або `bin/java` на Unix) у директорії з вкладеністю до `max_depth` рівнів (за замовчуванням 3).
pub fn find_java_exe(dir: &Path) -> Option<PathBuf> {
    find_java_exe_depth(dir, 3)
}

fn find_java_exe_depth(dir: &Path, remaining_depth: usize) -> Option<PathBuf> {
    #[cfg(windows)]
    let exe_name = "java.exe";
    #[cfg(not(windows))]
    let exe_name = "java";

    let direct = dir.join("bin").join(exe_name);
    if direct.is_file() {
        return Some(direct);
    }
    if remaining_depth == 0 {
        return None;
    }
    let mut subdirs: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    subdirs.sort();
    for sub in subdirs {
        if let Some(found) = find_java_exe_depth(&sub, remaining_depth - 1) {
            return Some(found);
        }
    }
    None
}

fn dedup_and_sort(list: Vec<JavaInfo>) -> Vec<JavaInfo> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for info in list {
        let key = fs::canonicalize(&info.path)
            .map(|p| p.to_string_lossy().to_lowercase())
            .unwrap_or_else(|_| info.path.to_lowercase());
        if seen.insert(key) {
            out.push(info);
        }
    }
    out.sort_by(|a, b| b.major.cmp(&a.major).then_with(|| a.path.cmp(&b.path)));
    out
}

pub fn detect() -> Vec<JavaInfo> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(h) = std::env::var_os("JAVA_HOME") {
        cands.push(PathBuf::from(h).join("bin").join("java.exe"));
    }
    const VENDORS: [&str; 9] = [
        "Java", "Eclipse Adoptium", "Microsoft", "Zulu", "BellSoft",
        "Amazon Corretto", "Semeru", "Eclipse Foundation", "AdoptOpenJDK",
    ];
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(var) {
            for vendor in VENDORS {
                if let Ok(rd) = fs::read_dir(PathBuf::from(&pf).join(vendor)) {
                    for e in rd.flatten() {
                        cands.push(e.path().join("bin").join("java.exe"));
                    }
                }
            }
        }
    }
    cands.sort();
    cands.dedup();

    let mut found: Vec<JavaInfo> = cands
        .iter()
        .filter(|p| p.is_file())
        .filter_map(|p| probe(p))
        .collect();
    if found.is_empty() {
        if let Some(info) = probe(Path::new("java")) {
            found.push(info); // java з PATH
        }
    }
    dedup_and_sort(found)
}

/// Java, завантажені лаунчером у `<root>/runtimes/` (підтримує вкладені папки архіву до 3 рівнів).
pub fn detect_local(root: &Path) -> Vec<JavaInfo> {
    let mut found = Vec::new();
    let runtimes = managed_runtimes_dir(root);
    if let Ok(rd) = fs::read_dir(&runtimes) {
        let mut entries: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| !n.eq_ignore_ascii_case("installers"))
                    .unwrap_or(true)
            })
            .collect();
        entries.sort();
        for dir in entries {
            if let Some(exe) = find_java_exe(&dir) {
                if let Some(info) = probe(&exe) {
                    found.push(info);
                }
            }
        }
    }
    dedup_and_sort(found)
}

/// Повний список доступних Java: системні + завантажені лаунчером (`managed_runtimes_dir`)
/// + збережені шляхи з `config.json` (`java_runtimes`), без дублікатів, від найновішої до найстарішої.
pub fn detect_all_with_saved(root: &Path, saved: &std::collections::HashMap<String, String>) -> Vec<JavaInfo> {
    let mut list = detect();
    list.extend(detect_local(root));
    for p in saved.values() {
        let path = Path::new(p.trim());
        if !p.trim().is_empty() && path.is_file() {
            if let Some(info) = probe(path) {
                list.push(info);
            }
        }
    }
    dedup_and_sort(list)
}

/// Повний список доступних Java: системні + завантажені лаунчером + збережені в конфігу.
pub fn detect_all(root: &Path) -> Vec<JavaInfo> {
    let cfg = crate::config::load();
    detect_all_with_saved(root, &cfg.java_runtimes)
}

/// Вибір Java: найменша з major >= потрібної; якщо вимоги немає — найновіша.
pub fn pick(list: &[JavaInfo], required: Option<u32>) -> Option<&JavaInfo> {
    match required {
        Some(r) => list.iter().filter(|j| j.major >= r).min_by_key(|j| j.major),
        None => list.iter().max_by_key(|j| j.major),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn majors() {
        assert_eq!(parse_major("1.8.0_392"), Some(8));
        assert_eq!(parse_major("17.0.9"), Some(17));
        assert_eq!(parse_major("21"), Some(21));
        assert_eq!(parse_major("22-ea"), Some(22));
        assert_eq!(parse_major("25.0.1"), Some(25));
    }

    #[test]
    fn parse_version_from_stderr_variants() {
        assert_eq!(
            parse_version_from_output("openjdk version \"1.8.0_392\"\nOpenJDK Runtime Environment"),
            Some(("1.8.0_392".into(), 8))
        );
        assert_eq!(
            parse_version_from_output("java version \"17.0.11\" 2024-04-16 LTS"),
            Some(("17.0.11".into(), 17))
        );
        assert_eq!(
            parse_version_from_output("openjdk version \"21.0.5\" 2024-10-15 LTS"),
            Some(("21.0.5".into(), 21))
        );
        assert_eq!(
            parse_version_from_output("openjdk version \"25\" 2025-09-16"),
            Some(("25".into(), 25))
        );
        // Локалізований префікс із лапками перед версією
        assert_eq!(
            parse_version_from_output("Увага: \"шлях\" · openjdk version \"25-ea\" 2025-09-16"),
            Some(("25-ea".into(), 25))
        );
        // Сміття без версії
        assert_eq!(parse_version_from_output("not a java binary"), None);
    }

    #[test]
    fn find_java_exe_in_nested_dirs() {
        #[cfg(windows)]
        let exe_name = "java.exe";
        #[cfg(not(windows))]
        let exe_name = "java";

        let base = std::env::temp_dir().join(format!("voxel-java-nest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);

        // Рівень 0: java-21/bin/java.exe
        let d0 = base.join("d0");
        let p0 = d0.join("bin").join(exe_name);
        fs::create_dir_all(p0.parent().unwrap()).unwrap();
        fs::write(&p0, b"fake").unwrap();
        assert_eq!(find_java_exe(&d0), Some(p0));

        // Рівень 1: java-21/jdk-21.0.5+11-jre/bin/java.exe
        let d1 = base.join("d1");
        let p1 = d1.join("jdk-21.0.5+11-jre").join("bin").join(exe_name);
        fs::create_dir_all(p1.parent().unwrap()).unwrap();
        fs::write(&p1, b"fake").unwrap();
        assert_eq!(find_java_exe(&d1), Some(p1));

        // Рівень 3: java-21/wrapper/jdk-21/Contents/bin/java.exe
        let d3 = base.join("d3");
        let p3 = d3.join("wrapper").join("jdk-21").join("Contents").join("bin").join(exe_name);
        fs::create_dir_all(p3.parent().unwrap()).unwrap();
        fs::write(&p3, b"fake").unwrap();
        assert_eq!(find_java_exe(&d3), Some(p3));

        // Порожня тека (без java.exe) → None
        let empty = base.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(find_java_exe(&empty), None);

        // Тека з пробілом та кирилицею
        let cyr = base.join("тест Java");
        let pc = cyr.join("temurin-17").join("bin").join(exe_name);
        fs::create_dir_all(pc.parent().unwrap()).unwrap();
        fs::write(&pc, b"fake").unwrap();
        assert_eq!(find_java_exe(&cyr), Some(pc));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn managed_paths_consistent() {
        let root = Path::new("C:\\Users\\Тест\\AppData\\Roaming\\Voxeler");
        assert_eq!(managed_runtimes_dir(root), root.join("runtimes"));
        assert_eq!(managed_java_dir(root, 21), root.join("runtimes").join("java-21"));
    }
}
