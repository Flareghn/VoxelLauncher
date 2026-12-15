import { StoreCatalog } from "../components/StoreCatalog";
import { useT } from "../i18n";
import { useStore } from "../store";
import { LoaderBadge } from "../components/LoaderBadge";

export function ResourcepacksView() {
  const { t } = useT();
  const { config } = useStore();
  const inst = config?.instances.find((i) => i.id === config.active_instance);
  return (
    <div className="flex flex-col gap-4">
      {inst ? (
        <div className="flex items-center gap-3 text-sm">
          <span className="text-muted">{t("storeInstanceLabel")}</span>
          <span className="font-medium">{inst.name}</span>
          <LoaderBadge loader={inst.loader} />
          <span className="text-muted">{inst.mc_version}</span>
        </div>
      ) : (
        <div className="rounded-xl border border-amber-400/25 bg-amber-400/10 px-3.5 py-2 text-xs text-amber-200">
          {t("storeNeedInstance")}
        </div>
      )}
      <StoreCatalog kind="resourcepack" />
    </div>
  );
}
