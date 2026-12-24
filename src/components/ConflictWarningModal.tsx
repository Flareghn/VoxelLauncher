import { useEffect } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { AlertTriangle, CopyPlus, Link2Off, Play, ShieldX, X } from "lucide-react";
import { useT, type TranslationKey } from "../i18n";
import { IOS_BACKDROP_TRANSITION, IOS_MODAL_MOTION } from "../lib/motion";
import { useStore } from "../store";

const KIND_META: Record<string, { icon: typeof AlertTriangle; key: TranslationKey; color: string }> = {
  duplicate: { icon: CopyPlus, key: "conflictDuplicate", color: "text-amber-400" },
  missing_dep: { icon: Link2Off, key: "conflictMissingDep", color: "text-orange-400" },
  incompatible: { icon: ShieldX, key: "conflictIncompatible", color: "text-red-400" },
};

export function ConflictWarningModal() {
  const { t } = useT();
  const { conflicts, conflictsOpen, conflictsPendingLaunch, setConflictsOpen, launch } = useStore();

  const open = conflictsOpen && conflicts.length > 0;
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setConflictsOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, setConflictsOpen]);

  const proceed = () => {
    setConflictsOpen(false);
    void launch(true);
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="fixed inset-x-0 bottom-0 top-9 z-50 grid place-items-center bg-black/60 p-4 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={IOS_BACKDROP_TRANSITION}
          onMouseDown={(e) => e.target === e.currentTarget && setConflictsOpen(false)}
        >
          <motion.div
            className="card w-[560px] max-w-[92vw] bg-surface p-6 shadow-glow"
            initial={IOS_MODAL_MOTION.initial}
            animate={IOS_MODAL_MOTION.animate}
            exit={IOS_MODAL_MOTION.exit}
            transition={IOS_MODAL_MOTION.transition}
          >
            <div className="flex items-start justify-between">
              <div className="flex items-center gap-3">
                <span className="grid h-10 w-10 place-items-center rounded-xl bg-amber-400/15 text-amber-400">
                  <AlertTriangle size={20} />
                </span>
                <div>
                  <h2 className="font-display text-lg font-semibold">{t("conflictTitle")}</h2>
                  <p className="text-xs text-muted">{t("conflictSubtitle", { count: conflicts.length })}</p>
                </div>
              </div>
              <button className="btn !p-2" onClick={() => setConflictsOpen(false)} aria-label={t("close")}>
                <X size={16} />
              </button>
            </div>

            <ul className="mt-5 flex max-h-[320px] flex-col gap-2 overflow-y-auto pr-1">
              {conflicts.map((c, i) => {
                const meta = KIND_META[c.kind] ?? KIND_META.duplicate;
                const Icon = meta.icon;
                return (
                  <li key={i} className="rounded-xl border border-white/10 bg-white/[0.03] p-3">
                    <div className="flex items-center gap-2 text-sm font-medium">
                      <Icon size={15} className={meta.color} />
                      {t(meta.key)}: «{c.mod_id}»
                    </div>
                    <p className="mt-1 text-xs leading-relaxed text-zinc-400">{c.message}</p>
                    <p className="mt-1 font-mono text-[11px] text-muted">{c.files.join(" · ")}</p>
                  </li>
                );
              })}
            </ul>

            <p className="mt-4 text-xs text-muted">{t("conflictTip")}</p>

            {conflictsPendingLaunch && (
              <div className="mt-5 flex justify-end gap-2">
                <button className="btn" onClick={() => setConflictsOpen(false)}>
                  {t("conflictCancel")}
                </button>
                <button className="btn-accent !bg-red-500/90 hover:!bg-red-500" onClick={() => void proceed()}>
                  <Play size={15} />
                  {t("conflictProceed")}
                </button>
              </div>
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
