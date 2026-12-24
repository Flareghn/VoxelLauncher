import { ChevronDown, Coffee, MemoryStick } from "lucide-react";
import { useT, type TranslationKey } from "../i18n";
import { currentModel } from "../lib/skins";
import { fmtGb } from "../lib/theme";
import { useStore, type Phase, type View } from "../store";
import { SkinPreview } from "./SkinPreview";

const TITLE_KEYS: Record<View, TranslationKey> = {
  home: "navHome",
  instances: "navInstances",
  modstore: "navModstore",
  resourcepacks: "navResourcepacks",
  shaders: "navShaders",
  servers: "navServers",
  catalog: "navCatalog",
  gallery: "navGallery",
  saves: "navSaves",
  skins: "navSkins",
  donations: "navDonations",
  settings: "navSettings",
};

const STATUS: Record<Phase, { key: TranslationKey; dot: string }> = {
  idle: { key: "statusIdle", dot: "bg-emerald-400" },
  checking: { key: "statusChecking", dot: "bg-amber-400 animate-pulse" },
  launching: { key: "statusLaunching", dot: "bg-amber-400 animate-pulse" },
  running: { key: "statusRunning", dot: "bg-accent animate-pulse" },
  error: { key: "statusError", dot: "bg-red-500" },
};

export function Header() {
  const { t } = useT();
  const { view, config, accounts, java, javaChecked, phase, skin, skinSync, onlineCount, setView, setAccountsOpen } = useStore();
  if (!config) return null;
  const st = STATUS[phase];
  const javaOk = java.length > 0 || config.java_path.trim() !== "";
  const activeAcc = accounts.find((a) => a.active);
  const accTypeLabel =
    activeAcc?.account_type === "microsoft"
      ? t("accountTypeMicrosoft")
      : activeAcc?.account_type === "elyby"
        ? t("accountTypeElyby")
        : t("offline");
  const chip =
    "flex items-center gap-2 rounded-xl border border-white/10 bg-white/5 px-2.5 py-1 text-xs font-medium text-zinc-300 transition-colors hover:bg-white/10";

  return (
    <header data-testid="header" className="mb-4 flex h-12 shrink-0 items-center justify-between px-4">
      <h1 className="font-display text-lg font-semibold tracking-tight">{t(TITLE_KEYS[view])}</h1>

      <div data-testid="header-right" className="flex items-center gap-2">
        {onlineCount !== null && onlineCount > 0 && (
          <div className={chip} title={t("onlineUsersTitle")}>
            <span className="h-2 w-2 rounded-full bg-emerald-400 animate-pulse" />
            {t("onlineUsersLabel")} <span className="tabular-nums">{onlineCount}</span>
          </div>
        )}
        <div className="flex items-center gap-2 px-1.5 text-xs text-muted">
          <span className={`h-2 w-2 rounded-full ${st.dot}`} />
          {t(st.key)}
        </div>

        <button className={chip} onClick={() => setView("settings")} title={t("ramSettingsTitle")}>
          <MemoryStick size={14} className="text-accent" />
          {fmtGb(config.ram_max_mb)}
        </button>
        <button className={chip} onClick={() => setView("settings")} title={t("javaSettingsTitle")}>
          <Coffee size={14} className={javaChecked && !javaOk ? "text-red-400" : "text-accent"} />
          {javaChecked && !javaOk ? t("javaNotFound") : java[0] && !config.java_path ? `Java ${java[0].major}` : "Java"}
        </button>

        <button
          data-testid="profile-pill"
          onClick={() => setAccountsOpen(true)}
          className="flex items-center gap-3 rounded-xl border border-white/10 bg-white/5 py-1.5 pl-1.5 pr-3 transition-colors hover:bg-white/10"
        >
          <span className="grid h-8 w-8 place-items-center overflow-hidden rounded-lg bg-bg/70">
            <SkinPreview skin={skin} model={currentModel(skinSync, config.active_account, config.account_models ?? {})} mode="head" scale={3} />
          </span>
          <span className="text-left leading-tight">
            <span className="block text-sm font-medium">{config.active_account}</span>
            <span className="block text-[11px] text-muted">{accTypeLabel}</span>
          </span>
          <ChevronDown size={14} className="text-muted" />
        </button>
      </div>
    </header>
  );
}
