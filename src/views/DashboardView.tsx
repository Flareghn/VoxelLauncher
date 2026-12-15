import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { api, type NewsItem } from "../lib/api";
import { IOS_EASE } from "../lib/motion";
import { useStore } from "../store";
import { LoaderBadge } from "../components/LoaderBadge";
import { VoxelCluster } from "../components/VoxelCluster";
import { useT } from "../i18n";

function NewsSlider() {
  const { t } = useT();
  const fallback: NewsItem[] = [
    { title: t("dashNews1Title"), text: t("dashNews1Text"), date: "", url: "" },
    { title: t("dashNews2Title"), text: t("dashNews2Text"), date: "", url: "" },
    { title: t("dashNews3Title"), text: t("dashNews3Text"), date: "", url: "" },
  ];
  const [remote, setRemote] = useState<NewsItem[] | null>(null);
  const [i, setI] = useState(0);
  const [paused, setPaused] = useState(false);

  const items = remote && remote.length > 0 ? remote : fallback;

  useEffect(() => {
    api
      .fetchNews()
      .then((n) => n.length > 0 && setRemote(n))
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (paused || items.length < 2) return;
    const timer = window.setInterval(() => setI((x) => (x + 1) % items.length), 7000);
    return () => window.clearInterval(timer);
  }, [paused, items.length]);

  const go = (d: number) => setI((x) => (x + d + items.length) % items.length);
  const current = items[Math.min(i, items.length - 1)];

  return (
    <section
      className="card flex flex-col p-5"
      onMouseEnter={() => setPaused(true)}
      onMouseLeave={() => setPaused(false)}
    >
      <div className="mb-3 flex items-center justify-between">
        <h2 className="text-sm font-medium text-muted">{t("dashNewsTitle")}</h2>
        <div className="flex gap-1">
          <button className="btn !p-1.5" onClick={() => go(-1)} aria-label={t("prev")}>
            <ChevronLeft size={16} />
          </button>
          <button className="btn !p-1.5" onClick={() => go(1)} aria-label={t("next")}>
            <ChevronRight size={16} />
          </button>
        </div>
      </div>
      <div className="relative min-h-[104px] flex-1">
        <AnimatePresence mode="wait">
          <motion.div
            key={current.title}
            initial={{ opacity: 0, x: 14 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: -14 }}
            transition={{ duration: 0.24, ease: IOS_EASE }}
          >
            {current.date && <span className="text-[10px] text-muted">{current.date}</span>}
            <h3 className="font-display text-lg font-semibold">{current.title}</h3>
            <p className="mt-1.5 max-w-prose text-sm leading-relaxed text-zinc-400">{current.text}</p>
          </motion.div>
        </AnimatePresence>
      </div>
      <div className="flex gap-1.5">
        {items.map((_, n) => (
          <button
            key={n}
            onClick={() => setI(n)}
            aria-label={t("dashNewsSlideAria", { n: n + 1 })}
            className={`h-1.5 rounded-full transition-all ${n === i ? "w-6 bg-accent" : "w-1.5 bg-white/20 hover:bg-white/40"}`}
          />
        ))}
      </div>
    </section>
  );
}

export function DashboardView() {
  const { t } = useT();
  const { config, selectInstance, setView, phase } = useStore();
  const [modsCount, setModsCount] = useState(0);
  const instances = config?.instances ?? [];
  const current = instances.find((i) => i.id === config?.active_instance);
  const busy = phase === "checking" || phase === "launching" || phase === "running";

  useEffect(() => {
    if (!current) return;
    void api
      .listMods(current.id)
      .then((m) => setModsCount(m.filter((x) => x.enabled).length))
      .catch(() => setModsCount(0));
  }, [current]);

  const blocks =
    config?.dashboard_blocks && config.dashboard_blocks.length > 0
      ? config.dashboard_blocks
      : [
          { id: "hero" as const, visible: true },
          { id: "quick_launch" as const, visible: true },
          { id: "news" as const, visible: true },
        ];

  const renderBlock = (id: "hero" | "quick_launch" | "news") => {
    if (id === "hero") {
      return (
        <section key="hero" className="card relative h-60 overflow-hidden">
          <div
            className="pointer-events-none absolute -right-10 top-1/2 h-[360px] w-[360px] -translate-y-1/2 rounded-full opacity-60 blur-3xl"
            style={{ background: "radial-gradient(circle, rgb(var(--accent) / 0.55), transparent 65%)" }}
          />
          <VoxelCluster className="pointer-events-none absolute -right-2 top-1/2 h-[125%] -translate-y-[46%]" />

          <div className="relative z-10 flex h-full max-w-[58%] flex-col justify-center gap-3 px-8">
            {current ? (
              <>
                <div className="flex items-center gap-2.5">
                  <LoaderBadge loader={current.loader} />
                  <span className="text-sm text-muted">Minecraft {current.mc_version}</span>
                </div>
                <h2
                  className="font-display text-5xl font-bold leading-tight tracking-tight"
                  style={{ textShadow: "0 2px 24px rgb(var(--accent) / 0.35)" }}
                >
                  {current.name}
                </h2>
                <span className="text-xs text-muted">{t("dashModsEnabled", { count: modsCount })}</span>
              </>
            ) : (
              <>
                <h2 className="font-display text-3xl font-semibold tracking-tight">{t("dashNoInstancesTitle")}</h2>
                <p className="text-sm leading-relaxed text-zinc-400">{t("dashNoInstancesDesc")}</p>
                <div>
                  <button className="btn-accent" onClick={() => setView("instances")}>
                    <Plus size={16} />
                    {t("dashCreateInstance")}
                  </button>
                </div>
              </>
            )}
          </div>
        </section>
      );
    }

    if (id === "quick_launch") {
      return (
        <section key="quick_launch">
          <h2 className="mb-3 text-sm font-medium text-muted">{t("dashQuickLaunch")}</h2>
          {instances.length === 0 ? (
            <div className="card p-5 text-sm text-muted">{t("dashQuickLaunchEmpty")}</div>
          ) : (
            <div className="grid grid-cols-2 gap-3 lg:grid-cols-3">
              {instances.slice(0, 6).map((i) => {
                const active = i.id === config?.active_instance;
                return (
                  <button
                    key={i.id}
                    disabled={busy}
                    onClick={() => selectInstance(i.id)}
                    className={`card ios-ease p-4 text-left hover:border-white/20 hover:bg-white/5 active:scale-[0.97] disabled:opacity-60 ${
                      active ? "!border-accent/50 shadow-glow-sm" : ""
                    }`}
                  >
                    <div className="mb-2 flex items-center justify-between gap-2">
                      <span className="truncate text-base font-semibold tracking-tight">{i.name}</span>
                      <LoaderBadge loader={i.loader} />
                    </div>
                    <span className="text-xs text-muted">Minecraft {i.mc_version}</span>
                  </button>
                );
              })}
            </div>
          )}
        </section>
      );
    }

    return (
      <div key="news" className="flex flex-col">
        <NewsSlider />
      </div>
    );
  };

  const visibleBlocks = blocks.filter((b) => b.visible);

  return (
    <div className="flex flex-col gap-5">
      {visibleBlocks.length === 0 ? (
        <div className="card p-6 text-center text-sm text-muted">{t("dashAllHidden")}</div>
      ) : (
        visibleBlocks.map((b) => renderBlock(b.id))
      )}
    </div>
  );
}
