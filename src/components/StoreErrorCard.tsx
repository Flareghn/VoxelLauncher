import { AlertCircle, KeyRound } from "lucide-react";
import { useT } from "../i18n";
import { useStore } from "../store";

interface Props {
  message: string;
  source?: "modrinth" | "curseforge";
  onRetry?: () => void;
  onSwitchToModrinth?: () => void;
  className?: string;
}

export function StoreErrorCard({
  message,
  source,
  onRetry,
  onSwitchToModrinth,
  className = "",
}: Props) {
  const { t } = useT();
  const setView = useStore((s) => s.setView);
  const keyMissing =
    message.includes("CURSEFORGE_KEY_REQUIRED") || message === t("errCurseforgeKeyRequired");

  return (
    <div
      role="alert"
      className={`flex flex-col items-center gap-3 rounded-2xl border border-red-500/20 bg-red-500/5 px-6 py-8 text-center ${className}`}
    >
      {keyMissing ? (
        <KeyRound size={22} className="text-red-400/90" />
      ) : (
        <AlertCircle size={22} className="text-red-400/90" />
      )}
      <p className="max-w-lg text-sm text-red-400">{message}</p>
      <div className="flex flex-wrap items-center justify-center gap-2">
        {onRetry && (
          <button type="button" className="btn-accent" onClick={onRetry}>
            {t("retry")}
          </button>
        )}
        {keyMissing && (
          <button type="button" className="btn" onClick={() => setView("settings")}>
            {t("navSettings")}
          </button>
        )}
        {source === "curseforge" && onSwitchToModrinth && (
          <button type="button" className="btn" onClick={onSwitchToModrinth}>
            {t("storeSwitchToModrinth")}
          </button>
        )}
      </div>
    </div>
  );
}
