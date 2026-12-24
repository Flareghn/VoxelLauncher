import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { Camera, Copy, FolderOpen, ImageOff, X } from "lucide-react";
import { useT } from "../i18n";
import { api, type Shot } from "../lib/api";
import { useStore } from "../store";

export function GalleryView() {
  const { t, fmtError } = useT();
  const { config } = useStore();
  const [shots, setShots] = useState<Shot[]>([]);
  const [preview, setPreview] = useState<{ shot: Shot; url: string } | null>(null);
  const [copied, setCopied] = useState("");
  const [note, setNote] = useState("");

  useEffect(() => {
    if (!config?.active_instance) return;
    api
      .listScreenshots(config.active_instance)
      .then(setShots)
      .catch(() => setShots([]));
  }, [config?.active_instance]);

  useEffect(() => {
    if (!preview) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setPreview(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [preview]);

  const open = async (shot: Shot) => {
    try {
      setPreview({ shot, url: await api.readImageB64(shot.path) });
    } catch {
      setNote(t("galleryOpenError"));
    }
  };

  if (!config?.active_instance) {
    return <div className="card grid place-items-center p-10 text-sm text-muted">{t("galleryNeedInstance")}</div>;
  }

  const mbUnit = t("unitMb");

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center justify-between">
        <h2 className="flex items-center gap-2 font-display text-base font-semibold">
          <Camera size={18} className="text-accent" />
          {t("galleryTitle")}
        </h2>
        <button
          className="btn"
          onClick={() => void api.openFolder(`${config.root_dir}\\instances\\${config.active_instance}\\screenshots`)}
        >
          <FolderOpen size={16} />
          {t("openFolder")}
        </button>
      </div>

      {note && <p className="text-xs text-amber-400">{note}</p>}

      {shots.length === 0 ? (
        <div className="card grid place-items-center gap-2 p-12 text-center text-sm text-muted">
          <ImageOff size={28} className="opacity-40" />
          {t("galleryEmpty")}
        </div>
      ) : (
        <div className="grid grid-cols-4 gap-3">
          {shots.map((s) => (
            <motion.button
              key={s.path}
              whileHover={{ y: -2 }}
              className="card group overflow-hidden p-0 text-left"
              onClick={() => void open(s)}
            >
              <div className="grid aspect-video place-items-center bg-black/30">
                <Camera size={20} className="text-muted opacity-50 transition-opacity group-hover:opacity-100" />
              </div>
              <div className="p-2">
                <div className="truncate text-xs font-medium">{s.name}</div>
                <div className="text-[10px] text-muted">{s.size_mb.toFixed(2)} {mbUnit}</div>
              </div>
            </motion.button>
          ))}
        </div>
      )}

      <AnimatePresence>
        {preview && (
          <motion.div
            className="fixed inset-x-0 bottom-0 top-9 z-50 grid place-items-center bg-black/80 p-8"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            onClick={() => setPreview(null)}
          >
            <motion.img
              src={preview.url}
              alt={preview.shot.name}
              className="max-h-[85vh] max-w-full rounded-xl shadow-glow"
              initial={{ scale: 0.96 }}
              animate={{ scale: 1 }}
              onClick={(e) => e.stopPropagation()}
            />
            <div className="absolute bottom-6 flex gap-2" onClick={(e) => e.stopPropagation()}>
              <button
                className="btn"
                onClick={async () => {
                  try {
                    await api.copyImageClipboard(preview.shot.path);
                    setCopied(t("galleryCopied"));
                  } catch (e) {
                    setCopied(fmtError(e));
                  }
                  window.setTimeout(() => setCopied(""), 2000);
                }}
              >
                <Copy size={15} />
                {t("galleryCopyImage")}
              </button>
              <button className="btn" onClick={() => void api.openFolder(preview.shot.path)}>
                <FolderOpen size={15} />
                {t("showInFolder")}
              </button>
              <button className="btn" onClick={() => setPreview(null)}>
                <X size={15} />
                {t("close")}
              </button>
            </div>
            {copied && <div className="absolute top-6 rounded-lg bg-emerald-400/15 px-3 py-1.5 text-xs text-emerald-300">{copied}</div>}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
