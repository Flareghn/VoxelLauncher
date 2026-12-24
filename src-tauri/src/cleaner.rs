//! Смарт-чистильник дискового простору: логи, звіти про збої, кеш вебперегляду,
//! залишкові інсталятори Java. Правила налаштовуються в налаштуваннях лаунчера.

use crate::config::{self, Config};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tauri::Manager;

#[derive(Serialize, Clone)]
pub struct UsageItem {
    pub label: String,
    pub path: String,
    pub size_mb: f64,
    pub files: u64,
}

fn dir_stats(dir: &Path, depth: u8) -> (u64, u64) {
    let (mut bytes, mut files) = (0u64, 0u64);
    if depth > 6 {
        return (0, 0);
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let (b, f) = dir_stats(&p, depth + 1);
                bytes += b;
                files += f;
            } else if let Ok(md) = e.metadata() {
                bytes += md.len();
                files += 1;
            }
        }
    }
    (bytes, files)
}

fn older_than(p: &Path, days: u32) -> bool {
    match fs::metadata(p).and_then(|m| m.modified()) {
        Ok(t) => SystemTime::now()
            .duration_since(t)
            .map(|d| d > Duration::from_secs(days as u64 * 86_400))
            .unwrap_or(false),
        Err(_) => false,
    }
}

/// Що можна прибрати. `items` для інтерфейсу, `cleanable` — ті самі теки для очищення.
pub fn scan(cfg: &Config, app_cache: Option<PathBuf>) -> Vec<UsageItem> {
    let root = PathBuf::from(&cfg.root_dir);
    let mut out = Vec::new();
    let push = |out: &mut Vec<UsageItem>, label: &str, p: PathBuf| {
        if p.exists() {
            let (b, f) = dir_stats(&p, 0);
            if f > 0 {
                out.push(UsageItem {
                    label: label.into(),
                    path: p.to_string_lossy().into_owned(),
                    size_mb: b as f64 / 1_048_576.0,
                    files: f,
                });
            }
        }
    };
    let inst_logs: Vec<PathBuf> = [root.join("instances").read_dir().map(|rd| {
        rd.flatten()
            .map(|e| e.path().join("logs"))
            .collect::<Vec<_>>()
    })
    .unwrap_or_default(), vec![config::voxeler_dir().join("logs")]]
        .concat();

    for l in &inst_logs {
        push(&mut out, "Логи ігор", l.clone());
    }
    if let Ok(rd) = root.join("instances").read_dir() {
        for e in rd.flatten() {
            push(&mut out, "Звіти про збої", e.path().join("crash-reports"));
            push(&mut out, "Кеш інстанції", e.path().join("webcache"));
            push(&mut out, "Старі бакапи світів", e.path().join("backups"));
        }
    }
    if let Some(c) = app_cache {
        push(&mut out, "Кеш вебперегляду лаунчера", c);
    }
    // залишкові інсталятори Java (*.msi/*.zip/*.exe у runtimes/)
    let rt = root.join("runtimes");
    if rt.exists() {
        let (mut b, mut f) = (0u64, 0u64);
        if let Ok(rd) = fs::read_dir(&rt) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file()
                    && matches!(p.extension().and_then(|x| x.to_str()), Some("msi" | "zip" | "exe" | "gz" | "tar"))
                {
                    if let Ok(md) = e.metadata() {
                        b += md.len();
                        f += 1;
                    }
                }
            }
        }
        if f > 0 {
            out.push(UsageItem {
                label: "Інсталятори Java".into(),
                path: rt.to_string_lossy().into_owned(),
                size_mb: b as f64 / 1_048_576.0,
                files: f,
            });
        }
    }
    out
}

/// Виконує очищення за правилами конфіга, повертає звільнені байти.
pub fn run(cfg: &Config, app_cache: Option<PathBuf>) -> u64 {
    let mut freed = 0u64;
    let days = cfg.cleaner_logs_days.max(1);

    let mut log_dirs = Vec::new();
    if let Ok(rd) = PathBuf::from(&cfg.root_dir).join("instances").read_dir() {
        for e in rd.flatten() {
            log_dirs.push(e.path().join("logs"));
            log_dirs.push(e.path().join("crash-reports"));
        }
    }
    log_dirs.push(config::voxeler_dir().join("logs"));
    for dir in log_dirs {
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() && older_than(&p, days) {
                    let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
                    if fs::remove_file(&p).is_ok() {
                        freed += sz;
                    }
                }
            }
        }
    }

    // інсталятори Java старші за добу
    let rt = PathBuf::from(&cfg.root_dir).join("runtimes");
    if let Ok(rd) = fs::read_dir(&rt) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file()
                && matches!(p.extension().and_then(|x| x.to_str()), Some("msi" | "zip" | "exe" | "gz" | "tar"))
                && older_than(&p, 1)
            {
                let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
                if fs::remove_file(&p).is_ok() {
                    freed += sz;
                }
            }
        }
    }

    // кеш вебперегляду: видаляємо найстаріші файли, поки не вліземо в ліміт
    if let Some(cache) = app_cache {
        let max = cfg.cleaner_cache_max_mb * 1_048_576;
        let (total, _) = dir_stats(&cache, 0);
        if total > max {
            let mut files: Vec<(SystemTime, PathBuf, u64)> = Vec::new();
            collect(&cache, &mut files, 0);
            files.sort_by_key(|a| a.0);
            let mut cur = total;
            for (_, p, sz) in files {
                if cur <= max {
                    break;
                }
                if fs::remove_file(&p).is_ok() {
                    cur = cur.saturating_sub(sz);
                    freed += sz;
                }
            }
        }
    }
    freed
}

fn collect(dir: &Path, out: &mut Vec<(SystemTime, PathBuf, u64)>, depth: u8) {
    if depth > 6 {
        return;
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect(&p, out, depth + 1);
            } else if let Ok(md) = e.metadata() {
                let t = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                out.push((t, p, md.len()));
            }
        }
    }
}

/// Видаляє всі файли у вказаній теці (рекурсивно), залишаючи структуру тек.
/// Використовується для вибіркового очищення просканованих пунктів.
pub fn delete_path(path: &str, app_cache: Option<PathBuf>) -> Result<u64, String> {
    let cfg = config::load();
    let root = PathBuf::from(&cfg.root_dir);
    let p = PathBuf::from(path);
    if !p.exists() {
        return Ok(0);
    }
    let canon = fs::canonicalize(&p).map_err(|e| e.to_string())?;
    let rt_canon = fs::canonicalize(root.join("runtimes")).ok();

    let mut allowed: Vec<PathBuf> = Vec::new();
    if let Some(c) = &rt_canon {
        allowed.push(c.clone());
    }
    if let Ok(c) = fs::canonicalize(config::voxeler_dir().join("logs")) {
        allowed.push(c);
    }
    if let Some(cache) = app_cache.and_then(|c| fs::canonicalize(c).ok()) {
        allowed.push(cache);
    }
    if let Ok(rd) = root.join("instances").read_dir() {
        for e in rd.flatten() {
            for sub in ["logs", "crash-reports", "webcache", "backups"] {
                if let Ok(c) = fs::canonicalize(e.path().join(sub)) {
                    allowed.push(c);
                }
            }
        }
    }
    if !allowed.iter().any(|a| a == &canon) {
        return Err("Шлях не входить до дозволених тек очищення".into());
    }

    let mut freed = 0u64;
    if rt_canon.as_ref() == Some(&canon) {
        if let Ok(rd) = fs::read_dir(&canon) {
            for e in rd.flatten() {
                let q = e.path();
                if q.is_file()
                    && matches!(q.extension().and_then(|x| x.to_str()), Some("msi" | "zip" | "exe" | "gz" | "tar"))
                {
                    let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
                    if fs::remove_file(&q).is_ok() {
                        freed += sz;
                    }
                }
            }
        }
        return Ok(freed);
    }

    fn walk(dir: &Path, freed: &mut u64) {
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let q = e.path();
                if q.is_dir() {
                    walk(&q, freed);
                } else if let Ok(md) = e.metadata() {
                    if fs::remove_file(&q).is_ok() {
                        *freed += md.len();
                    }
                }
            }
        }
    }
    walk(&canon, &mut freed);
    Ok(freed)
}

/// Автоочистка на старті, якщо ввімкнено.
pub fn auto(app: &tauri::AppHandle) {
    let cfg = config::load();
    if !cfg.cleaner_auto {
        return;
    }
    let cache = app.path().app_cache_dir().ok();
    std::thread::spawn(move || {
        run(&cfg, cache);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Тимчасова "коренева" тека конфігу для тестів.
    fn temp_root() -> PathBuf {
        let d = std::env::temp_dir().join(format!("voxel-cleaner-{}", std::process::id() as u64 ^ std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn make_file(p: &Path, size: usize, age_days: u32) {
        if let Some(par) = p.parent() {
            fs::create_dir_all(par).unwrap();
        }
        fs::write(p, vec![0u8; size]).unwrap();
        let old = SystemTime::now() - Duration::from_secs(age_days as u64 * 86_400);
        // ВАЖЛИВО: на Windows змінювати mtime можна лише з handle, відкритим на запис
        fs::OpenOptions::new().write(true).open(p).unwrap().set_modified(old).unwrap();
    }

    #[test]
    fn scan_finds_logs_and_crash_reports() {
        let root = temp_root();
        make_file(&root.join("instances/test1/logs/latest.log"), 100, 0);
        make_file(&root.join("instances/test1/crash-reports/crash.txt"), 50, 0);
        let cfg = Config { root_dir: root.to_string_lossy().into_owned(), ..Default::default() };
        let items = scan(&cfg, None);
        assert!(!items.is_empty(), "має знайти хоча б один пункт");
        assert!(items.iter().any(|i| i.label == "Логи ігор" && i.files == 1));
        assert!(items.iter().any(|i| i.label == "Звіти про збої" && i.files == 1));
        // розмір у МБ коректний
        let logs = items.iter().find(|i| i.label == "Логи ігор").unwrap();
        assert!((logs.size_mb - 100.0 / 1_048_576.0).abs() < 1e-9);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_skips_empty_dirs() {
        let root = temp_root();
        fs::create_dir_all(root.join("instances/test1/logs")).unwrap();
        let cfg = Config { root_dir: root.to_string_lossy().into_owned(), ..Default::default() };
        assert!(scan(&cfg, None).is_empty(), "порожні теки не мають потрапляти у звіт");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_finds_java_installers() {
        let root = temp_root();
        make_file(&root.join("runtimes/adoptium.msi"), 4096, 0);
        let cfg = Config { root_dir: root.to_string_lossy().into_owned(), ..Default::default() };
        let items = scan(&cfg, None);
        assert!(items.iter().any(|i| i.label == "Інсталятори Java" && i.files == 1));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn run_deletes_old_logs_keeps_fresh() {
        let root = temp_root();
        make_file(&root.join("instances/test1/logs/old.log"), 10, 30);
        make_file(&root.join("instances/test1/logs/new.log"), 20, 0);
        make_file(&root.join("instances/test1/logs/keep.txt"), 5, 30); // не .log — але чистка за розширенням не фільтрує… чистка бере все
        let cfg = Config { root_dir: root.to_string_lossy().into_owned(), cleaner_logs_days: 7, ..Default::default() };
        let freed = run(&cfg, None);
        assert_eq!(freed, 15, "звільнено лише старий файл (10+5 байт)");
        assert!(!root.join("instances/test1/logs/old.log").exists());
        assert!(!root.join("instances/test1/logs/keep.txt").exists(), "старі файли будь-якого типу в logs/ чистяться");
        assert!(root.join("instances/test1/logs/new.log").exists(), "свіжі файли не чіпаються");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn run_removes_old_java_installers() {
        let root = temp_root();
        make_file(&root.join("runtimes/setup.msi"), 2048, 5);
        make_file(&root.join("runtimes/fresh.zip"), 100, 0);
        let cfg = Config { root_dir: root.to_string_lossy().into_owned(), cleaner_logs_days: 7, ..Default::default() };
        let freed = run(&cfg, None);
        assert_eq!(freed, 2048, "звільнено лише старий інсталятор");
        assert!(!root.join("runtimes/setup.msi").exists());
        assert!(root.join("runtimes/fresh.zip").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
