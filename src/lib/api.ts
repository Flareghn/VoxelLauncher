import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";

export type Loader = "vanilla" | "fabric" | "forge" | "quilt" | "neoforge";

export interface Instance {
  id: string;
  name: string;
  mc_version: string;
  loader: Loader;
  loader_version: string;
  version_id: string;
}

export interface ModFile {
  name: string;
  size: number;
  enabled: boolean;
}

export interface ModpackProgress {
  id: string;
  stage: "downloading" | "installing" | "extracting" | "done" | "error";
  percent: number;
  current: number;
  total: number;
  unit: "files" | "bytes";
  message: string;
}

export type DownloadType = "mod" | "resourcepack" | "shader" | "modpack" | "java";
export type DownloadStatus = "queued" | "downloading" | "done" | "error" | "cancelled";

export interface DownloadProgressEvent {
  id: string;
  name: string;
  type: DownloadType;
  status: DownloadStatus;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  error?: string | null;
}

export interface ModHit {
  id: string;
  slug: string;
  title: string;
  description: string;
  icon_url: string | null;
  downloads: number;
  author: string;
  /** джерело пошуку: "modrinth" | "curseforge" */
  source: "modrinth" | "curseforge";
}

/** Єдиний список категорій модів для Modrinth і CurseForge (мапінг id обох API). */
export interface ModCategory {
  id: string;
  label: string;
  labelEn: string;
  /** фасет Modrinth (наприклад "optimization") або null */
  modrinth: string | null;
  /** числовий id категорії CurseForge або 0 */
  curseforge: number;
}

export const MOD_CATEGORIES: ModCategory[] = [
  { id: "all", label: "Усі", labelEn: "All", modrinth: null, curseforge: 0 },
  { id: "adventure", label: "Пригоди", labelEn: "Adventure", modrinth: "adventure", curseforge: 408 },
  { id: "cursed", label: "Прокляті", labelEn: "Cursed", modrinth: "cursed", curseforge: 0 },
  { id: "decoration", label: "Декор", labelEn: "Decoration", modrinth: "decoration", curseforge: 414 },
  { id: "economy", label: "Економіка", labelEn: "Economy", modrinth: "economy", curseforge: 0 },
  { id: "equipment", label: "Спорядження", labelEn: "Equipment", modrinth: "equipment", curseforge: 424 },
  { id: "food", label: "Їжа", labelEn: "Food", modrinth: "food", curseforge: 416 },
  { id: "game-mechanics", label: "Ігрові механіки", labelEn: "Game Mechanics", modrinth: "game-mechanics", curseforge: 0 },
  { id: "library", label: "Бібліотеки", labelEn: "Libraries", modrinth: "library", curseforge: 421 },
  { id: "magic", label: "Магія", labelEn: "Magic", modrinth: "magic", curseforge: 4256 },
  { id: "management", label: "Управління", labelEn: "Management", modrinth: "management", curseforge: 0 },
  { id: "minigame", label: "Мініігри", labelEn: "Minigames", modrinth: "minigame", curseforge: 0 },
  { id: "mobs", label: "Моби", labelEn: "Mobs", modrinth: "mobs", curseforge: 0 },
  { id: "optimization", label: "Оптимізація", labelEn: "Optimization", modrinth: "optimization", curseforge: 4587 },
  { id: "social", label: "Соціальне", labelEn: "Social", modrinth: "social", curseforge: 0 },
  { id: "storage", label: "Сховища", labelEn: "Storage", modrinth: "storage", curseforge: 420 },
  { id: "tech", label: "Технології", labelEn: "Technology", modrinth: "technology", curseforge: 412 },
  { id: "transportation", label: "Транспорт", labelEn: "Transportation", modrinth: "transportation", curseforge: 0 },
  { id: "utility", label: "Утиліти", labelEn: "Utility", modrinth: "utility", curseforge: 422 },
  { id: "worldgen", label: "Генерація світу", labelEn: "World Generation", modrinth: "worldgen", curseforge: 406 },
];

/** Чиста функція: валідація роздільності — ніколи не повертає 0×0. */
export const FALLBACK_RESOLUTION: [number, number] = [1920, 1080];

export function sanitizeResolution(w: number, h: number): [number, number] {
  if (!Number.isFinite(w) || !Number.isFinite(h)) return FALLBACK_RESOLUTION;
  const wi = Math.round(w);
  const hi = Math.round(h);
  if (wi <= 0 || hi <= 0 || wi > 32768 || hi > 32768) return FALLBACK_RESOLUTION;
  return [wi, hi];
}

export type WeatherMode = "off" | "snow" | "blizzard" | "rain" | "thunderstorm";
export type SidebarPosition = "left" | "right" | "bottom";
export type FriendsPosition = "right" | "left" | "hidden";
export type Language = "uk" | "en";

export interface DashboardBlockConfig {
  id: "hero" | "quick_launch" | "news";
  visible: boolean;
}

export interface Config {
  instances: Instance[];
  active_instance: string;
  root_dir: string;
  java_path: string;
  java_runtimes?: Record<string, string>;
  ram_min_mb: number;
  ram_max_mb: number;
  jvm_args: string;
  width: number;
  height: number;
  accounts: string[];
  active_account: string;
  accent: string;
  oled: boolean;
  winter_theme: boolean;
  // просте ручне перемикання погоди та кастомізація UI
  weather_mode: WeatherMode;
  weather_density: number;
  weather_speed: number;
  weather_wind: number;
  weather_opacity: number;
  weather_fps: 30 | 60;
  sidebar_position: SidebarPosition;
  sidebar_compact: boolean;
  friends_position: FriendsPosition;
  accent_color: string;
  card_opacity: number;
  glass_blur: number;
  border_radius: number;
  dashboard_blocks: DashboardBlockConfig[];
  performance_profile?: "potato" | "balance" | "ultra" | "";
  language?: Language;
  // екосистема 1.2
  gpu_mode: string;
  drp_enabled: boolean;
  social_enabled: boolean;
  news_url: string;
  cleaner_auto: boolean;
  cleaner_logs_days: number;
  cleaner_cache_max_mb: number;
  // екосистема 1.3
  friend_id: number;
  friends: Friend[];
  curseforge_api_key: string;
  microsoft_client_id?: string;
  online_url: string;
  // екосистема 1.4
  skin_sync: boolean;
  account_models: Record<string, string>;
  servers: McServer[];
}

/** Локальний Minecraft-сервер на ПК. */
export interface McServer {
  id: string;
  name: string;
  mc_version: string;
  /** vanilla | paper | purpur | fabric | forge */
  core: string;
  ram_mb: number;
  port: number;
}

export type ServerStatus = "offline" | "starting" | "online";

/** Тип контенту каталогу: mods/ або resourcepacks/ або shaderpacks/. */
export type StoreKind = "mod" | "resourcepack" | "shader";

export interface StoreSearchResult {
  hits: ModHit[];
  total: number;
}

/** Тека встановлення для кожного типу контенту. */
export const CONTENT_DIR: Record<StoreKind, string> = {
  mod: "mods",
  resourcepack: "resourcepacks",
  shader: "shaderpacks",
};

export interface Friend {
  id: number;
  code?: string;
  name: string;
  status: string;
  server_address?: string | null;
  session_started_at?: number | null;
}

export interface FriendRequestItem {
  code: string;
  name: string;
}

export interface FriendSearchResult {
  found: boolean;
  code: string;
  name: string;
  status: string;
  server_address?: string | null;
  session_started_at?: number | null;
}

export interface FriendsSyncPayload {
  my_code: string;
  friends: {
    code: string;
    name: string;
    status: string;
    server_address?: string | null;
    session_started_at?: number | null;
  }[];
  incoming: FriendRequestItem[];
  outgoing: FriendRequestItem[];
}

/** Валідація 5-значного ID друзів (10000–99999). */
export function isValidFriendId(id: number): boolean {
  return Number.isInteger(id) && id >= 10000 && id <= 99999;
}

export interface VersionInfo {
  id: string;
  loader: Loader;
  mc_version: string;
  has_jar: boolean;
  has_natives: boolean;
}

export interface ScanResult {
  versions: VersionInfo[];
  mods_count: number;
}

export interface JavaInfo {
  path: string;
  version: string;
  major: number;
}

// ------------------------- екосистема 1.2 -------------------------

export interface SkinLibraryItem {
  id: string;
  name: string;
  model: "default" | "slim";
  added_at: number;
  data_url: string;
}

export interface GpuInfo {
  name: string;
  vendor: string;
  discrete: boolean;
}

export interface UsageItem {
  label: string;
  path: string;
  size_mb: number;
  files: number;
}

export interface World {
  folder: string;
  name: string;
  last_played: string;
  game_mode: string;
  version: string;
  icon: string;
  size_mb: number;
}

export interface BackupInfo {
  file_name: string;
  world: string;
  path: string;
  size_mb: number;
  created: string;
}

export interface ModConflict {
  kind: "duplicate" | "missing_dep" | "incompatible";
  mod_id: string;
  files: string[];
  message: string;
}

export interface ExportResult {
  files: number;
  warnings: string[];
  path: string;
}

export interface Shot {
  name: string;
  path: string;
  size_mb: number;
  modified: number;
}

export interface NewsItem {
  title: string;
  text: string;
  date: string;
  url: string;
}

export interface Peer {
  id: string;
  name: string;
  addr: string;
  status: string;
  online: boolean;
}

export interface ChatMsg {
  from: string;
  text: string;
  mine: boolean;
  ts: number;
}

export interface HostInfo {
  invite: string;
  port: number;
  upnp: boolean;
  hint: string;
}

export const GC_PRESETS = {
  g1: "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=20 -XX:G1ReservePercent=20 -XX:MaxGCPauseMillis=50 -XX:G1HeapRegionSize=32M",
  zgc: "-XX:+UseZGC -XX:+ZGenerational",
  shenandoah: "-XX:+UnlockExperimentalVMOptions -XX:+UseShenandoahGC -XX:ShenandoahGCHeuristics=compact",
} as const;

export const DEFAULT_JVM_ARGS =
  "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=20 -XX:G1ReservePercent=20 -XX:MaxGCPauseMillis=50 -XX:G1HeapRegionSize=32M";

export const api = {
  getConfig: () => invoke<Config>("get_config"),
  saveConfig: (cfg: Config) => invoke<void>("save_config", { cfg }),
  scanVersions: () => invoke<ScanResult>("scan_versions"),
  checkJava: () => invoke<JavaInfo[]>("check_java_installation"),

  javaRequiredMajor: (mcVersion: string) => invoke<number>("java_required_major", { mcVersion }),

  installJavaRuntime: (major: number, force?: boolean) =>
    invoke<string>("install_java_runtime", { major, ...(force !== undefined ? { force } : {}) }),
  launch: (instanceId: string) => invoke<void>("launch_game", { instanceId }),
  mcVersions: () => invoke<string[]>("mc_versions"),
  systemRamMb: () => invoke<number>("system_ram_mb"),
  readGameLog: (instanceId: string) => invoke<string>("read_game_log", { instanceId }),
  listMods: (instanceId: string) => invoke<ModFile[]>("list_mods", { instanceId }),
  toggleMod: (instanceId: string, name: string) => invoke<void>("toggle_mod", { instanceId, name }),
  removeMod: (instanceId: string, name: string) => invoke<void>("remove_mod", { instanceId, name }),
  modrinthInstall: (instanceId: string, projectId: string, mc: string, loader: string) =>
    invoke<string[]>("modrinth_install", { instanceId, projectId, mc, loader }),
  /** Скасування активного завантаження за id. */
  cancelDownload: (id: string) => invoke<boolean>("cancel_download", { id }),
  /** Встановлення мода з CurseForge (з обов'язковими залежностями). */
  curseforgeInstall: (instanceId: string, modId: string, mc: string, loader: string) =>
    invoke<string[]>("curseforge_install", { instanceId, modId, mc, loader }),
  stop: () => invoke<void>("stop_game"),
  openFolder: (path?: string) => invoke<void>("open_folder", { path }),

  // ------------------------- скіни акаунтів (екосистема 1.4) -------------------------
  /** Повний стан скінів: sync, спільний скін, скіни кожного акаунта. */
  getSkinState: () =>
    invoke<{ sync: boolean; skin: string | null; shared_skin: string | null; account_skins: Record<string, string | null> }>(
      "get_skin_state",
    ),
  /** Перемикач «Синхронізувати скіни між аккаунтами». */
  setSkinSync: (on: boolean) => invoke<void>("set_skin_sync", { on }),
  /** Імпорт скіну: sync ON → спільний, sync OFF → активний акаунт. Повертає data URL. */
  importSkin: (src: string) => invoke<string>("import_skin", { src }),
  /** Скидання до стандартного скіну за моделлю (default → Стів, slim → Алекс). Повертає data URL. */
  resetSkin: (model: "default" | "slim") => invoke<string | null>("reset_skin", { model }),
  skinLibraryList: () => invoke<SkinLibraryItem[]>("skin_library_list"),
  skinLibrarySelect: (id: string) => invoke<string>("skin_library_select", { id }),
  skinLibraryDelete: (id: string) => invoke<void>("skin_library_delete", { id }),
  getCape: () => invoke<string | null>("get_cape"),
  importCape: (src: string) => invoke<string>("import_cape", { src }),
  resetCape: () => invoke<void>("reset_cape"),

  // ------------------------- екосистема 1.2 -------------------------
  listGpus: () => invoke<GpuInfo[]>("list_gpus"),
  cpuName: () => invoke<string>("cpu_name"),
  setGpuPreference: (javaPath: string, mode: string) => invoke<void>("set_gpu_preference", { javaPath, mode }),
  cleanerScan: () => invoke<UsageItem[]>("cleaner_scan"),
  cleanerRun: () => invoke<number>("cleaner_run"),

  cleanerDeleteItem: (path: string) => invoke<number>("cleaner_delete_item", { path }),
  listWorlds: (instanceId: string) => invoke<World[]>("list_worlds", { instanceId }),
  backupWorld: (instanceId: string, folder: string) => invoke<string>("backup_world", { instanceId, folder }),
  listWorldBackups: (instanceId: string) => invoke<BackupInfo[]>("list_world_backups", { instanceId }),
  restoreWorldBackup: (instanceId: string, zipPath: string) =>
    invoke<void>("restore_world_backup", { instanceId, zipPath }),
  deleteWorldBackup: (zipPath: string) => invoke<void>("delete_world_backup", { zipPath }),
  backupAllWorlds: (instanceId: string) => invoke<number>("backup_all_worlds", { instanceId }),
  worldBackupsDir: (instanceId: string) => invoke<string>("world_backups_dir", { instanceId }),
  openWorldBackupsFolder: (instanceId: string) => invoke<void>("open_world_backups_folder", { instanceId }),
  detectConflicts: (instanceId: string) => invoke<ModConflict[]>("detect_conflicts", { instanceId }),
  exportModpack: (instanceId: string, mode: "mrpack" | "zip", outPath: string) =>
    invoke<ExportResult>("export_modpack", { instanceId, mode, outPath }),
  createShareCode: (instanceId: string) => invoke<string>("create_share_code", { instanceId }),
  importShareCode: (code: string, name: string) =>
    invoke<{ instance: Instance; installed: number; failed: string[] }>("import_share_code", { code, name }),
  listScreenshots: (instanceId: string) => invoke<Shot[]>("list_screenshots", { instanceId }),
  readImageB64: (path: string) => invoke<string>("read_image_b64", { path }),
  copyImageClipboard: (path: string) => invoke<void>("copy_image_clipboard", { path }),
  fetchNews: () => invoke<NewsItem[]>("fetch_news"),
  socialStart: (name: string, status: string) => invoke<void>("social_start", { name, status }),
  socialStop: () => invoke<void>("social_stop"),
  socialSend: (peerAddr: string, text: string) => invoke<void>("social_send", { peerAddr, text }),
  hostWorldStart: (port: number) => invoke<HostInfo>("host_world_start", { port }),
  hostWorldStop: (port: number) => invoke<void>("host_world_stop", { port }),
  parseInviteCode: (code: string) => invoke<{ ip: string; port: number }>("parse_invite_code", { code }),

  // ------------------------- каталог контенту (1.4): моди/ресурспаки/шейдери -------------------------
  /**
   * Уніфікований пошук: kind = mod | resourcepack | shader,
   * sort = relevance | downloads | newest | updated, pageSize = 10 | 20 | 50.
   * Повертає хіти + total (для пагінації).
   */
  storeSearch: (
    kind: StoreKind,
    source: "modrinth" | "curseforge",
    query: string,
    mc: string,
    loader: string,
    category: string,
    sort: string,
    pageSize: number,
    offset: number,
    clientFilter: string,
    serverFilter: string,
  ) =>
    invoke<StoreSearchResult>("store_search", {
      kind,
      source,
      query,
      mc,
      loader,
      category,
      sort,
      pageSize,
      offset,
      clientFilter,
      serverFilter,
    }),
  /** Встановлення контенту в теку за типом (mods / resourcepacks / shaderpacks). */
  storeInstall: (
    instanceId: string,
    kind: StoreKind,
    source: "modrinth" | "curseforge",
    projectId: string,
    mc: string,
    loader: string,
    name?: string,
  ) =>
    invoke<string[]>("store_install", { instanceId, kind, source, projectId, mc, loader, ...(name ? { name } : {}) }),

  storeProjectDetails: (source: "modrinth" | "curseforge", id: string) =>
    invoke<{
      id: string;
      slug: string;
      title: string;
      description: string;
      body: string;
      icon_url: string | null;
      downloads: number;
      followers: number;
      author: string;
      categories: string[];
      gallery: string[];
      versions: { id: string; name: string; version_number: string; date_published: string; downloads: number }[];
      source_url: string | null;
      issues_url: string | null;
      wiki_url: string | null;
      discord_url: string | null;
    }>("store_project_details", { source, id }),

  storeInstallVersion: (
    instanceId: string,
    kind: StoreKind,
    source: "modrinth" | "curseforge",
    projectId: string,
    versionId: string,
    mc: string,
    loader: string,
    name?: string,
  ) =>
    invoke<string[]>("store_install_version", {
      instanceId,
      kind,
      source,
      projectId,
      versionId,
      mc,
      loader,
      ...(name ? { name } : {}),
    }),
  storeListInstalled: (instanceId: string, kind: StoreKind) =>
    invoke<ModFile[]>("store_list_installed", { instanceId, kind }),
  storeToggle: (instanceId: string, kind: StoreKind, name: string) =>
    invoke<void>("store_toggle", { instanceId, kind, name }),
  storeRemove: (instanceId: string, kind: StoreKind, name: string) =>
    invoke<void>("store_remove", { instanceId, kind, name }),

  // ------------------------- локальні сервери (1.4) -------------------------
  serverList: () => invoke<McServer[]>("server_list"),
  serverCoreVersions: (core: string) => invoke<string[]>("server_core_versions", { core }),
  serverQuickCreate: (name: string, mcVersion: string, core: string, ramMb: number, port: number) =>
    invoke<McServer>("server_quick_create", { name, mcVersion, core, ramMb, port }),
  serverRemove: (id: string) => invoke<void>("server_remove", { id }),
  serverStart: (id: string) => invoke<void>("server_start", { id }),
  serverStop: (id: string) => invoke<void>("server_stop", { id }),
  serverRestart: (id: string) => invoke<void>("server_restart", { id }),
  serverSend: (id: string, line: string) => invoke<void>("server_send", { id, line }),
  serverRunning: (id: string) => invoke<boolean>("server_running", { id }),
  serverStats: (id: string) => invoke<[number, number]>("server_stats", { id }),
  serverLogs: (id: string) => invoke<string>("server_logs", { id }),
  serverPropsGet: (id: string) => invoke<[string, string][]>("server_properties_get", { id }),
  serverPropsSave: (id: string, props: [string, string][]) => invoke<void>("server_properties_save", { id, props }),
  serverListFiles: (id: string) => invoke<ModFile[]>("server_list_files", { id }),
  serverAddFile: (id: string, src: string) => invoke<string>("server_add_file", { id, src }),
  serverDeleteFile: (id: string, name: string) => invoke<void>("server_delete_file", { id, name }),
  serverToggleFile: (id: string, name: string) => invoke<void>("server_toggle_file", { id, name }),
  serverInstallStoreItem: (serverId: string, source: "modrinth" | "curseforge", projectId: string, name?: string) =>
    invoke<string[]>("server_install_store_item", { serverId, source, projectId, ...(name ? { name } : {}) }),
  serverOpenFolder: (id: string) => invoke<void>("server_open_folder", { id }),
  serverLocalIp: () => invoke<string | null>("server_local_ip"),

  // роздільність монітора
  /** Категорії CurseForge за classId (6 — моди, 12 — ресурспаки, 4471 — модпаки, 6552 — шейдери). */
  curseforgeCategories: (classId: number) =>
    invoke<{ id: number; name: string }[]>("curseforge_categories", { classId }),
  /** Каталог популярних збірок (Modrinth / CurseForge), сортування за завантаженнями. */
  catalogModpacks: (source: "modrinth" | "curseforge", mc: string, offset: number) =>
    invoke<ModHit[]>("catalog_modpacks", { source, mc, offset }),
  /** Посторінковий каталог збірок (hits + total) з пошуком, категорією та сортуванням. */
  catalogModpacksPage: (
    source: "modrinth" | "curseforge",
    mc: string,
    limit: number,
    offset: number,
    query?: string,
    category?: string,
    sort?: string,
  ) =>
    invoke<StoreSearchResult>("catalog_modpacks_page", {
      source,
      mc,
      limit,
      offset,
      query: query ?? null,
      category: category ?? null,
      sort: sort ?? null,
    }),
  /** Встановлення збірки з каталогу в один клік (нова інстанція). */
  installModpack: (source: "modrinth" | "curseforge", projectId: string, mc: string, loader: string, name: string) =>
    invoke<{ instance: Instance; installed: number; failed: string[] }>("install_modpack", {
      source,
      projectId,
      mc,
      loader,
      name,
    }),
  /** Імпорт збірки з файлу (.mrpack / .zip CurseForge). */
  importModpackFile: (path: string, name: string) =>
    invoke<{ instance: Instance; installed: number; failed: string[] }>("import_modpack_file", { path, name }),

  // роздільність монітора
  monitorResolution: () => invoke<[number, number]>("monitor_resolution"),

  // друзі (5-значний ID)
  friendMyId: () => invoke<number>("friend_my_id"),
  friendsList: () => invoke<Friend[]>("friends_list"),
  friendAdd: (id: number) => invoke<Friend>("friend_add", { id }),
  friendRemove: (id: number) => invoke<void>("friend_remove", { id }),
  friendRequests: () => invoke<{ incoming: number[]; outgoing: number[] }>("friend_requests"),
  friendRespond: (from: number, accept: boolean) => invoke<void>("friend_respond", { from, accept }),
  friendRegister: () => invoke<{ friend_code: string; device_token: string }>("friend_register"),
  friendSearch: (code: string) => invoke<FriendSearchResult>("friend_search", { code }),
  friendRequest: (code: string) => invoke<{ ok: boolean; accepted?: boolean }>("friend_request", { code }),
  friendRespondCode: (code: string, accept: boolean) => invoke<void>("friend_respond_code", { code, accept }),
  friendDeleteCode: (code: string) => invoke<void>("friend_delete_code", { code }),
  friendHeartbeatNow: () => invoke<FriendsSyncPayload>("friend_heartbeat_now"),

  // телеметрія онлайну (останній відомий лічильник)
  onlineCount: () => invoke<number>("online_count"),

  relaunchApp: () => invoke<void>("relaunch_app"),

  checkGithubUpdate: () => invoke<{
    has_update: boolean;
    current_version: string;
    latest_version: string;
    release_notes: string;
    download_url: string;
    asset_size: number;
    expected_sha256?: string;
    installer_url?: string;
    installer_size?: number;
    installer_sha256?: string;
  }>("check_github_update"),

  installSelfUpdate: (downloadUrl: string, expectedSize: number, expectedSha256?: string) =>
    invoke<void>("install_self_update", { downloadUrl, expectedSize, expectedSha256: expectedSha256 ?? null }),

  installNsisUpdate: (installerUrl: string, expectedSize: number, expectedSha256?: string) =>
    invoke<void>("install_nsis_update", { installerUrl, expectedSize, expectedSha256: expectedSha256 ?? null }),

  // сигнал готовності фронтенду → показати головне вікно, прибрати сплеш
  frontendReady: () => invoke<void>("frontend_ready"),

  getDonationsLeaderboard: () => invoke<DonationsState>("get_donations_leaderboard"),
  buildMonobankPayUrl: (jarUrl: string, amountUah?: number, comment?: string) =>
    invoke<string>("build_monobank_pay_url", { jarUrl, amountUah: amountUah ?? null, comment: comment ?? null }),

  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),

  applyHardwareProfile: (instanceId: string, profile: "potato" | "balance" | "ultra") =>
    invoke<HardwareProfileResult>("apply_hardware_profile", { instanceId, profile }),
  crashDedupeMods: (instanceId: string) => invoke<string[]>("crash_dedupe_mods", { instanceId }),
  crashDisableConflictingMod: (instanceId: string, hint: string) =>
    invoke<string[]>("crash_disable_conflicting_mod", { instanceId, hint }),

  // мультиакаунтна авторизація
  accountsList: () => invoke<AccountPublic[]>("accounts_list"),
  accountsAddOffline: (username: string) => invoke<AccountPublic>("accounts_add_offline", { username }),
  accountsSelect: (accountId: string) => invoke<AccountPublic>("accounts_select", { accountId }),
  accountsRemove: (accountId: string) => invoke<AccountPublic[]>("accounts_remove", { accountId }),
  authElybyLogin: (login: string, password: string, totpToken?: string) =>
    invoke<AccountPublic>("auth_elyby_login", { login, password, totpToken: totpToken || null }),
  authElybyRefresh: (accountId: string) => invoke<AccountPublic>("auth_elyby_refresh", { accountId }),
  authMicrosoftStart: () => invoke<MsDeviceCode>("auth_microsoft_start"),
  authMicrosoftPoll: (deviceCode: string, interval: number, expiresIn: number) =>
    invoke<AccountPublic>("auth_microsoft_poll", { deviceCode, interval, expiresIn }),
  authMicrosoftCancel: () => invoke<void>("auth_microsoft_cancel"),
  authMicrosoftRefresh: (accountId: string) => invoke<AccountPublic>("auth_microsoft_refresh", { accountId }),
};

export type AccountType = "offline" | "elyby" | "microsoft";

export interface AccountPublic {
  id: string;
  account_type: AccountType;
  username: string;
  uuid: string;
  expires_at: number | null;
  skin_url: string | null;
  active: boolean;
}

export interface MsDeviceCode {
  user_code: string;
  verification_uri: string;
  device_code: string;
  interval: number;
  expires_in: number;
}

export interface HardwareProfileResult {
  profile: "potato" | "balance" | "ultra";
  ram_min_mb: number;
  ram_max_mb: number;
  jvm_args: string;
  options_updated: boolean;
  cpu_threads: number;
  total_ram_mb: number;
  summary: string;
}

export interface LeaderboardEntry {
  rank: number;
  name: string;
  amount_uah: number;
  message: string;
  badge: string;
}

export interface RecentDonation {
  name: string;
  amount_uah: number;
  message: string;
  created_at: number;
}

export interface DonationsState {
  jar_url: string;
  jar_title: string;
  collected_uah: number;
  goal_uah: number;
  top_all_time: LeaderboardEntry[];
  top_month: LeaderboardEntry[];
  recent: RecentDonation[];
  updated_at: number;
  online: boolean;
}

export const pickFolder = () => open({ directory: true, multiple: false });
export const pickFile = (name: string, extensions: string[]) =>
  open({ multiple: false, directory: false, filters: [{ name, extensions }] });
export const pickSave = (name: string, extensions: string[]) =>
  save({ filters: [{ name, extensions }] });
