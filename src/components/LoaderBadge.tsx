import type { Loader } from "../lib/api";
import { LOADER_LABEL } from "../lib/theme";

const STYLE: Record<Loader, string> = {
  vanilla: "bg-zinc-500/15 text-zinc-300 border-zinc-500/30",
  fabric: "bg-amber-400/10 text-amber-200 border-amber-400/30",
  forge: "bg-sky-400/10 text-sky-300 border-sky-400/30",
  quilt: "bg-fuchsia-400/10 text-fuchsia-300 border-fuchsia-400/30",
  neoforge: "bg-orange-400/10 text-orange-300 border-orange-400/30",
};

export function LoaderBadge({ loader }: { loader: Loader }) {
  return (
    <span className={`inline-flex items-center rounded-md border px-1.5 py-0.5 text-xs font-medium ${STYLE[loader]}`}>
      {LOADER_LABEL[loader]}
    </span>
  );
}
