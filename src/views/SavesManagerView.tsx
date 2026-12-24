import { useCallback, useEffect, useState } from "react";
import { Archive, ArchiveRestore, Check, Copy, FolderOpen, Globe, History, Loader2, Trash2 } from "lucide-react";
import { api, type BackupInfo, type World } from "../lib/api";
import { useStore } from "../store";
import { useT } from "../i18n";

export function SavesManagerView() {
  const { config } = useStore();
  const { t, fmtError } = useT();
  const [worlds, setWorlds] = useState<World[]>([]);
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const [backupDir, setBackupDir] = useState("");
  const [openingFolder, setOpeningFolder] = useState(false);
  const [copiedPath, setCopiedPath] = useState(false);
  const [busy, setBusy] = useState("");
  const [note, setNote] = useState<{ text: string; error: boolean } | null>(null);

  const id = config?.active_instance ?? "";

  const refresh = useCallback(() => {
    if (!id) {
      setWorlds([]);
      setBackups([]);
      setBackupDir("");
      return;
    }
    api.listWorlds(id).then(setWorlds).catch(() => setWorlds([]));
    api.listWorldBackups(id).then(setBackups).catch(() => setBackups([]));
    api.worldBackupsDir(id).then(setBackupDir).catch(() => setBackupDir(""));
  }, [id]);

  useEffect(refresh, [refresh]);

  const openBackupsFolder = async () => {
    if (!id || openingFolder) return;
    setOpeningFolder(true);
    setNote(null);
    try {
      await api.openWorldBackupsFolder(id);
    } catch (e) {
      setNote({ text: fmtError(e), error: true });
    } finally {
      setOpeningFolder(false);
    }
  };

  const copyBackupPath = async () => {
    if (!backupDir) return;
    try {
      await navigator.clipboard.writeText(backupDir);
      setCopiedPath(true);
      window.setTimeout(() => setCopiedPath(false), 1500);
    } catch (e) {
      setNote({ text: fmtError(e), error: true });
    }
  };

  const backup = async (w: World) => {
    setBusy(w.folder);
    setNote(null);
    try {
      await api.backupWorld(id, w.folder);
      setNote({ text: t("savesBackupCreated", { name: w.name }), error: false });
      refresh();
    } catch (e) {
      setNote({ text: fmtError(e), error: true });
    } finally {
      setBusy("");
    }
  };

  const restore = async (b: BackupInfo) => {
    setBusy(b.file_name);
    setNote(null);
    try {
      await api.restoreWorldBackup(id, b.path);
      setNote({ text: t("savesRestored", { name: b.world }), error: false });
      refresh();
    } catch (e) {
      setNote({ text: fmtError(e), error: true });
    } finally {
      setBusy("");
    }
  };

  const remove = async (b: BackupInfo) => {
    try {
      await api.deleteWorldBackup(b.path);
      refresh();
    } catch (e) {
      setNote({ text: fmtError(e), error: true });
    }
  };

  if (!id) {
    return <div className="card grid place-items-center p-10 text-sm text-muted">{t("savesNeedInstance")}</div>;
  }

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center justify-between">
        <h2 className="flex items-center gap-2 font-display text-base font-semibold">
          <Globe size={18} className="text-accent" />
          {t("savesTitle")}
        </h2>
        <button
          className="btn"
          onClick={async () => {
            setBusy("all");
            setNote(null);
            try {
              const n = await api.backupAllWorlds(id);
              setNote({ text: t("savesBackupAllDone", { count: n }), error: false });
              refresh();
            } catch (e) {
              setNote({ text: fmtError(e), error: true });
            } finally {
              setBusy("");
            }
          }}
          disabled={!!busy}
        >
          {busy === "all" ? <Loader2 size={16} className="animate-spin" /> : <History size={16} />}
          {t("savesBackupAllBtn")}
        </button>
      </div>
      {note && <p className={`text-xs ${note.error ? "text-red-400" : "text-emerald-400"}`}>{note.text}</p>}

      {worlds.length === 0 ? (
        <div className="card p-8 text-center text-sm text-muted">{t("savesWorldsEmpty")}</div>
      ) : (
        <div className="grid grid-cols-3 gap-3">
          {worlds.map((w) => (
            <div key={w.folder} className="card overflow-hidden p-0">
              <div className="grid aspect-video place-items-center bg-black/30">
                {w.icon ? (
                  <img src={w.icon} alt={w.name} className="h-full w-full object-cover" />
                ) : (
                  <Globe size={24} className="text-muted opacity-40" />
                )}
              </div>
              <div className="p-3">
                <div className="truncate text-sm font-medium">{w.name}</div>
                <div className="mt-0.5 text-[11px] text-muted">
                  {w.game_mode} · {w.size_mb.toFixed(1)} {t("unitMb")}
                  {w.version && ` · ${w.version}`}
                </div>
                <div className="text-[11px] text-muted">{t("savesLastPlayed", { date: w.last_played })}</div>
                <button className="btn mt-2 w-full justify-center text-xs" disabled={!!busy} onClick={() => void backup(w)}>
                  {busy === w.folder ? <Loader2 size={14} className="animate-spin" /> : <Archive size={14} />}
                  {t("savesBackupBtn")}
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      <section>
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-medium text-muted">{t("savesBackupsTitle", { count: backups.length })}</h3>
          <button
            type="button"
            className="btn shrink-0 text-xs"
            disabled={openingFolder}
            onClick={() => void openBackupsFolder()}
          >
            {openingFolder ? <Loader2 size={14} className="animate-spin" /> : <FolderOpen size={14} />}
            {t("openFolder")}
          </button>
        </div>
        {backupDir && (
          <div className="mb-2 flex items-center gap-2 rounded-lg border border-white/10 bg-white/[0.03] px-2.5 py-1.5">
            <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted" title={backupDir}>
              {backupDir}
            </span>
            <button
              type="button"
              className="btn shrink-0 !p-1"
              title={copiedPath ? t("copied") : t("copy")}
              aria-label={copiedPath ? t("copied") : t("copy")}
              onClick={() => void copyBackupPath()}
            >
              {copiedPath ? <Check size={13} className="text-emerald-400" /> : <Copy size={13} />}
            </button>
          </div>
        )}
        {backups.length === 0 ? (
          <div className="card p-4 text-xs text-muted">{t("savesBackupsHintEmpty")}</div>
        ) : (
          <ul className="flex flex-col gap-2">
            {backups.map((b) => (
              <li key={b.path} className="card flex items-center gap-3 p-3">
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm font-medium">{b.file_name}</div>
                  <div className="text-[11px] text-muted">
                    {b.world} · {b.size_mb.toFixed(2)} {t("unitMb")} · {b.created}
                  </div>
                </div>
                <button className="btn shrink-0" disabled={!!busy} onClick={() => void restore(b)}>
                  {busy === b.file_name ? <Loader2 size={14} className="animate-spin" /> : <ArchiveRestore size={14} />}
                  {t("savesRestoreBtn")}
                </button>
                <button
                  className="btn shrink-0 !p-2 hover:!text-red-400"
                  title={t("savesDeleteBackupTitle")}
                  aria-label={t("savesDeleteBackupTitle")}
                  onClick={() => void remove(b)}
                >
                  <Trash2 size={14} />
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
