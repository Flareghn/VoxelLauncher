import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { ChevronUp, Loader2, Play, Square, Terminal } from "lucide-react";
import { useT } from "../i18n";
import { IOS_EASE, IOS_MENU_TRANSITION, IOS_SPRING_SMOOTH, IOS_SPRING_SNAPPY } from "../lib/motion";
import { useStore } from "../store";
import { LoaderBadge } from "./LoaderBadge";

export function InstanceSelect({
  compact = false,
  onOpenChange,
}: {
  compact?: boolean;
  onOpenChange?: (open: boolean) => void;
}) {
  const { t } = useT();
  const { config, selectInstance, phase } = useStore();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const instances = config?.instances ?? [];
  const current = instances.find((i) => i.id === config?.active_instance);
  const busy = phase === "checking" || phase === "launching" || phase === "running";

  useEffect(() => {
    onOpenChange?.(open);
  }, [open, onOpenChange]);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [open]);

  return (
    <div ref={ref} data-testid="version-island" className={`relative shrink-0 ${compact ? "h-10" : "h-12"}`}>
      <button
        data-testid="version-pill-header"
        disabled={busy || instances.length === 0}
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        title={t("launchSelectInstance")}
        className={
          compact
            ? "flex h-10 max-w-[188px] shrink-0 items-center gap-2 whitespace-nowrap rounded-xl border border-white/10 bg-white/5 px-2.5 text-left transition-colors hover:bg-white/10 disabled:cursor-not-allowed disabled:opacity-50"
            : "flex h-12 shrink-0 items-center gap-3 whitespace-nowrap rounded-full border border-white/10 bg-surface/80 px-4 text-left shadow-glow backdrop-blur-xl transition-colors hover:bg-white/10 disabled:cursor-not-allowed disabled:opacity-50"
        }
      >
        {current ? (
          <span className="flex min-w-0 flex-col leading-tight">
            <span className={`truncate font-medium ${compact ? "text-xs" : "text-sm"}`}>{current.name}</span>
            <span className={`flex items-center gap-1.5 text-muted ${compact ? "text-[10px]" : "text-[11px]"}`}>
              {current.mc_version}
              <LoaderBadge loader={current.loader} />
            </span>
          </span>
        ) : (
          <span className={`text-muted ${compact ? "text-xs" : "text-sm"}`}>{t("launchCreateInstance")}</span>
        )}
        <ChevronUp size={compact ? 14 : 16} className={`shrink-0 text-muted transition-transform ${open ? "rotate-180" : ""}`} />
      </button>

      <AnimatePresence>
        {open && (
          <motion.div
            data-testid="version-pill"
            initial={{ opacity: 0, y: 6, scale: 0.95 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.95 }}
            transition={IOS_MENU_TRANSITION}
            className="absolute bottom-full left-0 z-50 mb-2 flex min-w-full w-max origin-bottom flex-col gap-1 overflow-y-auto rounded-2xl border border-white/10 bg-surface/95 p-1.5 shadow-glow backdrop-blur-xl"
            style={{ maxHeight: 288 }}
          >
            {instances.map((inst) => (
              <button
                key={inst.id}
                data-testid="version-option"
                onClick={() => {
                  selectInstance(inst.id);
                  setOpen(false);
                }}
                className={`flex items-center gap-3 rounded-xl px-3 py-2 text-left transition-colors hover:bg-white/5 ${
                  inst.id === config?.active_instance ? "bg-accent/15" : ""
                }`}
              >
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{inst.name}</span>
                  <span className="flex items-center gap-2 text-[11px] text-muted">
                    {inst.mc_version}
                    <LoaderBadge loader={inst.loader} />
                  </span>
                </span>
              </button>
            ))}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

export function LaunchBar() {
  const { t, fmtError } = useT();
  const { phase, progress, message, config, launch, stop, consoleOpen, setConsoleOpen } = useStore();
  const busy = phase === "checking" || phase === "launching";
  const running = phase === "running";
  const showBar = busy || running;
  const canLaunch = !!config?.active_instance;
  const winter = config?.winter_theme ?? true;
  if (config?.sidebar_position === "bottom") return null;

  return (
    <div className="pointer-events-none fixed bottom-4 left-1/2 z-40 -translate-x-1/2">
      <motion.div
        transition={IOS_SPRING_SMOOTH}
        className="pointer-events-auto relative flex w-full max-w-[1320px] flex-col overflow-visible rounded-[28px] border border-[#bae6fd]/20 bg-surface/80 shadow-glow backdrop-blur-xl"
      >
        {/* снігова кромка зверху */}
        <div className="pointer-events-none absolute inset-x-6 top-0 h-px bg-gradient-to-r from-transparent via-[#bae6fd]/60 to-transparent" />
        <div className="flex h-14 shrink-0 items-center gap-3 px-4">
          <InstanceSelect />
          <div className="min-w-0 flex-1 overflow-hidden">
            <AnimatePresence mode="wait">
              {showBar ? (
                <motion.div
                  key="bar"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: 4 }}
                  transition={{ duration: 0.15 }}
                  className="flex min-w-0 flex-1 flex-col justify-center"
                >
                  <div className="mb-1 flex items-baseline justify-between text-xs">
                    <span className="truncate text-zinc-300">{message}</span>
                    <span className="ml-3 tabular-nums text-muted">{progress}%</span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-white/10">
                    <motion.div
                      className="h-full w-full origin-left rounded-full bg-accent shadow-glow-sm"
                      initial={{ scaleX: 0 }}
                      animate={{ scaleX: progress / 100 }}
                      transition={{ duration: 0.28, ease: IOS_EASE }}
                    />
                  </div>
                </motion.div>
              ) : phase === "error" && message ? (
                <motion.p
                  key="err"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.15 }}
                  title={fmtError(message)}
                  className="truncate text-xs font-medium text-red-400"
                >
                  {fmtError(message)}
                </motion.p>
              ) : (
                <motion.p
                  key="hint"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.15 }}
                  className="truncate text-xs text-muted"
                >
                  {canLaunch ? t("launchReuseHint") : t("storeNeedInstance")}
                </motion.p>
              )}
            </AnimatePresence>
          </div>

          <button
            onClick={() => setConsoleOpen(!consoleOpen)}
            className={`btn h-10 w-10 shrink-0 !p-0 ${consoleOpen ? "!border-accent/40 !bg-accent/15 text-accent" : ""}`}
            title={t("consoleTitle")}
            aria-label={t("consoleTitle")}
          >
            <Terminal size={16} />
          </button>

          {running ? (
            <motion.button
              whileTap={{ scale: 0.965 }}
              transition={IOS_SPRING_SNAPPY}
              onClick={() => void stop()}
              className="flex h-10 shrink-0 items-center justify-center gap-2 rounded-full border border-red-500/40 bg-red-500/15 px-4 text-sm font-semibold tracking-wide text-red-300 transition-colors hover:bg-red-500/25"
            >
              <Square size={14} fill="currentColor" />
              {t("launchStop")}
            </motion.button>
          ) : (
            <motion.button
              whileHover={{ scale: busy || !canLaunch ? 1 : 1.025 }}
              whileTap={{ scale: busy || !canLaunch ? 1 : 0.965 }}
              transition={IOS_SPRING_SNAPPY}
              disabled={busy || !canLaunch}
              onClick={() => void launch()}
              className={`flex h-10 shrink-0 items-center justify-center gap-2 rounded-full px-5 text-sm font-bold tracking-wide text-white shadow-glow transition-[filter] hover:brightness-110 disabled:opacity-50 disabled:shadow-none ${
                winter
                  ? "bg-gradient-to-r from-[#9f1239] via-[#fbbf24] to-[#f97316]"
                  : "bg-accent"
              }`}
            >
              {busy ? <Loader2 size={16} className="animate-spin" /> : <Play size={16} fill="currentColor" />}
              {busy ? t("launchBtnBusy") : t("launchBtnText")}
            </motion.button>
          )}
        </div>
      </motion.div>
    </div>
  );
}
