import { syncAccentForThemeMode } from "./theme";

export type ThemeMode = "dark" | "light";
const KEY = "voxel-theme-mode";
export function loadThemeMode(): ThemeMode {
  try { const v = localStorage.getItem(KEY); if (v === "light" || v === "dark") return v; } catch {}
  return "dark";
}
export function saveThemeMode(m: ThemeMode) { try { localStorage.setItem(KEY, m); } catch {} }
export function applyThemeMode(m: ThemeMode) {
  document.documentElement.setAttribute("data-theme", m);
  document.documentElement.classList.toggle("light", m === "light");
  document.documentElement.classList.toggle("dark", m === "dark");
  const root = document.documentElement.style;
  if (m === "light") {
    root.removeProperty("--bg");
    root.removeProperty("--surface");
    root.removeProperty("--raised");
  } else {
    const winter = root.getPropertyValue("--winter") === "1";
    root.setProperty("--bg", winter ? "7 11 20" : "9 9 11");
    root.setProperty("--surface", winter ? "13 21 38" : "24 24 27");
    root.setProperty("--raised", winter ? "19 30 54" : "39 39 42");
  }
  syncAccentForThemeMode(m);
}