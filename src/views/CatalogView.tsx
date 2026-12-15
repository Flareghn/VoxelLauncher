import { useCallback, useEffect, useState } from "react";
import { Download, Loader2, Search } from "lucide-react";
import { useT } from "../i18n";
import { api, type ModHit } from "../lib/api";
import { useStore } from "../store";

const fmtCount = (n: number) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${Math.round(n / 1e3)}K` : String(n));

type Source = "modrinth" | "curseforge";

export function CatalogView() {
  const { t, fmtError } = useT();
  const { config, updateConfig } = useStore();
  const [source, setSource] = useState<Source>("modrinth");
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ModHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [installing, setInstalling] = useState("");
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [loaderFilter, setLoaderFilter] = useState("fabric");

  const mcVersion = config?.instances.find((i) => i.id === config.active_instance)?.mc_version ?? "1.21.1";

  const load = useCallback(async () => {
    setLoading(true);
    setNotice(null);
    try {
      setHits(await api.catalogModpacks(source, mcVersion, 0));
    } catch (e) {
      setHits([]);
      setNotice({ text: fmtError(e), error: true });
    } finally {
      setLoading(false);
    }
  }, [source, mcVersion, fmtError]);

  useEffect(() => {
    void load();
  }, [load]);

  const install = async (hit: ModHit) => {
    setInstalling(hit.id);
    setNotice(null);
    try {
      const r = await api.installModpack(hit.source, hit.id, mcVersion, loaderFilter, hit.title);
      const name = r.instance.name;
      const failed = r.failed.length ? t("catalogFailedSuffix", { count: r.failed.length }) : "";
      setNotice({ text: t("catalogInstalledNotice", { name, count: r.installed, failed }), error: r.failed.length > 0 });
      const fresh = await api.getConfig();
      updateConfig({ instances: fresh.instances, active_instance: fresh.active_instance });
    } catch (e) {
      setNotice({ text: fmtError(e), error: true });
    } finally {
      setInstalling("");
    }
  };

  const filtered = query.trim()
    ? hits.filter(
        (h) =>
          h.title.toLowerCase().includes(query.toLowerCase()) ||
          h.description.toLowerCase().includes(query.toLowerCase()) ||
          h.author.toLowerCase().includes(query.toLowerCase()),
      )
    : hits;

  return (
    <div className="flex flex-col gap-4">
      <section className="card p-4">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="font-display text-base font-semibold">{t("catalogTitle")}</h2>
          <span className="text-xs text-muted">{t("catalogSub", { mc: mcVersion })}</span>
          <div className="ml-auto flex gap-1.5">
            {(["modrinth", "curseforge"] as const).map((s) => (
              <button
                key={s}
                onClick={() => setSource(s)}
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
            <button className="btn shrink-0" onClick={() => void load()} title={t("refresh")}>
              {loading ? <Loader2 size={16} className="animate-spin" /> : <Search size={16} />}
            </button>
          </div>
          <select className="field w-40" value={loaderFilter} onChange={(e) => setLoaderFilter(e.target.value)} title={t("catalogLoaderTitle")}>
            <option value="fabric">Fabric</option>
            <option value="forge">Forge</option>
            <option value="neoforge">NeoForge</option>
            <option value="quilt">Quilt</option>
          </select>
        </div>

        {notice && <p className={`mt-3 text-sm ${notice.error ? "text-red-400" : "text-emerald-400"}`}>{notice.text}</p>}

        {loading ? (
          <div className="mt-4 flex items-center gap-2 text-sm text-muted">
            <Loader2 size={16} className="animate-spin" />
            {t("catalogLoading")}
          </div>
        ) : (
          <ul className="mt-4 grid grid-cols-2 gap-2.5">
            {filtered.map((h) => (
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
                </div>
                <button className="btn-accent shrink-0 !px-2.5 !py-1.5" disabled={installing !== ""} onClick={() => void install(h)}>
                  {installing === h.id ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
                  {t("install")}
                </button>
              </li>
            ))}
            {!loading && filtered.length === 0 && !notice && (
              <li className="col-span-2 text-sm text-muted">{t("catalogEmpty")}</li>
            )}
          </ul>
        )}
      </section>
    </div>
  );
}
