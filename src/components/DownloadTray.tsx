import { useState } from "react";
import { AlertCircle, Ban, CheckCircle2, ChevronDown, ChevronUp, Download, Loader2, RotateCcw, X } from "lucide-react";
import { useT } from "../i18n";
import { useStore, type DownloadTask } from "../store";

const fmtBytes = (b: number): string => {
  if (b >= 1_048_576) return `${(b / 1_048_576).toFixed(1)} MB`;
  if (b >= 1024) return `${Math.round(b / 1024)} KB`;
  return `${b} B`;
};

const TYPE_BADGE: Record<DownloadTask["type"], string> = {
  mod: "MOD",
  resourcepack: "RP",
  shader: "SH",
  modpack: "PACK",
  java: "JAVA",
};

export function DownloadTray() {
  const downloads = useStore((s) => s.downloads);
  const clearFinishedDownloads = useStore((s) => s.clearFinishedDownloads);
  const dismissDownload = useStore((s) => s.dismissDownload);
  const cancelDownload = useStore((s) => s.cancelDownload);
  const retryDownload = useStore((s) => s.retryDownload);
  const { lang } = useT();
  const [expanded, setExpanded] = useState(true);

  const items = Object.values(downloads).sort((a, b) => b.updatedAt - a.updatedAt);
  if (items.length === 0) return null;

  const active = items.filter((t) => t.status === "queued" || t.status === "downloading");
  const doneCount = items.filter((t) => t.status === "done").length;
  const errCount = items.filter((t) => t.status === "error").length;
  const cancelledCount = items.filter((t) => t.status === "cancelled").length;

  const avgPercent =
    active.length > 0
      ? Math.round(
          items.reduce((acc, item) => acc + (item.status === "done" ? 100 : item.percent), 0) /
            Math.max(1, items.length),
        )
      : errCount > 0 || cancelledCount > 0
        ? Math.round((doneCount * 100) / Math.max(1, items.length))
        : 100;

  const title =
    active.length > 0
      ? lang === "en"
        ? `Downloading ${active.length}…`
        : `Завантаження (${active.length})…`
      : errCount > 0
        ? lang === "en"
          ? `Done ${doneCount}/${items.length} · ${errCount} error`
          : `Готово ${doneCount}/${items.length} · помилок: ${errCount}`
        : cancelledCount > 0
          ? lang === "en"
            ? `Done ${doneCount}/${items.length} · ${cancelledCount} cancelled`
            : `Готово ${doneCount}/${items.length} · скасовано: ${cancelledCount}`
          : lang === "en"
            ? `Downloaded ${doneCount}`
            : `Завантажено: ${doneCount}`;

  return (
    <div
      data-testid="download-tray"
      className="fixed bottom-20 right-4 z-40 w-80 max-w-[calc(100vw-2rem)] overflow-hidden rounded-2xl border border-white/10 bg-surface/95 shadow-2xl backdrop-blur-xl"
    >
      <div className="flex items-center gap-2 px-3 py-2">
        {active.length > 0 ? (
          <Loader2 size={14} className="shrink-0 animate-spin text-accent" />
        ) : errCount > 0 ? (
          <AlertCircle size={14} className="shrink-0 text-amber-400" />
        ) : (
          <CheckCircle2 size={14} className="shrink-0 text-emerald-400" />
        )}
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="flex min-w-0 flex-1 items-center justify-between gap-2 text-left text-xs font-medium text-zinc-100"
        >
          <span className="truncate">{title}</span>
          <span className="shrink-0 tabular-nums text-[11px] text-accent">{avgPercent}%</span>
        </button>
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="rounded p-1 text-zinc-400 hover:bg-white/10 hover:text-zinc-200"
          aria-label={expanded ? "Згорнути" : "Розгорнути"}
        >
          {expanded ? <ChevronDown size={13} /> : <ChevronUp size={13} />}
        </button>
        {active.length === 0 && (
          <button
            type="button"
            onClick={clearFinishedDownloads}
            className="rounded p-1 text-zinc-400 hover:bg-white/10 hover:text-zinc-200"
            aria-label="Очистити список завантажень"
          >
            <X size={13} />
          </button>
        )}
      </div>

      {active.length > 0 && (
        <div className="h-1 w-full bg-white/5">
          <div
            className="h-full bg-accent transition-[width] duration-150"
            style={{ width: `${avgPercent}%` }}
          />
        </div>
      )}

      {expanded && (
        <ul className="max-h-56 divide-y divide-white/5 overflow-y-auto px-2 pb-1.5">
          {items.slice(0, 12).map((item) => {
            const pct = item.status === "done" ? 100 : item.percent;
            const showBytes = item.totalBytes > 0 && item.unit !== "files";
            return (
              <li key={item.id} className="flex flex-col gap-1 px-1.5 py-2">
                <div className="flex items-center gap-2">
                  {item.status === "downloading" ? (
                    <Download size={12} className="shrink-0 text-accent" />
                  ) : item.status === "done" ? (
                    <CheckCircle2 size={12} className="shrink-0 text-emerald-400" />
                  ) : item.status === "error" ? (
                    <AlertCircle size={12} className="shrink-0 text-red-400" />
                  ) : item.status === "cancelled" ? (
                    <Ban size={12} className="shrink-0 text-zinc-400" />
                  ) : (
                    <span className="h-2 w-2 shrink-0 rounded-full bg-zinc-500" />
                  )}
                  <span className="shrink-0 rounded bg-white/10 px-1 py-px text-[9px] font-semibold text-zinc-300">
                    {TYPE_BADGE[item.type]}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-[11px] font-medium text-zinc-200">
                    {item.name}
                  </span>
                  <span className="shrink-0 text-[10px] tabular-nums text-zinc-300">
                    {item.status === "queued"
                      ? lang === "en"
                        ? "queued"
                        : "черга"
                      : item.status === "cancelled"
                        ? lang === "en"
                          ? "cancelled"
                          : "скасовано"
                        : item.status === "error"
                          ? "!"
                          : `${pct}%`}
                  </span>
                  {(item.status === "queued" || item.status === "downloading") && (
                    <button
                      type="button"
                      onClick={() => cancelDownload(item.id)}
                      className="rounded p-0.5 text-zinc-400 hover:bg-white/10 hover:text-amber-300"
                      aria-label={lang === "en" ? `Cancel ${item.name}` : `Скасувати ${item.name}`}
                      title={lang === "en" ? "Cancel" : "Скасувати"}
                    >
                      <X size={11} />
                    </button>
                  )}
                  {(item.status === "error" || item.status === "cancelled") && (
                    <button
                      type="button"
                      onClick={() => retryDownload(item.id)}
                      className="rounded p-0.5 text-zinc-400 hover:bg-white/10 hover:text-accent"
                      aria-label={lang === "en" ? `Retry ${item.name}` : `Повторити ${item.name}`}
                      title={lang === "en" ? "Retry" : "Повторити"}
                    >
                      <RotateCcw size={11} />
                    </button>
                  )}
                  {(item.status === "done" || item.status === "error" || item.status === "cancelled") && (
                    <button
                      type="button"
                      onClick={() => dismissDownload(item.id)}
                      className="text-zinc-500 hover:text-zinc-200"
                      aria-label={`Закрити ${item.name}`}
                    >
                      <X size={11} />
                    </button>
                  )}
                </div>
                {(item.status === "downloading" || item.status === "queued") && (
                  <div className="flex items-center gap-2">
                    <div className="h-1 flex-1 overflow-hidden rounded-full bg-white/10">
                      <div
                        className={`h-full rounded-full transition-[width] duration-150 ${
                          item.status === "queued" ? "bg-zinc-500" : "bg-accent"
                        }`}
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                    {showBytes && (
                      <span className="shrink-0 text-[9px] tabular-nums text-muted">
                        {fmtBytes(item.downloadedBytes)} / {fmtBytes(item.totalBytes)}
                      </span>
                    )}
                    {item.unit === "files" && item.total && item.total > 0 && (
                      <span className="shrink-0 text-[9px] tabular-nums text-muted">
                        {item.current ?? 0} / {item.total}
                      </span>
                    )}
                  </div>
                )}
                {item.status === "error" && item.error && (
                  <p className="truncate text-[10px] text-red-400" title={item.error}>
                    {item.error}
                  </p>
                )}
              </li>
            );
          })}
          {items.length > 12 && (
            <li className="px-1.5 py-1 text-center text-[10px] text-muted">
              +{items.length - 12} {lang === "en" ? "more" : "ще"}
            </li>
          )}
        </ul>
      )}
    </div>
  );
}
