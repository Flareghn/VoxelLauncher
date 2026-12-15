import type { Config } from "./api";

export const ACCENT_PRESETS = [
  { name: "Фіолетовий", nameEn: "Purple", hex: "#7d29c2" },
  { name: "Крижаний синій", nameEn: "Ice Blue", hex: "#5b8def" },
  { name: "Синій", nameEn: "Blue", hex: "#0047ab" },
  { name: "Лаймовий", nameEn: "Lime", hex: "#b2e800" },
  { name: "Малиновий", nameEn: "Crimson", hex: "#dc1435" },
  { name: "Помаранчевий", nameEn: "Orange", hex: "#d9601f" },
];

function parseHex(hex: string): [number, number, number] {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return [125, 41, 194];
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

const triplet = (c: number[]) => c.map((x) => Math.round(x)).join(" ");

let lastAccentHex = "#7d29c2";

export function applyAccentVariables(hex: string, mode: "dark" | "light") {
  lastAccentHex = hex;
  const accent = parseHex(hex);
  const dark = accent.map((x) => x * 0.85);
  const rgbStr = triplet(accent);
  const root = document.documentElement.style;
  root.setProperty("--accent", rgbStr);
  root.setProperty("--accent-dark", triplet(dark));
  root.setProperty("--accent-soft", `rgb(${rgbStr} / ${mode === "light" ? 0.14 : 0.2})`);
  if (mode === "light") {
    root.setProperty("--control-bg", `color-mix(in srgb, rgb(${rgbStr}) 10%, rgba(226, 232, 240, 0.88))`);
    root.setProperty("--control-border", `color-mix(in srgb, rgb(${rgbStr}) 32%, rgba(15, 23, 42, 0.2))`);
    root.setProperty("--slider-track", `color-mix(in srgb, rgb(${rgbStr}) 20%, rgba(203, 213, 225, 0.92))`);
  } else {
    root.setProperty("--control-bg", `color-mix(in srgb, rgb(${rgbStr}) 12%, rgba(15, 20, 30, 0.82))`);
    root.setProperty("--control-border", `color-mix(in srgb, rgb(${rgbStr}) 36%, rgba(255, 255, 255, 0.16))`);
    root.setProperty("--slider-track", `color-mix(in srgb, rgb(${rgbStr}) 18%, rgba(15, 20, 30, 0.78))`);
  }
}

export function syncAccentForThemeMode(mode: "dark" | "light") {
  applyAccentVariables(lastAccentHex, mode);
}

export function applyTheme(
  cfg: Pick<Config, "accent" | "oled" | "winter_theme"> &
    Partial<Pick<Config, "accent_color" | "card_opacity" | "glass_blur" | "border_radius" | "language">>,
) {
  if (typeof document !== "undefined") {
    document.documentElement.lang = cfg.language === "en" ? "en" : "uk";
  }
  const winter = Boolean(cfg.winter_theme);
  const mode: "dark" | "light" =
    typeof document !== "undefined" && document.documentElement.getAttribute("data-theme") === "light"
      ? "light"
      : "dark";
  const accentHex = cfg.accent_color || cfg.accent || "#7d29c2";
  applyAccentVariables(accentHex, mode);

  const root = document.documentElement.style;
  const cardAlpha = Math.max(0.4, Math.min(1, cfg.card_opacity ?? 0.78));
  const glassBlur = Math.max(0, Math.min(16, Math.round(cfg.glass_blur ?? 10)));
  const borderRadius = Math.max(6, Math.min(22, Math.round(cfg.border_radius ?? 16)));
  root.setProperty("--card-alpha", cardAlpha.toFixed(2));
  root.setProperty("--glass-blur", `${glassBlur}px`);
  root.setProperty("--radius-card", `${borderRadius}px`);
  if (mode === "light") {
    root.removeProperty("--bg");
    root.removeProperty("--surface");
    root.removeProperty("--raised");
  } else {
    if (winter) root.setProperty("--bg", "7 11 20"); else root.setProperty("--bg", "9 9 11");
    if (winter) root.setProperty("--surface", "13 21 38"); else root.setProperty("--surface", "24 24 27");
    if (winter) root.setProperty("--raised", "19 30 54"); else root.setProperty("--raised", "39 39 42");
  }
  // зимові акценти: якщо winter_theme — додаткові змінні
  root.setProperty("--winter", winter ? "1" : "0");
}

export const fmtGb = (mb: number, lang?: "uk" | "en") => {
  const gb = mb / 1024;
  const isEn = lang ? lang === "en" : typeof document !== "undefined" && document.documentElement.lang === "en";
  return `${Number.isInteger(gb) ? gb : gb.toFixed(1)} ${isEn ? "GB" : "ГБ"}`;
};

export const LOADER_LABEL: Record<string, string> = {
  vanilla: "Vanilla",
  fabric: "Fabric",
  forge: "Forge",
  quilt: "Quilt",
  neoforge: "NeoForge",
};
