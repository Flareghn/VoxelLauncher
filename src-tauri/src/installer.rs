//! Встановлення лоадерів, коли потрібної версії ще немає в versions/:
//! Fabric/Quilt — готовий profile json з meta API; Forge/NeoForge — офіційний інсталятор у headless-режимі.

use crate::{
    config::Instance,
    downloader::{self, Prog},
};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
};

fn pick_loader_version(list: &serde_json::Value) -> Option<String> {
    let arr = list.as_array()?;
    arr.iter()
        .filter_map(|e| {
            let l = &e["loader"];
            let ver = l["version"].as_str()?;
            let stable = l["stable"].as_bool().unwrap_or(true);
            Some((ver.to_string(), stable && !ver.contains('-')))
        })
        .find(|(_, ok)| *ok)
        .or_else(|| {
            arr.first()
                .and_then(|e| e["loader"]["version"].as_str())
                .map(|v| (v.to_string(), false))
        })
        .map(|(v, _)| v)
}

/// Fabric / Quilt: версія завантажується одним json-файлом.
pub fn install_profile(root: &Path, inst: &Instance) -> Result<(), String> {
    let base = match inst.loader.as_str() {
        "fabric" => "https://meta.fabricmc.net/v2/versions/loader",
        "quilt" => "https://meta.quiltmc.org/v3/versions/loader",
        other => return Err(format!("Невідомий лоадер: {other}")),
    };
    let mc = &inst.mc_version;
    let lv = if inst.loader_version.is_empty() {
        let list = downloader::get_json(&format!("{base}/{mc}"))?;
        pick_loader_version(&list).ok_or_else(|| format!("Для Minecraft {mc} немає {}", inst.loader))?
    } else {
        inst.loader_version.clone()
    };
    let profile = downloader::get_json(&format!("{base}/{mc}/{lv}/profile/json"))?;
    let id = profile["id"].as_str().ok_or("У profile json немає id")?.to_string();
    let path = root.join("versions").join(&id).join(format!("{id}.json"));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, serde_json::to_string_pretty(&profile).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

/// Адреси інсталятора (кілька кандидатів: у старих Forge в імені є суфікс -<mc>).
fn installer_urls(inst: &Instance) -> Result<(Vec<String>, String), String> {
    let mc = &inst.mc_version;
    match inst.loader.as_str() {
        "forge" => {
            let fv = if inst.loader_version.is_empty() {
                let p = downloader::get_json("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json")?;
                p["promos"][format!("{mc}-recommended")]
                    .as_str()
                    .or_else(|| p["promos"][format!("{mc}-latest")].as_str())
                    .map(String::from)
                    .ok_or_else(|| format!("Для Minecraft {mc} немає Forge"))?
            } else {
                inst.loader_version.clone()
            };
            let base = "https://maven.minecraftforge.net/net/minecraftforge/forge";
            let urls: Vec<String> = [fv.clone(), format!("{fv}-{mc}")]
                .iter()
                .map(|v| format!("{base}/{mc}-{v}/forge-{mc}-{v}-installer.jar"))
                .collect();
            Ok((urls, format!("forge-{mc}-{fv}-installer.jar")))
        }
        "neoforge" => {
            let nv = if inst.loader_version.is_empty() {
                let mut parts = mc.split('.');
                let _ = parts.next();
                let major = parts.next().unwrap_or("0");
                let minor = parts.next().unwrap_or("0");
                let prefix = format!("{major}.{minor}.");
                let list = downloader::get_json("https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge")?;
                let all: Vec<String> = list["versions"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let matching: Vec<&String> = all.iter().filter(|v| v.starts_with(&prefix)).collect();
                matching
                    .iter()
                    .rev()
                    .find(|v| !v.contains("beta") && !v.contains("alpha"))
                    .or_else(|| matching.last())
                    .map(|v| (*v).clone())
                    .ok_or_else(|| format!("Для Minecraft {mc} немає NeoForge (підтримується 1.20.2+)"))?
            } else {
                inst.loader_version.clone()
            };
            let url = format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{nv}/neoforge-{nv}-installer.jar");
            Ok((vec![url], format!("neoforge-{nv}-installer.jar")))
        }
        other => Err(format!("Для {other} інсталятор не потрібен")),
    }
}

/// Forge / NeoForge: качає інсталятор і запускає `java -jar installer --installClient <root>`.
/// Інсталятор сам докачує бібліотеки та генерує client-*-srg/slim/extra.jar.
pub fn install_forge(
    root: &Path,
    inst: &Instance,
    java: &Path,
    log: &(dyn Fn(&str) + Sync),
    prog: Prog,
) -> Result<(), String> {
    let (urls, file) = installer_urls(inst)?;
    let jar: PathBuf = root.join("runtimes").join("installers").join(file);
    if !jar.exists() {
        prog(12, "Завантажую інсталятор лоадера");
        let mut last = String::new();
        let mut ok = false;
        for u in &urls {
            match downloader::download(u, &jar, None) {
                Ok(()) => {
                    ok = true;
                    break;
                }
                Err(e) => last = e,
            }
        }
        if !ok {
            return Err(last);
        }
    }
    let profiles = root.join("launcher_profiles.json");
    if !profiles.exists() {
        fs::write(&profiles, r#"{"profiles":{},"selectedProfile":"(Default)"}"#).map_err(|e| e.to_string())?;
    }

    prog(18, "Встановлюю лоадер (це може тривати кілька хвилин)");
    let mut cmd = Command::new(java);
    cmd.arg("-jar")
        .arg(&jar)
        .arg("--installClient")
        .arg(root)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::java::no_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("Не вдалося запустити інсталятор: {e}"))?;
    let out = child.stdout.take();
    let err = child.stderr.take();
    thread::scope(|sc| {
        if let Some(o) = out {
            sc.spawn(move || {
                for l in BufReader::new(o).lines().map_while(Result::ok) {
                    log(&l);
                }
            });
        }
        if let Some(e) = err {
            sc.spawn(move || {
                for l in BufReader::new(e).lines().map_while(Result::ok) {
                    log(&l);
                }
            });
        }
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!(
            "Інсталятор лоадера завершився з кодом {}. Деталі — у консолі.",
            status.code().unwrap_or(-1)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn inst(loader: &str, mc_version: &str, loader_version: &str) -> Instance {
        Instance {
            loader: loader.into(),
            mc_version: mc_version.into(),
            loader_version: loader_version.into(),
            ..Default::default()
        }
    }

    #[test]
    fn pick_loader_version_prefers_stable_without_hyphen() {
        let list = json!([
            { "loader": { "version": "0.17.0-beta.1", "stable": false } },
            { "loader": { "version": "0.16.9-rc.1", "stable": true } },
            { "loader": { "version": "0.16.8", "stable": true } },
            { "loader": { "version": "0.16.7", "stable": true } }
        ]);
        assert_eq!(pick_loader_version(&list).as_deref(), Some("0.16.8"));

        let fallback = json!([
            { "loader": { "version": "0.17.0-beta.1", "stable": false } }
        ]);
        assert_eq!(pick_loader_version(&fallback).as_deref(), Some("0.17.0-beta.1"));

        let default_stable = json!([
            { "loader": { "version": "0.25.0" } }
        ]);
        assert_eq!(pick_loader_version(&default_stable).as_deref(), Some("0.25.0"));

        assert_eq!(pick_loader_version(&json!([])), None);
        assert_eq!(pick_loader_version(&json!({})), None);
    }

    #[test]
    fn installer_urls_by_loader() {
        let (forge_urls, forge_file) = installer_urls(&inst("forge", "1.20.1", "47.3.0")).unwrap();
        assert_eq!(forge_file, "forge-1.20.1-47.3.0-installer.jar");
        assert_eq!(forge_urls.len(), 2);
        assert_eq!(
            forge_urls[0],
            "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-installer.jar"
        );
        assert_eq!(
            forge_urls[1],
            "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.3.0-1.20.1/forge-1.20.1-47.3.0-1.20.1-installer.jar"
        );

        let (neo_urls, neo_file) = installer_urls(&inst("neoforge", "1.21.1", "21.1.72")).unwrap();
        assert_eq!(neo_file, "neoforge-21.1.72-installer.jar");
        assert_eq!(
            neo_urls,
            vec!["https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.72/neoforge-21.1.72-installer.jar"]
        );

        for loader in ["vanilla", "fabric", "quilt"] {
            assert!(installer_urls(&inst(loader, "1.21.1", "")).is_err(), "{loader}");
        }
    }

    #[test]
    fn install_profile_rejects_non_meta_loaders() {
        let tmp = std::env::temp_dir().join(format!("voxel-inst-test-{}", std::process::id()));
        for loader in ["vanilla", "forge", "neoforge"] {
            assert!(install_profile(&tmp, &inst(loader, "1.21.1", "")).is_err(), "{loader}");
        }
    }
}
