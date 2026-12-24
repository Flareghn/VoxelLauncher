import { useEffect, useMemo, useState } from "react";
import { motion } from "framer-motion";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Bug, Copy, Minus, Square, X } from "lucide-react";
import { useT } from "../i18n";
import { IOS_SPRING_SNAPPY } from "../lib/motion";
import { useStore } from "../store";
import { BugReportModal } from "./BugReportModal";
import { LogoMark } from "./Logo";

export const APP_VERSION = "0.1.9 RELEASE";

export function TitleBar() {
  const win = useMemo(() => getCurrentWindow(), []);
  const [maximized, setMaximized] = useState(false);
  const [bugOpen, setBugOpen] = useState(false);
  const winter = useStore((s) => s.config?.winter_theme ?? true);
  const { t, lang, setLanguage } = useT();

  useEffect(() => {
    const sync = () => void win.isMaximized().then(setMaximized);
    sync();
    const unlisten = win.onResized(sync);
    return () => {
      void unlisten.then((f) => f());
    };
  }, [win]);

  const btn = "grid h-9 w-11 place-items-center text-zinc-400 transition-colors hover:bg-white/10 hover:text-white";

  return (
    <div data-tauri-drag-region className="relative flex h-9 shrink-0 items-center justify-between pl-4">
      {/* гірлянда казкових вогників вздовж верхнього краю */}
      {winter && (
      <div className="pointer-events-none absolute left-0 right-0 top-0 flex h-7 items-center justify-around overflow-hidden opacity-80">
        {Array.from({ length: 24 }).map((_, i) => {
          const colors = ["#fbbf24", "#38bdf8", "#f87171", "#fbbf24", "#38bdf8"];
          const c = colors[i % colors.length];
          return (
            <span
              key={i}
              className="fairy-bulb"
              style={{
                backgroundColor: c,
                animationDelay: `${(i * 0.37) % 2.5}s`,
                animationDuration: `${1.8 + (i % 5) * 0.3}s`,
              }}
            />
          );
        })}
      </div>
      )}
      <div className="pointer-events-none flex items-center gap-2">
        <LogoMark size={16} glow festive={winter} />
        <span className="text-xs font-medium text-zinc-300">Voxel Launcher</span>
        <span className="rounded bg-accent/15 px-1.5 py-px text-[10px] font-medium text-accent">v{APP_VERSION}</span>
      </div>
      <div className="flex items-center">
        <button
          type="button"
          onClick={() => setBugOpen(true)}
          title={t("bugReportTitle")}
          aria-label={t("bugReportTitle")}
          className="mr-2 flex h-6 items-center gap-1 rounded-md border border-white/10 bg-white/5 px-2 text-[10px] font-medium text-zinc-300 transition-colors hover:bg-white/10 hover:text-white active:scale-95"
        >
          <Bug size={12} className="text-accent" />
          <span>{t("bugReportBtn")}</span>
        </button>
        <div
          className="mr-2 flex items-center rounded-md border border-white/10 bg-white/5 p-0.5 text-[10px] font-semibold"
          title={t("langSwitchTitle")}
        >
          {(["en", "uk"] as const).map((code) => {
            const active = lang === code;
            return (
              <button
                key={code}
                type="button"
                onClick={() => setLanguage(code)}
                className={`relative rounded px-1.5 py-0.5 transition-colors active:scale-95 ${
                  active ? "text-white" : "text-zinc-400 hover:text-white"
                }`}
              >
                {active && (
                  <motion.span
                    layoutId="titlebar-lang-pill"
                    className="absolute inset-0 rounded bg-accent"
                    transition={IOS_SPRING_SNAPPY}
                  />
                )}
                <span className="relative z-10">{code === "en" ? "EN" : "UA"}</span>
              </button>
            );
          })}
        </div>
        <button className={btn} onClick={() => void win.minimize()} aria-label={t("winMinimize")}>
          <Minus size={15} />
        </button>
        <button className={btn} onClick={() => void win.toggleMaximize()} aria-label={maximized ? t("winRestore") : t("winMaximize")}>
          {maximized ? <Copy size={13} /> : <Square size={12} />}
        </button>
        <button className={`${btn} hover:!bg-red-500`} onClick={() => void win.close()} aria-label={t("winClose")}>
          <X size={16} />
        </button>
      </div>
      <style>{`
        .fairy-bulb {
          width: 4px; height: 4px; border-radius: 50%;
          box-shadow: 0 0 6px currentColor;
          animation-name: fairy-twinkle;
          animation-timing-function: ease-in-out;
          animation-iteration-count: infinite;
        }
        @keyframes fairy-twinkle {
          0%, 100% { opacity: 0.3; transform: scale(0.8); }
          50% { opacity: 1; transform: scale(1.2); }
        }
        @media (prefers-reduced-motion: reduce) { .fairy-bulb { animation: none; opacity: 0.7; } }
      `}</style>
      <BugReportModal open={bugOpen} onClose={() => setBugOpen(false)} />
    </div>
  );
}
