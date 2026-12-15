import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { Check, Copy, Download, FileArchive, PackageOpen, Upload, X } from "lucide-react";
import { api, pickFile, pickSave } from "../lib/api";
import { IOS_BACKDROP_TRANSITION, IOS_MODAL_MOTION } from "../lib/motion";
import { useStore } from "../store";
import { useT } from "../i18n";

export function ModpackExporterModal() {
  const { exporterOpen, setExporterOpen, config, setImportWarning } = useStore();
  const { t, fmtError } = useT();
  const [mode, setMode] = useState<"mrpack" | "zip">("mrpack");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<string>("");
  const [warnings, setWarnings] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [tab, setTab] = useState<"export" | "share">("export");
  const [code, setCode] = useState("");
  const [copied, setCopied] = useState(false);
  const [importCode, setImportCode] = useState("");
  const [importName, setImportName] = useState("");
  const [importMsg, setImportMsg] = useState("");
  const [failed, setFailed] = useState<string[]>([]);
  const [importPath, setImportPath] = useState<string | null>(null);

  const close = () => {
    setExporterOpen(false);
    setResult("");
    setWarnings([]);
    setError("");
    setCode("");
    setImportMsg("");
    setFailed([]);
  };

  useEffect(() => {
    if (!exporterOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [exporterOpen]);

  if (!config) return null;

  const doExport = async () => {
    const inst = config.instances.find((i) => i.id === config.active_instance);
    if (!inst) return;
    const path = await pickSave(t("exportPickTitle"), mode === "mrpack" ? ["mrpack"] : ["zip"]);
    if (!path) return;
    setBusy(true);
    setError("");
    setResult("");
    try {
      const r = await api.exportModpack(inst.id, mode, path as string);
      setResult(r.path);
      setWarnings(r.warnings);
    } catch (e) {
      setError(fmtError(e));
    } finally {
      setBusy(false);
    }
  };

  const doShareCode = async () => {
    setBusy(true);
    setError("");
    setCode("");
    try {
      setCode(await api.createShareCode(config.active_instance));
    } catch (e) {
      setError(fmtError(e));
    } finally {
      setBusy(false);
    }
  };

  const runImport = async (kind: "code" | "file", filePath?: string) => {
    setBusy(true);
    setError("");
    setImportMsg("");
    setFailed([]);
    try {
      const pathToUse = filePath ?? importPath;
      const r =
        kind === "code"
          ? await api.importShareCode(importCode, importName)
          : await api.importModpackFile(pathToUse as string, importName);
      const fresh = await api.getConfig();
      useStore.setState({ config: fresh });
      const failedStr = r.failed.length ? t("exportImportFailedInline", { count: r.failed.length }) : "";
      setImportMsg(t("exportImportDone", { name: r.instance.name, installed: r.installed, failed: failedStr }));
      setFailed(r.failed);
      setImportCode("");
      setImportPath(null);
    } catch (e) {
      setError(fmtError(e));
    } finally {
      setBusy(false);
    }
  };

  const doImport = async () => {
    if (!importCode.trim()) return;
    setImportWarning(true, () => void runImport("code"));
  };

  const doImportFile = async () => {
    const p = await pickFile(t("exportPickFileTitle"), ["mrpack", "zip"]);
    if (!p) return;
    setImportPath(p);
    setImportWarning(true, () => void runImport("file", p));
  };

  return (
    <AnimatePresence>
      {exporterOpen && (
        <motion.div
          className="fixed inset-x-0 bottom-0 top-9 z-50 grid place-items-center bg-black/60 p-4 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={IOS_BACKDROP_TRANSITION}
          onMouseDown={(e) => e.target === e.currentTarget && close()}
        >
          <motion.div
            className="card max-h-[82vh] w-[600px] max-w-[94vw] overflow-y-auto bg-surface p-6 shadow-glow"
            initial={IOS_MODAL_MOTION.initial}
            animate={IOS_MODAL_MOTION.animate}
            exit={IOS_MODAL_MOTION.exit}
            transition={IOS_MODAL_MOTION.transition}
          >
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-3">
                <span className="grid h-10 w-10 place-items-center rounded-xl bg-accent/15 text-accent">
                  <PackageOpen size={20} />
                </span>
                <div>
                  <h2 className="font-display text-lg font-semibold">{t("exportTitle")}</h2>
                  <p className="text-xs text-muted">{t("exportSub")}</p>
                </div>
              </div>
              <button className="btn !p-2" onClick={close} aria-label={t("close")}>
                <X size={16} />
              </button>
            </div>

            <div className="mt-4 flex gap-2">
              {(["export", "share"] as const).map((tb) => (
                <button
                  key={tb}
                  onClick={() => setTab(tb)}
                  className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors ${
                    tab === tb ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
                  }`}
                >
                  {tb === "export" ? t("exportTabFile") : t("exportTabShare")}
                </button>
              ))}
            </div>

            {tab === "export" ? (
              <div className="mt-4 flex flex-col gap-4">
                <div className="flex gap-2">
                  <button
                    onClick={() => setMode("mrpack")}
                    className={`flex-1 rounded-xl border p-3 text-left transition-colors ${
                      mode === "mrpack" ? "border-accent/50 bg-accent/10" : "border-white/10 hover:bg-white/5"
                    }`}
                  >
                    <div className="text-sm font-medium">.mrpack (Modrinth)</div>
                    <div className="mt-0.5 text-xs text-muted">{t("exportMrpackDesc")}</div>
                  </button>
                  <button
                    onClick={() => setMode("zip")}
                    className={`flex-1 rounded-xl border p-3 text-left transition-colors ${
                      mode === "zip" ? "border-accent/50 bg-accent/10" : "border-white/10 hover:bg-white/5"
                    }`}
                  >
                    <div className="text-sm font-medium">.zip ({t("offline").toLowerCase()})</div>
                    <div className="mt-0.5 text-xs text-muted">{t("exportZipDesc")}</div>
                  </button>
                </div>
                <p className="text-xs text-muted">
                  {t("exportExcludeHint")}
                </p>
                <button className="btn-accent" disabled={busy} onClick={() => void doExport()}>
                  {busy ? <FileArchive size={16} className="animate-pulse" /> : <Download size={16} />}
                  {busy ? t("exportCompressing") : t("exportChooseAndSave")}
                </button>
              </div>
            ) : (
              <div className="mt-4 flex flex-col gap-4">
                <div>
                  <button className="btn-accent" disabled={busy} onClick={() => void doShareCode()}>
                    <Copy size={16} />
                    {t("exportCreateCode")}
                  </button>
                  {code && (
                    <div className="mt-3 rounded-xl border border-white/10 bg-white/[0.03] p-3">
                      <p className="break-all font-mono text-[11px] leading-relaxed text-zinc-300">{code}</p>
                      <button
                        className="btn mt-2"
                        onClick={async () => {
                          await navigator.clipboard.writeText(code);
                          setCopied(true);
                          window.setTimeout(() => setCopied(false), 1500);
                        }}
                      >
                        {copied ? <Check size={15} className="text-emerald-400" /> : <Copy size={15} />}
                        {copied ? t("copied") : t("exportCopyCode")}
                      </button>
                    </div>
                  )}
                </div>
                <div className="border-t border-white/10 pt-4">
                  <p className="text-sm font-medium">{t("exportImportTitle")}</p>
                  <p className="mt-0.5 text-xs text-muted">
                    {t("exportImportDesc")}
                  </p>
                  <textarea
                    className="field mt-2 h-20 resize-none font-mono text-xs"
                    placeholder="VX1-…"
                    value={importCode}
                    onChange={(e) => setImportCode(e.target.value)}
                  />
                  <div className="mt-2 flex gap-2">
                    <input
                      className="field flex-1"
                      placeholder={t("exportImportNamePlaceholder")}
                      value={importName}
                      onChange={(e) => setImportName(e.target.value)}
                    />
                    <button className="btn-accent shrink-0" disabled={busy || !importCode.trim()} onClick={() => void doImport()}>
                      {t("exportImportBtn")}
                    </button>
                  </div>
                  <button className="btn mt-2 w-full" disabled={busy} onClick={() => void doImportFile()}>
                    <Upload size={15} />
                    {t("exportChooseFile")}
                  </button>
                  {importPath && (
                    <p className="mt-1 truncate text-[11px] text-muted">{t("exportChosenFile", { path: importPath })}</p>
                  )}
                  {importMsg && <p className="mt-2 text-xs text-emerald-400">{importMsg}</p>}
                  {failed.length > 0 && (
                    <div className="mt-2 rounded-xl border border-amber-400/30 bg-amber-400/10 p-2">
                      <p className="text-[11px] font-medium text-amber-300">{t("exportImportFailed", { count: failed.length })}</p>
                      <ul className="mt-1 max-h-24 list-inside list-disc overflow-y-auto text-[11px] text-amber-200/80">
                        {failed.map((f, i) => (
                          <li key={i} className="truncate">{f}</li>
                        ))}
                      </ul>
                    </div>
                  )}
                </div>
              </div>
            )}

            {result && (
              <div className="mt-4 rounded-xl border border-emerald-400/30 bg-emerald-400/10 p-3 text-xs text-emerald-300">
                <p className="font-medium">{t("exportDone", { path: result })}</p>
                {warnings.length > 0 && (
                  <ul className="mt-1 list-inside list-disc text-amber-300">
                    {warnings.map((w, i) => (
                      <li key={i}>{w}</li>
                    ))}
                  </ul>
                )}
              </div>
            )}
            {error && <p className="mt-4 text-xs text-red-400">{error}</p>}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
