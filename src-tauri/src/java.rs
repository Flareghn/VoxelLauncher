use serde::Serialize;
use std::{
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
    } else {
        Some(first)
    }
}

pub fn probe(path: &Path) -> Option<JavaInfo> {
    let mut cmd = Command::new(path);
    cmd.arg("-version");
    no_window(&mut cmd);
    let out = cmd.output().ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let start = text.find('"')? + 1;
    let rest = &text[start..];
    let end = rest.find('"')?;
    let version = &rest[..end];
    Some(JavaInfo {
        path: path.to_string_lossy().into_owned(),
        version: version.to_string(),
        major: parse_major(version)?,
    })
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
        .filter(|p| p.exists())
        .filter_map(|p| probe(p))
        .collect();
    if found.is_empty() {
        if let Some(info) = probe(Path::new("java")) {
            found.push(info); // java з PATH
        }
    }
    found.sort_by(|a, b| b.major.cmp(&a.major));
    found
}

/// Java, завантажені лаунчером у `<root>/runtimes/java-<N>/`.
pub fn detect_local(root: &Path) -> Vec<JavaInfo> {
    let mut found = Vec::new();
    if let Ok(rd) = fs::read_dir(root.join("runtimes")) {
        for e in rd.flatten() {
            let dir = e.path();
            if !dir.is_dir() {
                continue;
            }
            let mut cands = vec![dir.join("bin").join("java.exe")];
            if let Ok(inner) = fs::read_dir(&dir) {
                cands.extend(inner.flatten().map(|x| x.path().join("bin").join("java.exe")));
            }
            if let Some(info) = cands.iter().filter(|p| p.exists()).find_map(|p| probe(p)) {
                found.push(info);
            }
        }
    }
    found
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
    }
}
