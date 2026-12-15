import { useCallback, useEffect, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "framer-motion";
import { Bug, FileImage, Github, Send, Trash2, Upload, X } from "lucide-react";
import { useT } from "../i18n";
import { api, pickFile } from "../lib/api";
import { IOS_BACKDROP_TRANSITION, IOS_MODAL_MOTION } from "../lib/motion";
import { useStore } from "../store";

const LAUNCHER_VERSION = "0.1.8-BETA";
const TELEGRAM_URL = "https://t.me/voxel_mc";
const GITHUB_NEW_ISSUE_URL = "https://github.com/Flareghn/voxeler/issues/new";
const ALLOWED_EXTS = ["png", "jpg", "jpeg", "webp", "mp4", "webm", "mov"];

interface AttachedMedia {
  name: string;
  sizeBytes?: number;
  path?: string;
  fromClipboard?: boolean;
}

interface Props {
  open: boolean;
  onClose: () => void;
}

function formatSize(bytes?: number): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function BugReportModal({ open, onClose }: Props) {
  const { t } = useT();
  const { config, view } = useStore();
  const inst = config?.instances.find((i) => i.id === config.active_instance);

  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [includeTech, setIncludeTech] = useState(true);
  const [media, setMedia] = useState<AttachedMedia | null>(null);
  const [dragActive, setDragActive] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  const screenRes = useMemo(() => {
    if (typeof window === "undefined") return "1920×1080";
    return `${window.screen.width}×${window.screen.height}`;
  }, []);

  const techLines = useMemo(
    () => [
      `- **${t("bugTechLauncher")}:** ${LAUNCHER_VERSION}`,
      `- **${t("bugTechTab")}:** ${view}`,
      `- **${t("bugTechMc")}:** ${inst?.mc_version || "—"}`,
      `- **${t("bugTechLoader")}:** ${inst?.loader || "—"}`,
      `- **${t("bugTechScreen")}:** ${screenRes}`,
    ],
    [inst?.loader, inst?.mc_version, screenRes, t, view],
  );

  // Закриття по Escape
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  // Вставка скріншота з буфера обміну по Ctrl+V
  useEffect(() => {
    if (!open) return;
    const onPaste = (e: ClipboardEvent) => {
      const items = e.clipboardData?.items;
      if (!items) return;
      for (const item of Array.from(items)) {
        if (item.kind === "file" && (item.type.startsWith("image/") || item.type.startsWith("video/"))) {
          const file = item.getAsFile();
          if (file) {
            e.preventDefault();
            setMedia({
              name: file.name || `${t("bugMediaPastedName")}.png`,
              sizeBytes: file.size,
              fromClipboard: true,
            });
            setNotice("");
            break;
          }
        }
      }
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [open, t]);

  const handlePickFile = useCallback(async () => {
    const picked = await pickFile(t("bugMediaPickerTitle"), ALLOWED_EXTS);
    if (!picked) return;
    const name = picked.split(/[\\/]/).pop() || picked;
    setMedia({ name, path: picked });
    setNotice("");
  }, [t]);

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setDragActive(false);
    const file = e.dataTransfer.files?.[0];
    if (!file) return;
    const ext = file.name.split(".").pop()?.toLowerCase() ?? "";
    if (!ALLOWED_EXTS.includes(ext)) return;
    const filePath = (file as File & { path?: string }).path;
    setMedia({ name: file.name, sizeBytes: file.size, path: filePath });
    setNotice("");
  };

  const buildReportBody = (forGithub: boolean) => {
    const cleanDesc = description.trim() || "—";
    const parts: string[] = [];
    if (!forGithub) {
      parts.push(`🐞 **${title.trim()}**`, "");
    }
    parts.push("### Опис / Description", cleanDesc);
    if (includeTech) {
      parts.push("", "### Технічні дані / Environment", ...techLines);
    }
    if (forGithub) {
      parts.push(
        "",
        "### Скріншот або відео / Screenshot or video",
        media
          ? `<!-- Перетягніть файл «${media.name}» сюди / Drag and drop «${media.name}» here -->`
          : "<!-- Перетягніть скріншот або відео сюди / Drag and drop screenshot or video here -->",
      );
    } else if (media) {
      parts.push("", `📎 Медіа: ${media.name}`);
    }
    return parts.join("\n");
  };

  const handleSendTelegram = async () => {
    if (!title.trim()) {
      setError(t("bugTitleRequired"));
      return;
    }
    setError("");
    const text = buildReportBody(false);
    await navigator.clipboard.writeText(text).catch(() => {});
    if (media?.path) {
      void api.openFolder(media.path).catch(() => {});
    }
    void api.openExternalUrl(TELEGRAM_URL).catch(() => {});
    setNotice(media && !media.path ? t("bugTelegramCopiedPasteHint") : t("bugTelegramCopied"));
  };

  const handleCreateGithub = async () => {
    if (!title.trim()) {
      setError(t("bugTitleRequired"));
      return;
    }
    setError("");
    const body = buildReportBody(true);
    await navigator.clipboard.writeText(body).catch(() => {});
    const url = `${GITHUB_NEW_ISSUE_URL}?title=${encodeURIComponent(title.trim())}&body=${encodeURIComponent(body)}`;
    void api.openExternalUrl(url).catch(() => {});
    setNotice(t("bugGithubOpened"));
  };

  const content = (
    <AnimatePresence>
      {open && (
        <motion.div
          className="fixed inset-x-0 bottom-0 top-9 z-50 grid place-items-center bg-black/60 p-4 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={IOS_BACKDROP_TRANSITION}
          onMouseDown={(e) => e.target === e.currentTarget && onClose()}
        >
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label={t("bugReportTitle")}
            initial={IOS_MODAL_MOTION.initial}
            animate={IOS_MODAL_MOTION.animate}
            exit={IOS_MODAL_MOTION.exit}
            transition={IOS_MODAL_MOTION.transition}
            className="glass flex max-h-[84vh] w-[580px] max-w-[94vw] flex-col overflow-hidden rounded-2xl border border-white/10 bg-surface/95 shadow-glow backdrop-blur-xl"
          >
            <div className="flex items-center justify-between gap-3 border-b border-white/10 px-5 py-4">
              <div className="flex items-center gap-3">
                <span className="grid h-9 w-9 place-items-center rounded-xl bg-accent/15 text-accent">
                  <Bug size={18} />
                </span>
                <div>
                  <h2 className="font-display text-base font-semibold">{t("bugReportTitle")}</h2>
                  <p className="text-xs text-muted">{t("bugReportSubtitle")}</p>
                </div>
              </div>
              <button type="button" className="btn !p-1.5" onClick={onClose} aria-label={t("close")}>
                <X size={16} />
              </button>
            </div>

            <div className="flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto px-5 py-4">
              <label className="flex flex-col gap-1.5 text-xs font-medium text-zinc-300">
                <span>
                  {t("bugTitleLabel")} <span className="text-red-400">*</span>
                </span>
                <input
                  className="field text-sm"
                  placeholder={t("bugTitlePlaceholder")}
                  maxLength={120}
                  value={title}
                  onChange={(e) => {
                    setTitle(e.target.value);
                    if (error) setError("");
                  }}
                />
              </label>

              <label className="flex flex-col gap-1.5 text-xs font-medium text-zinc-300">
                <span>{t("bugDescLabel")}</span>
                <textarea
                  rows={4}
                  className="field resize-y text-xs leading-relaxed"
                  placeholder={t("bugDescPlaceholder")}
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                />
              </label>

              <div className="flex flex-col gap-1.5">
                <span className="text-xs font-medium text-zinc-300">{t("bugMediaLabel")}</span>
                <div
                  onDragOver={(e) => {
                    e.preventDefault();
                    setDragActive(true);
                  }}
                  onDragLeave={() => setDragActive(false)}
                  onDrop={handleDrop}
                  className={`flex flex-col gap-2 rounded-xl border border-dashed p-3 transition-colors ${
                    dragActive ? "border-accent bg-accent/10" : "border-white/15 bg-white/[0.02]"
                  }`}
                >
                  {media ? (
                    <div className="flex items-center justify-between gap-2 rounded-lg bg-white/5 px-3 py-2">
                      <div className="flex min-w-0 items-center gap-2">
                        <FileImage size={16} className="shrink-0 text-accent" />
                        <span className="truncate text-xs font-medium">{media.name}</span>
                        {media.sizeBytes ? (
                          <span className="shrink-0 text-[11px] text-muted">{formatSize(media.sizeBytes)}</span>
                        ) : null}
                      </div>
                      <button
                        type="button"
                        className="btn !p-1 text-zinc-400 hover:text-red-400"
                        onClick={() => setMedia(null)}
                        aria-label={t("clear")}
                      >
                        <Trash2 size={14} />
                      </button>
                    </div>
                  ) : (
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="min-w-0">
                        <p className="text-xs text-zinc-300">{t("bugMediaDropHint")}</p>
                        <p className="text-[10px] text-muted">{t("bugMediaFormats")}</p>
                      </div>
                      <button type="button" className="btn shrink-0 text-xs" onClick={() => void handlePickFile()}>
                        <Upload size={14} />
                        {t("bugMediaPickBtn")}
                      </button>
                    </div>
                  )}
                </div>
              </div>

              <div className="rounded-xl border border-white/10 bg-white/[0.03] p-3">
                <button
                  type="button"
                  role="switch"
                  aria-checked={includeTech}
                  onClick={() => setIncludeTech((v) => !v)}
                  className="flex w-full items-center justify-between gap-3 text-left"
                >
                  <span className="text-xs font-medium text-zinc-200">{t("bugTechToggle")}</span>
                  <span
                    className={`ios-switch-track relative flex h-5 w-9 shrink-0 items-center rounded-full px-0.5 ${
                      includeTech ? "bg-accent" : "bg-[var(--control-bg)] ring-1 ring-inset ring-[var(--control-border)]"
                    }`}
                  >
                    <span
                      className={`ios-switch-thumb h-4 w-4 rounded-full bg-white shadow-sm ${
                        includeTech ? "translate-x-4" : "translate-x-0"
                      }`}
                    />
                  </span>
                </button>
                {includeTech && (
                  <div className="mt-2.5 flex flex-wrap gap-1.5 text-[11px] text-muted">
                    <span className="rounded-md bg-white/5 px-2 py-0.5">{t("bugTechLauncher")}: {LAUNCHER_VERSION}</span>
                    <span className="rounded-md bg-white/5 px-2 py-0.5">{t("bugTechTab")}: {view}</span>
                    <span className="rounded-md bg-white/5 px-2 py-0.5">{t("bugTechMc")}: {inst?.mc_version || "—"}</span>
                    <span className="rounded-md bg-white/5 px-2 py-0.5">{t("bugTechLoader")}: {inst?.loader || "—"}</span>
                    <span className="rounded-md bg-white/5 px-2 py-0.5">{t("bugTechScreen")}: {screenRes}</span>
                  </div>
                )}
              </div>

              {error && <p className="text-xs text-red-400">{error}</p>}
              {notice && <p className="text-xs text-emerald-400">{notice}</p>}
            </div>

            <div className="flex flex-wrap items-center justify-end gap-2 border-t border-white/10 px-5 py-3.5">
              <button type="button" className="btn text-xs" onClick={() => void handleCreateGithub()}>
                <Github size={15} />
                {t("bugSendGithub")}
              </button>
              <button type="button" className="btn-accent text-xs" onClick={() => void handleSendTelegram()}>
                <Send size={15} />
                {t("bugSendTelegram")}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );

  if (typeof document === "undefined") return content;
  return createPortal(content, document.body);
}
