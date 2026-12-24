import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, Check, FolderOpen, Loader2, Plus, RefreshCw, Share2, Trash2 } from "lucide-react";
import { api, type Loader } from "../lib/api";
import { LOADER_LABEL } from "../lib/theme";
import { useStore } from "../store";
import { LoaderBadge } from "../components/LoaderBadge";
import { useT } from "../i18n";

const LOADERS: Loader[] = ["vanilla", "fabric", "quilt", "forge", "neoforge"];

const makeId = (name: string) => {
  const base = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "instance";
  return `${base}-${Date.now().toString(36)}`;
};

function CreateForm() {
  const { addInstance, config, phase } = useStore();
  const { t } = useT();
  const [mcList, setMcList] = useState<string[]>([]);
  const [loadingList, setLoadingList] = useState(true);
  const [listError, setListError] = useState("");
  const [name, setName] = useState("");
  const [mc, setMc] = useState("");
  const [loader, setLoader] = useState<Loader>("vanilla");
  const [loaderVersion, setLoaderVersion] = useState("");

  useEffect(() => {
    api
      .mcVersions()
      .then((l) => {
        setMcList(l);
        setMc((cur) => cur || l[0] || "");
      })
      .catch((e) => setListError(String(e)))
      .finally(() => setLoadingList(false));
  }, []);

  const busy = phase === "checking" || phase === "launching" || phase === "running";
  const canCreate = mc.trim() !== "" && !!config;

  const create = () => {
    const nm = name.trim() || `${LOADER_LABEL[loader]} ${mc}`;
    addInstance({
      id: makeId(nm),
      name: nm,
      mc_version: mc.trim(),
      loader,
      loader_version: loaderVersion.trim(),
      version_id: "",
    });
    setName("");
    setLoaderVersion("");
  };

  return (
    <section className="card p-5">
      <h2 className="font-display text-base font-semibold">{t("instNewTitle")}</h2>
      <p className="mt-0.5 text-xs text-muted">
        {t("instNewHint")}
      </p>
      <div className="mt-4 grid grid-cols-2 gap-3">
        <label className="flex flex-col gap-1.5 text-xs text-muted">
          {t("instNameLabel")}
          <input className="field" placeholder={t("instNamePlaceholder")} maxLength={26} value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="flex flex-col gap-1.5 text-xs text-muted">
          {t("instMcVersion")}
          {listError || (!loadingList && mcList.length === 0) ? (
            <input className="field" placeholder="1.21.1" value={mc} onChange={(e) => setMc(e.target.value)} />
          ) : (
            <select className="field" value={mc} onChange={(e) => setMc(e.target.value)} disabled={loadingList}>
              {loadingList && <option>{t("loading")}</option>}
              {mcList.map((v) => (
                <option key={v} value={v}>
                  {v}
                </option>
              ))}
            </select>
          )}
        </label>
        <div className="flex flex-col gap-1.5 text-xs text-muted">
          {t("instLoader")}
          <div className="flex flex-wrap gap-1.5">
            {LOADERS.map((l) => (
              <button
                key={l}
                onClick={() => setLoader(l)}
                className={`rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors ${
                  loader === l ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"
                }`}
              >
                {LOADER_LABEL[l]}
              </button>
            ))}
          </div>
        </div>
        <label className="flex flex-col gap-1.5 text-xs text-muted">
          {t("instLoaderVersion")}
          <input
            className="field disabled:opacity-40"
            placeholder={t("instLoaderVersionPlaceholder")}
            disabled={loader === "vanilla"}
            value={loaderVersion}
            onChange={(e) => setLoaderVersion(e.target.value)}
          />
        </label>
      </div>
      {listError && <p className="mt-2 text-xs text-amber-400">{t("instVersionsOffline")}</p>}
      <div className="mt-4">
        <button className="btn-accent" disabled={!canCreate || busy} onClick={create}>
          <Plus size={16} />
          {t("instCreateBtn")}
        </button>
      </div>
    </section>
  );
}

export function InstancesView() {
  const { config, versions, rescan, selectInstance, removeInstance, phase, addInstance, setExporterOpen } = useStore();
  const { t } = useT();
  const [scanning, setScanning] = useState(false);
  if (!config) return null;
  const busy = phase === "checking" || phase === "launching" || phase === "running";
  const instances = config.instances;
  const adopted = new Set(instances.map((i) => i.version_id).filter(Boolean));
  const loose = versions.filter((v) => !adopted.has(v.id));

  const remove = async (id: string, name: string) => {
    const yes = await ask(t("instDeleteConfirm", { name }), {
      title: t("instDeleteTitle"),
      kind: "warning",
    });
    if (yes) removeInstance(id);
  };

  return (
    <div className="flex flex-col gap-5">
      <CreateForm />

      <section>
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-sm font-medium text-muted">{t("instListCount", { count: instances.length })}</h2>
          <div className="flex gap-2">
            <button className="btn" onClick={() => setExporterOpen(true)} title={t("navSharePacksTitle")}>
              <Share2 size={16} />
              {t("navSharePacks")}
            </button>
            <button className="btn" onClick={() => void api.openFolder(`${config.root_dir}\\instances`)}>
              <FolderOpen size={16} />
              {t("instFolderBtn")}
            </button>
          </div>
        </div>
        {instances.length === 0 ? (
          <div className="card p-5 text-sm text-muted">{t("instEmpty")}</div>
        ) : (
          <ul className="flex flex-col gap-2">
            {instances.map((i) => {
              const active = i.id === config.active_instance;
              return (
                <li key={i.id} className={`card flex items-center gap-4 p-4 ${active ? "!border-accent/50 shadow-glow-sm" : ""}`}>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2.5">
                      <span className="truncate text-lg font-semibold tracking-tight">{i.name}</span>
                      <LoaderBadge loader={i.loader} />
                    </div>
                    <div className="mt-1 text-xs text-muted">
                      Minecraft {i.mc_version}
                      {i.loader_version && ` · ${i.loader_version}`}
                    </div>
                  </div>
                  <button
                    className="btn !p-2"
                    title={t("instOpenFolderTitle")}
                    aria-label={t("instOpenFolderTitle")}
                    onClick={() => void api.openFolder(`${config.root_dir}\\instances\\${i.id}`)}
                  >
                    <FolderOpen size={16} />
                  </button>
                  <button
                    className="btn !p-2 hover:!text-red-400"
                    title={t("instRemoveTitle")}
                    aria-label={t("instRemoveTitle")}
                    disabled={busy}
                    onClick={() => void remove(i.id, i.name)}
                  >
                    <Trash2 size={16} />
                  </button>
                  {active ? (
                    <span className="flex w-24 items-center justify-end gap-1.5 text-sm font-medium text-accent">
                      <Check size={16} />
                      {t("instSelectedLabel")}
                    </span>
                  ) : (
                    <button className="btn w-24" disabled={busy} onClick={() => selectInstance(i.id)}>
                      {t("instSelect")}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </section>

      <section>
        <div className="mb-3 flex items-center justify-between">
          <h2 className="text-sm font-medium text-muted">{t("instInstalledVersionsTitle")}</h2>
          <button
            className="btn"
            disabled={scanning}
            onClick={async () => {
              setScanning(true);
              try {
                await rescan();
              } finally {
                setScanning(false);
              }
            }}
          >
            {scanning ? <Loader2 size={16} className="animate-spin" /> : <RefreshCw size={16} />}
            {t("refresh")}
          </button>
        </div>
        {loose.length === 0 ? (
          <div className="card flex items-center gap-2 p-4 text-sm text-muted">
            <CheckCircle2 size={16} className="text-emerald-400" />
            {t("instAllVersionsHaveInstances")}
          </div>
        ) : (
          <ul className="flex flex-col gap-2">
            {loose.map((v) => (
              <li key={v.id} className="card flex items-center gap-3 p-3">
                <span className="min-w-0 flex-1 truncate text-sm">{v.id}</span>
                <LoaderBadge loader={v.loader} />
                <button
                  className="btn"
                  disabled={busy}
                  onClick={() =>
                    addInstance({
                      id: makeId(v.id),
                      name: v.id,
                      mc_version: v.mc_version,
                      loader: v.loader,
                      loader_version: "",
                      version_id: v.id,
                    })
                  }
                >
                  <Plus size={15} />
                  {t("dashCreateInstance")}
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
