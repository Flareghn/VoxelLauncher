import { useEffect, useRef, useState, type ReactNode } from "react";
import { motion } from "framer-motion";
import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { ArrowDown, ArrowUp, Cpu, Download, FolderOpen, Loader2, Monitor, RefreshCw, RotateCcw, Sparkles, Trash2 } from "lucide-react";
import { IOS_SPRING_SNAPPY } from "../lib/motion";
import {
  api,
  DEFAULT_JVM_ARGS,
  FALLBACK_RESOLUTION,
  GC_PRESETS,
  pickFile,
  pickFolder,
  sanitizeResolution,
  type Config,
  type DashboardBlockConfig,
  type FriendsPosition,
  type GpuInfo,
  type SidebarPosition,
  type UsageItem,
  type WeatherMode,
} from "../lib/api";
import { ACCENT_PRESETS, fmtGb } from "../lib/theme";
import { loadThemeMode, saveThemeMode, applyThemeMode, type ThemeMode } from "../lib/themeMode";
import { useStore } from "../store";
import { useT } from "../i18n";

const DEFAULT_BLOCKS: DashboardBlockConfig[] = [
  { id: "hero", visible: true },
  { id: "quick_launch", visible: true },
  { id: "news", visible: true },
];

function Section({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <section className="card p-4">
      <h2 className="font-display text-base font-semibold">{title}</h2>
      {hint && <p className="mt-0.5 text-xs text-muted">{hint}</p>}
      <div className="mt-3 flex flex-col gap-3">{children}</div>
    </section>
  );
}

function Slider({
  label,
  mb,
  maxGb,
  onChange,
}: {
  label: string;
  mb: number;
  maxGb: number;
  onChange: (mb: number) => void;
}) {
  return (
    <div>
      <div className="mb-1.5 flex items-baseline justify-between text-sm">
        <span>{label}</span>
        <span className="font-medium tabular-nums text-accent">{fmtGb(mb)}</span>
      </div>
      <input
        type="range"
        min={1}
        max={maxGb}
        step={0.5}
        value={mb / 1024}
        onChange={(e) => onChange(Math.round(Number(e.target.value) * 1024))}
        className="w-full"
      />
    </div>
  );
}

type Gc = "g1" | "zgc" | "zgc-gen" | "shenandoah";

const GC_TOKEN = /^-XX:([+-]Use(G1|Z|Shenandoah|Parallel|Serial)GC|[+-]ZGenerational|G1\w*=.*|ShenandoahGC\w*=.*|MaxGCPauseMillis=.*|[+-]UnlockExperimentalVMOptions)$/;

function currentGc(args: string): Gc {
  if (args.includes("+UseZGC")) return args.includes("+ZGenerational") ? "zgc-gen" : "zgc";
  if (args.includes("+UseShenandoahGC")) return "shenandoah";
  return "g1";
}

function withGc(args: string, gc: Gc): string {
  const rest = args.split(/\s+/).filter((t) => t && !GC_TOKEN.test(t));
  const preset = gc === "g1" ? GC_PRESETS.g1 : gc === "zgc" ? "-XX:+UseZGC" : gc === "zgc-gen" ? GC_PRESETS.zgc : GC_PRESETS.shenandoah;
  return [...preset.split(" "), ...rest].join(" ");
}

function GpuSection() {
  const { config, updateConfig } = useStore();
  const { t } = useT();
  const [gpus, setGpus] = useState<GpuInfo[]>([]);
  const [cpuName, setCpuName] = useState("");

  useEffect(() => {
    api.listGpus().then(setGpus).catch(() => setGpus([]));
    api.cpuName().then(setCpuName).catch(() => setCpuName(""));
  }, []);

  if (!config) return null;
  const mode = config.gpu_mode || "auto";

  return (
    <Section
      title={t("setGpuTitle")}
      hint={t("setGpuHint")}
    >
      <div className="flex flex-wrap gap-2">
        {(
          [
            { id: "auto", label: t("setGpuAuto") },
            { id: "discrete", label: t("setGpuDiscrete") },
            { id: "integrated", label: t("setGpuIntegrated") },
          ] as const
        ).map((m) => (
          <button
            key={m.id}
            onClick={() => updateConfig({ gpu_mode: m.id })}
            className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors ${
              mode === m.id ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
            }`}
          >
            {m.label}
          </button>
        ))}
      </div>
      {gpus.length > 0 && (
        <ul className="flex flex-col gap-1">
          {gpus.map((g) => (
            <li key={g.name} className="flex items-center gap-2 rounded-lg border border-white/10 px-3 py-1.5 text-xs">
              <Cpu size={13} className={g.discrete ? "text-accent" : "text-muted"} />
              <span className="min-w-0 flex-1 truncate">{g.name}</span>
              <span className={`shrink-0 text-[10px] ${g.discrete ? "text-accent" : "text-muted"}`}>
                {g.discrete ? t("setGpuTagDiscrete") : t("setGpuTagIntegrated")}
              </span>
            </li>
          ))}
        </ul>
      )}
      {mode === "integrated" && (
        <p className={`text-xs ${gpus.some((g) => !g.discrete) ? "text-zinc-300" : "text-red-400"}`}>
          {gpus.some((g) => !g.discrete)
            ? t("setGpuYourCpu", { cpu: cpuName || gpus.find((g) => !g.discrete)?.name || t("setGpuIntegratedFallback") })
            : t("setGpuNoIntegrated")}
        </p>
      )}
    </Section>
  );
}

function CleanerSection() {
  const { config, updateConfig } = useStore();
  const { t, fmtError } = useT();
  const [items, setItems] = useState<UsageItem[]>([]);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [logsDaysDraft, setLogsDaysDraft] = useState(() => String(config?.cleaner_logs_days ?? 7));
  const [cacheMaxDraft, setCacheMaxDraft] = useState(() => String(config?.cleaner_cache_max_mb ?? 1024));

  useEffect(() => {
    if (config) {
      setLogsDaysDraft(String(config.cleaner_logs_days));
      setCacheMaxDraft(String(config.cleaner_cache_max_mb));
    }
  }, [config?.cleaner_logs_days, config?.cleaner_cache_max_mb]);

  if (!config) return null;

  const scan = async (preserveNote?: string) => {
    setBusy(true);
    try {
      const v = await api.cleanerScan();
      setItems(v);
      setSelected(new Set(v.map((it) => it.path)));
      if (preserveNote) {
        setNote(preserveNote);
      } else {
        setNote(v.length === 0 ? t("setCleanerAllClean") : "");
      }
    } catch (e) {
      setNote(fmtError(e));
    } finally {
      setBusy(false);
    }
  };

  const cleanAll = async () => {
    setBusy(true);
    try {
      const targets = selected.size > 0 ? [...selected] : items.map((it) => it.path);
      let freed = 0;
      let failedCount = 0;
      for (const p of targets) {
        try {
          freed += await api.cleanerDeleteItem(p);
        } catch {
          failedCount += 1;
        }
      }
      const freedMsg = t("setCleanerFreed", { mb: freed.toFixed(1) });
      const msg =
        failedCount > 0
          ? `${freedMsg} · Не вдалося видалити: ${failedCount}`
          : freedMsg;
      setNote(msg);
      await scan(msg);
    } finally {
      setBusy(false);
    }
  };

  const commitLogsDays = () => {
    const parsed = parseInt(logsDaysDraft, 10);
    const val = Number.isFinite(parsed) && parsed >= 1 ? parsed : 7;
    setLogsDaysDraft(String(val));
    updateConfig({ cleaner_logs_days: val });
  };

  const commitCacheMax = () => {
    const parsed = parseInt(cacheMaxDraft, 10);
    const val = Number.isFinite(parsed) && parsed >= 128 ? parsed : 1024;
    setCacheMaxDraft(String(val));
    updateConfig({ cleaner_cache_max_mb: val });
  };

  const toggle = (path: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  return (
    <Section title={t("setCleanerTitle")} hint={t("setCleanerHint")}>
      <button
        role="switch"
        aria-checked={config.cleaner_auto}
        onClick={() => updateConfig({ cleaner_auto: !config.cleaner_auto })}
        className="flex items-center justify-between rounded-xl border border-white/10 px-4 py-3 text-left transition-colors hover:bg-white/5"
      >
        <span>
          <span className="block text-sm font-medium">{t("setCleanerAutoTitle")}</span>
          <span className="block text-xs text-muted">{t("setCleanerAutoDesc")}</span>
        </span>
        <span className={`ios-switch-track relative flex h-6 w-11 shrink-0 items-center rounded-full px-0.5 ${config.cleaner_auto ? "bg-accent" : "bg-[var(--control-bg)] ring-1 ring-inset ring-[var(--control-border)]"}`}>
          <span
            className={`ios-switch-thumb h-5 w-5 rounded-full bg-white shadow-sm ${config.cleaner_auto ? "translate-x-5" : "translate-x-0"}`}
          />
        </span>
      </button>
      <div className="flex gap-3">
        <label className="flex flex-1 flex-col gap-1.5 text-xs text-muted">
          {t("setCleanerLogsDays")}
          <input
            className="field"
            inputMode="numeric"
            value={logsDaysDraft}
            onChange={(e) => setLogsDaysDraft(e.target.value.replace(/\D/g, ""))}
            onBlur={commitLogsDays}
            onKeyDown={(e) => e.key === "Enter" && commitLogsDays()}
          />
        </label>
        <label className="flex flex-1 flex-col gap-1.5 text-xs text-muted">
          {t("setCleanerCacheMax")}
          <input
            className="field"
            inputMode="numeric"
            value={cacheMaxDraft}
            onChange={(e) => setCacheMaxDraft(e.target.value.replace(/\D/g, ""))}
            onBlur={commitCacheMax}
            onKeyDown={(e) => e.key === "Enter" && commitCacheMax()}
          />
        </label>
      </div>
      <div className="flex gap-2">
        <button className="btn" disabled={busy} onClick={() => void scan()}>
          <Sparkles size={16} />
          {busy ? t("setCleanerScanning") : t("setCleanerScanBtn")}
        </button>
        <button
          className="btn"
          disabled={busy || items.length === 0}
          onClick={() => setSelected(new Set(items.map((it) => it.path)))}
        >
          {t("setCleanerSelectAll")}
        </button>
        <button
          className="btn"
          disabled={busy || items.length === 0}
          onClick={() => setSelected(new Set())}
        >
          {t("setCleanerUnselect")}
        </button>
        <button
          className="btn-accent"
          disabled={busy || items.length === 0 || selected.size === 0}
          onClick={() => void cleanAll()}
        >
          <Trash2 size={16} />
          {t("setCleanerCleanBtn")}
        </button>
      </div>
      {note && <p className="text-xs text-emerald-400">{note}</p>}
      {items.length > 0 && (
        <ul className="flex flex-col gap-1">
          {items.map((it) => (
            <li key={it.path} className="flex items-center gap-3 rounded-lg border border-white/10 px-3 py-2 text-xs">
              <input
                type="checkbox"
                checked={selected.has(it.path)}
                onChange={() => toggle(it.path)}
                className="h-4 w-4 shrink-0"
              />
              <span className="min-w-0 flex-1 truncate">{it.label}</span>
              <span className="shrink-0 text-muted tabular-nums">
                {t("setCleanerFilesCount", { mb: it.size_mb.toFixed(1), count: it.files })}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}

function IntegrationsSection() {
  const { config, updateConfig } = useStore();
  const { t } = useT();
  if (!config) return null;
  return (
    <Section title={t("setIntegrationsTitle")} hint={t("setIntegrationsHint")}>
      <input
        className="field font-mono"
        placeholder="$2a$10$…"
        value={config.curseforge_api_key}
        onChange={(e) => updateConfig({ curseforge_api_key: e.target.value })}
      />
      <label className="flex flex-col gap-1 text-xs text-muted">
        <span>{t("setMsClientIdLabel")}</span>
        <input
          className="field font-mono"
          placeholder="00000000-0000-0000-0000-000000000000"
          value={config.microsoft_client_id ?? ""}
          onChange={(e) => updateConfig({ microsoft_client_id: e.target.value })}
        />
        <span className="text-[11px] text-muted">{t("setMsClientIdHint")}</span>
      </label>
    </Section>
  );
}

export function hasRequiredJava(list: { major: number }[], requiredMajor: number): boolean {
  if (requiredMajor <= 8) {
    return list.some((j) => j.major === 8);
  }
  return list.some((j) => j.major >= requiredMajor);
}

export function SettingsView() {
  const { config, updateConfig, saved, java, javaChecked, detectJava, setRoot, systemRamMb } = useStore();
  const { t, lang, fmtError } = useT();
  const [monitor, setMonitor] = useState<[number, number] | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<number | null>(null);
  const [updateError, setUpdateError] = useState("");
  const [availableUpdate, setAvailableUpdate] = useState<{
    latest_version: string;
    download_url: string;
    asset_size: number;
    expected_sha256?: string;
    installer_url?: string;
    installer_size?: number;
    installer_sha256?: string;
  } | null>(null);
  const updateUnlistenRef = useRef<(() => void) | null>(null);
  const mountedRef = useRef(true);
  const [requiredMajor, setRequiredMajor] = useState<number | null>(null);
  const [installingJava, setInstallingJava] = useState(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      updateUnlistenRef.current?.();
      updateUnlistenRef.current = null;
    };
  }, []);

  const inst = config?.instances.find((i) => i.id === config.active_instance);
  const [updateStatus, setUpdateStatus] = useState("");
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => loadThemeMode());
  const [profileNotice, setProfileNotice] = useState("");
  const [applyingProfile, setApplyingProfile] = useState<string | null>(null);
  const [appVersion, setAppVersion] = useState("0.1.9 RELEASE");
  const [widthDraft, setWidthDraft] = useState(() =>
    String(config?.width ? config.width : FALLBACK_RESOLUTION[0]),
  );
  const [heightDraft, setHeightDraft] = useState(() =>
    String(config?.height ? config.height : FALLBACK_RESOLUTION[1]),
  );

  useEffect(() => {
    if (config) {
      setWidthDraft(String(config.width === 0 ? FALLBACK_RESOLUTION[0] : config.width));
      setHeightDraft(String(config.height === 0 ? FALLBACK_RESOLUTION[1] : config.height));
    }
  }, [config?.width, config?.height]);

  const commitResolution = (nextW = widthDraft, nextH = heightDraft) => {
    const [w, h] = sanitizeResolution(Number(nextW), Number(nextH));
    setWidthDraft(String(w));
    setHeightDraft(String(h));
    updateConfig({ width: w, height: h });
  };

  const weatherModes: { id: WeatherMode; label: string }[] = [
    { id: "off", label: t("setWeatherOff") },
    { id: "snow", label: t("setWeatherSnow") },
    { id: "blizzard", label: t("setWeatherBlizzard") },
    { id: "rain", label: t("setWeatherRain") },
    { id: "thunderstorm", label: t("setWeatherStorm") },
  ];

  const dashBlockLabels: Record<DashboardBlockConfig["id"], string> = {
    hero: t("setDashBlockHero"),
    quick_launch: t("setDashBlockQuickLaunch"),
    news: t("setDashBlockNews"),
  };

  const gcLabels: Record<Gc, string> = {
    g1: t("setGcDefault"),
    zgc: "ZGC",
    "zgc-gen": "Generational ZGC",
    shenandoah: "Shenandoah",
  };

  useEffect(() => {
    getVersion().then(setAppVersion).catch(() => {});
  }, []);

  useEffect(() => {
    api
      .monitorResolution()
      .then(([w, h]) => setMonitor(sanitizeResolution(w, h)))
      .catch(() => setMonitor(FALLBACK_RESOLUTION));
  }, []);

  useEffect(() => {
    if (inst) api.javaRequiredMajor(inst.mc_version).then(setRequiredMajor).catch(() => setRequiredMajor(null));
    else setRequiredMajor(null);
  }, [inst?.mc_version]);

  if (!config) return null;
  const maxGb = Math.max(2, Math.floor(systemRamMb / 1024));
  const gc = currentGc(config.jvm_args);

  return (
    <div className="flex flex-col gap-4 pb-2">
      <p className="text-right text-xs text-muted">{saved ? t("saved") : t("saving")}</p>

      <Section
        title={t("setHwProfileTitle")}
        hint={t("setHwProfileHint", {
          ram: fmtGb(systemRamMb),
          target: inst ? t("setHwProfileForInstance", { name: inst.name }) : t("setHwProfileForActive"),
        })}
      >
        <div className="grid grid-cols-3 gap-2.5">
          {(
            [
              { id: "potato", title: t("setHwPotato"), desc: t("setHwPotatoDesc") },
              { id: "balance", title: t("setHwBalance"), desc: t("setHwBalanceDesc") },
              { id: "ultra", title: t("setHwUltra"), desc: t("setHwUltraDesc") },
            ] as const
          ).map((p) => {
            const active = config.performance_profile === p.id;
            const busy = applyingProfile === p.id;
            return (
              <button
                key={p.id}
                disabled={applyingProfile !== null}
                onClick={async () => {
                  setApplyingProfile(p.id);
                  setProfileNotice("");
                  try {
                    const res = await api.applyHardwareProfile(inst?.id ?? "", p.id);
                    updateConfig({
                      ram_min_mb: res.ram_min_mb,
                      ram_max_mb: res.ram_max_mb,
                      jvm_args: res.jvm_args,
                      performance_profile: res.profile,
                    });
                    setProfileNotice(
                      `${res.summary}${res.options_updated ? t("setHwOptionsUpdated") : ""}`,
                    );
                  } catch (e) {
                    setProfileNotice(t("errorPrefix", { msg: fmtError(e) }));
                  } finally {
                    setApplyingProfile(null);
                  }
                }}
                className={`flex flex-col items-start gap-1 rounded-xl border p-3 text-left transition-colors ${
                  active
                    ? "border-accent/60 bg-accent/15 text-white shadow-glow-sm"
                    : "border-white/10 bg-white/[0.02] text-zinc-200 hover:bg-white/5"
                }`}
              >
                <span className="flex w-full items-center justify-between text-sm font-semibold">
                  {p.title}
                  {busy && <Loader2 size={14} className="animate-spin text-accent" />}
                </span>
                <span className="text-[11px] leading-snug text-muted">{p.desc}</span>
              </button>
            );
          })}
        </div>
        {profileNotice && <p className="text-xs text-emerald-400">{profileNotice}</p>}
      </Section>

      <Section
        title={t("setMemoryTitle")}
        hint={t("setMemoryHint", {
          total: fmtGb(systemRamMb),
          rec: fmtGb(Math.floor((systemRamMb * 0.7) / 512) * 512),
        })}
      >
        <Slider
          label={t("setMemoryMin")}
          maxGb={maxGb}
          mb={config.ram_min_mb}
          onChange={(mb) => updateConfig({ ram_min_mb: mb, ram_max_mb: Math.max(mb, config.ram_max_mb) })}
        />
        <Slider
          label={t("setMemoryMax")}
          maxGb={maxGb}
          mb={config.ram_max_mb}
          onChange={(mb) => updateConfig({ ram_max_mb: mb, ram_min_mb: Math.min(mb, config.ram_min_mb) })}
        />
      </Section>

      <Section title={t("setJavaTitle")} hint={t("setJavaHint")}>
        <div className="flex gap-2">
          <input
            className="field font-mono"
            placeholder={t("setJavaAuto")}
            value={config.java_path}
            onChange={(e) => updateConfig({ java_path: e.target.value })}
          />
          <button
            className="btn shrink-0"
            onClick={async () => {
              const p = await pickFile("Java", ["exe"]);
              if (p) updateConfig({ java_path: p as string });
            }}
          >
            <FolderOpen size={16} />
            {t("setJavaBrowse")}
          </button>
          <button className="btn shrink-0" onClick={() => void detectJava()}>
            <RefreshCw size={16} />
            {t("setJavaScan")}
          </button>
        </div>
        {javaChecked && java.length === 0 && (
          <p className="text-sm text-amber-400">{t("setJavaNotFoundHint")}</p>
        )}
        {java.length > 0 && (
          <ul className="flex flex-col gap-1.5">
            {java.map((j) => (
              <li key={j.path}>
                <button
                  onClick={() => updateConfig({ java_path: j.path })}
                  className={`flex w-full items-center justify-between gap-3 rounded-lg border px-3 py-2 text-left text-xs transition-colors hover:bg-white/5 ${
                    config.java_path === j.path ? "border-accent/40 bg-accent/10" : "border-white/10"
                  }`}
                >
                  <span className="font-medium">Java {j.major}</span>
                  <span className="truncate font-mono text-muted">{j.path}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
        {inst && requiredMajor !== null && (() => {
          const hasReq = hasRequiredJava(java, requiredMajor);
          return (
            <div
              className={`flex items-center justify-between gap-3 rounded-lg border px-3 py-2 text-xs ${
                hasReq ? "border-emerald-400/25 bg-emerald-400/10" : "border-white/10 bg-white/5"
              }`}
            >
              <span className={hasReq ? "text-emerald-300" : "text-muted"}>
                {hasReq
                  ? t("setJavaAlreadyInstalled")
                  : t("setJavaNeedMajor", { mc: inst.mc_version, major: requiredMajor })}
              </span>
              <button
                className={hasReq ? "btn !px-3 !py-1 text-xs" : "btn-accent !px-3 !py-1 text-xs"}
                disabled={installingJava}
                onClick={async () => {
                  setInstallingJava(true);
                  try {
                    await api.installJavaRuntime(requiredMajor, hasReq);
                    const freshCfg = await api.getConfig().catch(() => null);
                    if (freshCfg) useStore.setState({ config: freshCfg });
                    await detectJava();
                  } catch (e) {
                    alert(fmtError(e));
                  } finally {
                    setInstallingJava(false);
                    useStore.setState((s) => (s.phase === "checking" ? { phase: "idle", progress: 0, message: "" } : s));
                  }
                }}
              >
                {installingJava ? <Loader2 size={14} className="animate-spin" /> : null}
                {hasReq
                  ? t("setJavaRedownload")
                  : t("setJavaInstallMajor", { major: requiredMajor })}
              </button>
            </div>
          );
        })()}
      </Section>

      <Section title={t("setJvmTitle")} hint={t("setJvmHint")}>
        <div className="flex flex-wrap gap-2">
          {(Object.keys(gcLabels) as Gc[]).map((k) => (
            <button
              key={k}
              onClick={() => updateConfig({ jvm_args: withGc(config.jvm_args, k) })}
              className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors ${
                gc === k ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
              }`}
            >
              {gcLabels[k]}
            </button>
          ))}
        </div>
        <p className="-mt-2 text-xs text-muted">{t("setJvmZgcNote")}</p>
        <textarea
          className="field h-24 resize-none font-mono text-xs"
          spellCheck={false}
          value={config.jvm_args}
          onChange={(e) => updateConfig({ jvm_args: e.target.value })}
        />
        <div>
          <button className="btn" onClick={() => updateConfig({ jvm_args: DEFAULT_JVM_ARGS })}>
            <RotateCcw size={15} />
            {t("setJvmDefaultBtn")}
          </button>
        </div>
      </Section>

      <Section title={t("setWindowTitle")} hint={t("setWindowHint")}>
        <div className="flex items-center gap-3">
          <input
            className="field w-28"
            inputMode="numeric"
            aria-label={t("setWindowWidth")}
            value={widthDraft}
            onChange={(e) => setWidthDraft(e.target.value.replace(/\D/g, ""))}
            onBlur={() => commitResolution()}
            onKeyDown={(e) => e.key === "Enter" && commitResolution()}
          />
          <span className="text-muted">×</span>
          <input
            className="field w-28"
            inputMode="numeric"
            aria-label={t("setWindowHeight")}
            value={heightDraft}
            onChange={(e) => setHeightDraft(e.target.value.replace(/\D/g, ""))}
            onBlur={() => commitResolution()}
            onKeyDown={(e) => e.key === "Enter" && commitResolution()}
          />
        </div>
        {monitor && (
          <div className="flex items-center justify-between rounded-xl border border-white/10 px-3 py-2 text-xs">
            <span className="flex items-center gap-2 text-muted">
              <Monitor size={13} />
              {t("setWindowMonitor")}{" "}
              <span className="font-medium tabular-nums text-zinc-200">
                {monitor[0]} × {monitor[1]}
              </span>
            </span>
            <button
              className="btn !px-2.5 !py-1 !text-xs"
              onClick={() => {
                const [w, h] = sanitizeResolution(monitor[0], monitor[1]);
                updateConfig({ width: w, height: h });
              }}
            >
              {t("setWindowApplyMonitor")}
            </button>
          </div>
        )}
        {!monitor && <p className="text-xs text-muted">{t("setWindowDetecting")}</p>}
      </Section>

      <Section title={t("setGameDirTitle")} hint={t("setGameDirHint")}>
        <div className="flex gap-2">
          <input className="field font-mono" readOnly value={config.root_dir} />
          <button
            className="btn shrink-0"
            onClick={async () => {
              const dir = await pickFolder();
              if (dir) await setRoot(dir as string);
            }}
          >
            <FolderOpen size={16} />
            {t("setGameDirChange")}
          </button>
          <button className="btn shrink-0" onClick={() => void api.openFolder()}>
            {t("setGameDirOpen")}
          </button>
        </div>
      </Section>

      <GpuSection />
      <CleanerSection />
      <IntegrationsSection />

      <Section title={t("setAppearanceTitle")} hint={t("setAppearanceHint")}>
        {/* 0. Language switcher */}
        <div className="flex items-center justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.03] px-3.5 py-2.5">
          <span className="text-sm font-medium">{t("setLanguageLabel")}</span>
          <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5">
            {(
              [
                { id: "uk", label: "Українська" },
                { id: "en", label: "English" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                onClick={() => updateConfig({ language: opt.id })}
                className={`rounded-md px-3 py-1 text-xs font-medium transition-colors ${
                  lang === opt.id ? "bg-accent text-white" : "text-muted hover:text-white"
                }`}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>

        {/* 1. Quick presets */}
        <div className="flex flex-col gap-2">
          <span className="text-xs font-medium text-zinc-300">{t("setPresetsLabel")}</span>
          <div className="flex flex-wrap gap-2">
            {(
              [
                {
                  label: t("setPresetWinter"),
                  patch: {
                    winter_theme: true,
                    weather_mode: "snow" as WeatherMode,
                    weather_density: 65,
                    weather_speed: 1.0,
                    weather_wind: 0.15,
                    weather_opacity: 0.85,
                    weather_fps: 30 as const,
                    sidebar_position: "left" as SidebarPosition,
                    sidebar_compact: false,
                    friends_position: "right" as FriendsPosition,
                    accent: "#5b8def",
                    accent_color: "#5b8def",
                    card_opacity: 0.78,
                    glass_blur: 10,
                    border_radius: 16,
                  },
                },
                {
                  label: t("setPresetDock"),
                  patch: {
                    sidebar_position: "bottom" as SidebarPosition,
                    sidebar_compact: false,
                    friends_position: "right" as FriendsPosition,
                    accent: "#0047ab",
                    accent_color: "#0047ab",
                    card_opacity: 0.72,
                    glass_blur: 14,
                    border_radius: 20,
                  },
                },
                {
                  label: t("setPresetMinimal"),
                  patch: {
                    winter_theme: false,
                    weather_mode: "off" as WeatherMode,
                    sidebar_position: "left" as SidebarPosition,
                    sidebar_compact: true,
                    friends_position: "right" as FriendsPosition,
                    card_opacity: 0.94,
                    glass_blur: 0,
                    border_radius: 10,
                  },
                },
                {
                  label: t("setPresetReset"),
                  patch: {
                    winter_theme: true,
                    weather_mode: "snow" as WeatherMode,
                    weather_density: 55,
                    weather_speed: 1.0,
                    weather_wind: 0.15,
                    weather_opacity: 0.85,
                    weather_fps: 30 as const,
                    sidebar_position: "left" as SidebarPosition,
                    sidebar_compact: false,
                    friends_position: "right" as FriendsPosition,
                    accent: "#7d29c2",
                    accent_color: "#7d29c2",
                    card_opacity: 0.78,
                    glass_blur: 10,
                    border_radius: 16,
                    dashboard_blocks: DEFAULT_BLOCKS,
                  },
                  resetDark: true,
                },
              ] as { label: string; patch: Partial<Config>; resetDark?: boolean }[]
            ).map((preset) => (
              <button
                key={preset.label}
                className="btn !px-3 !py-1.5 text-xs"
                onClick={() => {
                  if (preset.resetDark) {
                    setThemeMode("dark");
                    saveThemeMode("dark");
                    applyThemeMode("dark");
                  }
                  updateConfig(preset.patch);
                }}
              >
                {preset.label}
              </button>
            ))}
          </div>
        </div>

        {/* 2. Atmosphere & weather */}
        <div className="flex flex-col gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-3.5">
          <div className="flex items-center justify-between gap-2">
            <div>
              <span className="block text-sm font-medium">{t("setWeatherTitle")}</span>
              <span className="block text-xs text-muted">{t("setWeatherDesc")}</span>
            </div>
            <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5">
              {([30, 60] as const).map((fps) => {
                const active = (config.weather_fps ?? 30) === fps;
                return (
                  <button
                    key={fps}
                    onClick={() => updateConfig({ weather_fps: fps })}
                    className={`relative rounded-md px-2.5 py-1 text-xs font-medium transition-colors active:scale-95 ${
                      active ? "text-white" : "text-muted hover:text-white"
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="settings-fps-pill"
                        className="absolute inset-0 rounded-md bg-accent"
                        transition={IOS_SPRING_SNAPPY}
                      />
                    )}
                    <span className="relative z-10">{fps} FPS</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="flex flex-wrap gap-1.5">
            {weatherModes.map((m) => {
              const active = (config.weather_mode ?? "snow") === m.id;
              return (
                <button
                  key={m.id}
                  onClick={() => updateConfig({ weather_mode: m.id })}
                  className={`relative rounded-lg border px-3 py-1.5 text-xs font-medium transition-colors active:scale-[0.97] ${
                    active ? "border-accent/50 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
                  }`}
                >
                  {active && (
                    <motion.span
                      layoutId="settings-weather-pill"
                      className="absolute inset-0 rounded-lg bg-accent/15"
                      transition={IOS_SPRING_SNAPPY}
                    />
                  )}
                  <span className="relative z-10">{m.label}</span>
                </button>
              );
            })}
          </div>

          {(config.weather_mode ?? "snow") !== "off" && (
            <div className="grid grid-cols-2 gap-x-5 gap-y-3 pt-1">
              <label className="flex flex-col gap-1 text-xs text-muted">
                <span className="flex justify-between">
                  <span>{t("setWeatherDensity")}</span>
                  <span className="tabular-nums text-zinc-200">{config.weather_density ?? 55}</span>
                </span>
                <input
                  type="range"
                  min={10}
                  max={200}
                  step={5}
                  value={config.weather_density ?? 55}
                  onChange={(e) => updateConfig({ weather_density: Number(e.target.value) })}
                />
              </label>

              <label className="flex flex-col gap-1 text-xs text-muted">
                <span className="flex justify-between">
                  <span>{t("setWeatherSpeed")}</span>
                  <span className="tabular-nums text-zinc-200">{(config.weather_speed ?? 1.0).toFixed(1)}×</span>
                </span>
                <input
                  type="range"
                  min={0.3}
                  max={2.5}
                  step={0.1}
                  value={config.weather_speed ?? 1.0}
                  onChange={(e) => updateConfig({ weather_speed: Number(e.target.value) })}
                />
              </label>

              <label className="flex flex-col gap-1 text-xs text-muted">
                <span className="flex justify-between">
                  <span>{t("setWeatherWind")}</span>
                  <span className="tabular-nums text-zinc-200">{Math.round((config.weather_wind ?? 0.15) * 100)}%</span>
                </span>
                <input
                  type="range"
                  min={-1}
                  max={1}
                  step={0.05}
                  value={config.weather_wind ?? 0.15}
                  onChange={(e) => updateConfig({ weather_wind: Number(e.target.value) })}
                />
              </label>

              <label className="flex flex-col gap-1 text-xs text-muted">
                <span className="flex justify-between">
                  <span>{t("setWeatherOpacity")}</span>
                  <span className="tabular-nums text-zinc-200">{Math.round((config.weather_opacity ?? 0.85) * 100)}%</span>
                </span>
                <input
                  type="range"
                  min={0.15}
                  max={1}
                  step={0.05}
                  value={config.weather_opacity ?? 0.85}
                  onChange={(e) => updateConfig({ weather_opacity: Number(e.target.value) })}
                />
              </label>
            </div>
          )}
        </div>

        {/* 3. Panel layout */}
        <div className="flex flex-col gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-3.5">
          <span className="text-sm font-medium">{t("setLayoutTitle")}</span>

          <div className="flex items-center justify-between gap-3">
            <span className="text-xs text-muted">{t("setSidebarPos")}</span>
            <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5">
              {(
                [
                  { id: "left", label: t("setPosLeft") },
                  { id: "right", label: t("setPosRight") },
                  { id: "bottom", label: t("setPosBottomDock") },
                ] as { id: SidebarPosition; label: string }[]
              ).map((pos) => {
                const active = (config.sidebar_position ?? "left") === pos.id;
                return (
                  <button
                    key={pos.id}
                    onClick={() => updateConfig({ sidebar_position: pos.id })}
                    className={`relative rounded-md px-2.5 py-1 text-xs font-medium transition-colors active:scale-95 ${
                      active ? "text-white" : "text-muted hover:text-white"
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="settings-sidebar-pill"
                        className="absolute inset-0 rounded-md bg-accent"
                        transition={IOS_SPRING_SNAPPY}
                      />
                    )}
                    <span className="relative z-10">{pos.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {(config.sidebar_position ?? "left") !== "bottom" && (
            <button
              role="switch"
              aria-checked={config.sidebar_compact ?? false}
              onClick={() => updateConfig({ sidebar_compact: !(config.sidebar_compact ?? false) })}
              className="flex items-center justify-between rounded-xl border border-white/10 px-3.5 py-2.5 text-left transition-colors hover:bg-white/5 active:scale-[0.99]"
            >
              <span>
                <span className="block text-xs font-medium text-zinc-200">{t("setCompactMenuTitle")}</span>
                <span className="block text-[11px] text-muted">{t("setCompactMenuDesc")}</span>
              </span>
              <span className={`ios-switch-track relative flex h-5 w-9 shrink-0 items-center rounded-full px-0.5 ${config.sidebar_compact ? "bg-accent" : "bg-[var(--control-bg)] ring-1 ring-inset ring-[var(--control-border)]"}`}>
                <span
                  className={`ios-switch-thumb h-4 w-4 rounded-full bg-white shadow-sm ${config.sidebar_compact ? "translate-x-4" : "translate-x-0"}`}
                />
              </span>
            </button>
          )}

          <div className="flex items-center justify-between gap-3">
            <span className="text-xs text-muted">{t("setFriendsPos")}</span>
            <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5">
              {(
                [
                  { id: "right", label: t("setPosRight") },
                  { id: "left", label: t("setPosLeft") },
                  { id: "hidden", label: t("setPosHide") },
                ] as { id: FriendsPosition; label: string }[]
              ).map((pos) => {
                const active = (config.friends_position ?? "right") === pos.id;
                return (
                  <button
                    key={pos.id}
                    onClick={() => updateConfig({ friends_position: pos.id })}
                    className={`relative rounded-md px-2.5 py-1 text-xs font-medium transition-colors active:scale-95 ${
                      active ? "text-white" : "text-muted hover:text-white"
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="settings-friends-pill"
                        className="absolute inset-0 rounded-md bg-accent"
                        transition={IOS_SPRING_SNAPPY}
                      />
                    )}
                    <span className="relative z-10">{pos.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="flex items-center justify-between gap-3">
            <span className="text-xs text-muted">{t("setThemeModeLabel")}</span>
            <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5">
              {(["dark", "light"] as ThemeMode[]).map((m) => {
                const active = themeMode === m;
                return (
                  <button
                    key={m}
                    onClick={() => { setThemeMode(m); saveThemeMode(m); applyThemeMode(m); }}
                    className={`relative rounded-md px-2.5 py-1 text-xs font-medium transition-colors active:scale-95 ${active ? "text-white" : "text-muted hover:text-white"}`}
                  >
                    {active && (
                      <motion.span
                        layoutId="settings-theme-pill"
                        className="absolute inset-0 rounded-md bg-accent"
                        transition={IOS_SPRING_SNAPPY}
                      />
                    )}
                    <span className="relative z-10">{m === "dark" ? t("setThemeDark") : t("setThemeLight")}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <button
            role="switch"
            aria-checked={config.winter_theme}
            onClick={() => updateConfig({ winter_theme: !config.winter_theme })}
            className="flex items-center justify-between rounded-xl border border-white/10 px-3.5 py-2.5 text-left transition-colors hover:bg-white/5 active:scale-[0.99]"
          >
            <span>
              <span className="block text-xs font-medium text-zinc-200">{t("setWinterThemeTitle")}</span>
              <span className="block text-[11px] text-muted">{t("setWinterThemeDesc")}</span>
            </span>
            <span className={`ios-switch-track relative flex h-5 w-9 shrink-0 items-center rounded-full px-0.5 ${config.winter_theme ? "bg-accent" : "bg-[var(--control-bg)] ring-1 ring-inset ring-[var(--control-border)]"}`}>
              <span
                className={`ios-switch-thumb h-4 w-4 rounded-full bg-white shadow-sm ${config.winter_theme ? "translate-x-4" : "translate-x-0"}`}
              />
            </span>
          </button>
        </div>

        {/* 4. Color & shape */}
        <div className="flex flex-col gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-3.5">
          <span className="text-sm font-medium">{t("setColorShapeTitle")}</span>

          <div className="flex flex-wrap items-center gap-2.5">
            {ACCENT_PRESETS.map((p) => {
              const activeAccent = (config.accent_color || config.accent).toLowerCase() === p.hex.toLowerCase();
              const label = lang === "en" ? p.nameEn : p.name;
              return (
                <button
                  key={p.hex}
                  title={label}
                  aria-label={label}
                  onClick={() => updateConfig({ accent: p.hex, accent_color: p.hex })}
                  className={`h-7 w-7 rounded-full border-2 transition-transform hover:scale-110 ${
                    activeAccent ? "border-white ring-2 ring-accent/40" : "border-transparent"
                  }`}
                  style={{ background: p.hex }}
                />
              );
            })}
          </div>

          <div className="grid grid-cols-3 gap-4 pt-1">
            <label className="flex flex-col gap-1 text-xs text-muted">
              <span className="flex justify-between">
                <span>{t("setBorderRadius")}</span>
                <span className="tabular-nums text-zinc-200">{config.border_radius ?? 16} px</span>
              </span>
              <input
                type="range"
                min={6}
                max={22}
                step={1}
                value={config.border_radius ?? 16}
                onChange={(e) => updateConfig({ border_radius: Number(e.target.value) })}
              />
            </label>

            <label className="flex flex-col gap-1 text-xs text-muted">
              <span className="flex justify-between">
                <span>{t("setCardOpacity")}</span>
                <span className="tabular-nums text-zinc-200">{Math.round((config.card_opacity ?? 0.78) * 100)}%</span>
              </span>
              <input
                type="range"
                min={0.4}
                max={1}
                step={0.02}
                value={config.card_opacity ?? 0.78}
                onChange={(e) => updateConfig({ card_opacity: Number(e.target.value) })}
              />
            </label>

            <label className="flex flex-col gap-1 text-xs text-muted">
              <span className="flex justify-between">
                <span>{t("setGlassBlur")}</span>
                <span className="tabular-nums text-zinc-200">{config.glass_blur ?? 10} px</span>
              </span>
              <input
                type="range"
                min={0}
                max={16}
                step={1}
                value={config.glass_blur ?? 10}
                onChange={(e) => updateConfig({ glass_blur: Number(e.target.value) })}
              />
            </label>
          </div>
        </div>

        {/* 5. Dashboard blocks */}
        <div className="flex flex-col gap-2 rounded-xl border border-white/10 bg-white/[0.03] p-3.5">
          <span className="text-sm font-medium">{t("setDashBlocksTitle")}</span>
          <span className="text-xs text-muted">{t("setDashBlocksHint")}</span>
          <ul className="mt-1 flex flex-col gap-1.5">
            {(config.dashboard_blocks?.length ? config.dashboard_blocks : DEFAULT_BLOCKS).map((block, idx, arr) => {
              const move = (dir: -1 | 1) => {
                const target = idx + dir;
                if (target < 0 || target >= arr.length) return;
                const next = [...arr];
                const [item] = next.splice(idx, 1);
                next.splice(target, 0, item);
                updateConfig({ dashboard_blocks: next });
              };
              const toggleVis = () => {
                const next = arr.map((b) => (b.id === block.id ? { ...b, visible: !b.visible } : b));
                updateConfig({ dashboard_blocks: next });
              };
              return (
                <li
                  key={block.id}
                  className="flex items-center justify-between gap-2 rounded-xl border border-white/10 bg-white/[0.02] px-3 py-2"
                >
                  <label className="flex cursor-pointer items-center gap-2.5 text-xs font-medium text-zinc-200">
                    <input
                      type="checkbox"
                      checked={block.visible}
                      onChange={toggleVis}
                      className="h-4 w-4"
                    />
                    {dashBlockLabels[block.id] ?? block.id}
                  </label>
                  <div className="flex items-center gap-1">
                    <button
                      className="btn !p-1"
                      disabled={idx === 0}
                      onClick={() => move(-1)}
                      title={t("setMoveUp")}
                      aria-label={t("setMoveUp")}
                    >
                      <ArrowUp size={13} />
                    </button>
                    <button
                      className="btn !p-1"
                      disabled={idx === arr.length - 1}
                      onClick={() => move(1)}
                      title={t("setMoveDown")}
                      aria-label={t("setMoveDown")}
                    >
                      <ArrowDown size={13} />
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
      </Section>
      <Section title={t("setUpdatesTitle")} hint={t("setUpdatesHint")}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <span className="text-sm text-muted">{t("setUpdatesCurrent", { ver: appVersion.replace("-", " ") })}</span>
          <div className="flex items-center gap-2">
            {availableUpdate && (availableUpdate.download_url || availableUpdate.installer_url) && (
              <button
                className="btn-accent"
                disabled={installingUpdate || checkingUpdate}
                onClick={async () => {
                  const usePortable = Boolean(availableUpdate.download_url);
                  const url = usePortable ? availableUpdate.download_url : (availableUpdate.installer_url ?? "");
                  const size = usePortable ? availableUpdate.asset_size : (availableUpdate.installer_size ?? 0);
                  setInstallingUpdate(true);
                  setUpdateError("");
                  setUpdateProgress(0);
                  updateUnlistenRef.current?.();
                  let unlisten: (() => void) | null = null;
                  try {
                    unlisten = await listen<{ downloaded: number; total: number }>("update-progress", (e) => {
                      if (!mountedRef.current) return;
                      const total = e.payload.total || size || 0;
                      const pct =
                        total > 0
                          ? Math.max(0, Math.min(100, Math.round((e.payload.downloaded / total) * 100)))
                          : 0;
                      setUpdateProgress(pct);
                    });
                    if (!mountedRef.current) {
                      unlisten();
                      unlisten = null;
                      return;
                    }
                    updateUnlistenRef.current = unlisten;
                    if (usePortable) {
                      await api.installSelfUpdate(url, size, availableUpdate.expected_sha256);
                    } else {
                      await api.installNsisUpdate(url, size, availableUpdate.installer_sha256);
                    }
                  } catch (e) {
                    if (mountedRef.current) setUpdateError(fmtError(e));
                  } finally {
                    unlisten?.();
                    if (updateUnlistenRef.current === unlisten) updateUnlistenRef.current = null;
                    if (mountedRef.current) {
                      setInstallingUpdate(false);
                      setUpdateProgress(null);
                    }
                  }
                }}
              >
                {installingUpdate ? <Loader2 size={14} className="animate-spin" /> : <Download size={14} />}
                {installingUpdate && updateProgress !== null ? `${updateProgress}%` : (lang === "en" ? "Update" : "Оновити")}
              </button>
            )}
            <button
              className="btn"
              disabled={checkingUpdate || installingUpdate}
              onClick={async () => {
                setCheckingUpdate(true);
                setUpdateError("");
                setAvailableUpdate(null);
                setUpdateStatus(t("setUpdatesChecking"));
                try {
                  const r = await api.checkGithubUpdate();
                  if (r.has_update) {
                    setUpdateStatus(t("setUpdatesFound", { ver: r.latest_version }));
                    setAvailableUpdate({
                      latest_version: r.latest_version,
                      download_url: r.download_url,
                      asset_size: r.asset_size,
                      expected_sha256: r.expected_sha256,
                      installer_url: r.installer_url,
                      installer_size: r.installer_size,
                      installer_sha256: r.installer_sha256,
                    });
                  } else {
                    setUpdateStatus(t("setUpdatesLatest"));
                  }
                } catch (e) {
                  setUpdateStatus(t("setUpdatesFailed"));
                  console.warn(e);
                } finally {
                  setCheckingUpdate(false);
                }
              }}
            >
              {checkingUpdate ? <Loader2 size={14} className="animate-spin" /> : <RefreshCw size={14} />}
              {t("setUpdatesCheckBtn")}
            </button>
          </div>
        </div>
        {installingUpdate && updateProgress !== null && (
          <div className="flex items-center gap-2">
            <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-white/10">
              <div
                className="h-full rounded-full bg-accent transition-[width] duration-150"
                style={{ width: `${updateProgress}%` }}
              />
            </div>
            <span className="shrink-0 text-[11px] tabular-nums text-zinc-300">{updateProgress}%</span>
          </div>
        )}
        {updateStatus && <p className="text-xs text-muted">{updateStatus}</p>}
        {updateError && <p className="text-xs text-red-400">{updateError}</p>}
      </Section>
    </div>
  );
}
