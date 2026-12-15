import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { AlertOctagon, CheckCircle2, ClipboardCopy, Lightbulb, Loader2, Play, Terminal, Wrench, X } from "lucide-react";
import { useT } from "../i18n";
import { api } from "../lib/api";
import type { AutoFixAction } from "../lib/crash";
import { IOS_BACKDROP_TRANSITION, IOS_MODAL_MOTION } from "../lib/motion";
import { useStore } from "../store";

export function CrashAnalyzerModal() {
  const { t, lang, fmtError } = useT();
  const { crash, closeCrash, setConsoleOpen, config, systemRamMb, updateConfig, detectJava, launch } = useStore();
  const [fixingId, setFixingId] = useState<string | null>(null);
  const [fixResult, setFixResult] = useState<Record<string, { ok: boolean; msg: string }>>({});

  useEffect(() => {
    setFixResult({});
    setFixingId(null);
  }, [crash]);

  useEffect(() => {
    if (!crash) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeCrash();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [crash, closeCrash]);

  const runAutoFix = async (findingId: string, action: AutoFixAction) => {
    const inst = config?.instances.find((i) => i.id === config.active_instance);
    setFixingId(findingId);
    try {
      let msg = "";
      if (action.kind === "install_mod") {
        if (!inst) throw new Error(t("crashFixSelectInstance"));
        const installed = await api.modrinthInstall(inst.id, action.slug, inst.mc_version, inst.loader);
        msg =
          installed.length > 0
            ? t("crashFixModInstalled", { name: action.name, files: installed.join(", ") })
            : t("crashFixModAlready", { name: action.name });
      } else if (action.kind === "switch_java") {
        const list = await api.checkJava();
        const found = list.find((j) => j.major === action.major);
        if (found) {
          updateConfig({ java_path: found.path });
          msg = t("crashFixJavaSwitched", { major: action.major, path: found.path });
        } else {
          const installedPath = await api.installJavaRuntime(action.major);
          updateConfig({ java_path: installedPath });
          await detectJava();
          msg = t("crashFixJavaDone", { major: action.major });
        }
      } else if (action.kind === "dedupe_mods") {
        if (!inst) throw new Error(t("crashFixSelectInstance"));
        const removed = await api.crashDedupeMods(inst.id);
        msg =
          removed.length > 0
            ? t("crashFixDupList", { count: removed.length, files: removed.join(", ") })
            : t("crashFixDupNone");
      } else if (action.kind === "disable_conflict") {
        if (!inst) throw new Error(t("crashFixSelectInstance"));
        const disabled = await api.crashDisableConflictingMod(inst.id, action.modHint);
        msg =
          disabled.length > 0
            ? t("crashFixConflictDisabled", { files: disabled.join(", ") })
            : t("crashFixConflictNotFound", { hint: action.modHint });
      } else if (action.kind === "increase_ram") {
        if (!config) throw new Error(t("crashFixNoConfig"));
        const cap = Math.max(4096, Math.floor((systemRamMb * 0.75) / 512) * 512);
        const nextMax = Math.min(cap, Math.max(4096, config.ram_max_mb + 2048));
        updateConfig({ ram_max_mb: nextMax });
        msg = t("crashFixRamDone", { gb: (nextMax / 1024).toFixed(1).replace(/\.0$/, "") });
      }
      setFixResult((prev) => ({ ...prev, [findingId]: { ok: true, msg } }));
    } catch (e) {
      setFixResult((prev) => ({ ...prev, [findingId]: { ok: false, msg: fmtError(e) } }));
    } finally {
      setFixingId(null);
    }
  };

  const anyFixed = Object.values(fixResult).some((r) => r.ok);

  return (
    <AnimatePresence>
      {crash && (
        <motion.div
          className="fixed inset-x-0 bottom-0 top-9 z-50 grid place-items-center bg-black/60 p-6 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={IOS_BACKDROP_TRANSITION}
          onMouseDown={(e) => e.target === e.currentTarget && closeCrash()}
        >
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label={t("crashTitle")}
            initial={IOS_MODAL_MOTION.initial}
            animate={IOS_MODAL_MOTION.animate}
            exit={IOS_MODAL_MOTION.exit}
            transition={IOS_MODAL_MOTION.transition}
            className="glass flex max-h-full w-full max-w-2xl flex-col overflow-hidden rounded-2xl shadow-2xl shadow-glow-sm"
          >
            <div className="flex items-start justify-between gap-4 border-b border-white/10 p-5">
              <div className="flex items-center gap-3">
                <span className="grid h-10 w-10 place-items-center rounded-xl bg-red-500/15 text-red-400">
                  <AlertOctagon size={20} />
                </span>
                <div>
                  <h2 className="font-display text-lg font-semibold">{t("crashTitle")}</h2>
                  <p className="text-xs text-muted">{t("crashExitCode", { code: crash.code ?? t("unknown") })}</p>
                </div>
              </div>
              <button className="btn !p-1.5" onClick={closeCrash} aria-label={t("close")}>
                <X size={16} />
              </button>
            </div>

            <div className="flex flex-col gap-4 overflow-y-auto p-5">
              {crash.findings.map((f) => {
                const res = fixResult[f.id];
                const busy = fixingId === f.id;
                return (
                  <section key={f.id} className="rounded-xl border border-white/10 bg-white/[0.03] p-4">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <h3 className="font-medium text-zinc-100">{f.title}</h3>
                      {f.autoFix && (
                        <button
                          className="btn-accent !px-3 !py-1.5 text-xs"
                          disabled={fixingId !== null || res?.ok}
                          onClick={() => void runAutoFix(f.id, f.autoFix!)}
                        >
                          {busy ? (
                            <Loader2 size={14} className="animate-spin" />
                          ) : res?.ok ? (
                            <CheckCircle2 size={14} />
                          ) : (
                            <Wrench size={14} />
                          )}
                          {res?.ok ? t("crashFixedBtn") : t("crashAutoFixBtn")}
                        </button>
                      )}
                    </div>
                    <p className="mt-1 text-sm leading-relaxed text-zinc-400">{f.cause}</p>
                    {f.autoFix && !res && (
                      <p className="mt-2 text-xs text-accent/90">
                        {t("crashActionLabel", { label: lang === "en" ? f.autoFix.kind.replace("_", " ") : f.autoFix.label })}
                      </p>
                    )}
                    {res && (
                      <p className={`mt-2 text-xs ${res.ok ? "text-emerald-400" : "text-red-400"}`}>{res.msg}</p>
                    )}
                    <div className="mt-3 flex items-center gap-1.5 text-xs font-medium text-accent">
                      <Lightbulb size={14} />
                      {t("crashWhatToDo")}
                    </div>
                    <ol className="mt-1.5 list-decimal space-y-1 pl-5 text-sm leading-relaxed text-zinc-300">
                      {f.steps.map((st) => (
                        <li key={st}>{st}</li>
                      ))}
                    </ol>
                  </section>
                );
              })}
            </div>

            <div className="flex justify-end gap-2 border-t border-white/10 p-4">
              <button className="btn" onClick={() => void navigator.clipboard.writeText(crash.log)}>
                <ClipboardCopy size={15} />
                {t("crashCopyLog")}
              </button>
              {anyFixed && (
                <button
                  className="btn-accent"
                  onClick={() => {
                    closeCrash();
                    void launch();
                  }}
                >
                  <Play size={15} />
                  {t("crashRelaunch")}
                </button>
              )}
              <button
                className={anyFixed ? "btn" : "btn-accent"}
                onClick={() => {
                  setConsoleOpen(true);
                  closeCrash();
                }}
              >
                <Terminal size={15} />
                {t("crashShowConsole")}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
