//! Виявлення відеоадаптерів і примусовий вибір дискретного GPU для Java.
//!
//! Windows: шим `SHIM_MCCOMPAT` + запис `GpuPreference` у реєстр
//! (HKCU\SOFTWARE\Microsoft\DirectX\UserGpuPreferences) для java.exe.
//! Linux/гібриди: класичні env-перемінні PRIME render offload / DRI_PRIME.

use serde::Serialize;

#[derive(Serialize, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub discrete: bool,
}

/// env-перемінні, які треба додати до процесу Java для обраного режиму.
pub fn launch_env(mode: &str) -> Vec<(&'static str, &'static str)> {
    match mode {
        "discrete" => vec![
            ("SHIM_MCCOMPAT", "0x1"),
            ("__NV_PRIME_RENDER_OFFLOAD", "1"),
            ("__NV_PRIME_RENDER_OFFLOAD_PROVIDER", "NVIDIA-G0"),
            ("__GLX_VENDOR_LIBRARY_NAME", "nvidia"),
            ("DRI_PRIME", "1"),
        ],
        "integrated" => vec![("DRI_PRIME", "0"), ("SHIM_MCCOMPAT", "0x2")],
        _ => vec![],
    }
}

#[cfg(windows)]
mod imp {
    use super::GpuInfo;
    use std::sync::OnceLock;
    use winreg::enums::*;
    use winreg::RegKey;

    /// Клас відеоадаптерів у реєстрі Windows
    const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

    fn classify(name: &str, vendor: &str) -> (String, bool) {
        let n = format!("{name} {vendor}").to_lowercase();
        let vendor = if n.contains("nvidia") || n.contains("geforce") {
            "NVIDIA"
        } else if n.contains("intel") {
            "Intel"
        } else if n.contains("amd") || n.contains("radeon") || n.contains("ati") {
            "AMD"
        } else {
            "Інший"
        };
        // Евристика: NVIDIA — майже завжди дискретна; Intel Arc — дискретна;
        // AMD «Radeon(TM) Graphics» / Vega / N-с серії M — інтегрована.
        let discrete = if vendor == "NVIDIA" {
            true
        } else if vendor == "Intel" {
            n.contains("arc") && !n.contains("graphics ")
        } else if vendor == "AMD" {
            (n.contains(" rx ") || n.contains("rx ") && !n.ends_with("m"))
                && !n.contains("vega")
                && !n.contains("(tm) graphics")
        } else {
            false
        };
        (vendor.to_string(), discrete)
    }

    pub fn list() -> Vec<GpuInfo> {
        static CACHE: OnceLock<Vec<GpuInfo>> = OnceLock::new();
        if let Some(v) = CACHE.get() {
            return v.clone();
        }
        let mut out = Vec::new();
        let hk = RegKey::predef(HKEY_LOCAL_MACHINE);
        if let Ok(root) = hk.open_subkey(CLASS) {
            for key in root.enum_keys().flatten() {
                if key.len() != 4 || !key.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                if let Ok(sub) = root.open_subkey(&key) {
                    let name: String = sub.get_value("DriverDesc").unwrap_or_default();
                    if name.is_empty() {
                        continue;
                    }
                    let vendor: String = sub.get_value("ProviderName").unwrap_or_default();
                    let (v, d) = classify(&name, &vendor);
                    out.push(GpuInfo { name, vendor: v, discrete: d });
                }
            }
        }
        out.sort_by(|a, b| b.discrete.cmp(&a.discrete));
        let _ = CACHE.set(out.clone());
        out
    }

    /// Записує GpuPreference для java.exe: 2 — висока продуктивність, 1 — енергозбереження.
    /// `java_path` — повний шлях до java.exe (він же — ім'я значення в реєстрі).
    pub fn set_gpu_preference(java_path: &str, mode: &str) -> Result<(), String> {
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let key = hk
            .create_subkey(r"SOFTWARE\Microsoft\DirectX\UserGpuPreferences")
            .map_err(|e| format!("Реєстр: {e}"))?
            .0;
        match mode {
            "discrete" => key.set_value(java_path, &"GpuPreference=2;".to_string()),
            "integrated" => key.set_value(java_path, &"GpuPreference=1;".to_string()),
            _ => key.delete_value(java_path),
        }
        .map_err(|e| format!("Реєстр: {e}"))?;
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::GpuInfo;
    /// Не-Windows: точного переліку без lspci немає — повертаємо порожній список,
    /// а вибір GPU працює через env-перемінні (DRI_PRIME тощо).
    pub fn list() -> Vec<GpuInfo> {
        Vec::new()
    }
    pub fn set_gpu_preference(_java: &str, _mode: &str) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::list;

#[cfg(windows)]
pub use imp::set_gpu_preference;
#[cfg(not(windows))]
pub use imp::set_gpu_preference;

/// Назва процесора (для відображення у режимі «Інтегрована»).
pub fn cpu_name() -> String {
    let sys = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::new().with_cpu(sysinfo::CpuRefreshKind::new()),
    );
    sys.cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}
