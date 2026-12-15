//! Визначення роздільності монітора користувача.
//! Ланцюжок: поточний монітор головного вікна (Tauri Monitor API) →
//! primary-монітор → WinAPI GetSystemMetrics → фолбек 1920×1080.
//! Значення 0×0 неможливе за визначенням — усе нормалізується `sanitize()`.

use tauri::Manager;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

/// Фолбек за замовчуванням — 1920×1080.
pub const FALLBACK: Resolution = Resolution { width: 1920, height: 1080 };

impl Resolution {
    pub fn as_tuple(self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// Гарантує коректні позитивні значення: 0/викривлені → фолбек.
pub fn sanitize(width: u32, height: u32) -> Resolution {
    if width == 0 || height == 0 || width > 32_768 || height > 32_768 {
        FALLBACK
    } else {
        Resolution { width, height }
    }
}

/// Роздільність поточного монітора головного вікна, з усіма фолбеками.
pub fn detect(app: &tauri::AppHandle) -> Resolution {
    // 1. Tauri Monitor API (фізична роздільність)
    if let Some(win) = app.get_webview_window("main") {
        let mon = win
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| win.primary_monitor().ok().flatten());
        if let Some(m) = mon {
            let size = m.size();
            let r = sanitize(size.width, size.height);
            if r != FALLBACK {
                return r;
            }
        }
    }
    // 2. WinAPI (працює навіть до створення вікна)
    #[cfg(windows)]
    {
        let (w, h) = system_metrics();
        let r = sanitize(w as u32, h as u32);
        if r != FALLBACK {
            return r;
        }
    }
    // 3. Надійний фолбек
    FALLBACK
}

#[cfg(windows)]
fn system_metrics() -> (i32, i32) {
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(nIndex: i32) -> i32;
    }
    // SAFETY: GetSystemMetrics — проста безпечна WinAPI-функція без стану
    (unsafe { GetSystemMetrics(SM_CXSCREEN) }, unsafe { GetSystemMetrics(SM_CYSCREEN) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_zero() {
        assert_eq!(sanitize(0, 0), FALLBACK);
        assert_eq!(sanitize(0, 1080), FALLBACK);
        assert_eq!(sanitize(1920, 0), FALLBACK);
    }

    #[test]
    fn fallback_value() {
        assert_eq!(FALLBACK.as_tuple(), (1920, 1080));
        assert_eq!(sanitize(0, 0).as_tuple(), (1920, 1080));
    }

    #[test]
    fn valid_values_pass_through() {
        assert_eq!(sanitize(2560, 1440).as_tuple(), (2560, 1440));
        assert_eq!(sanitize(1366, 768).as_tuple(), (1366, 768));
    }

    #[test]
    fn absurd_values_rejected() {
        assert_eq!(sanitize(99999, 99999), FALLBACK);
        assert_eq!(sanitize(1, 1).as_tuple(), (1, 1)); // маленьке, але ненульове — валидне
    }
}
