import { create } from "zustand";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  pickFile,
  type AccountPublic,
  type ChatMsg,
  type Config,
  type DownloadProgressEvent,
  type DownloadStatus,
  type DownloadType,
  type Friend,
  type FriendRequestItem,
  type FriendsSyncPayload,
  type Instance,
  type JavaInfo,
  type ModConflict,
  type ModHit,
  type ModpackProgress,
  type Peer,
  type StoreKind,
  type VersionInfo,
} from "./lib/api";
import { analyze, getGenericFinding, type Finding } from "./lib/crash";
import { en } from "./i18n/en";
import { uk, type TranslationKey } from "./i18n/uk";

function tr(lang: "uk" | "en", key: TranslationKey, params?: Record<string, string | number>): string {
  let text: string = (lang === "en" ? en[key] : uk[key]) ?? uk[key] ?? key;
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      text = text.split(`{${k}}`).join(String(v));
    }
  }
  return text;
}
import { applyTheme } from "./lib/theme";
import { applySkinChange, applyModelChange, currentModel, currentSkin, fromSkinState, type SkinStorage } from "./lib/skins";
import type { McServer } from "./lib/api";
import type { ServerStatus } from "./lib/server-helpers";

export type View =
  | "home"
  | "instances"
  | "modstore"
  | "resourcepacks"
  | "shaders"
  | "servers"
  | "catalog"
  | "gallery"
  | "saves"
  | "skins"
  | "donations"
  | "settings";
export type Phase = "idle" | "checking" | "launching" | "running" | "error";
export interface LogEntry {
  line: string;
  stream: "stdout" | "stderr" | "launcher";
}

export interface CrashReport {
  code: number | null;
  findings: Finding[];
  log: string;
}

export interface DownloadTask {
  id: string;
  name: string;
  type: DownloadType;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  status: DownloadStatus;
  error?: string;
  current?: number;
  total?: number;
  unit?: "files" | "bytes";
  batchId?: string;
  updatedAt: number;
}

export type DownloadTarget =
  | { mode: "instance"; instanceId: string; kind: StoreKind; mc: string; loader: string; versionId?: string }
  | { mode: "server"; serverIds: string[] };

export interface BatchDownloadSummary {
  id: string;
  ok: number;
  failed: number;
  total: number;
  errors: { id: string; name: string; error: string }[];
  finished: boolean;
}

const clampPct = (v: number): number => {
  if (!Number.isFinite(v)) return 0;
  return Math.max(0, Math.min(100, Math.round(v)));
};

const isRetryableDownloadError = (err: unknown): boolean => {
  const msg = String(err ?? "").toLowerCase();
  if (
    msg.includes("download_cancelled") ||
    msg.includes("cancelled") ||
    msg.includes("vanilla") ||
    msg.includes("немає сумісної версії") ||
    msg.includes("немає сумісного файлу") ||
    msg.includes("curseforge_key_required") ||
    msg.includes("http 400") ||
    msg.includes("http 401") ||
    msg.includes("http 403") ||
    msg.includes("http 404") ||
    msg.includes("небезпечне ім'я") ||
    msg.includes("некоректн")
  ) {
    return false;
  }
  return true;
};

const DL_CONCURRENCY = 3;
const DL_MAX_RETRIES = 2;
const dlDelay = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

interface State {
  systemRamMb: number;
  crash: CrashReport | null;
  ready: boolean;
  initError: string;
  config: Config | null;
  saved: boolean;
  versions: VersionInfo[];
  java: JavaInfo[];
  javaChecked: boolean;
  skin: string | null;
  skinError: string;
  /** перемикач «Синхронізувати скіни між аккаунтами» */
  skinSync: boolean;
  /** сховище скінів: спільний + індивідуальні за акаунтами */
  skinStorage: SkinStorage;
  /** плащ поточного контексту (sync ? спільний : активний акаунт) */
  cape: string | null;
  view: View;
  accounts: AccountPublic[];
  accountsOpen: boolean;
  consoleOpen: boolean;
  phase: Phase;
  progress: number;
  message: string;
  logs: LogEntry[];

  // локальні сервери (1.4)
  servers: McServer[];
  serverStatus: Record<string, ServerStatus>;
  serverStats: Record<string, { ramMb: number; cpu: number }>;
  serverLogs: Record<string, LogEntry[]>;

  // екосистема 1.2
  conflicts: ModConflict[];
  conflictsOpen: boolean;
  conflictsPendingLaunch: boolean;
  exporterOpen: boolean;
  socialOpen: boolean;
  socialPeers: Peer[];
  chat: Record<string, ChatMsg[]>;
  activePeer: string | null;

  // екосистема 1.3
  myFriendId: number;
  myFriendCode: string;
  friends: Friend[];
  friendRequests: { incoming: number[]; outgoing: number[] };
  incomingCodeRequests: FriendRequestItem[];
  outgoingCodeRequests: FriendRequestItem[];
  onlineCount: number | null;
  friendsError: string;
  importWarning: { open: boolean; onConfirm: (() => void) | null };

  // глобальна черга завантажень (не скидається при зміні вкладок)
  downloads: Record<string, DownloadTask>;
  downloadVersion: number;
  lastBatchSummary: BatchDownloadSummary | null;
  activeModpackId: string;
  enqueueStoreDownloads: (
    items: ModHit[],
    target: DownloadTarget,
    options?: { maxRetries?: number; retryBaseMs?: number; concurrency?: number },
  ) => Promise<BatchDownloadSummary>;
  enqueueModpackInstall: (
    hit: ModHit,
    mc: string,
    loader: string,
  ) => Promise<{ instance: Instance; installed: number; failed: string[] }>;
  dismissDownload: (id: string) => void;
  cancelDownload: (id: string) => void;
  retryDownload: (id: string) => void;
  clearFinishedDownloads: () => void;
  resetDownloadsState: () => void;

  init: () => Promise<void>;
  setView: (v: View) => void;
  setAccountsOpen: (o: boolean) => void;
  setConsoleOpen: (o: boolean) => void;
  clearLogs: () => void;
  updateConfig: (patch: Partial<Config>) => void;
  setRoot: (dir: string) => Promise<void>;
  rescan: () => Promise<void>;
  detectJava: () => Promise<void>;
  selectInstance: (id: string) => void;
  addInstance: (inst: Instance) => void;
  removeInstance: (id: string) => void;
  closeCrash: () => void;
  launch: (force?: boolean) => Promise<void>;
  stop: () => Promise<void>;
  /** Обробник події виходу процесу гри (коди 0/1/null/негативні) — гарантовано скидає стан лаунчера. */
  onGameExit: (code: number | null) => void;
  changeSkin: () => Promise<void>;
  resetSkin: () => Promise<void>;
  /** перемикач синхронізації скінів між акаунтами */
  setSkinSync: (on: boolean) => Promise<void>;
  /** зміна активного акаунта з урахуванням режиму sync */
  switchAccount: (nameOrId: string) => void;
  /** видалити акаунт із безпечним перемиканням активного профілю */
  removeAccount: (accountId: string) => Promise<void>;
  /** оновити список мультиакаунтів, конфіг та скіни з бекенду */
  refreshAccounts: () => Promise<void>;
  /** зміна моделі скіну (Classic/Slim) з урахуванням sync */
  setAccountModel: (model: "default" | "slim") => void;
  importCape: () => Promise<void>;
  resetCape: () => Promise<void>;

  // локальні сервери (1.4)
  refreshServers: () => Promise<void>;
  quickCreateServer: (name: string, mc: string, core: string, ramMb: number, port: number) => Promise<void>;
  removeServer: (id: string) => Promise<void>;
  serverStart: (id: string) => Promise<void>;
  serverStop: (id: string) => Promise<void>;
  serverRestart: (id: string) => Promise<void>;
  serverSend: (id: string, line: string) => Promise<void>;
  serverSetStatus: (id: string, status: ServerStatus) => void;
  pollServerStats: (id: string) => Promise<void>;
  clearServerLogs: (id: string) => void;

  // екосистема 1.2
  preflightConflicts: (force?: boolean) => Promise<boolean>;
  setConflictsOpen: (o: boolean) => void;
  setExporterOpen: (o: boolean) => void;
  setSocialOpen: (o: boolean) => void;
  toggleSocial: (on: boolean) => Promise<void>;
  setActivePeer: (id: string | null) => void;
  sendPeerMsg: (peer: Peer, text: string) => Promise<void>;

  // екосистема 1.3
  refreshFriends: () => Promise<void>;
  addFriend: (id: number) => Promise<boolean>;
  removeFriend: (id: number) => Promise<void>;
  respondFriend: (from: number, accept: boolean) => Promise<void>;
  refreshFriendRequests: () => Promise<void>;
  setImportWarning: (open: boolean, onConfirm?: () => void) => void;
}

let saveTimer: number | undefined;
let initialized = false;
let unlisteners: Array<() => void> = [];
let stopping = false;
/// Сторож «ЗУПИНИТИ»: якщо подія game-exit не дійшла, примусово скидаємо фазу.
let stopWatchdog: number | undefined;
/// Час очікування події виходу після натискання «ЗУПИНИТИ».
const STOP_WATCHDOG_MS = 8000;

const MAX_GAME_LOGS = 1000;
const MAX_SERVER_LOGS = 500;
const MAX_CHAT_MSGS = 200;
const LOG_FLUSH_MS = 100;

const pushLog = (logs: LogEntry[], e: LogEntry) => [...logs, e].slice(-MAX_GAME_LOGS);

let pendingGameLogs: LogEntry[] = [];
let gameLogTimer: number | undefined;
let pendingServerLogs: Record<string, LogEntry[]> = {};
let serverLogTimer: number | undefined;

let saveChain: Promise<void> = Promise.resolve();
let modpackListenerCount = 0;
let modpackUnlisten: (() => void) | null = null;
let modpackListenPromise: Promise<void> | null = null;
let dlUnlisten: (() => void) | null = null;
let dlListenPromise: Promise<void> | null = null;
let batchSeq = 0;

type RetrySpec =
  | { kind: "store"; hit: ModHit; target: DownloadTarget }
  | { kind: "modpack"; hit: ModHit; mc: string; loader: string };

const cancelledIds = new Set<string>();
const retrySpecs = new Map<string, RetrySpec>();

const isCancelledErr = (err: unknown): boolean => {
  const msg = String(err ?? "");
  return msg.includes("DOWNLOAD_CANCELLED");
};

export const useStore = create<State>((set, get) => {
  const applyDownloadEvent = (p: DownloadProgressEvent) => {
    const pct = p.status === "done" ? 100 : clampPct(p.totalBytes > 0 ? (p.downloadedBytes * 100) / p.totalBytes : p.percent);
    set((s) => {
      const prev = s.downloads[p.id];
      // Do not regress a completed/failed/cancelled item back to downloading from a late throttled packet
      if (
        prev &&
        (prev.status === "done" || prev.status === "error" || prev.status === "cancelled") &&
        p.status === "downloading"
      ) {
        return s;
      }
      if (cancelledIds.has(p.id) && p.status === "downloading") {
        return s;
      }
      return {
        downloads: {
          ...s.downloads,
          [p.id]: {
            id: p.id,
            name: p.name || prev?.name || p.id,
            type: p.type || prev?.type || "mod",
            downloadedBytes: p.downloadedBytes ?? prev?.downloadedBytes ?? 0,
            totalBytes: p.totalBytes ?? prev?.totalBytes ?? 0,
            percent: pct,
            status: p.status,
            error: p.error ?? (p.status === "error" ? prev?.error : undefined),
            current: prev?.current,
            total: prev?.total,
            unit: prev?.unit,
            batchId: prev?.batchId,
            updatedAt: Date.now(),
          },
        },
      };
    });
  };

  const applyModpackEvent = (p: ModpackProgress) => {
    const pct = p.stage === "done" ? 100 : clampPct(p.percent);
    const status: DownloadStatus =
      p.stage === "done" ? "done" : p.stage === "error" ? "error" : "downloading";
    set((s) => {
      const prev = s.downloads[p.id];
      if (
        prev &&
        (prev.status === "done" || prev.status === "error" || prev.status === "cancelled") &&
        status === "downloading"
      ) {
        return s;
      }
      if (cancelledIds.has(p.id) && status === "downloading") {
        return s;
      }
      const nextStatus: DownloadStatus =
        cancelledIds.has(p.id) && status === "error" && p.message.includes("DOWNLOAD_CANCELLED")
          ? "cancelled"
          : status;
      return {
        downloads: {
          ...s.downloads,
          [p.id]: {
            id: p.id,
            name: prev?.name || p.id,
            type: "modpack",
            downloadedBytes: p.unit === "bytes" ? p.current : (prev?.downloadedBytes ?? 0),
            totalBytes: p.unit === "bytes" ? p.total : (prev?.totalBytes ?? 0),
            percent: pct,
            status: nextStatus,
            error: nextStatus === "error" ? (p.message || prev?.error) : undefined,
            current: p.current,
            total: p.total,
            unit: p.unit,
            updatedAt: Date.now(),
          },
        },
      };
    });
  };

  const ensureDownloadListener = async () => {
    if (dlUnlisten) return;
    if (!dlListenPromise) {
      dlListenPromise = listen<DownloadProgressEvent>("download-progress", (e) => {
        applyDownloadEvent(e.payload);
      })
        .then((fn) => {
          dlUnlisten = fn;
        })
        .catch(() => {})
        .finally(() => {
          dlListenPromise = null;
        });
    }
    await dlListenPromise;
  };

  const acquireModpackListener = async () => {
    modpackListenerCount++;
    if (modpackUnlisten) return;
    if (!modpackListenPromise) {
      modpackListenPromise = listen<ModpackProgress>("modpack-progress", (e) => {
        applyModpackEvent(e.payload);
      })
        .then((fn) => {
          if (modpackListenerCount > 0) {
            modpackUnlisten = fn;
          } else {
            fn();
          }
        })
        .catch(() => {})
        .finally(() => {
          modpackListenPromise = null;
        });
    }
    await modpackListenPromise;
  };

  const releaseModpackListener = () => {
    modpackListenerCount = Math.max(0, modpackListenerCount - 1);
    if (modpackListenerCount === 0 && modpackUnlisten) {
      const fn = modpackUnlisten;
      modpackUnlisten = null;
      fn();
    }
  };

  const flushSave = () => {
    window.clearTimeout(saveTimer);
    saveChain = saveChain.then(async () => {
      const cfg = get().config;
      if (!cfg) return;
      try {
        await api.saveConfig(cfg);
        if (get().config === cfg) {
          set({ saved: true });
        }
      } catch (e) {
        // конфіг не записано: лишаємо saved=false (UI покаже незбережений стан)
        set({ saved: false });
        console.warn("Не вдалося зберегти конфіг:", e);
      }
    });
    return saveChain;
  };

  return {
    systemRamMb: 16384,
    crash: null,
    ready: false,
    initError: "",
    config: null,
    saved: true,
    versions: [],
    java: [],
    javaChecked: false,
    skin: null,
    skinError: "",
    skinSync: false,
    skinStorage: { shared: null, per: {} },
    cape: null,
    view: "home",

    servers: [],
    serverStatus: {},
    serverStats: {},
    serverLogs: {},
    accounts: [],
    accountsOpen: false,
    consoleOpen: false,
    phase: "idle",
    progress: 0,
    message: "",
    logs: [],

    conflicts: [],
    conflictsOpen: false,
    conflictsPendingLaunch: false,
    exporterOpen: false,
    socialOpen: false,
    socialPeers: [],
    chat: {},
    activePeer: null,

    // екосистема 1.3
    myFriendId: 0,
    myFriendCode: "",
    friends: [],
    friendRequests: { incoming: [], outgoing: [] },
    incomingCodeRequests: [],
    outgoingCodeRequests: [],
    onlineCount: null,
    friendsError: "",
    importWarning: { open: false, onConfirm: null },

    // глобальна черга завантажень
    downloads: {},
    downloadVersion: 0,
    lastBatchSummary: null,
    activeModpackId: "",

    init: async () => {
      if (initialized) return;
      initialized = true;
      set({ initError: "" });
      for (const unlisten of unlisteners) unlisten();
      unlisteners = [];

      unlisteners.push(
        await listen<{ stage: "checking" | "launching" | "running"; percent: number; message: string }>(
          "launch-progress",
          (e) => set({ phase: e.payload.stage, progress: e.payload.percent, message: e.payload.message }),
        ),
        await listen<JavaInfo[]>("java-updated", (e) => {
          set({ java: e.payload, javaChecked: true });
        }),
        await listen<LogEntry>("game-log", (e) => {
          pendingGameLogs.push(e.payload);
          if (gameLogTimer === undefined) {
            gameLogTimer = window.setTimeout(() => {
              const batch = pendingGameLogs;
              pendingGameLogs = [];
              gameLogTimer = undefined;
              if (batch.length > 0) {
                set((s) => ({ logs: [...s.logs, ...batch].slice(-MAX_GAME_LOGS) }));
              }
            }, LOG_FLUSH_MS);
          }
        }),
        await listen<{ code: number | null }>("game-exit", (e) => {
          get().onGameExit(e.payload.code);
        }),
        await listen<DownloadProgressEvent>("download-progress", (e) => {
          applyDownloadEvent(e.payload);
        }),
      );

      try {
        const config = await api.getConfig();
        applyTheme(config);
        const [scan, skinState, systemRamMb, servers, cape, accounts] = await Promise.all([
          api.scanVersions(),
          api.getSkinState(),
          api.systemRamMb(),
          api.serverList().catch(() => []),
          api.getCape().catch(() => null),
          api.accountsList().catch(() => []),
        ]);
        const account = config.active_account;
        const skinParsed = fromSkinState(skinState, account);
        const activeAcc = accounts.find((a) => a.active);
        const resolvedSkin =
          activeAcc && activeAcc.account_type !== "offline"
            ? (skinParsed.storage.per[activeAcc.username] ?? activeAcc.skin_url ?? null)
            : skinParsed.skin;
        // початкові статуси серверів (чи працюють ще після перезапуску лаунчера)
        const statusMap: Record<string, ServerStatus> = {};
        for (const s of servers) {
          statusMap[s.id] = (await api.serverRunning(s.id).catch(() => false)) ? "starting" : "offline";
        }
        set({
          config,
          accounts,
          versions: scan.versions,
          skin: resolvedSkin,
          skinSync: skinParsed.sync,
          skinStorage: skinParsed.storage,
          cape,
          systemRamMb,
          servers,
          serverStatus: statusMap,
          ready: true,
        });
        void get().detectJava();
      } catch (e) {
        console.error("Помилка ініціалізації лаунчера:", e);
        initialized = false;
        for (const unlisten of unlisteners) unlisten();
        unlisteners = [];
        const errMsg = e instanceof Error ? e.message : String(e);
        set({
          ready: true,
          initError: errMsg,
          phase: "error",
          message: errMsg,
        });
        return;
      }

      // --- соціальна панель: події присутності та повідомлень ---
      unlisteners.push(
        await listen<Peer[]>("social-peers", (e) => set({ socialPeers: e.payload })),
        await listen<{ from: string; name: string; text: string }>("social-msg", (e) => {
          const msg: ChatMsg = { from: e.payload.from, text: e.payload.text, mine: false, ts: Date.now() };
          set((s) => ({
            chat: {
              ...s.chat,
              [e.payload.from]: [...(s.chat[e.payload.from] ?? []), msg].slice(-MAX_CHAT_MSGS),
            },
          }));
        }),

        // --- екосистема 1.3 ---
        // анонімний лічильник онлайну (heartbeat у бекенді)
        await listen<number>("online-count", (e) => set({ onlineCount: e.payload })),
        // список друзів, оновлений з бекенду
        await listen<Friend[]>("friends-updated", (e) => set({ friends: e.payload })),
        await listen<FriendsSyncPayload>("friends-sync", (e) => {
          const p = e.payload;
          const mapped: Friend[] = (p.friends ?? []).map((f, idx) => ({
            id: idx + 1,
            code: f.code,
            name: f.name,
            status: f.status,
            server_address: f.server_address ?? null,
            session_started_at: f.session_started_at ?? null,
          }));
          set({
            myFriendCode: p.my_code || get().myFriendCode,
            friends: mapped,
            incomingCodeRequests: p.incoming ?? [],
            outgoingCodeRequests: p.outgoing ?? [],
          });
        }),
      );
      // 5-значний ID профілю + HWID-код + друзі + заявки
      const myFriendId = await api.friendMyId().catch(() => 0);
      set({ myFriendId });
      void api
        .friendRegister()
        .then((r) => {
          if (r?.friend_code) set({ myFriendCode: r.friend_code });
        })
        .catch((e) => {
          console.warn("Не вдалося зареєструвати friend-код:", e);
        });
      void get().refreshFriends();
      void get().refreshFriendRequests();

      // --- локальні сервери (1.4) ---
      unlisteners.push(
        await listen<{ id: string; line: string; stream: "stdout" | "stderr" | "launcher" }>("server-log", (e) => {
          const { id, line, stream } = e.payload;
          (pendingServerLogs[id] ??= []).push({ line, stream });
          if (serverLogTimer === undefined) {
            serverLogTimer = window.setTimeout(() => {
              const batches = pendingServerLogs;
              pendingServerLogs = {};
              serverLogTimer = undefined;
              const ids = Object.keys(batches);
              if (ids.length === 0) return;
              set((s) => {
                const next = { ...s.serverLogs };
                for (const sid of ids) {
                  next[sid] = [...(next[sid] ?? []), ...batches[sid]].slice(-MAX_SERVER_LOGS);
                }
                return { serverLogs: next };
              });
            }, LOG_FLUSH_MS);
          }
        }),
        await listen<{ id: string; status: ServerStatus }>("server-status", (e) => {
          set((s) => ({ serverStatus: { ...s.serverStatus, [e.payload.id]: e.payload.status } }));
        }),
      );
    },

    setView: (view) => set({ view }),
    setAccountsOpen: (accountsOpen) => set({ accountsOpen }),
    setConsoleOpen: (consoleOpen) => set({ consoleOpen }),
    clearLogs: () => set({ logs: [] }),

    updateConfig: (patch) => {
      let nextCfg: Config | null = null;
      set((s) => {
        if (!s.config) return s;
        nextCfg = { ...s.config, ...patch };
        return { config: nextCfg, saved: false };
      });
      if (!nextCfg) return;
      applyTheme(nextCfg);
      window.clearTimeout(saveTimer);
      saveTimer = window.setTimeout(() => void flushSave(), 400);
    },

    setRoot: async (dir) => {
      get().updateConfig({ root_dir: dir });
      await flushSave();
      await get().rescan();
    },

    rescan: async () => {
      await flushSave();
      const scan = await api.scanVersions();
      set({ versions: scan.versions });
    },

    detectJava: async () => {
      const java = await api.checkJava();
      set({ java, javaChecked: true });
    },

    selectInstance: (id) => get().updateConfig({ active_instance: id }),

    addInstance: (inst) =>
      get().updateConfig({ instances: [...get().config!.instances, inst], active_instance: inst.id }),

    removeInstance: (id) => {
      const instances = get().config!.instances.filter((i) => i.id !== id);
      const active = get().config!.active_instance;
      get().updateConfig({ instances, active_instance: active === id ? (instances[0]?.id ?? "") : active });
    },

    closeCrash: () => set({ crash: null }),

    // ------------------------- екосистема 1.2 -------------------------

    /// Pre-launch перевірка модів: false — знайдено конфлікти, показуємо діалог
    preflightConflicts: async (force) => {
      const id = get().config?.active_instance;
      if (force || !id) {
        set({ conflicts: [], conflictsOpen: false, conflictsPendingLaunch: false });
        return true;
      }
      const conflicts = await api.detectConflicts(id).catch(() => []);
      if (conflicts.length === 0) {
        set({ conflicts: [], conflictsOpen: false, conflictsPendingLaunch: false });
        return true;
      }
      set({ conflicts, conflictsOpen: true, conflictsPendingLaunch: true });
      return false;
    },

    setConflictsOpen: (conflictsOpen) => set({ conflictsOpen }),
    setExporterOpen: (exporterOpen) => set({ exporterOpen }),
    setSocialOpen: (socialOpen) => set({ socialOpen }),

    toggleSocial: async (on) => {
      get().updateConfig({ social_enabled: on });
      const lang = get().config?.language === "en" ? "en" : "uk";
      if (on) {
        const name = get().config?.active_account || tr(lang, "defaultPlayerName");
        try {
          await api.socialStart(name, "online");
        } catch (e) {
          console.warn(String(e));
        }
      } else {
        await api.socialStop().catch(() => {});
        set({ socialPeers: [], activePeer: null });
      }
    },

    setActivePeer: (activePeer) => set({ activePeer }),

    sendPeerMsg: async (peer, text) => {
      const lang = get().config?.language === "en" ? "en" : "uk";
      const msg: ChatMsg = { from: "me", text, mine: true, ts: Date.now() };
      set((s) => ({
        chat: { ...s.chat, [peer.id]: [...(s.chat[peer.id] ?? []), msg].slice(-MAX_CHAT_MSGS) },
      }));
      try {
        await api.socialSend(peer.addr, text);
      } catch {
        const err: ChatMsg = { from: "sys", text: tr(lang, "socialSendFailed"), mine: false, ts: Date.now() };
        set((s) => ({
          chat: { ...s.chat, [peer.id]: [...(s.chat[peer.id] ?? []), err].slice(-MAX_CHAT_MSGS) },
        }));
      }
    },

    launch: async (force) => {
      const { config, phase } = get();
      if (!config?.active_instance || phase === "checking" || phase === "launching" || phase === "running") return;
      const lang = config.language === "en" ? "en" : "uk";
      stopping = false;
      window.clearTimeout(stopWatchdog);
      stopWatchdog = undefined;
      set({ phase: "checking", progress: 0, message: tr(lang, "launchPreparing"), logs: [], crash: null });
      // pre-flight: сканер конфліктів модів перед запуском Java.
      // force=true («Все одно запустити») — пропускаємо перевірку та гарантовано стартуємо.
      if (force) {
        set({ conflicts: [], conflictsOpen: false, conflictsPendingLaunch: false });
      } else {
        const clear = await get().preflightConflicts();
        if (!clear) {
          set({ phase: "idle", progress: 0, message: "" });
          return;
        }
      }
      try {
        await flushSave();
        await api.launch(config.active_instance);
      } catch (e) {
        set((s) => ({
          phase: "error",
          progress: 0,
          message: String(e),
          consoleOpen: true,
          logs: pushLog(s.logs, { line: tr(lang, "errorPrefix", { msg: String(e) }), stream: "stderr" }),
        }));
      }
    },

    stop: async () => {
      const lang = get().config?.language === "en" ? "en" : "uk";
      stopping = true;
      window.clearTimeout(stopWatchdog);
      try {
        await api.stop();
      } finally {
        // сторож: якщо подія game-exit не прийде (бекенд недоступний/завис),
        // через STOP_WATCHDOG_MS примусово повертаємо лаунчер у стан «не запущено»
        window.clearTimeout(stopWatchdog);
        stopWatchdog = window.setTimeout(() => {
          stopWatchdog = undefined;
          const phase = get().phase;
          if (phase !== "running" && phase !== "checking" && phase !== "launching") return;
          stopping = false;
          set((s) => ({
            phase: "idle",
            progress: 0,
            message: "",
            logs: pushLog(s.logs, {
              line: tr(lang, "launchStopTimeout"),
              stream: "launcher",
            }),
          }));
        }, STOP_WATCHDOG_MS);
      }
    },

    onGameExit: (code) => {
      const lang = get().config?.language === "en" ? "en" : "uk";
      // подія виходу анулює сторож стопу
      window.clearTimeout(stopWatchdog);
      stopWatchdog = undefined;
      const ok = stopping || code === 0;
      stopping = false;
      set((s) => ({
        phase: ok ? "idle" : "error",
        progress: 0,
        message: ok ? "" : tr(lang, "launchExitWithCode", { code: code ?? "?" }),
        consoleOpen: s.consoleOpen,
        logs: pushLog(s.logs, { line: tr(lang, "launchProcessExited", { code: code ?? "?" }), stream: "launcher" }),
      }));
      if (ok) return;
      // Аналізатор крашів: читаємо logs/latest-game.log інстанції
      const id = get().config?.active_instance ?? "";
      void api
        .readGameLog(id)
        .catch(() => "")
        .then((log) => {
          const findings = analyze(log ?? "", lang);
          set({ crash: { code, findings: findings.length ? findings : [getGenericFinding(lang)], log: log ?? "" } });
        });
    },

    changeSkin: async () => {
      const lang = get().config?.language === "en" ? "en" : "uk";
      const path = await pickFile(tr(lang, "skinPickerTitle"), ["png"]);
      if (!path) return;
      try {
        const url = await api.importSkin(path as string);
        const account = get().config?.active_account ?? "";
        const storage = applySkinChange(get().skinSync, account, get().skinStorage, url);
        set({ skinStorage: storage, skin: url, skinError: "" });
      } catch (e) {
        set({ skinError: String(e) });
      }
    },

    resetSkin: async () => {
      // Скидання до стандартного: перевіряємо вибрану модель —
      // Classic (default) → встановлюємо й показуємо Стіва, Slim → Алекса.
      const account = get().config?.active_account ?? "";
      const model = currentModel(get().skinSync, account, get().config?.account_models ?? {});
      try {
        const url = await api.resetSkin(model);
        const storage = applySkinChange(get().skinSync, account, get().skinStorage, url);
        set({ skinStorage: storage, skin: currentSkin(get().skinSync, account, storage), skinError: "" });
      } catch (e) {
        set({ skinError: String(e) });
      }
    },

    setSkinSync: async (on) => {
      await api.setSkinSync(on);
      const [st, cape] = await Promise.all([
        api.getSkinState().catch(() => null),
        api.getCape().catch(() => null),
      ]);
      const cfg = get().config;
      const account = cfg?.active_account ?? "";
      const storage: SkinStorage = st
        ? { shared: st.shared_skin, per: st.account_skins }
        : get().skinStorage;
      set({
        skinSync: on,
        skinStorage: storage,
        skin: currentSkin(on, account, storage),
        cape,
        skinError: "",
        ...(cfg ? { config: { ...cfg, skin_sync: on } } : {}),
      });
    },

    switchAccount: (nameOrId) => {
      const list = get().accounts;
      const found = list.find((a) => a.id === nameOrId || a.username === nameOrId);
      const nextName = found ? found.username : nameOrId;
      get().updateConfig({ active_account: nextName });
      const storage = get().skinStorage;
      const nextSkin =
        found && found.account_type !== "offline"
          ? (storage.per[nextName] ?? found.skin_url ?? null)
          : currentSkin(get().skinSync, nextName, storage);
      set({
        accounts: found ? list.map((a) => ({ ...a, active: a.id === found.id })) : list,
        skin: nextSkin,
      });
      if (found) {
        void api
          .accountsSelect(found.id)
          .then(() => api.getCape().catch(() => null))
          .then((cape) => {
            if (get().config?.active_account === nextName) {
              set({ cape });
            }
          })
          .catch(() => {});
      } else {
        void api
          .getCape()
          .then((cape) => {
            if (get().config?.active_account === nextName) {
              set({ cape });
            }
          })
          .catch(() => {});
      }
    },

    removeAccount: async (accountId) => {
      const updated = await api.accountsRemove(accountId);
      const activeAcc = updated.find((a) => a.active) ?? updated[0];
      const nextName = activeAcc?.username ?? "Player";
      const cfg = get().config;
      const [skinState, cape] = await Promise.all([
        api.getSkinState().catch(() => null),
        api.getCape().catch(() => null),
      ]);
      const storage = skinState ? fromSkinState(skinState, nextName).storage : get().skinStorage;
      const nextSkin =
        activeAcc && activeAcc.account_type !== "offline"
          ? (storage.per[nextName] ?? activeAcc.skin_url ?? null)
          : currentSkin(get().skinSync, nextName, storage);
      set({
        accounts: updated,
        config: cfg
          ? {
              ...cfg,
              accounts: updated.map((a) => a.username),
              active_account: nextName,
            }
          : cfg,
        skin: nextSkin,
        skinStorage: storage,
        cape,
      });
    },

    refreshAccounts: async () => {
      const [accounts, cfg, skinState, cape] = await Promise.all([
        api.accountsList().catch(() => get().accounts),
        api.getConfig().catch(() => get().config),
        api.getSkinState().catch(() => null),
        api.getCape().catch(() => null),
      ]);
      const activeAcc = accounts.find((a) => a.active) ?? accounts[0];
      const activeName = activeAcc?.username ?? cfg?.active_account ?? "Player";
      const skinParsed = skinState ? fromSkinState(skinState, activeName) : null;
      const storage = skinParsed ? skinParsed.storage : get().skinStorage;
      const resolvedSkin =
        activeAcc && activeAcc.account_type !== "offline"
          ? (storage.per[activeName] ?? activeAcc.skin_url ?? null)
          : (skinParsed ? skinParsed.skin : currentSkin(get().skinSync, activeName, storage));
      set({
        accounts,
        config: cfg ?? get().config,
        skin: resolvedSkin,
        cape,
        ...(skinParsed ? { skinSync: skinParsed.sync, skinStorage: skinParsed.storage } : {}),
      });
    },

    setAccountModel: (model) => {
      const cfg = get().config;
      if (!cfg) return;
      const next = applyModelChange(get().skinSync, cfg.accounts, cfg.active_account, cfg.account_models ?? {}, model);
      get().updateConfig({ account_models: next });
    },

    importCape: async () => {
      const lang = get().config?.language === "en" ? "en" : "uk";
      const path = await pickFile(tr(lang, "capePickerTitle"), ["png"]);
      if (!path) return;
      try {
        set({ cape: await api.importCape(path as string), skinError: "" });
      } catch (e) {
        set({ skinError: String(e) });
      }
    },

    resetCape: async () => {
      await api.resetCape();
      set({ cape: null });
    },

    // ------------------------- локальні сервери (1.4) -------------------------

    refreshServers: async () => {
      const servers = await api.serverList().catch(() => []);
      const status = { ...get().serverStatus };
      for (const s of servers) {
        if (!(s.id in status)) status[s.id] = "offline";
      }
      set({ servers, serverStatus: status });
    },

    quickCreateServer: async (name, mc, core, ramMb, port) => {
      const srv = await api.serverQuickCreate(name, mc, core, ramMb, port);
      set((s) => ({
        servers: [...s.servers, srv],
        serverStatus: { ...s.serverStatus, [srv.id]: "offline" },
      }));
    },

    removeServer: async (id) => {
      await api.serverRemove(id);
      set((s) => {
        const { [id]: _drop, ...status } = s.serverStatus;
        const { [id]: _drop2, ...stats } = s.serverStats;
        const { [id]: _drop3, ...logs } = s.serverLogs;
        void _drop;
        void _drop2;
        void _drop3;
        return { servers: s.servers.filter((x) => x.id !== id), serverStatus: status, serverStats: stats, serverLogs: logs };
      });
    },

    serverStart: async (id) => {
      await api.serverStart(id);
      set((s) => ({ serverStatus: { ...s.serverStatus, [id]: "starting" } }));
    },

    serverStop: async (id) => {
      set((s) => ({ serverStatus: { ...s.serverStatus, [id]: "stopping" } }));
      try {
        await api.serverStop(id);
      } catch (e) {
        set((s) => ({ serverStatus: { ...s.serverStatus, [id]: "offline" } }));
        throw e;
      }
    },

    serverRestart: async (id) => {
      set((s) => ({ serverStatus: { ...s.serverStatus, [id]: "restarting" } }));
      try {
        await api.serverRestart(id);
      } catch (e) {
        set((s) => ({ serverStatus: { ...s.serverStatus, [id]: "offline" } }));
        throw e;
      }
    },

    serverSend: async (id, line) => {
      await api.serverSend(id, line);
    },

    serverSetStatus: (id, status) => {
      set((s) => ({ serverStatus: { ...s.serverStatus, [id]: status } }));
    },

    pollServerStats: async (id) => {
      try {
        const [ramMb, cpu] = await api.serverStats(id);
        set((s) => ({ serverStats: { ...s.serverStats, [id]: { ramMb, cpu } } }));
      } catch {
        // сервер не запущений — статистики немає
      }
    },

    clearServerLogs: (id) => {
      set((s) => ({ serverLogs: { ...s.serverLogs, [id]: [] } }));
    },

    // ------------------------- екосистема 1.3 -------------------------

    refreshFriends: async () => {
      const friends = await api.friendsList().catch(() => []);
      set({ friends, friendsError: "" });
    },

    addFriend: async (id) => {
      try {
        await api.friendAdd(id);
        await get().refreshFriends();
        set({ friendsError: "" });
        return true;
      } catch (e) {
        set({ friendsError: String(e) });
        return false;
      }
    },

    removeFriend: async (id) => {
      await api.friendRemove(id).catch((e) => set({ friendsError: String(e) }));
      await get().refreshFriends();
    },

    respondFriend: async (from, accept) => {
      try {
        await api.friendRespond(from, accept);
        await get().refreshFriends();
        await get().refreshFriendRequests();
      } catch (e) {
        set({ friendsError: String(e) });
      }
    },

    refreshFriendRequests: async () => {
      const reqs = await api.friendRequests().catch(() => ({ incoming: [], outgoing: [] }));
      set({ friendRequests: reqs });
    },

    setImportWarning: (open, onConfirm) => {
      set({ importWarning: { open, onConfirm: open ? (onConfirm ?? null) : null } });
    },

    // ------------------------- глобальна черга завантажень -------------------------

    enqueueStoreDownloads: async (items, target, options) => {
      if (items.length === 0) {
        return { id: "", ok: 0, failed: 0, total: 0, errors: [], finished: true };
      }
      await ensureDownloadListener();
      // Дедуплікація в межах однієї пачки за source+id
      const seen = new Set<string>();
      const unique: ModHit[] = [];
      for (const h of items) {
        const key = `${h.source}-${h.id}`;
        if (!seen.has(key)) {
          seen.add(key);
          unique.push(h);
        }
      }

      const batchId = `batch-${++batchSeq}-${Date.now()}`;
      const dlType: DownloadType = target.mode === "instance" ? target.kind : "mod";
      const maxRetries = options?.maxRetries ?? DL_MAX_RETRIES;
      const retryBaseMs = options?.retryBaseMs ?? 500;
      const concurrency = Math.max(1, Math.min(4, options?.concurrency ?? DL_CONCURRENCY));

      // Атомарно додаємо ВСІ N елементів у стан без перезапису попередніх завдань
      const now = Date.now();
      for (const h of unique) {
        cancelledIds.delete(h.id);
        retrySpecs.set(h.id, { kind: "store", hit: h, target });
      }
      set((s) => {
        const next = { ...s.downloads };
        for (const h of unique) {
          next[h.id] = {
            id: h.id,
            name: h.title,
            type: dlType,
            downloadedBytes: 0,
            totalBytes: 0,
            percent: 0,
            status: "queued",
            batchId,
            updatedAt: now,
          };
        }
        return {
          downloads: next,
          lastBatchSummary: {
            id: batchId,
            ok: 0,
            failed: 0,
            total: unique.length,
            errors: [],
            finished: false,
          },
        };
      });

      let cursor = 0;
      let ok = 0;
      const errors: { id: string; name: string; error: string }[] = [];

      const runItem = async (h: ModHit) => {
        if (cancelledIds.has(h.id)) {
          set((s) => ({
            downloads: {
              ...s.downloads,
              [h.id]: {
                ...(s.downloads[h.id] ?? {
                  id: h.id,
                  name: h.title,
                  type: dlType,
                  downloadedBytes: 0,
                  totalBytes: 0,
                  percent: 0,
                  batchId,
                }),
                status: "cancelled",
                error: undefined,
                updatedAt: Date.now(),
              },
            },
          }));
          return;
        }
        set((s) => ({
          downloads: {
            ...s.downloads,
            [h.id]: {
              ...(s.downloads[h.id] ?? {
                id: h.id,
                name: h.title,
                type: dlType,
                downloadedBytes: 0,
                totalBytes: 0,
                percent: 0,
                batchId,
              }),
              status: "downloading",
              error: undefined,
              updatedAt: Date.now(),
            },
          },
        }));

        let lastErr: unknown = null;
        let succeeded = false;
        let cancelled = false;
        for (let attempt = 0; attempt <= maxRetries; attempt++) {
          if (cancelledIds.has(h.id)) {
            cancelled = true;
            break;
          }
          try {
            if (target.mode === "server") {
              for (const srvId of target.serverIds) {
                if (cancelledIds.has(h.id)) {
                  cancelled = true;
                  break;
                }
                await api.serverInstallStoreItem(srvId, h.source, h.id, h.title);
              }
              if (cancelled) break;
            } else if (target.versionId) {
              await api.storeInstallVersion(
                target.instanceId,
                target.kind,
                h.source,
                h.id,
                target.versionId,
                target.mc,
                target.loader,
                h.title,
              );
            } else {
              await api.storeInstall(
                target.instanceId,
                target.kind,
                h.source,
                h.id,
                target.mc,
                target.loader,
                h.title,
              );
            }
            if (cancelledIds.has(h.id)) {
              cancelled = true;
              break;
            }
            succeeded = true;
            break;
          } catch (e) {
            if (cancelledIds.has(h.id) || isCancelledErr(e)) {
              cancelled = true;
              break;
            }
            lastErr = e;
            if (attempt < maxRetries && isRetryableDownloadError(e)) {
              await dlDelay(retryBaseMs * Math.pow(2, attempt));
              continue;
            }
            break;
          }
        }

        if (cancelled) {
          set((s) => ({
            downloads: {
              ...s.downloads,
              [h.id]: {
                ...(s.downloads[h.id] ?? { id: h.id, name: h.title, type: dlType, downloadedBytes: 0, totalBytes: 0, percent: 0, batchId }),
                status: "cancelled",
                error: undefined,
                updatedAt: Date.now(),
              },
            },
          }));
        } else if (succeeded) {
          ok++;
          set((s) => ({
            downloads: {
              ...s.downloads,
              [h.id]: {
                ...(s.downloads[h.id] ?? { id: h.id, name: h.title, type: dlType, downloadedBytes: 0, totalBytes: 0, batchId }),
                status: "done",
                percent: 100,
                error: undefined,
                updatedAt: Date.now(),
              },
            },
            downloadVersion: s.downloadVersion + 1,
            lastBatchSummary:
              s.lastBatchSummary && s.lastBatchSummary.id === batchId
                ? { ...s.lastBatchSummary, ok, failed: errors.length, errors: [...errors] }
                : s.lastBatchSummary,
          }));
        } else {
          const errStr = String(lastErr ?? "Unknown error");
          errors.push({ id: h.id, name: h.title, error: errStr });
          set((s) => ({
            downloads: {
              ...s.downloads,
              [h.id]: {
                ...(s.downloads[h.id] ?? { id: h.id, name: h.title, type: dlType, downloadedBytes: 0, totalBytes: 0, percent: 0, batchId }),
                status: "error",
                error: errStr,
                updatedAt: Date.now(),
              },
            },
            lastBatchSummary:
              s.lastBatchSummary && s.lastBatchSummary.id === batchId
                ? { ...s.lastBatchSummary, ok, failed: errors.length, errors: [...errors] }
                : s.lastBatchSummary,
          }));
        }
      };

      const workerCount = Math.min(concurrency, unique.length);
      const workers = Array.from({ length: workerCount }, async () => {
        while (true) {
          const idx = cursor++;
          if (idx >= unique.length) break;
          await runItem(unique[idx]);
        }
      });
      await Promise.all(workers);

      const summary: BatchDownloadSummary = {
        id: batchId,
        ok,
        failed: errors.length,
        total: unique.length,
        errors,
        finished: true,
      };
      set((s) => ({
        lastBatchSummary:
          s.lastBatchSummary && s.lastBatchSummary.id === batchId ? summary : s.lastBatchSummary,
      }));
      return summary;
    },

    enqueueModpackInstall: async (hit, mc, loader) => {
      await acquireModpackListener();
      cancelledIds.delete(hit.id);
      retrySpecs.set(hit.id, { kind: "modpack", hit, mc, loader });
      set((s) => ({
        activeModpackId: hit.id,
        downloads: {
          ...s.downloads,
          [hit.id]: {
            id: hit.id,
            name: hit.title,
            type: "modpack",
            downloadedBytes: 0,
            totalBytes: 0,
            percent: 0,
            status: "downloading",
            current: 0,
            total: 0,
            unit: "bytes",
            updatedAt: Date.now(),
          },
        },
      }));
      try {
        const res = await api.installModpack(hit.source, hit.id, mc, loader, hit.title);
        set((s) => ({
          downloads: {
            ...s.downloads,
            [hit.id]: {
              ...(s.downloads[hit.id] ?? { id: hit.id, name: hit.title, type: "modpack", downloadedBytes: 0, totalBytes: 0 }),
              status: "done",
              percent: 100,
              error: undefined,
              updatedAt: Date.now(),
            },
          },
          downloadVersion: s.downloadVersion + 1,
        }));
        try {
          const fresh = await api.getConfig();
          if (fresh && Array.isArray(fresh.instances)) {
            set({ config: fresh });
          }
        } catch {
          /* ignore */
        }
        return res;
      } catch (e) {
        if (cancelledIds.has(hit.id) || isCancelledErr(e)) {
          set((s) => ({
            downloads: {
              ...s.downloads,
              [hit.id]: {
                ...(s.downloads[hit.id] ?? { id: hit.id, name: hit.title, type: "modpack", downloadedBytes: 0, totalBytes: 0, percent: 0 }),
                status: "cancelled",
                error: undefined,
                updatedAt: Date.now(),
              },
            },
          }));
          throw e;
        }
        const errStr = String(e);
        set((s) => ({
          downloads: {
            ...s.downloads,
            [hit.id]: {
              ...(s.downloads[hit.id] ?? { id: hit.id, name: hit.title, type: "modpack", downloadedBytes: 0, totalBytes: 0, percent: 0 }),
              status: "error",
              error: errStr,
              updatedAt: Date.now(),
            },
          },
        }));
        throw e;
      } finally {
        releaseModpackListener();
        set((s) => ({
          activeModpackId: s.activeModpackId === hit.id ? "" : s.activeModpackId,
        }));
      }
    },

    dismissDownload: (id) => {
      set((s) => {
        const { [id]: _drop, ...rest } = s.downloads;
        void _drop;
        return { downloads: rest };
      });
    },

    cancelDownload: (id) => {
      cancelledIds.add(id);
      set((s) => {
        const prev = s.downloads[id];
        if (!prev || (prev.status !== "queued" && prev.status !== "downloading")) {
          return s;
        }
        return {
          downloads: {
            ...s.downloads,
            [id]: {
              ...prev,
              status: "cancelled",
              error: undefined,
              updatedAt: Date.now(),
            },
          },
        };
      });
      void api.cancelDownload(id).catch(() => false);
    },

    retryDownload: (id) => {
      const spec = retrySpecs.get(id);
      if (!spec) return;
      cancelledIds.delete(id);
      if (spec.kind === "store") {
        void get().enqueueStoreDownloads([spec.hit], spec.target);
      } else {
        void get()
          .enqueueModpackInstall(spec.hit, spec.mc, spec.loader)
          .catch(() => {});
      }
    },

    clearFinishedDownloads: () => {
      set((s) => {
        const next: Record<string, DownloadTask> = {};
        for (const [k, v] of Object.entries(s.downloads)) {
          if (v.status === "queued" || v.status === "downloading") {
            next[k] = v;
          }
        }
        return {
          downloads: next,
          lastBatchSummary: s.lastBatchSummary?.finished ? null : s.lastBatchSummary,
        };
      });
    },

    resetDownloadsState: () => {
      cancelledIds.clear();
      retrySpecs.clear();
      set({ downloads: {}, lastBatchSummary: null, activeModpackId: "" });
    },
  };
});
