/**
 * Чиста логіка каталогу контенту (Mod Store / Resourcepack Store / Shader Store):
 * мапінг сортування, розрахунок пагінації за схематикою Modrinth.
 * Усі функції — чисті, покриваються юніт-тестами.
 */
import type { StoreKind } from "./api";

export type SortValue = "relevance" | "downloads" | "newest" | "updated";
export type ModpackSortValue = SortValue | "follows";
export type StoreSource = "modrinth" | "curseforge";

/** Режими сортування панелі «Сортувати за:». */
export const SORT_OPTIONS: { id: SortValue; label: string; labelEn: string }[] = [
  { id: "relevance", label: "Релевантність", labelEn: "Relevance" },
  { id: "downloads", label: "Завантаження", labelEn: "Downloads" },
  { id: "newest", label: "Дата публікації", labelEn: "Date published" },
  { id: "updated", label: "Дата оновлення", labelEn: "Date updated" },
];

/** Режими сортування для каталогу збірок (додає `follows` для Modrinth). */
export const MODPACK_SORT_OPTIONS: { id: ModpackSortValue; label: string; labelEn: string }[] = [
  { id: "relevance", label: "Релевантність", labelEn: "Relevance" },
  { id: "downloads", label: "Завантаження", labelEn: "Downloads" },
  { id: "follows", label: "Підписники", labelEn: "Follows" },
  { id: "newest", label: "Дата публікації", labelEn: "Date published" },
  { id: "updated", label: "Дата оновлення", labelEn: "Date updated" },
];

/** Категорії модпаків Modrinth (слаги перевірені з API /tag/category?project_type=modpack). */
export const MODPACK_CATEGORIES: StoreCategory[] = [
  { id: "all", label: "Усі", labelEn: "All", modrinth: null, curseforge: 0 },
  { id: "adventure", label: "Пригоди", labelEn: "Adventure", modrinth: "adventure", curseforge: 0 },
  { id: "challenging", label: "Складні", labelEn: "Challenging", modrinth: "challenging", curseforge: 0 },
  { id: "combat", label: "Бойові", labelEn: "Combat", modrinth: "combat", curseforge: 0 },
  { id: "kitchen-sink", label: "Kitchen-Sink", labelEn: "Kitchen-Sink", modrinth: "kitchen-sink", curseforge: 0 },
  { id: "lightweight", label: "Легкі", labelEn: "Lightweight", modrinth: "lightweight", curseforge: 0 },
  { id: "magic", label: "Магія", labelEn: "Magic", modrinth: "magic", curseforge: 0 },
  { id: "multiplayer", label: "Мультиплеєр", labelEn: "Multiplayer", modrinth: "multiplayer", curseforge: 0 },
  { id: "optimization", label: "Оптимізація", labelEn: "Optimization", modrinth: "optimization", curseforge: 0 },
  { id: "quests", label: "Квести", labelEn: "Quests", modrinth: "quests", curseforge: 0 },
  { id: "technology", label: "Технології", labelEn: "Technology", modrinth: "technology", curseforge: 0 },
];

/** Розміри сторінки селектора «Перегляд:». */
export const PAGE_SIZES = [10, 20, 50] as const;
export const DEFAULT_PAGE_SIZE = 20;

/**
 * Мапінг сортування → параметр `index` Modrinth API.
 * relevance без пошукового запиту безглуздий → сортуємо за завантаженнями.
 */
export function modrinthIndex(sort: SortValue, hasQuery: boolean): string {
  if (sort === "relevance" && !hasQuery) return "downloads";
  return sort;
}

/**
 * Мапінг сортування → числовий sortField CurseForge API:
 * relevance → власна релевантність CF (сортуємо за Popularity=2, як раніше),
 * downloads → TotalDownloads (6), newest → ReleasedDate (11), updated → LastUpdated (3).
 */
export function curseforgeSortField(sort: SortValue): number {
  switch (sort) {
    case "downloads":
      return 6;
    case "newest":
      return 11;
    case "updated":
      return 3;
    default:
      return 2;
  }
}

/** offset (Modrinth) / index (CurseForge) для сторінки: стор. 1 → 0. */
export function pageToOffset(page: number, pageSize: number): number {
  const p = Math.max(1, Math.floor(page));
  const size = Math.max(1, Math.floor(pageSize));
  return (p - 1) * size;
}

/** Кількість сторінок: ceil(total / pageSize), мінімум 1 (ніколи не 0×0). */
export function totalPages(total: number, pageSize: number): number {
  const size = Math.max(1, Math.floor(pageSize));
  const t = Math.max(0, Math.floor(total));
  return Math.max(1, Math.ceil(t / size));
}

/**
 * Список сторінок у стилі Modrinth: активна, сусідні, «...», остання.
 * Наприклад (1, 3972) → [1, 2, "...", 3971, 3972].
 */
export function pageList(current: number, total: number): (number | "...")[] {
  const t = Math.max(1, Math.floor(total));
  const c = Math.min(Math.max(1, Math.floor(current)), t);
  if (t <= 7) return Array.from({ length: t }, (_, i) => i + 1);
  const set = new Set<number>([1, 2, c - 1, c, c + 1, t - 1, t]);
  const pages = [...set].filter((p) => p >= 1 && p <= t).sort((a, b) => a - b);
  const out: (number | "...")[] = [];
  let prev = 0;
  for (const p of pages) {
    if (p - prev > 1) out.push("...");
    out.push(p);
    prev = p;
  }
  return out;
}

/** Категорії контенту: фасет Modrinth (або null) + числовий id CurseForge (0 — усі). */
export interface StoreCategory {
  id: string;
  label: string;
  labelEn: string;
  modrinth: string | null;
  curseforge: number;
}

/** Ресурспаки: id категорій CurseForge classId=12 перевірені напряму через API. */
export const RESOURCEPACK_CATEGORIES: StoreCategory[] = [
  { id: "all", label: "Усі", labelEn: "All", modrinth: null, curseforge: 0 },
  { id: "realistic", label: "Реалістичні", labelEn: "Realistic", modrinth: "realistic", curseforge: 400 },
  { id: "simplistic", label: "Спрощені", labelEn: "Simplistic", modrinth: "simplistic", curseforge: 403 },
  { id: "themed", label: "Тематичні", labelEn: "Themed", modrinth: "themed", curseforge: 401 },
  { id: "decoration", label: "Декор", labelEn: "Decoration", modrinth: "decoration", curseforge: 0 },
  { id: "vanilla-like", label: "Ваніллоподібні", labelEn: "Vanilla-like", modrinth: "vanilla-like", curseforge: 0 },
  { id: "cursed", label: "Прокляті", labelEn: "Cursed", modrinth: "cursed", curseforge: 0 },
  { id: "utility", label: "Утиліти", labelEn: "Utility", modrinth: "utility", curseforge: 0 },
  { id: "fonts", label: "Шрифти", labelEn: "Fonts", modrinth: "fonts", curseforge: 0 },
];

/** Шейдери: категорії Modrinth; CurseForge-шейдери — лише «Усі» (категорії недоступні). */
export const SHADER_CATEGORIES: StoreCategory[] = [
  { id: "all", label: "Усі", labelEn: "All", modrinth: null, curseforge: 0 },
  { id: "realistic", label: "Реалістичні", labelEn: "Realistic", modrinth: "realistic", curseforge: 0 },
  { id: "semi-realistic", label: "Напівреалістичні", labelEn: "Semi-realistic", modrinth: "semi-realistic", curseforge: 0 },
  { id: "fantasy", label: "Фентезі", labelEn: "Fantasy", modrinth: "fantasy", curseforge: 0 },
  { id: "cartoon", label: "Мультяшні", labelEn: "Cartoon", modrinth: "cartoon", curseforge: 0 },
  { id: "vanilla-like", label: "Ваніллоподібні", labelEn: "Vanilla-like", modrinth: "vanilla-like", curseforge: 0 },
  { id: "potato", label: "Для слабких ПК", labelEn: "Potato PC", modrinth: "potato", curseforge: 0 },
  { id: "cursed", label: "Прокляті", labelEn: "Cursed", modrinth: "cursed", curseforge: 0 },
];

/** Категорії для кожного типу контенту. */
export function categoriesFor(kind: StoreKind): StoreCategory[] {
  switch (kind) {
    case "resourcepack":
      return RESOURCEPACK_CATEGORIES;
    case "shader":
      return SHADER_CATEGORIES;
    default:
      return []; // моди використовують MOD_CATEGORIES з api.ts
  }
}

export interface ProjectVersionCandidate {
  id: string;
  name?: string;
  version_number?: string;
  game_versions?: string[];
  loaders?: string[];
  date_published?: string;
  downloads?: number;
}

/**
 * Підбирає найкращу сумісну версію проєкту під активну версію MC і лоадер.
 * Для resourcepack/shader лоадер не враховується.
 * Повертає `{ version, exactMatch }` — якщо точного збігу немає, `exactMatch = false`.
 */
export function pickCompatibleVersion<T extends ProjectVersionCandidate>(
  versions: T[],
  mcVersion?: string,
  loader?: string,
  kind: StoreKind = "mod",
): { version: T | null; exactMatch: boolean } {
  if (!versions.length) return { version: null, exactMatch: false };
  const cleanMc = (mcVersion ?? "").trim();
  const cleanLoader = (loader ?? "").trim().toLowerCase();
  const needLoader = kind === "mod" && cleanLoader !== "" && cleanLoader !== "any" && cleanLoader !== "vanilla";

  const matchesMc = (v: T) =>
    !cleanMc || !v.game_versions?.length || v.game_versions.includes(cleanMc);
  const matchesLoader = (v: T) =>
    !needLoader || !v.loaders?.length || v.loaders.some((l) => l.toLowerCase() === cleanLoader);

  const exact = versions.find((v) => matchesMc(v) && matchesLoader(v));
  if (exact) return { version: exact, exactMatch: true };

  if (cleanMc) {
    const byMc = versions.find((v) => v.game_versions?.includes(cleanMc));
    if (byMc) return { version: byMc, exactMatch: false };
  }
  if (needLoader) {
    const byLoader = versions.find((v) => v.loaders?.some((l) => l.toLowerCase() === cleanLoader));
    if (byLoader) return { version: byLoader, exactMatch: false };
  }
  return { version: versions[0], exactMatch: false };
}

/**
 * Динамічно визначає лоадер модпака за категоріями/тегами хіта або активним фільтром.
 */
export function detectModpackLoader(
  hit: { categories?: string[]; title?: string; description?: string },
  preferredLoader?: string,
): string {
  const known = ["neoforge", "fabric", "forge", "quilt"] as const;
  const pref = (preferredLoader ?? "").trim().toLowerCase();
  if ((known as readonly string[]).includes(pref)) return pref;
  const cats = (hit.categories ?? []).map((c) => c.toLowerCase());
  for (const l of known) {
    if (cats.includes(l)) return l;
  }
  const text = `${hit.title ?? ""} ${hit.description ?? ""}`.toLowerCase();
  for (const l of known) {
    if (text.includes(l)) return l;
  }
  return "";
}

/** Бейдж ядра локального сервера. */
export const SERVER_CORES: { id: string; label: string; files: "mods" | "plugins" }[] = [
  { id: "vanilla", label: "Vanilla", files: "mods" },
  { id: "paper", label: "Paper", files: "plugins" },
  { id: "purpur", label: "Purpur", files: "plugins" },
  { id: "fabric", label: "Fabric", files: "mods" },
  { id: "forge", label: "Forge", files: "mods" },
];
