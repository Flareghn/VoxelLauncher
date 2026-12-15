import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowUp, Download, Loader2, Users } from "lucide-react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import rehypeRaw from "rehype-raw";
import rehypeSanitize from "rehype-sanitize";
import { api, type McServer, type ModHit, type StoreKind } from "../lib/api";
import { pickCompatibleVersion, type ProjectVersionCandidate } from "../lib/store-catalog";
import { useStore } from "../store";
import { useT } from "../i18n";

interface Props {
  hit: ModHit;
  kind: StoreKind;
  source: "modrinth" | "curseforge";
  serverMode?: boolean;
  chosenServers?: McServer[];
  onClose: () => void;
  onInstalled: () => void;
}

export function ProjectDetailModal({
  hit,
  kind,
  source,
  serverMode = false,
  chosenServers = [],
  onClose,
  onInstalled,
}: Props) {
  const { config } = useStore();
  const { t, locale, fmtError } = useT();
  const inst = config?.instances.find((i) => i.id === config.active_instance);
  const [details, setDetails] = useState<any>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [tab, setTab] = useState<"desc" | "gallery" | "versions">("desc");
  const [versionId, setVersionId] = useState("");
  const [exactMatch, setExactMatch] = useState(true);
  const [verLimit, setVerLimit] = useState(30);
  const [installing, setInstalling] = useState(false);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [scrolled, setScrolled] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  const isVanillaBlocked = !serverMode && kind === "mod" && inst?.loader === "vanilla";
  const canInstall = serverMode ? chosenServers.length > 0 : Boolean(inst && !isVanillaBlocked);

  const kindLabel: Record<StoreKind, string> = {
    mod: t("storeKindMod"),
    resourcepack: t("storeKindResourcepack"),
    shader: t("storeKindShader"),
  };

  const links: { key: "source_url" | "issues_url" | "wiki_url" | "discord_url"; label: string; icon: string }[] = [
    { key: "source_url", label: t("storeDetailSourceCode"), icon: "⚙" },
    { key: "issues_url", label: t("storeDetailIssues"), icon: "!" },
    { key: "wiki_url", label: t("storeDetailWiki"), icon: "📖" },
    { key: "discord_url", label: t("storeDetailDiscord"), icon: "💬" },
  ];

  // Закриття по Escape
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError("");
    api
      .storeProjectDetails(source, hit.id)
      .then((d) => {
        if (cancelled) return;
        setDetails(d);
        const list: ProjectVersionCandidate[] = d.versions ?? [];
        const picked = pickCompatibleVersion(list, inst?.mc_version, inst?.loader, kind);
        if (picked.version) {
          setVersionId(picked.version.id);
          setExactMatch(picked.exactMatch);
        } else {
          setVersionId("");
          setExactMatch(false);
        }
      })
      .catch((e) => {
        if (!cancelled) setError(fmtError(e));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [hit.id, source, inst?.mc_version, inst?.loader, kind]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const onScroll = () => setScrolled(el.scrollTop > 120);
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, [loading]);

  const scrollToTop = () => scrollRef.current?.scrollTo({ top: 0, behavior: "smooth" });

  const openExternal = (url: string) => {
    if (!url) return;
    void api.openExternalUrl(url).catch(() => {});
  };

  const install = async () => {
    if (serverMode) {
      if (chosenServers.length === 0) {
        setNotice({ text: t("storeSelectServerFirst"), error: true });
        return;
      }
      setInstalling(true);
      setNotice(null);
      const ok: string[] = [];
      const errs: string[] = [];
      try {
        for (const srv of chosenServers) {
          if (srv.core === "vanilla") {
            errs.push(`${srv.name}: ${t("storeNoModsBadge")}`);
            continue;
          }
          try {
            await api.serverInstallStoreItem(srv.id, source, hit.id);
            ok.push(srv.name);
          } catch (e) {
            errs.push(`${srv.name}: ${fmtError(e)}`);
          }
        }
        const parts: string[] = [];
        if (ok.length) parts.push(t("storeInstalledToServers", { servers: ok.join(", ") }));
        if (errs.length) parts.push(errs.join("; "));
        setNotice({ text: parts.join(" · ") || t("storeDetailInstalledOk"), error: errs.length > 0 && ok.length === 0 });
        if (ok.length) onInstalled();
      } finally {
        setInstalling(false);
      }
      return;
    }

    if (!inst) {
      setNotice({ text: t("storeNeedInstance"), error: true });
      return;
    }
    if (isVanillaBlocked) {
      setNotice({ text: t("storeVanillaCantInstall"), error: true });
      return;
    }
    setInstalling(true);
    setNotice(null);
    try {
      if (source === "modrinth" && versionId && exactMatch) {
        await api.storeInstallVersion(inst.id, kind, source, hit.id, versionId, inst.mc_version, inst.loader);
      } else {
        await api.storeInstall(inst.id, kind, source, hit.id, inst.mc_version, inst.loader);
      }
      setNotice({ text: t("storeDetailInstalledOk"), error: false });
      onInstalled();
    } catch (e) {
      setNotice({ text: fmtError(e), error: true });
    } finally {
      setInstalling(false);
    }
  };

  const fmtNum = (n: number) => n.toLocaleString(locale);

  const gallery = details?.gallery ?? [];
  const versions: ProjectVersionCandidate[] = details?.versions ?? [];

  const mdComponents = useMemo(
    () => ({
      a: ({ href, children, ...props }: any) => (
        <a
          {...props}
          href={href}
          onClick={(e) => {
            e.preventDefault();
            if (href && /^https?:\/\//i.test(href)) openExternal(href);
          }}
        >
          {children}
        </a>
      ),
    }),
    [],
  );

  return (
    <div className="fixed inset-x-0 bottom-0 top-9 z-50 flex flex-col bg-bg text-zinc-100">
      <div className="flex items-center justify-between border-b border-white/10 px-6 py-3">
        <button className="rounded-full border border-white/10 bg-white/5 px-4 py-1.5 text-sm font-medium hover:bg-white/10" onClick={onClose}>
          {t("storeDetailBackToList")}
        </button>
        {source === "modrinth" && details?.slug && (
          <button
            type="button"
            onClick={() =>
              openExternal(
                `https://modrinth.com/${kind === "resourcepack" ? "resourcepack" : kind === "shader" ? "shader" : "mod"}/${details.slug}`,
              )
            }
            className="rounded-full border border-white/10 bg-white/5 px-4 py-1.5 text-sm font-medium hover:bg-white/10"
          >
            {t("storeDetailOpenModrinth")}
          </button>
        )}
      </div>

      {scrolled && (
        <div className="sticky top-0 z-40 flex items-center gap-3 border-b border-white/10 bg-bg/80 px-6 py-2 backdrop-blur-md">
          {hit.icon_url && <img src={hit.icon_url} alt="" className="h-6 w-6 rounded-md" />}
          <span className="truncate text-sm font-medium">{hit.title}</span>
          <div className="ml-4 flex gap-1">
            {(["desc", "gallery", "versions"] as const).map((tb) => {
              const label = tb === "desc" ? t("storeDetailDesc") : tb === "gallery" ? t("storeDetailGallery", { count: gallery.length }) : t("storeDetailVersions", { count: versions.length });
              return (
                <button
                  key={tb}
                  onClick={() => setTab(tb)}
                  className={`rounded-full px-3 py-1 text-xs font-medium transition-colors ${
                    tab === tb ? "bg-white/10 text-white" : "text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {label}
                </button>
              );
            })}
          </div>
          <div className="ml-auto flex items-center gap-2">
            <button className="btn-accent !px-3 !py-1 text-xs" disabled={installing || !canInstall} onClick={() => void install()}>
              {installing ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
              {t("install")}
            </button>
            <button className="btn !px-2 !py-1" onClick={scrollToTop} aria-label={t("storeDetailUpAria")}>
              <ArrowUp size={14} />
            </button>
          </div>
        </div>
      )}

      <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto max-w-[1120px] px-6 py-6">
          <div className="flex flex-col gap-6 sm:flex-row sm:items-start sm:justify-between">
            <div className="flex min-w-0 gap-4">
              {hit.icon_url ? (
                <img src={hit.icon_url} alt="" className="h-[76px] w-[76px] shrink-0 rounded-2xl bg-white/5 object-cover" />
              ) : (
                <div className="h-[76px] w-[76px] shrink-0 rounded-2xl bg-white/5" />
              )}
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h1 className="text-2xl font-bold tracking-tight">{hit.title}</h1>
                  <span className="rounded-full bg-accent/20 px-2 py-0.5 text-xs font-medium text-accent">{kindLabel[kind]}</span>
                </div>
                <p className="mt-1 text-sm text-zinc-400">{t("storeDetailAuthor")}: {hit.author}</p>
                <p className="mt-1 line-clamp-2 text-sm text-zinc-300">{hit.description}</p>
                <div className="mt-2 flex flex-wrap items-center gap-4 text-xs text-zinc-400">
                  <span className="flex items-center gap-1.5">
                    <Download size={13} /> {fmtNum(hit.downloads)}
                  </span>
                  {details?.followers != null && (
                    <span className="flex items-center gap-1.5">
                      <Users size={13} /> {t("storeDetailFollowers", { count: fmtNum(details.followers) })}
                    </span>
                  )}
                </div>
              </div>
            </div>
            <div className="flex flex-col items-end gap-1.5">
              <button
                className="btn-accent shrink-0"
                disabled={installing || !canInstall}
                onClick={() => void install()}
              >
                {installing ? <Loader2 size={16} className="animate-spin" /> : <Download size={16} />}
                {t("install")}
              </button>
              {isVanillaBlocked && (
                <span className="text-[11px] text-amber-300">{t("storeVanillaCantInstall")}</span>
              )}
            </div>
          </div>

          <div className="mt-6 flex gap-1 border-b border-white/10 pb-2">
            {(["desc", "gallery", "versions"] as const).map((tb) => {
              const label =
                tb === "desc" ? t("storeDetailDesc") : tb === "gallery" ? t("storeDetailGallery", { count: gallery.length }) : t("storeDetailVersions", { count: versions.length });
              return (
                <button
                  key={tb}
                  onClick={() => setTab(tb)}
                  className={`rounded-full px-4 py-1.5 text-sm font-medium transition-colors ${
                    tab === tb ? "bg-white/10 text-white" : "text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {label}
                </button>
              );
            })}
          </div>

          <div className="mt-6 grid grid-cols-1 gap-6 lg:grid-cols-[1fr_290px]">
            <div className="min-w-0">
              {loading && (
                <div className="flex items-center gap-2 text-sm text-muted">
                  <Loader2 size={16} className="animate-spin" /> {t("storeDetailLoading")}
                </div>
              )}
              {error && <p className="text-sm text-red-400">{error}</p>}
              {!loading && details && tab === "desc" && (
                <div className="markdown-body max-w-none text-sm leading-relaxed">
                  <ReactMarkdown
                    remarkPlugins={[remarkGfm]}
                    rehypePlugins={[rehypeRaw, rehypeSanitize]}
                    components={mdComponents}
                  >
                    {details.body || details.description || hit.description}
                  </ReactMarkdown>
                </div>
              )}
              {!loading && details && tab === "gallery" && (
                <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
                  {gallery.map((url: string, i: number) => (
                    <img key={i} src={url} alt="" loading="lazy" decoding="async" className="aspect-video w-full rounded-xl border border-white/10 object-cover" />
                  ))}
                  {gallery.length === 0 && <p className="text-sm text-muted">{t("storeDetailGalleryEmpty")}</p>}
                </div>
              )}
              {!loading && details && tab === "versions" && (
                <div className="flex flex-col gap-2">
                  {versions.slice(0, verLimit).map((v) => {
                    const isPicked = v.id === versionId;
                    return (
                      <div key={v.id} className={`flex items-center justify-between rounded-xl border px-4 py-3 ${isPicked ? "border-accent/50 bg-accent/10" : "border-white/10 bg-white/[0.03]"}`}>
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <p className="truncate text-sm font-medium">{v.name || v.version_number}</p>
                            {v.loaders?.slice(0, 3).map((l) => (
                              <span key={l} className="rounded bg-white/10 px-1.5 py-0.5 text-[10px] uppercase">{l}</span>
                            ))}
                            {v.game_versions?.slice(0, 2).map((gv) => (
                              <span key={gv} className="rounded bg-white/5 px-1.5 py-0.5 text-[10px] text-muted">{gv}</span>
                            ))}
                          </div>
                          <p className="text-xs text-muted">{v.date_published?.slice(0, 10)} · {t("storeDetailDownloads", { count: fmtNum(v.downloads ?? 0) })}</p>
                        </div>
                        <button
                          className="btn shrink-0"
                          disabled={installing || !canInstall}
                          onClick={async () => {
                            if (serverMode) {
                              await install();
                              return;
                            }
                            if (!inst || isVanillaBlocked) return;
                            setVersionId(v.id);
                            setInstalling(true);
                            setNotice(null);
                            try {
                              await api.storeInstallVersion(inst.id, kind, source, hit.id, v.id, inst.mc_version, inst.loader);
                              setNotice({ text: t("storeDetailInstalledOk"), error: false });
                              onInstalled();
                            } catch (e) {
                              setNotice({ text: fmtError(e), error: true });
                            } finally {
                              setInstalling(false);
                            }
                          }}
                        >
                          {installing && versionId === v.id ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
                          {t("install")}
                        </button>
                      </div>
                    );
                  })}
                  {versions.length > verLimit && (
                    <button
                      className="btn mt-1 self-center text-xs"
                      onClick={() => setVerLimit((n) => n + 30)}
                    >
                      {t("storeDetailShowMore", { count: versions.length - verLimit })}
                    </button>
                  )}
                  {versions.length === 0 && <p className="text-sm text-muted">{t("storeDetailVersionsEmpty")}</p>}
                </div>
              )}
              {notice && (
                <p className={`mt-3 text-xs ${notice.error ? "text-red-400" : "text-emerald-400"}`}>
                  {notice.text}
                </p>
              )}
            </div>

            <aside className="flex flex-col gap-4 lg:sticky lg:top-16 lg:self-start">
              {gallery.length > 0 && (
                <div className="rounded-2xl border border-white/[0.08] bg-surface p-4">
                  <div className="aspect-video w-full overflow-hidden rounded-xl bg-white/5">
                    <img src={gallery[0]} alt="" loading="lazy" decoding="async" className="h-full w-full object-cover" />
                  </div>
                  <div className="mt-2 grid grid-cols-3 gap-2">
                    {gallery.slice(0, 3).map((url: string, i: number) => (
                      <div key={i} className="relative aspect-video overflow-hidden rounded-lg bg-white/5">
                        <img src={url} alt="" loading="lazy" decoding="async" className="h-full w-full object-cover" />
                        {i === 2 && gallery.length > 3 && (
                          <div className="absolute inset-0 flex items-center justify-center bg-black/60 text-sm font-semibold">
                            +{gallery.length - 3}
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                  <button
                    className="mt-3 w-full rounded-lg border border-white/10 bg-white/5 px-3 py-1.5 text-xs font-medium hover:bg-white/10"
                    onClick={() => setTab("gallery")}
                  >
                    {t("storeDetailAllGallery", { count: gallery.length })}
                  </button>
                </div>
              )}

              <div className="rounded-2xl border border-white/[0.08] bg-surface p-4">
                <h3 className="mb-3 text-sm font-semibold">{t("storeDetailInfo")}</h3>
                <dl className="flex flex-col gap-2 text-xs">
                  <div className="flex items-center justify-between">
                    <dt className="text-muted">{t("storeDetailType")}</dt>
                    <dd>{kindLabel[kind]}</dd>
                  </div>
                  <div className="flex items-center justify-between">
                    <dt className="text-muted">{t("storeDetailAuthor")}</dt>
                    <dd className="truncate">{hit.author}</dd>
                  </div>
                  <div className="flex items-center justify-between">
                    <dt className="text-muted">{t("storeDetailDownloadsLabel")}</dt>
                    <dd>{fmtNum(hit.downloads)}</dd>
                  </div>
                </dl>
                {details?.categories?.length > 0 && (
                  <div className="mt-3">
                    <p className="mb-1.5 text-xs text-muted">{t("storeDetailCategories")}</p>
                    <div className="flex flex-wrap gap-1.5">
                      {details.categories.map((c: string) => (
                        <span key={c} className="rounded-full border border-white/10 bg-white/5 px-2 py-0.5 text-[10px]">
                          {c}
                        </span>
                      ))}
                    </div>
                  </div>
                )}
              </div>

              {(details?.source_url || details?.issues_url || details?.wiki_url || details?.discord_url) && (
                <div className="rounded-2xl border border-white/[0.08] bg-surface p-4">
                  <h3 className="mb-3 text-sm font-semibold">{t("storeDetailLinks")}</h3>
                  <ul className="flex flex-col gap-1.5">
                    {links.map(({ key, label, icon }) => {
                      const url = details?.[key];
                      if (!url) return null;
                      return (
                        <li key={key}>
                          <button
                            type="button"
                            onClick={() => openExternal(url)}
                            className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs hover:bg-white/5"
                          >
                            <span>{icon}</span>
                            <span>{label}</span>
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                </div>
              )}
            </aside>
          </div>
        </div>
      </div>
    </div>
  );
}
