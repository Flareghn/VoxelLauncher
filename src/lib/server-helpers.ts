/**
 * Чисті допоміжні функції розділу «Сервери»: статуси з логу, RAM-аргументи,
 * форма редагування server.properties.
 */

export type ServerStatus = "offline" | "starting" | "online" | "stopping" | "restarting";

/** Визначення «сервер онлайн» з рядка логу: vanilla/paper/fabric/forge пишуть «Done (…)!». */
export function statusFromLogLine(line: string): ServerStatus | null {
  if (/Done \(/.test(line)) return "online";
  return null;
}

/** Людиночитаємі значення статусу. */
export const STATUS_LABEL: Record<ServerStatus, { text: string; dot: string }> = {
  offline: { text: "Офлайн", dot: "bg-zinc-500" },
  starting: { text: "Запускається…", dot: "bg-amber-400 animate-pulse" },
  online: { text: "Онлайн", dot: "bg-emerald-400 animate-pulse" },
  stopping: { text: "Зупиняється…", dot: "bg-orange-400 animate-pulse" },
  restarting: { text: "Перезапускається…", dot: "bg-sky-400 animate-pulse" },
};

/** -Xmx з RAM у МБ (мінімум 512). */
export function xmxArg(ramMb: number): string {
  return `-Xmx${Math.max(512, Math.round(ramMb))}M`;
}

/** Формат RAM для UI: 4096 → «4 ГБ» / «4 GB». */
export function fmtRam(mb: number, lang?: "uk" | "en"): string {
  const isEn = lang ? lang === "en" : typeof document !== "undefined" && document.documentElement.lang === "en";
  return `${Math.max(1, Math.round(mb / 1024))} ${isEn ? "GB" : "ГБ"}`;
}

/** Поле редагуваного server.properties. */
export interface PropField {
  key: string;
  label: string;
  labelEn: string;
  type: "text" | "number" | "toggle" | "select";
  options?: { value: string; label: string; labelEn: string }[];
  hint?: string;
  hintEn?: string;
}

/** Поля візуального редактора server.properties (режим гри, складність, піратка тощо). */
export const PROP_FIELDS: PropField[] = [
  {
    key: "motd",
    label: "MOTD (опис сервера)",
    labelEn: "MOTD (server description)",
    type: "text",
  },
  {
    key: "gamemode",
    label: "Режим гри",
    labelEn: "Game mode",
    type: "select",
    options: [
      { value: "survival", label: "Виживання", labelEn: "Survival" },
      { value: "creative", label: "Креатив", labelEn: "Creative" },
      { value: "adventure", label: "Пригоди", labelEn: "Adventure" },
      { value: "spectator", label: "Спостерігач", labelEn: "Spectator" },
    ],
  },
  {
    key: "difficulty",
    label: "Складність",
    labelEn: "Difficulty",
    type: "select",
    options: [
      { value: "peaceful", label: "Мирна", labelEn: "Peaceful" },
      { value: "easy", label: "Легка", labelEn: "Easy" },
      { value: "normal", label: "Нормальна", labelEn: "Normal" },
      { value: "hard", label: "Важка", labelEn: "Hard" },
    ],
  },
  {
    key: "online-mode",
    label: "Ліцензія (online-mode)",
    labelEn: "Online mode (licensed)",
    type: "toggle",
    hint: "Вимкнено — піратський сервер",
    hintEn: "Disabled — offline/cracked accounts allowed",
  },
  { key: "pvp", label: "PvP", labelEn: "PvP", type: "toggle" },
  { key: "white-list", label: "Whitelist", labelEn: "Whitelist", type: "toggle" },
  { key: "allow-flight", label: "Політ (allow-flight)", labelEn: "Allow flight", type: "toggle" },
  { key: "max-players", label: "Макс. гравців", labelEn: "Max players", type: "number" },
  { key: "server-port", label: "Порт", labelEn: "Port", type: "number" },
];

/** Перетворює пари key=value на карту для форми. */
export function propsToMap(props: [string, string][]): Record<string, string> {
  return Object.fromEntries(props);
}

/** Збирає оновлені пари з форми редагування. */
export function mapToProps(map: Record<string, string>): [string, string][] {
  return Object.entries(map).map(([k, v]) => [k, v]);
}

/** Формат статистики процесу: RAM МБ → ГБ/GB, CPU %. */
export function fmtStats(ramMb: number, cpu: number, lang?: "uk" | "en"): string {
  const isEn = lang ? lang === "en" : typeof document !== "undefined" && document.documentElement.lang === "en";
  return `${(ramMb / 1024).toFixed(1)} ${isEn ? "GB" : "ГБ"} RAM · ${cpu.toFixed(0)}% CPU`;
}
