import { useEffect, useRef } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { ClipboardCopy, Trash2, X } from "lucide-react";
import { useT } from "../i18n";
import { IOS_SPRING_SHEET } from "../lib/motion";
import { useStore } from "../store";

const COLOR = { stdout: "text-zinc-300", stderr: "text-amber-300", launcher: "text-accent" } as const;

export function ConsolePanel() {
  const { t } = useT();
  const { consoleOpen, setConsoleOpen, logs, clearLogs } = useStore();
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (consoleOpen) endRef.current?.scrollIntoView({ block: "end" });
  }, [logs, consoleOpen]);

  useEffect(() => {
    if (!consoleOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setConsoleOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [consoleOpen, setConsoleOpen]);

  const copy = () => void navigator.clipboard.writeText(logs.map((l) => l.line).join("\n")).catch(() => {});

  return (
    <AnimatePresence>
      {consoleOpen && (
        <motion.section
          initial={{ opacity: 0, y: 24, scale: 0.98 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 20, scale: 0.98 }}
          transition={IOS_SPRING_SHEET}
          className="glass absolute inset-x-6 bottom-28 z-20 flex h-72 flex-col overflow-hidden rounded-xl shadow-2xl"
        >
          <div className="flex items-center justify-between border-b border-white/10 px-4 py-2">
            <span className="text-sm font-medium">{t("consoleTitle")}</span>
            <div className="flex gap-1">
              <button className="btn !px-2 !py-1.5" onClick={copy} title={t("copy")} aria-label={t("copy")}>
                <ClipboardCopy size={15} />
              </button>
              <button className="btn !px-2 !py-1.5" onClick={clearLogs} title={t("clear")} aria-label={t("clear")}>
                <Trash2 size={15} />
              </button>
              <button className="btn !px-2 !py-1.5" onClick={() => setConsoleOpen(false)} title={t("close")} aria-label={t("close")}>
                <X size={15} />
              </button>
            </div>
          </div>
          <div className="flex-1 overflow-y-auto px-4 py-2 font-mono text-xs leading-5" style={{ userSelect: "text" }}>
            {logs.length === 0 ? (
              <p className="text-muted">{t("consoleEmpty")}</p>
            ) : (
              logs.map((l, i) => (
                <div key={i} className={`whitespace-pre-wrap break-all ${COLOR[l.stream]}`}>
                  {l.line}
                </div>
              ))
            )}
            <div ref={endRef} />
          </div>
        </motion.section>
      )}
    </AnimatePresence>
  );
}
