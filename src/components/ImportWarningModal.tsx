import { useEffect } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { AlertTriangle, X } from "lucide-react";
import { useT } from "../i18n";
import { IOS_BACKDROP_TRANSITION, IOS_MODAL_MOTION } from "../lib/motion";
import { useStore } from "../store";

export function ImportWarningModal() {
  const { t } = useT();
  const warning = useStore((s) => s.importWarning);
  const setImportWarning = useStore((s) => s.setImportWarning);

  const cancel = () => setImportWarning(false);
  const confirm = () => {
    warning.onConfirm?.();
    setImportWarning(false);
  };

  useEffect(() => {
    if (!warning.open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setImportWarning(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [warning.open, setImportWarning]);

  return (
    <AnimatePresence>
      {warning.open && (
        <motion.div
          className="fixed inset-x-0 bottom-0 top-9 z-[60] grid place-items-center bg-black/70 p-4 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={IOS_BACKDROP_TRANSITION}
          onMouseDown={(e) => e.target === e.currentTarget && cancel()}
        >
          <motion.div
            className="card w-[480px] max-w-[94vw] bg-surface p-6 shadow-glow"
            initial={IOS_MODAL_MOTION.initial}
            animate={IOS_MODAL_MOTION.animate}
            exit={IOS_MODAL_MOTION.exit}
            transition={IOS_MODAL_MOTION.transition}
          >
            <div className="flex items-start gap-3">
              <span className="grid h-10 w-10 shrink-0 place-items-center rounded-xl bg-amber-400/15 text-amber-400">
                <AlertTriangle size={20} />
              </span>
              <div className="min-w-0 flex-1">
                <h2 className="font-display text-lg font-semibold">{t("importWarnTitle")}</h2>
                <p className="mt-2 text-sm leading-relaxed text-zinc-300">
                  <span className="font-semibold text-amber-300">{t("importWarnBody1")}</span> {t("importWarnBody2")}{" "}
                  <span className="font-semibold text-red-400">{t("importWarnBody3")}</span> {t("importWarnBody4")}
                </p>
                <p className="mt-1.5 text-xs text-muted">{t("importWarnMandatory")}</p>
              </div>
              <button className="btn !p-2" onClick={cancel} aria-label={t("close")}>
                <X size={16} />
              </button>
            </div>
            <div className="mt-5 flex justify-end gap-2">
              <button className="btn" onClick={cancel}>
                {t("cancel")}
              </button>
              <button className="btn-accent" onClick={confirm}>
                {t("importWarnConfirm")}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
