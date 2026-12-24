//! Фотогалерея: скріншоти інстанції з переглядом, копіюванням в буфер і швидким шерингом.

use serde::Serialize;
use std::{fs, path::{Path, PathBuf}, time::UNIX_EPOCH};

#[derive(Serialize, Clone)]
pub struct Shot {
    pub name: String,
    pub path: String,
    pub size_mb: f64,
    pub modified: u64,
}

pub fn list(instance_dir: &std::path::Path) -> Vec<Shot> {
    let dir = instance_dir.join("screenshots");
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        // лише файли: теки з "png"-іменем не повинні потрапляти у галерею
        if !p.is_file() {
            continue;
        }
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            continue;
        }
        let md = match e.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        out.push(Shot {
            name: p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            path: p.to_string_lossy().into_owned(),
            size_mb: md.len() as f64 / 1_048_576.0,
            modified: md.modified().unwrap_or(UNIX_EPOCH).duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
        });
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

fn validate_screenshot_path(path: &str, instances_root: &Path) -> Result<(PathBuf, String), String> {
    let p = PathBuf::from(path);
    let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
        return Err("Підтримуються лише PNG/JPG".into());
    }
    let canon = fs::canonicalize(&p).map_err(|e| e.to_string())?;
    let root_canon = fs::canonicalize(instances_root).map_err(|e| e.to_string())?;
    let in_screenshots = canon.starts_with(&root_canon)
        && canon
            .parent()
            .and_then(|par| par.file_name())
            .and_then(|n| n.to_str())
            == Some("screenshots");
    if !in_screenshots {
        return Err("Шлях зображення поза текою instances/*/screenshots".into());
    }
    Ok((canon, ext))
}

/// PNG/JPG у data-URL для перегляду лише з дозволених тек `instances/*/screenshots/`.
pub fn image_b64_in_instances(path: &str, instances_root: &Path) -> Result<String, String> {
    let (canon, ext) = validate_screenshot_path(path, instances_root)?;
    let meta = fs::metadata(&canon).map_err(|e| e.to_string())?;
    if meta.len() > 15 * 1_048_576 {
        return Err("Файл завеликий для перегляду".into());
    }
    let bytes = fs::read(&canon).map_err(|e| e.to_string())?;
    let mime = if ext == "png" { "image/png" } else { "image/jpeg" };
    use base64::Engine;
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

/// PNG/JPG у data-URL для перегляду без файлового сервера (обмежено `instances/*/screenshots/`).
pub fn image_b64(path: &str) -> Result<String, String> {
    let instances_root = PathBuf::from(crate::config::load().root_dir).join("instances");
    image_b64_in_instances(path, &instances_root)
}

/// Копіює зображення в системний буфер обміну (Windows: PowerShell Set-Clipboard).
pub fn copy_clipboard(path: &str) -> Result<(), String> {
    let instances_root = PathBuf::from(crate::config::load().root_dir).join("instances");
    let (canon, _) = validate_screenshot_path(path, &instances_root)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Set-Clipboard -LiteralPath $env:VOXEL_CLIP_PATH",
            ])
            .env("VOXEL_CLIP_PATH", &canon)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("Не вдалося скопіювати зображення (код {:?})", out.status.code()));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Копіювання зображень поки працює лише на Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("voxel-gallery-{}", std::process::id() as u64 ^ std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn list_filters_extensions_and_sorts() {
        let root = temp_dir();
        let shots = root.join("inst/screenshots");
        fs::create_dir_all(&shots).unwrap();
        fs::write(shots.join("a.png"), vec![0u8; 100]).unwrap();
        fs::write(shots.join("b.jpg"), vec![0u8; 50]).unwrap();
        fs::write(shots.join("c.JPEG"), vec![0u8; 30]).unwrap(); // верхній регістр
        fs::write(shots.join("note.txt"), "text").unwrap(); // не зображення
        let items = list(&root.join("inst"));
        assert_eq!(items.len(), 3, "лише png/jpg/jpeg файли (маємо {})", items.len());
        assert!(items.iter().all(|s| !s.name.contains("note")));
        // тека "sub.png" (навіть з png-іменем) НЕ має потрапити у список — виправлено
        fs::create_dir_all(shots.join("sub.png")).unwrap();
        let items2 = list(&root.join("inst"));
        assert_eq!(items2.len(), 3, "тека sub.png виключена (маємо {})", items2.len());
        assert!(items2.iter().all(|s| s.path != shots.join("sub.png").to_string_lossy()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn list_empty_when_no_screenshots_dir() {
        let root = temp_dir();
        assert!(list(&root.join("inst")).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn image_b64_rejects_non_images() {
        assert!(image_b64("C:\\dossier\\file.txt").is_err());
        assert!(image_b64("C:\\dossier\\no-such-file.png").is_err());
    }

    #[test]
    fn image_b64_correct_mime() {
        let root = temp_dir();
        let instances = root.join("instances");
        let shots = instances.join("inst1").join("screenshots");
        fs::create_dir_all(&shots).unwrap();
        let img = shots.join("p.png");
        fs::write(&img, vec![1, 2, 3]).unwrap();
        let url = image_b64_in_instances(img.to_str().unwrap(), &instances).unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
        // base64 співпадає зі стандартним кодуванням
        use base64::Engine;
        assert!(url.ends_with(&base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3])));
        // поза текою screenshots відхиляється
        let outside = root.join("secret.png");
        fs::write(&outside, vec![1, 2, 3]).unwrap();
        assert!(image_b64_in_instances(outside.to_str().unwrap(), &instances).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn image_b64_blocks_path_traversal() {
        let root = temp_dir();
        let instances = root.join("instances");
        let shots = instances.join("inst1").join("screenshots");
        let sub = shots.join("sub");
        let mods = instances.join("inst1").join("mods");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&mods).unwrap();
        fs::write(root.join("secret.png"), vec![1, 2, 3]).unwrap();
        fs::write(instances.join("inst1").join("other.png"), vec![1, 2, 3]).unwrap();
        fs::write(mods.join("evil.png"), vec![1, 2, 3]).unwrap();
        fs::write(sub.join("nested.png"), vec![1, 2, 3]).unwrap();

        let escape_root = shots.join("..").join("..").join("..").join("secret.png");
        let escape_inst = shots.join("..").join("other.png");
        let wrong_dir = mods.join("evil.png");
        let nested = sub.join("nested.png");

        assert!(image_b64_in_instances(escape_root.to_str().unwrap(), &instances).is_err());
        assert!(image_b64_in_instances(escape_inst.to_str().unwrap(), &instances).is_err());
        assert!(image_b64_in_instances(wrong_dir.to_str().unwrap(), &instances).is_err());
        assert!(image_b64_in_instances(nested.to_str().unwrap(), &instances).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
