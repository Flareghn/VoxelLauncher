import { useCallback, useEffect, useRef, useState } from "react";
import { Download, Loader2, Search } from "lucide-react";
import { useT } from "../i18n";
import { api, type ModHit } from "../lib/api";
import { MODPACK_CATEGORIES, MODPACK_SORT_OPTIONS, SORT_OPTIONS, type ModpackSortValue, type StoreCategory } from "../lib/store-catalog";
import { useStore } from "../store";
import { StoreErrorCard } from "../components/StoreErrorCard";

const fmtCount = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${Math.round(n / 1e3)}K` : String(n));
const MODPACK_PAGE_SIZE = 36;

type Source = "modrinth" | "curseforge";

export function CatalogView() {
  const { t, lang, fmtError } = useT();
  const { config, downloads, activeModpackId, enqueueModpackInstall } = useStore();
  const [source, setSource] = useState<Source>("modrinth");
  const [query, setQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [category, setCategory] = useState("all");
  const [sort, setSort] = useState<ModpackSortValue>("downloads");
  const [mcFilter, setMcFilter] = useState("");
  const [cfCats, setCfCats] = useState<{ id: number; name: string }[]>([]);
  const [cfCatsLoaded, setCfCatsLoaded] = useState(false);
  const [hits, setHits] = useState<ModHit[]>([]);
  const [total, setTotal] = useState(0);
  const [offset, setOffset] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [loaderFilter, setLoaderFilter] = useState("fabric");
  const mountedRef = useRef(true);
  const reqIdRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const activeMc = config?.instances.find((i) => i.id === config.active_instance)?.mc_version ?? "1.21.1";
  const mcVersion = mcFilter || activeMc;

  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedQuery(query), 300);
    return () => window.clearTimeout(timer);
  }, [query]);

  useEffect(() => {
    if (source !== "curseforge" || cfCatsLoaded) return;
    let cancelled = false;
    api
      .curseforgeCategories(4471)
      .then((list) => {
        if (cancelled) return;
        setCfCats(list);
        setCfCatsLoaded(true);
      })
      .catch(() => {
        if (cancelled) return;
        setCfCats([]);
      });
    return () => {
      cancelled = true;
    };
  }, [source, cfCatsLoaded]);

  const categories: StoreCategory[] =
    source === "curseforge"
      ? [
          { id: "all", label: "Усі", labelEn: "All", modrinth: null, curseforge: 0 },
          ...cfCats.map((c) => ({ id: String(c.id), label: c.name, labelEn: c.name, modrinth: null, curseforge: c.id })),
        ]
      : MODPACK_CATEGORIES;

  const load = useCallback(async (append = false, nextOffset = 0) => {
    const reqId = ++reqIdRef.current;
    if (append) {
      setLoadingMore(true);
    } else {
      setLoading(true);
      setHits([]);
      setTotal(0);
      setOffset(0);
      setHasMore(false);
    }
    setNotice(null);
    try {
      const catParam =
        category === "all"
          ? ""
          : source === "curseforge"
            ? (/^\d+$/.test(category) ? category : "")
            : category;
      const res = await api.catalogModpacksPage(
        source,
        mcFilter,
        MODPACK_PAGE_SIZE,
        nextOffset,
        debouncedQuery,
        catParam,
        source === "curseforge" && sort === "follows" ? "downloads" : sort,
      );
      if (reqId !== reqIdRef.current) return;
      const incoming = res.hits;
      const totalCount = res.total;
      setTotal(totalCount);
      setOffset(nextOffset + incoming.length);
      if (append) {
        setHits((prev) => {
          const seen = new Set(prev.map((item) => `${item.source}-${item.id}`));
          const merged = [...prev];
          for (const h of incoming) {
            const key = `${h.source}-${h.id}`;
            if (!seen.has(key)) {
              seen.add(key);
              merged.push(h);
            }
          }
          return merged;
        });
      } else {
        setHits(incoming);
      }
      const reachedEnd = incoming.length < MODPACK_PAGE_SIZE || (totalCount > 0 && nextOffset + incoming.length >= totalCount);
      setHasMore(!reachedEnd);
    } catch (e) {
      if (reqId !== reqIdRef.current) return;
      if (!append) {
        setHits([]);
        setTotal(0);
        setHasMore(false);
      }
      setNotice({ text: fmtError(e), error: true });
    } finally {
      if (reqId === reqIdRef.current) {
        setLoading(false);
        setLoadingMore(false);
      }
    }
  }, [source, mcFilter, debouncedQuery, category, sort, fmtError]);

  useEffect(() => {
    void load(false, 0);
  }, [load]);

  const resetFilters = () => {
    setQuery("");
    setDebouncedQuery("");
    setCategory("all");
    setSort("downloads");
    setMcFilter("");
  };

  const install = async (hit: ModHit) => {
    setNotice(null);
    try {
      const r = await enqueueModpackInstall(hit, mcVersion, loaderFilter);
      const name = r.instance.name;
      const failed = r.failed.length ? t("catalogFailedSuffix", { count: r.failed.length }) : "";
      if (mountedRef.current) {
        setNotice({ text: t("catalogInstalledNotice", { name, count: r.installed, failed }), error: r.failed.length > 0 });
      }
    } catch (e) {
      if (mountedRef.current) setNotice({ text: fmtError(e), error: true });
    }
  };

  const filtered = hits;

  return (
    <div className="flex flex-col gap-4">
      <section className="card p-4">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="font-display text-base font-semibold">{t("catalogTitle")}</h2>
          <span className="text-xs text-muted">{t("catalogSub", { mc: mcFilter || t("storeAnyMc") })}</span>
          <div className="ml-auto flex gap-1.5">
            {(["modrinth", "curseforge"] as const).map((s) => (
              <button
                key={s}
                onClick={() => {
                  setSource(s);
                  setCategory("all");
                  if (s === "curseforge" && sort === "follows") setSort("downloads");
                }}
                className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors ${
                  source === s ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
                }`}
              >
                {s === "modrinth" ? "Modrinth" : "CurseForge"}
              </button>
            ))}
          </div>
        </div>

        <div className="mt-3 flex flex-wrap gap-2">
          <div className="flex min-w-[220px] flex-1 gap-2">
            <input
              className="field"
              placeholder={t("catalogSearchPlaceholder")}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <button className="btn shrink-0" onClick={() => void load(false, 0)} title={t("refresh")}>
              {loading ? <Loader2 size={16} className="animate-spin" /> : <Search size={16} />}
            </button>
          </div>
          <select className="field w-40" value={sort} onChange={(e) => setSort(e.target.value as ModpackSortValue)} title={t("storeSort")}>
            {(source === "modrinth" ? MODPACK_SORT_OPTIONS : SORT_OPTIONS).map((o) => (
              <option key={o.id} value={o.id}>{lang === "en" ? o.labelEn : o.label}</option>
            ))}
          </select>
          <select className="field w-36" value={mcFilter} onChange={(e) => setMcFilter(e.target.value)} title={t("storeAnyMc")}>
            <option value="">{t("storeAnyMc")}</option>
            <option value={activeMc}>{activeMc}</option>
          </select>
          <select className="field w-40" value={loaderFilter} onChange={(e) => setLoaderFilter(e.target.value)} title={t("catalogLoaderTitle")}>
            <option value="fabric">Fabric</option>
            <option value="forge">Forge</option>
            <option value="neoforge">NeoForge</option>
            <option value="quilt">Quilt</option>
          </select>
        </div>

        <div className="mt-3 flex flex-wrap gap-1.5">
          {categories.map((c) => (
            <button
              key={c.id}
              type="button"
              onClick={() => setCategory(c.id === category ? "all" : c.id)}
              className={`rounded-lg border px-2.5 py-1 text-xs transition-colors ${
                category === c.id ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
              }`}
            >
              {lang === "en" ? c.labelEn : c.label}
            </button>
          ))}
        </div>

        {notice &&
          (notice.error ? (
            <StoreErrorCard
              className="mt-3"
              message={notice.text}
              source={source}
              onRetry={() => void load(false, 0)}
              onSwitchToModrinth={() => {
                setSource("modrinth");
                setCategory("all");
                setNotice(null);
              }}
            />
          ) : (
            <p className="mt-3 text-sm text-emerald-400">{notice.text}</p>
          ))}

        {loading ? (
          <div className="mt-4 flex items-center gap-2 text-sm text-muted">
            <Loader2 size={16} className="animate-spin" />
            {t("catalogLoading")}
          </div>
        ) : (
          <ul className="mt-4 grid grid-cols-2 gap-2.5">
            {filtered.map((h) => {
              const task = downloads[h.id];
              const isInstalling = task?.status === "downloading" || task?.status === "queued";
              const prog = isInstalling ? task : null;
              const pct = prog ? prog.percent : 0;
              return (
              <li key={`${h.source}-${h.id}`} className="flex items-start gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-3">
                {h.icon_url ? (
                  <img src={h.icon_url} alt="" loading="lazy" decoding="async" className="h-12 w-12 shrink-0 rounded-lg bg-white/5 object-cover" />
                ) : (
                  <div className="h-12 w-12 shrink-0 rounded-lg bg-white/5" />
                )}
                <div className="min-w-0 flex-1">
                  <div className="flex items-baseline gap-2">
                    <span className="truncate text-sm font-semibold">{h.title}</span>
                  </div>
                  <div className="text-[11px] text-muted">
                    {t("storeByAuthor", { author: h.author || t("unknown") })} · {t("storeDetailDownloads", { count: fmtCount(h.downloads) })}
                  </div>
                  <p className="mt-0.5 line-clamp-2 text-xs text-zinc-400">{h.description}</p>
                  {prog && (
                    <div className="mt-2 flex items-center gap-2">
                      <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-white/10">
                        <div
                          className="h-full rounded-full bg-accent transition-[width] duration-150"
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                      <span className="shrink-0 text-[10px] tabular-nums text-zinc-300">{pct}%</span>
                      {prog.unit === "files" && prog.total && prog.total > 0 && (
                        <span className="shrink-0 text-[10px] tabular-nums text-muted">
                          {prog.current ?? 0} / {prog.total}
                        </span>
                      )}
                    </div>
                  )}
                </div>
                <button className="btn-accent shrink-0 !px-2.5 !py-1.5 tabular-nums" disabled={activeModpackId !== "" || isInstalling} onClick={() => void install(h)}>
                  {isInstalling ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
                  {isInstalling ? `${pct}%` : t("install")}
                </button>
              </li>
              );
            })}
            {!loading && filtered.length === 0 && !notice && (
              <li className="col-span-2 flex flex-col items-center gap-3 rounded-2xl border border-white/10 bg-white/[0.02] px-6 py-8 text-center">
                <p className="text-sm text-muted">{t("catalogEmpty")}</p>
                <button type="button" className="btn" onClick={resetFilters}>{t("storeResetFilters")}</button>
              </li>
            )}
          </ul>
        )}
        {!loading && hasMore && (
          <div className="mt-4 flex items-center justify-center">
            <button
              type="button"
              className="btn px-4 py-2 text-xs"
              disabled={loadingMore || loading}
              onClick={() => void load(true, offset)}
            >
              {loadingMore && <Loader2 size={14} className="animate-spin" />}
              {lang === "en" ? "Load more" : "Завантажити ще"}
              {total > 0 && (
                <span className="tabular-nums text-muted">
                  ({hits.length} / {total})
                </span>
              )}
            </button>
          </div>
        )}
      </section>
    </div>
  );
}
