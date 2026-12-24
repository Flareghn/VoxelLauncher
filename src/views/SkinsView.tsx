import { useCallback, useEffect, useState } from "react";
import { ImagePlus, RotateCcw, Trash2, Users } from "lucide-react";
import { useT } from "../i18n";
import { api, type SkinLibraryItem } from "../lib/api";
import { useStore } from "../store";
import { SkinPreview } from "../components/SkinPreview";
import { SkinViewer3D } from "../components/SkinViewer3D";
import { applySkinChange, currentModel } from "../lib/skins";

export function SkinsView() {
  const { t } = useT();
  const {
    skin,
    cape,
    skinError,
    skinSync,
    skinStorage,
    config,
    accounts,
    changeSkin,
    resetSkin,
    setSkinSync,
    setAccountModel,
    importCape,
    resetCape,
    setAccountsOpen,
  } = useStore();
  const [library, setLibrary] = useState<SkinLibraryItem[]>([]);

  const loadLibrary = useCallback(async () => {
    const items = await api.skinLibraryList().catch(() => []);
    setLibrary(items);
  }, []);

  useEffect(() => {
    void loadLibrary();
  }, [loadLibrary, skin]);

  if (!config) return null;
  const activeAcc = accounts.find((a) => a.active);
  const displaySkin = skin ?? activeAcc?.skin_url ?? null;
  const modelValue = currentModel(skinSync, config.active_account, config.account_models ?? {});

  const handleSelectLibrary = async (item: SkinLibraryItem) => {
    try {
      const url = await api.skinLibrarySelect(item.id);
      const storage = applySkinChange(skinSync, config.active_account, skinStorage, url);
      useStore.setState({ skinStorage: storage, skin: url, skinError: "" });
      setAccountModel(item.model);
    } catch (e) {
      useStore.setState({ skinError: String(e) });
    }
  };

  const handleDeleteLibrary = async (id: string) => {
    try {
      await api.skinLibraryDelete(id);
      setLibrary((prev) => prev.filter((it) => it.id !== id));
    } catch (e) {
      useStore.setState({ skinError: String(e) });
    }
  };
  const accType = activeAcc?.account_type ?? "offline";
  const accTypeLabel =
    accType === "microsoft"
      ? t("accountTypeMicrosoft")
      : accType === "elyby"
        ? t("accountTypeElyby")
        : t("offline").toLowerCase();

  return (
    <div className="grid grid-cols-5 gap-5">
      <section className="card col-span-2 flex flex-col items-center gap-4 p-5">
        <div
          className="w-full overflow-hidden rounded-2xl border border-white/5"
          style={{ background: "radial-gradient(circle at 50% 40%, rgb(var(--accent) / 0.18), transparent 70%)" }}
        >
          <SkinViewer3D skin={displaySkin} model={modelValue} cape={cape} />
        </div>
        <div className="flex items-center gap-1.5">
          {(["default", "slim"] as const).map((m) => (
            <button
              key={m}
              onClick={() => setAccountModel(m)}
              className={`rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
                modelValue === m ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
              }`}
            >
              {m === "default" ? "Classic (Steve)" : "Slim (Alex)"}
            </button>
          ))}
        </div>
        <div className="text-center">
          <div className="font-display text-lg font-semibold">{config.active_account}</div>
          <div className="text-xs text-muted">
            {accType !== "offline"
              ? accTypeLabel
              : displaySkin
                ? t("skinsCustomLabel")
                : t("skinsDefaultLabel")}
          </div>
        </div>
      </section>

      <section className="card col-span-3 flex flex-col gap-4 p-6">
        <div className="flex items-center justify-between gap-4 rounded-xl border border-white/10 bg-white/[0.03] p-4">
          <div className="min-w-0">
            <h2 className="font-display text-base font-semibold">{t("skinsSyncTitle")}</h2>
            <p className="mt-1 text-xs leading-relaxed text-zinc-400">
              {skinSync ? t("skinsSyncOnDesc") : t("skinsSyncOffDesc")}
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={skinSync}
            aria-label={t("skinsSyncTitle")}
            data-testid="skin-sync-toggle"
            onClick={() => void setSkinSync(!skinSync)}
            className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full p-0.5 transition-colors duration-200 ${
              skinSync ? "bg-accent" : "bg-[var(--control-bg)] ring-1 ring-inset ring-[var(--control-border)]"
            }`}
          >
            <span
              className={`block h-5 w-5 rounded-full bg-white shadow-sm transition-transform duration-200 ease-[cubic-bezier(0.32,0.72,0,1)] ${
                skinSync ? "translate-x-5" : "translate-x-0"
              }`}
            />
          </button>
        </div>

        <div>
          <h2 className="font-display text-lg font-semibold">{t("skinsSectionTitle")}</h2>
          <p className="mt-1 text-sm leading-relaxed text-zinc-400">{t("skinsSectionDesc")}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <button className="btn-accent" onClick={() => void changeSkin()}>
            <ImagePlus size={16} />
            {t("skinsChangeBtn")}
          </button>
          <button className="btn" disabled={!skin} onClick={() => void resetSkin()}>
            <RotateCcw size={16} />
            {t("skinsResetBtn")}
          </button>
          <button className="btn" onClick={() => void importCape()}>
            <ImagePlus size={16} />
            {t("skinsCapeBtn")}
          </button>
          <button className="btn" disabled={!cape} onClick={() => void resetCape()}>
            <RotateCcw size={16} />
            {t("skinsResetCapeBtn")}
          </button>
        </div>
        {skinError && <p className="text-sm text-red-400">{skinError}</p>}

        <div className="flex items-center gap-4 rounded-xl border border-white/10 bg-white/[0.03] p-3">
          <SkinPreview skin={displaySkin} model={modelValue} mode="full" scale={4} />
          <p className="text-xs text-muted">
            {accType !== "offline"
              ? t("accountSkinRemoteHint", { provider: accTypeLabel })
              : t("skins2dHint")}
          </p>
        </div>

        {library.length > 0 && (
          <div className="flex flex-col gap-2">
            <h3 className="text-xs font-medium text-zinc-300">Бібліотека скінів</h3>
            <div className="flex flex-wrap gap-2">
              {library.map((item) => {
                const isSelected = skin === item.data_url;
                return (
                  <div
                    key={item.id}
                    className={`group relative flex flex-col items-center gap-1 rounded-xl border p-1.5 transition-colors ${
                      isSelected ? "border-accent/60 bg-accent/15" : "border-white/10 bg-white/[0.03] hover:bg-white/10"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => void handleSelectLibrary(item)}
                      title={`${item.name} (${item.model === "slim" ? "Slim" : "Classic"})`}
                      className="flex flex-col items-center gap-1"
                    >
                      <span className="grid h-10 w-10 place-items-center overflow-hidden rounded-lg bg-bg/70">
                        <SkinPreview skin={item.data_url} model={item.model} mode="head" scale={4} />
                      </span>
                      <span className="max-w-[52px] truncate text-[10px] text-zinc-300">{item.name}</span>
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleDeleteLibrary(item.id);
                      }}
                      title="Видалити з бібліотеки"
                      aria-label="Видалити з бібліотеки"
                      className="absolute -right-1 -top-1 hidden h-4 w-4 items-center justify-center rounded-full bg-zinc-900/90 text-zinc-400 ring-1 ring-white/15 hover:text-red-400 group-hover:flex"
                    >
                      <Trash2 size={10} />
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        <div className="mt-2 border-t border-white/10 pt-4">
          <h2 className="font-display text-lg font-semibold">{t("skinsAccountTitle")}</h2>
          <p className="mt-1 text-sm text-zinc-400">
            {t("skinsAccountActive")} <span className="font-medium text-zinc-100">{config.active_account}</span> · {accTypeLabel} ·{" "}
            {t("skinsAccountCount", { count: Math.max(accounts.length, config.accounts.length) })}
          </p>
          <button className="btn mt-3" onClick={() => setAccountsOpen(true)}>
            <Users size={16} />
            {t("skinsManageAccounts")}
          </button>
        </div>
      </section>
    </div>
  );
}
