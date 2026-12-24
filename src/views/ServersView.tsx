import { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Copy,
  FolderOpen,
  Loader2,
  MonitorPlay,
  Play,
  Plus,
  RotateCw,
  Save,
  Square,
  Trash2,
} from "lucide-react";
import { api, type McServer } from "../lib/api";
import { useStore } from "../store";
import { pickFile } from "../lib/api";
import { PROP_FIELDS, STATUS_LABEL, fmtRam, fmtStats, propsToMap, type ServerStatus as S } from "../lib/server-helpers";
import { SERVER_CORES } from "../lib/store-catalog";
import { useT } from "../i18n";

export function ServersView() {
  const {
    servers,
    serverStatus,
    systemRamMb,
    refreshServers,
    quickCreateServer,
    pollServerStats,
  } = useStore();
  const { t, fmtError } = useT();

  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [mc, setMc] = useState("1.21.1");
  const [core, setCore] = useState("paper");
  const [ramGb, setRamGb] = useState(4);
  const [port, setPort] = useState(25565);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [versions, setVersions] = useState<string[]>([]);
  const [versionsLoading, setVersionsLoading] = useState(true);
  const [localIp, setLocalIp] = useState<string | null>(null);

  useEffect(() => {
    void refreshServers();
    void api.serverLocalIp().then(setLocalIp).catch(() => {});
  }, [refreshServers]);

  useEffect(() => {
    let cancelled = false;
    setVersionsLoading(true);
    void api
      .serverCoreVersions(core)
      .then((list) => {
        if (cancelled) return;
        setVersions(list);
        setMc((cur) => (list.includes(cur) ? cur : (list[0] ?? "1.21.1")));
      })
      .catch(() => {
        if (cancelled) return;
        setVersions([]);
      })
      .finally(() => {
        if (!cancelled) setVersionsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [core]);

  useEffect(() => {
    const running = servers.filter((s) => serverStatus[s.id] && serverStatus[s.id] !== "offline");
    if (running.length === 0) return;
    const timer = window.setInterval(() => {
      for (const s of running) void pollServerStats(s.id);
    }, 2000);
    return () => window.clearInterval(timer);
  }, [servers, serverStatus, pollServerStats]);

  const maxRamGb = Math.max(1, Math.floor(systemRamMb / 1024));

  const create = async () => {
    const numPort = Math.trunc(port);
    if (!Number.isFinite(numPort) || numPort < 1024 || numPort > 65535) {
      setNotice({ text: "Порт має бути в діапазоні 1024–65535", error: true });
      return;
    }
    if (servers.some((s) => s.port === numPort)) {
      setNotice({ text: `Порт ${numPort} уже використовується іншим сервером`, error: true });
      return;
    }
    setCreating(true);
    setNotice(null);
    try {
      await quickCreateServer(name || t("srvNamePlaceholder"), mc, core, ramGb * 1024, numPort);
      setNotice({ text: t("srvCreatedNotice"), error: false });
      setName("");
    } catch (e) {
      setNotice({ text: fmtError(e), error: true });
    } finally {
      setCreating(false);
    }
  };

  return (
    <div className="flex flex-col gap-4">
      <section className="card p-4">
        <h2 className="font-display text-base font-semibold">{t("srvCreateTitle")}</h2>
        <p className="mt-1 text-xs text-muted">
          {t("srvCreateHint")}
        </p>
        <div className="mt-3 grid grid-cols-2 gap-2.5 md:grid-cols-5">
          <label className="col-span-2 flex flex-col gap-1 text-xs text-muted md:col-span-1">
            {t("srvNameLabel")}
            <input className="field" placeholder={t("srvNamePlaceholder")} value={name} maxLength={40} onChange={(e) => setName(e.target.value)} />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted">
            {t("srvMcLabel")}
            <select
              className="field"
              value={mc}
              disabled={versionsLoading}
              onChange={(e) => setMc(e.target.value)}
            >
              {versionsLoading ? (
                <option value={mc}>{t("srvLoadingVersions")}</option>
              ) : (
                <>
                  {versions.length === 0 && <option value="1.21.1">1.21.1</option>}
                  {versions.map((v) => (
                    <option key={v} value={v}>
                      {v}
                    </option>
                  ))}
                </>
              )}
            </select>
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted">
            {t("srvCoreLabel")}
            <select className="field" value={core} onChange={(e) => setCore(e.target.value)}>
              {SERVER_CORES.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.label}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted">
            RAM: {ramGb} {t("unitGb")}
            <input
              type="range"
              min={1}
              max={Math.min(8, maxRamGb)}
              step={1}
              value={ramGb}
              onChange={(e) => setRamGb(Number(e.target.value))}
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-muted">
            {t("srvPortLabel")}
            <input className="field" type="number" min={1024} max={65535} value={port} onChange={(e) => setPort(Number(e.target.value))} />
          </label>
        </div>
        <button className="btn-accent mt-3" disabled={creating || versionsLoading} onClick={() => void create()}>
          {creating ? <Loader2 size={16} className="animate-spin" /> : <Plus size={16} />}
          {creating ? t("srvCreatingBtn") : t("srvCreateBtn")}
        </button>
        {notice && <p className={`mt-2 text-sm ${notice.error ? "text-red-400" : "text-emerald-400"}`}>{notice.text}</p>}
      </section>

      {servers.length === 0 ? (
        <div className="card p-6 text-sm text-muted">{t("srvEmpty")}</div>
      ) : (
        servers.map((s) => <ServerCard key={s.id} srv={s} />)
      )}

      {localIp && (
        <p className="text-xs text-muted">
          {t("srvLocalIpHint")} <span className="text-zinc-300">{localIp}</span>
        </p>
      )}
    </div>
  );
}

function ServerCard({ srv }: { srv: McServer }) {
  const { serverStatus, serverStats, serverLogs, serverStop, serverStart, serverRestart, removeServer, serverSend } = useStore();
  const { t } = useT();
  const status: S = serverStatus[srv.id] ?? "offline";
  const stats = serverStats[srv.id];
  const logs = serverLogs[srv.id] ?? [];
  const [cmd, setCmd] = useState("");
  const [cmdHistory, setCmdHistory] = useState<string[]>([]);
  const [histIdx, setHistIdx] = useState<number>(-1);
  const [copied, setCopied] = useState(false);
  const [tab, setTab] = useState<"console" | "props" | "files">("console");
  const coreDef = SERVER_CORES.find((c) => c.id === srv.core);
  const st = STATUS_LABEL[status] ?? STATUS_LABEL.offline;
  const statusText: Record<S, string> = {
    offline: t("srvStatusOffline"),
    starting: t("srvStatusStarting"),
    online: t("srvStatusOnline"),
    stopping: t("srvStatusStopping"),
    restarting: t("srvStatusRestarting"),
  };
  const addr = `localhost:${srv.port}`;
  const isBusy = status === "starting" || status === "stopping" || status === "restarting";
  const canSendCmd = status === "online" || status === "starting";

  const copyAddr = async () => {
    try {
      await navigator.clipboard.writeText(addr);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      /* clipboard unavailable */
    }
  };

  const send = () => {
    const line = cmd.trim();
    if (!line || !canSendCmd) return;
    setCmdHistory((prev) => (prev[prev.length - 1] === line ? prev : [...prev.slice(-49), line]));
    setHistIdx(-1);
    setCmd("");
    void serverSend(srv.id, line).catch((e) => console.warn("serverSend:", e));
  };

  const onCmdKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      send();
    } else if (e.key === "ArrowUp") {
      if (cmdHistory.length === 0) return;
      e.preventDefault();
      const nextIdx = histIdx === -1 ? cmdHistory.length - 1 : Math.max(0, histIdx - 1);
      setHistIdx(nextIdx);
      setCmd(cmdHistory[nextIdx]);
    } else if (e.key === "ArrowDown") {
      if (histIdx === -1) return;
      e.preventDefault();
      if (histIdx >= cmdHistory.length - 1) {
        setHistIdx(-1);
        setCmd("");
      } else {
        const nextIdx = histIdx + 1;
        setHistIdx(nextIdx);
        setCmd(cmdHistory[nextIdx]);
      }
    }
  };

  return (
    <section className="card p-4">
      <div className="flex flex-wrap items-center gap-3">
        <span className={`h-2.5 w-2.5 shrink-0 rounded-full ${st.dot}`} data-testid={`server-status-${srv.id}`} />
        <h2 className="font-display text-base font-semibold">{srv.name}</h2>
        <span className="rounded-full bg-white/10 px-2 py-0.5 text-[10px] font-bold uppercase tracking-wide">{srv.core}</span>
        <span className="text-xs text-muted">{srv.mc_version}</span>
        <span className="text-xs text-muted">{statusText[status] ?? st.text}</span>
        {stats && <span className="text-xs tabular-nums text-muted">{fmtStats(stats.ramMb, stats.cpu)}</span>}
        <div className="ml-auto flex items-center gap-2">
          <span className="rounded-lg border border-white/10 bg-white/5 px-2 py-1 text-xs tabular-nums">{addr}</span>
          <button className="btn !p-1.5" title={t("srvCopyAddrTitle")} aria-label={t("srvCopyAddrTitle")} onClick={() => void copyAddr()}>
            {copied ? <Check size={14} className="text-emerald-400" /> : <Copy size={14} />}
          </button>
        </div>
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-2">
        <button
          className="btn-accent"
          disabled={status !== "offline"}
          onClick={() => void serverStart(srv.id).catch((e) => alert(String(e)))}
        >
          <Play size={15} />
          {t("srvStart")}
        </button>
        <button
          className="btn"
          disabled={status === "offline" || status === "stopping" || status === "restarting"}
          onClick={() => void serverStop(srv.id).catch((e) => alert(String(e)))}
        >
          <Square size={15} />
          {t("srvStop")}
        </button>
        <button
          className="btn"
          disabled={status === "offline" || isBusy}
          onClick={() => void serverRestart(srv.id).catch((e) => alert(String(e)))}
        >
          <RotateCw size={15} className={status === "restarting" ? "animate-spin" : ""} />
          {t("srvRestart")}
        </button>
        <button className="btn" onClick={() => void api.serverOpenFolder(srv.id).catch((e) => alert(String(e)))}>
          <FolderOpen size={15} />
          {t("srvOpenFolder")}
        </button>
        <button
          className="btn !text-red-400 ml-auto"
          title={t("srvDeleteTitle")}
          onClick={() => {
            if (window.confirm(t("srvDeleteConfirm", { name: srv.name }))) void removeServer(srv.id).catch((e) => alert(String(e)));
          }}
        >
          <Trash2 size={15} />
        </button>
        <span className="text-xs text-muted">
          {t("srvRamPortMeta", { ram: fmtRam(srv.ram_mb), port: srv.port })}
        </span>
      </div>

      <div className="mt-3 flex gap-1.5 border-b border-white/10 pb-2">
        {(
          [
            { id: "console", label: t("srvTabConsole") },
            { id: "props", label: t("srvTabPropsFull") },
            { id: "files", label: coreDef?.files === "plugins" ? t("srvTabPlugins") : t("srvTabMods") },
          ] as const
        ).map((tb) => (
          <button
            key={tb.id}
            onClick={() => setTab(tb.id)}
            className={`rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
              tab === tb.id ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
            }`}
          >
            {tb.label}
          </button>
        ))}
      </div>

      {tab === "console" && (
        <div className="mt-3 flex flex-col gap-2">
          <ServerConsole id={srv.id} logs={logs} />
          <div className="flex gap-2">
            <input
              className="field"
              placeholder={t("srvCmdPlaceholder")}
              value={cmd}
              disabled={!canSendCmd}
              onChange={(e) => {
                setCmd(e.target.value);
                setHistIdx(-1);
              }}
              onKeyDown={onCmdKeyDown}
            />
            <button className="btn-accent shrink-0" disabled={!canSendCmd || !cmd.trim()} onClick={send}>
              <MonitorPlay size={15} />
              {t("srvCmdSend")}
            </button>
          </div>
        </div>
      )}

      {tab === "props" && <ServerProps id={srv.id} port={srv.port} />}
      {tab === "files" && <ServerFiles id={srv.id} core={srv.core} />}
    </section>
  );
}

function ServerConsole({ id, logs }: { id: string; logs: { line: string; stream: string }[] }) {
  const { serverLogs, clearServerLogs } = useStore();
  const { t } = useT();
  const boxRef = useRef<HTMLDivElement>(null);
  const tail = useMemo(() => logs.slice(-250), [logs]);
  useEffect(() => {
    boxRef.current?.scrollTo({ top: boxRef.current.scrollHeight });
  }, [tail.length]);
  useEffect(() => {
    if ((serverLogs[id] ?? []).length === 0) {
      void api
        .serverLogs(id)
        .then((text) => {
          if (!text.trim()) return;
          const lines = text.split("\n").slice(-200);
          useStore.setState((s) => ({
            serverLogs: {
              ...s.serverLogs,
              [id]: lines.map((line) => ({ line, stream: "stdout" as const })),
            },
          }));
        })
        .catch(() => {});
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between">
        <span className="text-xs text-muted">{t("srvLiveOutput")}</span>
        <button className="btn !px-2 !py-1 text-xs" onClick={() => clearServerLogs(id)}>
          {t("clear")}
        </button>
      </div>
      <div
        ref={boxRef}
        className="light-dark-surface max-h-72 min-h-40 overflow-y-auto rounded-xl border border-white/10 bg-black/40 p-3 font-mono text-[11px] leading-relaxed text-zinc-300"
      >
        {tail.length === 0 ? (
          <span className="text-zinc-500">{t("srvConsoleEmpty")}</span>
        ) : (
          tail.map((l, i) => (
            <div key={i} className={l.stream === "stderr" ? "text-red-300" : l.stream === "launcher" ? "text-accent" : ""}>
              {l.line}
            </div>
          ))
        )}
      </div>
    </div>
  );
}

function ServerProps({ id, port }: { id: string; port: number }) {
  const { t, lang } = useT();
  const [props, setProps] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    void api
      .serverPropsGet(id)
      .then((pairs) => setProps(propsToMap(pairs)))
      .catch(() => {});
  }, [id]);

  const set = (key: string, value: string) => {
    setProps((p) => ({ ...p, [key]: value }));
    setSaved(false);
  };

  const save = async () => {
    setSaving(true);
    try {
      await api.serverPropsSave(id, Object.entries(props) as [string, string][]);
      setSaved(true);
      window.setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      alert(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="mt-3 flex flex-col gap-3">
      <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2">
        {PROP_FIELDS.map((f) => {
          const value = props[f.key] ?? "";
          const fieldLabel = lang === "en" ? f.labelEn : f.label;
          const fieldHint = lang === "en" ? f.hintEn : f.hint;
          if (f.type === "toggle") {
            const on = value === "true";
            return (
              <div key={f.key} className="flex items-center justify-between gap-3 rounded-lg border border-white/10 bg-white/[0.03] px-3 py-2">
                <span className="text-xs text-zinc-300">
                  {fieldLabel}
                  {fieldHint && <span className="block text-[10px] text-muted">{fieldHint}</span>}
                </span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={on}
                  aria-label={fieldLabel}
                  onClick={() => set(f.key, on ? "false" : "true")}
                  className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full p-0.5 transition-colors duration-200 ${
                    on ? "bg-accent" : "bg-[var(--control-bg)] ring-1 ring-inset ring-[var(--control-border)]"
                  }`}
                >
                  <span
                    className={`block h-5 w-5 rounded-full bg-white shadow-sm transition-transform duration-200 ease-[cubic-bezier(0.32,0.72,0,1)] ${
                      on ? "translate-x-5" : "translate-x-0"
                    }`}
                  />
                </button>
              </div>
            );
          }
          if (f.type === "select") {
            return (
              <label key={f.key} className="flex flex-col gap-1 text-xs text-muted">
                {fieldLabel}
                <select className="field" value={value} onChange={(e) => set(f.key, e.target.value)}>
                  {f.options?.map((o) => (
                    <option key={o.value} value={o.value}>
                      {lang === "en" ? o.labelEn : o.label}
                    </option>
                  ))}
                </select>
              </label>
            );
          }
          return (
            <label key={f.key} className="flex flex-col gap-1 text-xs text-muted">
              {fieldLabel}
              <input
                className="field"
                type={f.type === "number" ? "number" : "text"}
                value={f.key === "server-port" && !value ? String(port) : value}
                onChange={(e) => set(f.key, e.target.value)}
              />
            </label>
          );
        })}
      </div>
      <button className="btn-accent w-fit" disabled={saving} onClick={() => void save()}>
        {saving ? <Loader2 size={15} className="animate-spin" /> : <Save size={15} />}
        {saved ? t("savedCheck") : t("srvPropsSave")}
      </button>
      <p className="text-xs text-muted">{t("srvPropsAfterRestart")}</p>
    </div>
  );
}

function ServerFiles({ id, core }: { id: string; core: string }) {
  const { t } = useT();
  const coreDef = SERVER_CORES.find((c) => c.id === core);
  const isPlugins = coreDef?.files === "plugins";
  const [files, setFiles] = useState<{ name: string; size: number; enabled: boolean }[]>([]);
  const [busy, setBusy] = useState(false);

  const refresh = async () => setFiles(await api.serverListFiles(id).catch(() => []));
  useEffect(() => {
    void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const add = async () => {
    const path = await pickFile(isPlugins ? t("srvPickPlugin") : t("srvPickMod"), ["jar", "zip"]);
    if (!path) return;
    setBusy(true);
    try {
      await api.serverAddFile(id, path as string);
      await refresh();
    } catch (e) {
      alert(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mt-3 flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <button className="btn-accent" disabled={busy} onClick={() => void add()}>
          {busy ? <Loader2 size={15} className="animate-spin" /> : <Plus size={15} />}
          {isPlugins ? t("srvAddPlugin") : t("srvAddMod")}
        </button>
        <span className="text-xs text-muted">
          {t("srvFolderFilesCount", { dir: isPlugins ? "plugins/" : "mods/", count: files.length })}
        </span>
      </div>
      {files.length === 0 ? (
        <p className="text-sm text-muted">{t("srvEmptyFolder")}</p>
      ) : (
        <ul className="flex flex-col gap-1.5">
          {files.map((f) => (
            <li key={f.name} className="flex items-center gap-3 rounded-lg border border-white/5 px-3 py-2">
              <span className="min-w-0 flex-1 truncate text-sm">{f.name}</span>
              <span className="text-xs text-muted">{Math.max(1, Math.round(f.size / 1024))} {t("unitKb")}</span>
              <button
                className="btn !p-1.5 hover:!text-red-400"
                title={t("delete")}
                aria-label={t("delete")}
                onClick={async () => {
                  try {
                    await api.serverDeleteFile(id, f.name);
                    await refresh();
                  } catch (e) {
                    console.warn("serverDeleteFile:", e);
                  }
                }}
              >
                <Trash2 size={14} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
