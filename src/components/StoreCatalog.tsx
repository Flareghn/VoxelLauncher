import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { ChevronRight, Download, Loader2, PackageCheck, Search, Server, Trash2, X } from "lucide-react";
import {
  api,
  MOD_CATEGORIES,
  type ModFile,
  type ModHit,
  type StoreKind,
} from "../lib/api";
import { useStore } from "../store";
import {
  DEFAULT_PAGE_SIZE,
  SORT_OPTIONS,
  categoriesFor,
  detectModpackLoader,
  pageToOffset,
  totalPages,
  type SortValue,
  type StoreSource,
} from "../lib/store-catalog";
import { useT } from "../i18n";

const ProjectDetailModal = lazy(() => import("./ProjectDetailModal").then((m) => ({ default: m.ProjectDetailModal })));

const fmtCount = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${Math.round(n / 1e3)}K` : String(n));

const SOURCE_LABEL: Record<StoreSource, string> = { modrinth: "Modrinth", curseforge: "CurseForge" };

const RECENT_KEY = "voxel-recent-hits";
const RECENT_DOWNLOADS_KEY = "voxel-recent-downloads";
const RECENT_LIMIT = 50;

function loadRecent(): ModHit[] {
  try {
    const raw = localStorage.getItem(RECENT_KEY);
    if (!raw) return [];
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? arr.slice(0, RECENT_LIMIT) : [];
  } catch {
    return [];
  }
}
function saveRecent(list: ModHit[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list.slice(0, RECENT_LIMIT)));
  } catch {
    /* ignore */
  }
}
function loadRecentDownloads(): { hit: ModHit; date: string }[] {
  try {
    const raw = localStorage.getItem(RECENT_DOWNLOADS_KEY);
    if (!raw) return [];
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? arr.slice(0, RECENT_LIMIT) : [];
  } catch {
    return [];
  }
}
function saveRecentDownloads(list: { hit: ModHit; date: string }[]) {
  try {
    localStorage.setItem(RECENT_DOWNLOADS_KEY, JSON.stringify(list.slice(0, RECENT_LIMIT)));
  } catch {
    /* ignore */
  }
}

interface Props {
  kind: StoreKind;
}

export function StoreCatalog({ kind }: Props) {
  const { config, servers, refreshServers } = useStore();
  const { t, lang, locale, fmtError } = useT();
  const inst = config?.instances.find((i) => i.id === config.active_instance);
  const [source, setSource] = useState<StoreSource>("modrinth");
  const [category, setCategory] = useState("all");
  const [query, setQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [sort, setSort] = useState<SortValue>("relevance");
  const [pageSize, setPageSize] = useState<number>(DEFAULT_PAGE_SIZE);
  const [page, setPage] = useState(1);
  const [hits, setHits] = useState<ModHit[]>([]);
  const [total, setTotal] = useState(0);
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState("");
  const [installing, setInstalling] = useState("");
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [detailHit, setDetailHit] = useState<ModHit | null>(null);

  // modpacks
  const [mpHits, setMpHits] = useState<ModHit[]>([]);
  const [mpLoading, setMpLoading] = useState(false);
  const [mpNotice, setMpNotice] = useState<{ text: string; error: boolean } | null>(null);

  // view mode: catalog vs installed vs recent
  const [viewMode, setViewMode] = useState<"catalog" | "installed" | "recent">("catalog");
  const [recent, setRecent] = useState<ModHit[]>(() => loadRecent());
  const [recentQuery, setRecentQuery] = useState("");
  const [installedQuery, setInstalledQuery] = useState("");

  // встановлені моди/плагіни
  const [installedItems, setInstalledItems] = useState<(ModFile & { serverId?: string; serverName?: string })[]>([]);
  const [installedLoading, setInstalledLoading] = useState(false);
  const [busyFile, setBusyFile] = useState("");

  // серверні моди/плагіни: вибір одного або кількох локальних серверів
  const [serverMode, setServerMode] = useState(false);
  const [selectedServers, setSelectedServers] = useState<string[]>([]);

  // недавні завантаження з датою
  const [recentDownloads, setRecentDownloads] = useState<{ hit: ModHit; date: string }[]>(() => loadRecentDownloads());

  // filters (за замовчуванням відкриваємо популярні моди без жорсткого блокування версією чи Vanilla-лоадером)
  const [mcVersion, setMcVersion] = useState<string>("");
  const [loader, setLoader] = useState<string>(() => (inst && inst.loader !== "vanilla" ? inst.loader : "any"));
  const [clientFilter, setClientFilter] = useState<string>("any");
  const [serverFilter, setServerFilter] = useState<string>("any");

  // multi-select
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const selectedRef = useRef<Set<string>>(selected);
  selectedRef.current = selected;
  const [dragging, setDragging] = useState(false);
  const [dragRect, setDragRect] = useState<{ left: number; top: number; width: number; height: number } | null>(null);
  const dragStart = useRef<{ x: number; y: number } | null>(null);
  const listRef = useRef<HTMLUListElement>(null);

  const openDetail = (h: ModHit) => {
    setDetailHit(h);
    const next = [h, ...recent.filter((r) => !(r.id === h.id && r.source === h.source))].slice(0, RECENT_LIMIT);
    setRecent(next);
    saveRecent(next);
  };
  const topRef = useRef<HTMLDivElement>(null);
  const [kindState, setKindState] = useState<StoreKind>(kind);
  const [modpackMode, setModpackMode] = useState(false);

  // Синхронізація типу контенту при переході між Модами / Ресурспаками / Шейдерами
  useEffect(() => {
    setKindState(kind);
    setServerMode(false);
    setModpackMode(false);
    setViewMode("catalog");
    setCategory("all");
    setError("");
    setPage(1);
  }, [kind]);

  // Скидаємо застарілі фільтри версії/лоадера при перемиканні активної інстанції
  useEffect(() => {
    setLoader(inst && inst.loader !== "vanilla" ? inst.loader : "any");
    setMcVersion((prev) => (prev && inst && prev !== inst.mc_version ? "" : prev));
  }, [inst?.id, inst?.mc_version, inst?.loader]);

  const chosenServers = servers.filter((s) => selectedServers.includes(s.id));
  const primaryServer = chosenServers.find((s) => s.core !== "vanilla") ?? chosenServers[0] ?? null;

  // Підтягуємо список локальних серверів при вході в режим серверних модів
  useEffect(() => {
    if (!serverMode) return;
    if (servers.length === 0) void refreshServers();
  }, [serverMode, servers.length, refreshServers]);

  // Автовибір першого підходящого сервера при відкритті режиму серверних модів
  useEffect(() => {
    if (!serverMode || servers.length === 0) return;
    setSelectedServers((prev) => {
      const valid = prev.filter((id) => servers.some((s) => s.id === id));
      if (valid.length > 0) return valid;
      const first = servers.find((s) => s.core !== "vanilla") ?? servers[0];
      return first ? [first.id] : [];
    });
  }, [serverMode, servers]);

  // Для Paper/Purpur плагінів автоматично ставимо Modrinth
  useEffect(() => {
    if (serverMode && primaryServer && (primaryServer.core === "paper" || primaryServer.core === "purpur") && source !== "modrinth") {
      setSource("modrinth");
    }
  }, [serverMode, primaryServer, source]);

  const noContent = serverMode ? !primaryServer || primaryServer.core === "vanilla" : false;
  const isVanillaModInstance = !serverMode && kindState === "mod" && inst?.loader === "vanilla";
  const categories = serverMode || kindState === "mod" ? MOD_CATEGORIES : categoriesFor(kindState);
  const isShaderOrPack = !serverMode && (kindState === "resourcepack" || kindState === "shader");

  // debounce query
  useEffect(() => {
    const t = window.setTimeout(() => setDebouncedQuery(query), 300);
    return () => window.clearTimeout(t);
  }, [query]);

  const searchReqId = useRef(0);
  const mpReqId = useRef(0);

  const loadInstalled = useCallback(async () => {
    setInstalledLoading(true);
    try {
      if (serverMode) {
        if (chosenServers.length === 0) {
          setInstalledItems([]);
          return;
        }
        const lists = await Promise.all(
          chosenServers.map(async (srv) => {
            const files = await api.serverListFiles(srv.id).catch(() => []);
            return files.map((f) => ({ ...f, serverId: srv.id, serverName: srv.name }));
          }),
        );
        setInstalledItems(lists.flat());
      } else if (inst) {
        const files = await api.storeListInstalled(inst.id, kindState).catch(() => []);
        setInstalledItems(files);
      } else {
        setInstalledItems([]);
      }
    } finally {
      setInstalledLoading(false);
    }
  }, [serverMode, chosenServers.map((s) => s.id).join(","), inst?.id, kindState]);

  useEffect(() => {
    void loadInstalled();
  }, [loadInstalled]);

  const load = useCallback(async () => {
    if (noContent) {
      setHits([]);
      setTotal(0);
      setSearching(false);
      return;
    }
    const reqId = ++searchReqId.current;
    setSearching(true);
    setError("");
    setNotice(null);
    try {
      const catDef = categories.find((c) => c.id === category);
      const effectiveSource: StoreSource =
        serverMode && primaryServer && (primaryServer.core === "paper" || primaryServer.core === "purpur")
          ? "modrinth"
          : source;
      const catValue = effectiveSource === "modrinth" ? (catDef?.modrinth ?? "") : String(catDef?.curseforge ?? 0);
      // Якщо вибрано «Будь-яка MC» (""), не нав'язуємо версію інстанції — показуємо популярні моди одразу
      const mc = serverMode
        ? mcVersion || primaryServer!.mc_version
        : mcVersion;
      const ld = serverMode
        ? primaryServer!.core
        : loader === "any"
          ? ""
          : loader;
      const res = await api.storeSearch(
        serverMode ? "mod" : kindState,
        effectiveSource,
        debouncedQuery,
        mc,
        ld,
        catValue,
        sort,
        pageSize,
        pageToOffset(page, pageSize),
        clientFilter,
        serverFilter,
      );
      if (reqId !== searchReqId.current) return;
      setHits(res.hits);
      setTotal(res.total);
    } catch (e) {
      if (reqId !== searchReqId.current) return;
      setHits([]);
      setTotal(0);
      setError(String(e));
    } finally {
      if (reqId === searchReqId.current) setSearching(false);
    }
  }, [noContent, serverMode, primaryServer, categories, category, source, debouncedQuery, page, pageSize, sort, mcVersion, loader, clientFilter, serverFilter, kindState]);

  useEffect(() => {
    if (viewMode === "catalog" && !modpackMode) void load();
  }, [load, viewMode, modpackMode]);

  const loadModpacks = useCallback(async () => {
    const reqId = ++mpReqId.current;
    setMpLoading(true);
    setMpNotice(null);
    try {
      const res = await api.catalogModpacks(source, mcVersion || inst?.mc_version || "", 0);
      if (reqId !== mpReqId.current) return;
      setMpHits(res);
    } catch (e) {
      if (reqId !== mpReqId.current) return;
      setMpHits([]);
      setMpNotice({ text: fmtError(e), error: true });
    } finally {
      if (reqId === mpReqId.current) setMpLoading(false);
    }
  }, [inst?.mc_version, mcVersion, source, fmtError]);

  useEffect(() => {
    if (modpackMode) void loadModpacks();
  }, [modpackMode, loadModpacks]);

  const install = async (h: ModHit) => {
    if (serverMode) {
      if (chosenServers.length === 0) {
        setNotice({ text: t("storeSelectServerFirst"), error: true });
        return;
      }
      setInstalling(h.id);
      setNotice(null);
      try {
        const okNames: string[] = [];
        const errs: string[] = [];
        for (const srv of chosenServers) {
          try {
            await api.serverInstallStoreItem(srv.id, h.source, h.id);
            okNames.push(srv.name);
          } catch (e) {
            errs.push(`${srv.name}: ${fmtError(e)}`);
          }
        }
        setNotice({
          text:
            (okNames.length ? t("storeInstalledOnServers", { title: h.title, servers: okNames.join(", ") }) : "") +
            (errs.length ? `${okNames.length ? " · " : ""}${t("storeErrorsInline", { errors: errs.join("; ") })}` : ""),
          error: errs.length > 0 && okNames.length === 0,
        });
        void loadInstalled();
      } finally {
        setInstalling("");
      }
      return;
    }
    if (!inst) {
      setNotice({ text: t("storeNeedInstance"), error: true });
      return;
    }
    if (kindState === "mod" && inst.loader === "vanilla") {
      setNotice({ text: t("storeVanillaCantInstall"), error: true });
      return;
    }
    setInstalling(h.id);
    setNotice(null);
    try {
      const files = await api.storeInstall(inst.id, kindState, h.source, h.id, inst.mc_version, inst.loader);
      setNotice({ text: t("storeInstalledOk", { files: files.join(", ") || h.title }), error: false });
      const entry = { hit: h, date: new Date().toLocaleString(locale) };
      const next = [entry, ...recentDownloads.filter((r) => !(r.hit.id === h.id && r.hit.source === h.source))].slice(0, RECENT_LIMIT);
      setRecentDownloads(next);
      saveRecentDownloads(next);
      void loadInstalled();
    } catch (e) {
      setNotice({ text: fmtError(e), error: true });
    } finally {
      setInstalling("");
    }
  };

  const toggleInstalledFile = async (item: ModFile & { serverId?: string }) => {
    const key = `${item.serverId ?? "inst"}:${item.name}`;
    setBusyFile(key);
    setNotice(null);
    try {
      if (item.serverId) {
        await api.serverToggleFile(item.serverId, item.name);
      } else if (inst) {
        await api.storeToggle(inst.id, kindState, item.name);
      }
      await loadInstalled();
    } catch (e) {
      setNotice({ text: fmtError(e), error: true });
    } finally {
      setBusyFile("");
    }
  };

  const removeInstalledFile = async (item: ModFile & { serverId?: string }) => {
    const key = `${item.serverId ?? "inst"}:${item.name}`;
    setBusyFile(key);
    setNotice(null);
    try {
      if (item.serverId) {
        await api.serverDeleteFile(item.serverId, item.name);
      } else if (inst) {
        await api.storeRemove(inst.id, kindState, item.name);
      }
      await loadInstalled();
    } catch (e) {
      setNotice({ text: fmtError(e), error: true });
    } finally {
      setBusyFile("");
    }
  };

  const installModpack = async (h: ModHit) => {
    setInstalling(h.id);
    setMpNotice(null);
    try {
      const mpLoader = detectModpackLoader(h, loader !== "any" ? loader : inst?.loader);
      const r = await api.installModpack(h.source, h.id, mcVersion || inst?.mc_version || "1.21.1", mpLoader, h.title);
      const fresh = await api.getConfig();
      useStore.setState({ config: fresh });
      setMpNotice({ text: t("storeModpackInstalled", { name: r.instance.name, count: r.installed }), error: r.failed.length > 0 });
      const entry = { hit: h, date: new Date().toLocaleString(locale) };
      const next = [entry, ...recentDownloads.filter((x) => !(x.hit.id === h.id && x.hit.source === h.source))].slice(0, RECENT_LIMIT);
      setRecentDownloads(next);
      saveRecentDownloads(next);
    } catch (e) {
      setMpNotice({ text: fmtError(e), error: true });
    } finally {
      setInstalling("");
    }
  };

  const installSelected = async () => {
    if (selected.size === 0) return;
    if (!serverMode && !inst) return;
    if (serverMode && chosenServers.length === 0) return;
    setInstalling("batch");
    setNotice(null);
    const chosen = hits.filter((h) => selected.has(`${h.source}-${h.id}`));
    let ok = 0;
    const errs: string[] = [];
    for (const h of chosen) {
      try {
        if (serverMode) {
          for (const srv of chosenServers) {
            await api.serverInstallStoreItem(srv.id, h.source, h.id);
          }
        } else {
          await api.storeInstall(inst!.id, kindState, h.source, h.id, inst!.mc_version, inst!.loader);
        }
        ok++;
      } catch (e) {
        errs.push(`${h.title}: ${fmtError(e)}`);
      }
    }
    setNotice({ text: t("storeBatchDone", { ok, total: chosen.length }) + (errs.length ? ` · ${t("storeErrorsLower", { errors: errs.join("; ") })}` : ""), error: errs.length > 0 });
    setSelected(new Set());
    setInstalling("");
    void loadInstalled();
  };

  const toggleSelect = (key: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  // drag selection
  const onListMouseDown = (e: React.MouseEvent) => {
    if (!e.ctrlKey && !e.metaKey) return;
    if (!listRef.current) return;
    e.preventDefault();
    const rect = listRef.current.getBoundingClientRect();
    dragStart.current = { x: e.clientX, y: e.clientY };
    setDragRect({ left: e.clientX - rect.left, top: e.clientY - rect.top, width: 0, height: 0 });
    setDragging(true);
  };

  useEffect(() => {
    if (!dragging) return;
    const baseSelection = new Set(selectedRef.current);
    let rafId = 0;
    const onMove = (e: MouseEvent) => {
      if (!dragStart.current || !listRef.current) return;
      const clientX = e.clientX;
      const clientY = e.clientY;
      if (rafId) cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => {
        if (!dragStart.current || !listRef.current) return;
        const rect = listRef.current.getBoundingClientRect();
        const x0 = Math.min(dragStart.current.x, clientX);
        const y0 = Math.min(dragStart.current.y, clientY);
        const x1 = Math.max(dragStart.current.x, clientX);
        const y1 = Math.max(dragStart.current.y, clientY);
        setDragRect({ left: x0 - rect.left, top: y0 - rect.top, width: x1 - x0, height: y1 - y0 });
        const vr = { left: x0, top: y0, right: x1, bottom: y1 };
        const els = listRef.current.querySelectorAll<HTMLElement>("[data-hit-key]");
        const next = new Set(baseSelection);
        els.forEach((el) => {
          const key = el.dataset.hitKey!;
          const er = el.getBoundingClientRect();
          const intersect = !(er.right < vr.left || er.left > vr.right || er.bottom < vr.top || er.top > vr.bottom);
          if (intersect) next.add(key);
        });
        setSelected((prev) => {
          if (prev.size === next.size && [...next].every((k) => prev.has(k))) return prev;
          return next;
        });
      });
    };
    const onUp = () => {
      if (rafId) cancelAnimationFrame(rafId);
      setDragging(false);
      setDragRect(null);
      dragStart.current = null;
    };
    document.addEventListener("mousemove", onMove);
    document.addEventListener("mouseup", onUp);
    return () => {
      if (rafId) cancelAnimationFrame(rafId);
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("mouseup", onUp);
    };
  }, [dragging]);

  const resetFilters = () => {
    setQuery("");
    setCategory("all");
    setSort("relevance");
    setPage(1);
    setPageSize(DEFAULT_PAGE_SIZE);
    setMcVersion("");
    setLoader("any");
    setClientFilter("any");
    setServerFilter("any");
    setSelected(new Set());
  };

  const clearRecent = () => {
    setRecent([]);
    saveRecent([]);
    setRecentDownloads([]);
    saveRecentDownloads([]);
  };

  const totalPagesCount = totalPages(total, pageSize);

  const catList = categories;

  return (
    <div ref={topRef} className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-2">
        <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5">
          {(["modrinth", "curseforge"] as const).map((s) => (
            <button
              key={s}
              onClick={() => { setSource(s); setPage(1); }}
              className={`rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                source === s ? "border border-accent/50 bg-accent/15 text-white" : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {SOURCE_LABEL[s]}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap rounded-lg border border-white/10 bg-white/5 p-0.5">
          {(["mod", "resourcepack", "shader"] as const).map((k) => (
            <button
              key={k}
              onClick={() => { setServerMode(false); setModpackMode(false); setKindState(k); setCategory("all"); setPage(1); }}
              className={`rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                !serverMode && !modpackMode && kindState === k ? "border border-accent/50 bg-accent/15 text-white" : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {k === "mod" ? t("storeMods") : k === "resourcepack" ? t("storeResources") : t("storeShaders")}
            </button>
          ))}
          <button
            onClick={() => { setServerMode(false); setModpackMode(true); setPage(1); }}
            className={`rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
              !serverMode && modpackMode ? "border border-accent/50 bg-accent/15 text-white" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            {t("storeModpacks")}
          </button>
          <button
            onClick={() => { setServerMode(true); setModpackMode(false); setKindState("mod"); setPage(1); }}
            className={`flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
              serverMode ? "border border-accent/50 bg-accent/15 text-white" : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <Server size={13} />
            {t("storeServerMods")}
          </button>
        </div>
        <div className="flex items-center gap-2">
          <select className="field text-xs" value={mcVersion} onChange={(e) => { setMcVersion(e.target.value); setPage(1); }}>
            <option value="">{serverMode && primaryServer ? t("storeServerMc", { mc: primaryServer.mc_version }) : t("storeAnyMc")}</option>
            {!serverMode && inst && <option value={inst.mc_version}>{inst.mc_version}</option>}
            {serverMode && primaryServer && <option value={primaryServer.mc_version}>{primaryServer.mc_version}</option>}
          </select>
          {!serverMode && (
            <select className="field text-xs" value={loader} onChange={(e) => { setLoader(e.target.value); setPage(1); }} disabled={isShaderOrPack}>
              <option value="any">{t("storeAnyLoader")}</option>
              <option value="fabric">Fabric</option>
              <option value="forge">Forge</option>
              <option value="neoforge">NeoForge</option>
              <option value="quilt">Quilt</option>
            </select>
          )}
        </div>
      </div>

      {isVanillaModInstance && (
        <div className="rounded-xl border border-amber-400/25 bg-amber-400/10 px-3.5 py-2 text-xs text-amber-200">
          {t("storeVanillaBrowseHint")}
        </div>
      )}

      {serverMode && (
        <div className="flex flex-col gap-2 rounded-xl border border-accent/30 bg-accent/5 p-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="flex items-center gap-2 text-xs font-medium text-zinc-200">
              <Server size={14} className="text-accent" />
              {t("storeServerHintTitle")}
            </span>
            {primaryServer && primaryServer.core !== "vanilla" && (
              <span className="text-[11px] text-muted">
                {t("storeServerSearchFor", {
                  core: primaryServer.core.toUpperCase(),
                  mc: primaryServer.mc_version,
                  dir: primaryServer.core === "paper" || primaryServer.core === "purpur" ? "plugins/" : "mods/",
                })}
              </span>
            )}
          </div>
          {servers.length === 0 ? (
            <p className="text-xs text-amber-300">
              {t("storeNoServers")}
            </p>
          ) : (
            <div className="flex flex-wrap gap-2">
              {servers.map((srv) => {
                const checked = selectedServers.includes(srv.id);
                const isVanilla = srv.core === "vanilla";
                return (
                  <button
                    key={srv.id}
                    type="button"
                    onClick={() =>
                      setSelectedServers((prev) =>
                        prev.includes(srv.id) ? prev.filter((x) => x !== srv.id) : [...prev, srv.id],
                      )
                    }
                    className={`flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-xs transition-colors ${
                      checked
                        ? "border-accent/60 bg-accent/20 text-white"
                        : "border-white/10 bg-white/[0.03] text-zinc-300 hover:bg-white/10"
                    }`}
                  >
                    <input
                      type="checkbox"
                      readOnly
                      checked={checked}
                      className="pointer-events-none h-3.5 w-3.5"
                    />
                    <span className="font-medium">{srv.name}</span>
                    <span className="rounded bg-white/10 px-1.5 py-0.5 text-[10px] uppercase">{srv.core}</span>
                    <span className="text-[10px] text-muted">{srv.mc_version}</span>
                    {isVanilla && <span className="text-[10px] text-amber-300">{t("storeNoModsBadge")}</span>}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5">
          <button onClick={() => { setModpackMode(false); setViewMode("catalog"); }} className={`rounded-md px-3 py-1.5 text-xs font-medium ${!modpackMode && viewMode === "catalog" ? "bg-accent/15 text-white" : "text-zinc-400 hover:text-zinc-200"}`}>{t("storeTabCatalog")}</button>
          <button
            onClick={() => { setModpackMode(false); setViewMode("installed"); void loadInstalled(); }}
            className={`flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium ${!modpackMode && viewMode === "installed" ? "bg-accent/15 text-white" : "text-zinc-400 hover:text-zinc-200"}`}
          >
            <PackageCheck size={13} />
            {t("storeTabInstalled")}
            <span className="rounded-full bg-white/10 px-1.5 text-[10px] tabular-nums">{installedItems.length}</span>
          </button>
          <button onClick={() => { setModpackMode(false); setViewMode("recent"); }} className={`rounded-md px-3 py-1.5 text-xs font-medium ${!modpackMode && viewMode === "recent" ? "bg-accent/15 text-white" : "text-zinc-400 hover:text-zinc-200"}`}>{t("storeTabRecent")}</button>
        </div>
        <div className="relative flex-1">
          <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-muted" />
          <input
            className="field w-full pl-9 pr-9 text-xs"
            placeholder={viewMode === "installed" ? t("storeFilterInstalled") : t("search")}
            value={viewMode === "recent" ? recentQuery : viewMode === "installed" ? installedQuery : query}
            onChange={(e) =>
              viewMode === "recent"
                ? setRecentQuery(e.target.value)
                : viewMode === "installed"
                  ? setInstalledQuery(e.target.value)
                  : setQuery(e.target.value)
            }
          />
          {(viewMode === "recent" ? recentQuery : viewMode === "installed" ? installedQuery : query) && (
            <button
              className="absolute right-2 top-1/2 -translate-y-1/2 text-muted hover:text-zinc-200"
              onClick={() =>
                viewMode === "recent"
                  ? setRecentQuery("")
                  : viewMode === "installed"
                    ? setInstalledQuery("")
                    : setQuery("")
              }
            >
              <X size={14} />
            </button>
          )}
        </div>
      </div>

      <div className="flex gap-4">
        <aside className="w-60 shrink-0 self-start rounded-2xl border border-white/[0.05] bg-surface p-4 h-fit">
          <div className="mb-3 flex items-center justify-between">
            <h3 className="text-sm font-semibold">{t("storeFilters")}</h3>
            <button className="text-xs text-muted hover:text-zinc-200" onClick={resetFilters}>{t("storeResetFilters")}</button>
          </div>
          <label className="mb-3 flex flex-col gap-1 text-xs text-muted">
            {t("storeSort")}
            <select className="field text-xs" value={sort} onChange={(e) => { setSort(e.target.value as SortValue); setPage(1); }}>
              {SORT_OPTIONS.map((o) => <option key={o.id} value={o.id}>{lang === "en" ? o.labelEn : o.label}</option>)}
            </select>
          </label>
          <div className="mb-3">
            <p className="mb-1 text-xs text-muted">{t("storeClientSide")}</p>
            <div className="flex flex-wrap gap-1">
              {["any", "required", "optional", "unsupported"].map((v) => (
                <button key={v} onClick={() => { setClientFilter(v === "any" ? "any" : v); setPage(1); }}
                  className={`rounded-full px-2 py-0.5 text-[10px] ${clientFilter === (v === "any" ? "any" : v) ? "bg-accent/20 text-accent" : "bg-white/5 text-zinc-400"}`}>
                  {v === "any" ? t("storeSideAny") : v === "required" ? t("storeSideRequired") : v === "optional" ? t("storeSideOptional") : t("storeSideUnsupported")}
                </button>
              ))}
            </div>
          </div>
          <div className="mb-3">
            <p className="mb-1 text-xs text-muted">{t("storeServerSide")}</p>
            <div className="flex flex-wrap gap-1">
              {["any", "required", "optional", "unsupported"].map((v) => (
                <button key={v} onClick={() => { setServerFilter(v === "any" ? "any" : v); setPage(1); }}
                  className={`rounded-full px-2 py-0.5 text-[10px] ${serverFilter === (v === "any" ? "any" : v) ? "bg-accent/20 text-accent" : "bg-white/5 text-zinc-400"}`}>
                  {v === "any" ? t("storeSideAny") : v === "required" ? t("storeSideRequired") : v === "optional" ? t("storeSideOptional") : t("storeSideUnsupported")}
                </button>
              ))}
            </div>
          </div>
          <div>
            <p className="mb-1 text-xs text-muted">{t("storeCategories")}</p>
            <div className="flex max-h-64 flex-col gap-1 overflow-y-auto pr-1">
              {catList.map((c) => (
                <button
                  key={c.id}
                  onClick={() => { setCategory(c.id === category ? "all" : c.id); setPage(1); }}
                  className={`rounded-lg px-2 py-1 text-left text-xs transition-colors ${category === c.id ? "bg-accent/15 text-white" : "text-zinc-400 hover:bg-white/5"}`}
                >
                  {lang === "en" ? c.labelEn : c.label}
                </button>
              ))}
            </div>
          </div>
          {viewMode === "recent" && (
            <button className="mt-3 w-full rounded-lg border border-white/10 bg-white/5 px-3 py-1.5 text-xs hover:bg-white/10" onClick={clearRecent}>
              {t("storeClearHistory")}
            </button>
          )}
        </aside>

        <div className="min-w-0 flex-1">
          <p className="mb-2 text-[11px] text-muted">{t("storeMultiSelectHint")}</p>

          {modpackMode ? (
            <div className="flex flex-col gap-2">
              {mpLoading && <div className="flex items-center gap-2 text-sm text-muted"><Loader2 size={16} className="animate-spin" /> {t("loading")}</div>}
              {mpNotice && <p className={`text-sm ${mpNotice.error ? "text-red-400" : "text-emerald-400"}`}>{mpNotice.text}</p>}
              {mpHits.map((h) => (
                <div key={`${h.source}-${h.id}`} className="flex items-center gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-2.5">
                  {h.icon_url ? <img src={h.icon_url} alt="" loading="lazy" decoding="async" className="h-10 w-10 shrink-0 rounded-lg bg-white/5 object-cover" /> : <div className="h-10 w-10 shrink-0 rounded-lg bg-white/5" />}
                  <div className="min-w-0 flex-1">
                    <span className="truncate text-sm font-medium text-zinc-200">{h.title}</span>
                    <p className="truncate text-xs text-zinc-400">{h.description}</p>
                  </div>
                  <span className="shrink-0 text-xs tabular-nums text-muted">{fmtCount(h.downloads)}</span>
                  <button className="btn shrink-0" disabled={installing !== ""} onClick={() => void installModpack(h)}>
                    {installing === h.id ? <Loader2 size={15} className="animate-spin" /> : <Download size={15} />}
                    {t("install")}
                  </button>
                </div>
              ))}
              {!mpLoading && mpHits.length === 0 && <p className="text-sm text-muted">{t("storeNothingFound")}</p>}
            </div>
          ) : viewMode === "installed" ? (
            <div className="flex flex-col gap-2">
              {notice && (
                <p className={`mb-1 text-xs ${notice.error ? "text-red-400" : "text-emerald-400"}`}>{notice.text}</p>
              )}
              {installedLoading && (
                <div className="flex items-center gap-2 text-sm text-muted">
                  <Loader2 size={15} className="animate-spin" /> {t("loading")}
                </div>
              )}
              {!installedLoading && installedItems.length === 0 && (
                <p className="py-4 text-sm text-muted">
                  {serverMode
                    ? t("storeInstalledEmptyServer")
                    : t("storeInstalledEmptyInstance")}
                </p>
              )}
              {installedItems
                .filter((item) => !installedQuery || item.name.toLowerCase().includes(installedQuery.toLowerCase()))
                .map((item) => {
                  const key = `${item.serverId ?? "inst"}:${item.name}`;
                  const busy = busyFile === key;
                  const displayName = item.name.replace(/\.disabled$/i, "");
                  const sizeStr =
                    item.size >= 1048576
                      ? `${(item.size / 1048576).toFixed(1)} ${t("unitMb")}`
                      : `${Math.max(1, Math.round(item.size / 1024))} ${t("unitKb")}`;
                  return (
                    <div
                      key={key}
                      className={`flex items-center gap-3 rounded-xl border p-2.5 transition-colors ${
                        item.enabled
                          ? "border-white/10 bg-white/[0.03]"
                          : "border-white/5 bg-white/[0.01] opacity-65"
                      }`}
                    >
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void toggleInstalledFile(item)}
                        title={item.enabled ? t("storeToggleDisable") : t("storeToggleEnable")}
                        aria-label={item.enabled ? t("storeDisableItemAria", { name: displayName }) : t("storeEnableItemAria", { name: displayName })}
                        className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border transition-all ${
                          item.enabled
                            ? "border-emerald-400/40 bg-emerald-400/15 text-emerald-300 hover:bg-emerald-400/25"
                            : "border-white/10 bg-white/5 text-zinc-500 hover:bg-white/10 hover:text-zinc-300"
                        }`}
                      >
                        <ChevronRight
                          size={15}
                          className={`transition-transform ${item.enabled ? "rotate-90" : "rotate-0"}`}
                        />
                      </button>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className={`truncate text-sm font-medium ${item.enabled ? "text-zinc-200" : "text-zinc-400 line-through"}`}>
                            {displayName}
                          </span>
                          {item.serverName && (
                            <span className="shrink-0 rounded-full bg-accent/15 px-2 py-0.5 text-[10px] font-medium text-accent">
                              {item.serverName}
                            </span>
                          )}
                          {!item.enabled && (
                            <span className="shrink-0 rounded-full bg-white/10 px-1.5 py-0.5 text-[10px] text-zinc-400">
                              {t("disabled")}
                            </span>
                          )}
                        </div>
                        <span className="text-[11px] text-muted">{sizeStr}</span>
                      </div>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void removeInstalledFile(item)}
                        title={t("storeDeleteOneClick")}
                        aria-label={t("storeDeleteItemAria", { name: displayName })}
                        className="btn shrink-0 !border-red-500/20 !bg-red-500/10 !px-2.5 !py-1.5 text-xs !text-red-300 hover:!bg-red-500/20"
                      >
                        {busy ? <Loader2 size={14} className="animate-spin" /> : <Trash2 size={14} />}
                        {t("delete")}
                      </button>
                    </div>
                  );
                })}
            </div>
          ) : viewMode === "recent" ? (
            <div className="flex flex-col gap-2">
              {recentDownloads.length === 0 && <p className="text-sm text-muted">{t("storeRecentEmpty")}</p>}
              {recentDownloads
                .filter((e) => !recentQuery || e.hit.title.toLowerCase().includes(recentQuery.toLowerCase()))
                .map((e) => (
                <div key={`${e.hit.source}-${e.hit.id}`} className="flex items-center gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-2.5">
                  {e.hit.icon_url ? <img src={e.hit.icon_url} alt="" loading="lazy" decoding="async" className="h-10 w-10 shrink-0 rounded-lg bg-white/5 object-cover" /> : <div className="h-10 w-10 shrink-0 rounded-lg bg-white/5" />}
                  <div className="min-w-0 flex-1">
                    <span className="truncate text-sm font-medium text-zinc-200">{e.hit.title}</span>
                    <p className="truncate text-xs text-zinc-400">{e.hit.description}</p>
                    <p className="text-[10px] text-muted">{t("storeDownloadedAt", { date: e.date })}</p>
                  </div>
                  <span className="shrink-0 text-xs tabular-nums text-muted">{fmtCount(e.hit.downloads)}</span>
                  <button className="btn shrink-0" disabled={installing !== ""} onClick={() => void install(e.hit)}>
                    {installing === e.hit.id ? <Loader2 size={15} className="animate-spin" /> : <Download size={15} />}
                    {t("download")}
                  </button>
                </div>
              ))}
            </div>
          ) : (
            <>
              {notice && (
                <p className={`mb-2 text-xs ${notice.error ? "text-red-400" : "text-emerald-400"}`}>
                  {notice.text}
                </p>
              )}
              {searching && (
                <div className="flex flex-col gap-2">
                  {Array.from({ length: 5 }).map((_, i) => (
                    <div key={i} className="flex items-center gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-2.5 animate-pulse">
                      <div className="h-10 w-10 shrink-0 rounded-lg bg-white/10" />
                      <div className="flex-1 space-y-2">
                        <div className="h-3 w-1/3 rounded bg-white/10" />
                        <div className="h-2 w-2/3 rounded bg-white/10" />
                      </div>
                    </div>
                  ))}
                </div>
              )}
              {!searching && error && (
                <div className="flex flex-col items-center gap-3 rounded-2xl border border-red-500/20 bg-red-500/5 px-6 py-8 text-center">
                  <p className="text-sm text-red-400">{fmtError(error)}</p>
                  <div className="flex flex-wrap items-center justify-center gap-2">
                    <button className="btn-accent" onClick={() => void load()}>{t("retry")}</button>
                    {source === "curseforge" && (
                      <button
                        className="btn"
                        onClick={() => { setSource("modrinth"); setError(""); setPage(1); }}
                      >
                        {t("storeSwitchToModrinth")}
                      </button>
                    )}
                  </div>
                </div>
              )}
              {!searching && !error && (
                <div className="relative">
                  <ul
                    ref={listRef}
                    className={`flex flex-col gap-2`}
                    onMouseDown={onListMouseDown}
                    style={{ userSelect: dragging ? "none" : "auto" }}
                  >
                    {hits.map((h) => {
                      const key = `${h.source}-${h.id}`;
                      const isSel = selected.has(key);
                      return (
                        <li
                          key={key}
                          data-hit-key={key}
                          onClick={(e) => {
                            if (e.ctrlKey || e.metaKey) { toggleSelect(key); return; }
                            openDetail(h);
                          }}
                          className={`flex items-center gap-3 rounded-xl border p-2.5 transition-colors cursor-pointer ${
                            isSel ? "border-accent/50 bg-accent/10" : "border-white/10 bg-white/[0.03] hover:bg-white/5"
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={isSel}
                            onChange={() => toggleSelect(key)}
                            onClick={(e) => e.stopPropagation()}
                            className="h-4 w-4 shrink-0"
                          />
                          {h.icon_url ? <img src={h.icon_url} alt="" loading="lazy" decoding="async" className="h-10 w-10 shrink-0 rounded-lg bg-white/5 object-cover" /> : <div className="h-10 w-10 shrink-0 rounded-lg bg-white/5" />}
                          <div className="min-w-0 flex-1">
                            <div className="flex items-baseline gap-2">
                              <span className="truncate text-sm font-medium text-zinc-200 hover:text-accent">{h.title}</span>
                              <span className={`shrink-0 rounded-full px-1.5 py-0.5 text-[9px] font-bold uppercase tracking-wide ${h.source === "curseforge" ? "bg-orange-400/15 text-orange-300" : "bg-emerald-400/15 text-emerald-300"}`}>
                                {h.source === "curseforge" ? "CF" : "MR"}
                              </span>
                              <span className="shrink-0 text-xs text-muted">{t("storeByAuthor", { author: h.author })}</span>
                            </div>
                            <p className="truncate text-xs text-zinc-400">{h.description}</p>
                          </div>
                          <span className="shrink-0 text-xs tabular-nums text-muted">{fmtCount(h.downloads)}</span>
                          <button className="btn shrink-0" disabled={installing !== ""} onClick={(e) => { e.stopPropagation(); void install(h); }}>
                            {installing === h.id ? <Loader2 size={15} className="animate-spin" /> : <Download size={15} />}
                            {t("install")}
                          </button>
                        </li>
                      );
                    })}
                    {!searching && hits.length === 0 && !notice && (
                      <li className="flex flex-col items-center gap-3 rounded-2xl border border-white/10 bg-white/[0.02] px-6 py-8 text-center">
                        <p className="text-sm text-muted">{t("storeEmptyHint")}</p>
                        <button className="btn" onClick={resetFilters}>{t("storeResetFilters")}</button>
                      </li>
                    )}
                  </ul>
                  {dragRect && (
                    <div
                      className="pointer-events-none absolute border-2 border-accent bg-accent/15 rounded-lg"
                      style={{ left: dragRect.left, top: dragRect.top, width: dragRect.width, height: dragRect.height }}
                    />
                  )}
                </div>
              )}
            </>
          )}

          {viewMode === "catalog" && !modpackMode && !searching && hits.length > 0 && (
            <div className="mt-4 flex items-center justify-center gap-3 border-t border-white/10 pt-3">
              <button className="btn !px-3 !py-1 text-xs" disabled={page <= 1} onClick={() => setPage((p) => Math.max(1, p - 1))}>{t("back")}</button>
              <span className="flex items-center gap-2 text-xs text-muted">
                {t("storePageLabel")}
                <input
                  type="number"
                  min={1}
                  max={totalPagesCount}
                  value={page}
                  onChange={(e) => {
                    const v = parseInt(e.target.value, 10);
                    if (!isNaN(v)) setPage(Math.min(Math.max(1, v), totalPagesCount));
                  }}
                  onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); }}
                  className="field w-14 text-center text-xs"
                />
                {t("storePageOf", { total: totalPagesCount })}
              </span>
              <button className="btn !px-3 !py-1 text-xs" disabled={page >= totalPagesCount} onClick={() => setPage((p) => Math.min(totalPagesCount, p + 1))}>{t("next")}</button>
            </div>
          )}
        </div>
      </div>

      {selected.size > 0 && (
        <div className="fixed bottom-24 left-1/2 z-40 -translate-x-1/2 flex items-center gap-3 rounded-full border border-white/10 bg-surface/90 px-4 py-2 shadow-glow backdrop-blur-xl">
          <span className="text-xs font-medium">{t("storeSelectedCount", { count: selected.size })}</span>
          <button className="btn-accent !px-3 !py-1 text-xs" disabled={installing !== ""} onClick={() => void installSelected()}>
            {installing === "batch" ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
            {t("storeDownloadBatch")}
          </button>
          <button className="btn !px-3 !py-1 text-xs" onClick={() => setSelected(new Set())}>{t("storeClearSelection")}</button>
        </div>
      )}

      {detailHit && (
        <Suspense fallback={null}>
          <ProjectDetailModal
            hit={detailHit}
            kind={kindState}
            source={detailHit.source}
            serverMode={serverMode}
            chosenServers={chosenServers}
            onClose={() => setDetailHit(null)}
            onInstalled={() => { void loadInstalled(); }}
          />
        </Suspense>
      )}
    </div>
  );
}
