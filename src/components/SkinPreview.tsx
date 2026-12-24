import { useEffect, useRef } from "react";
import { defaultSkinUrl, type SkinModel } from "../lib/skins";

interface Props {
  skin: string | null;
  model?: SkinModel;
  mode: "head" | "full";
  scale: number;
  className?: string;
}

// [джерело x, y, w, h] → позиція на полотні (у пікселях скіна)
type Part = { src: [number, number, number, number]; dst: [number, number]; flipFrom?: [number, number, number, number] };

const BASE: Part[] = [
  { src: [8, 8, 8, 8], dst: [4, 0] },
  { src: [20, 20, 8, 12], dst: [4, 8] },
  { src: [44, 20, 4, 12], dst: [0, 8] },
  { src: [36, 52, 4, 12], dst: [12, 8], flipFrom: [44, 20, 4, 12] },
  { src: [4, 20, 4, 12], dst: [4, 20] },
  { src: [20, 52, 4, 12], dst: [8, 20], flipFrom: [4, 20, 4, 12] },
];
const OVERLAY: Part[] = [
  { src: [40, 8, 8, 8], dst: [4, 0] },
  { src: [20, 36, 8, 12], dst: [4, 8] },
  { src: [44, 36, 4, 12], dst: [0, 8] },
  { src: [52, 52, 4, 12], dst: [12, 8] },
  { src: [4, 36, 4, 12], dst: [4, 20] },
  { src: [4, 52, 4, 12], dst: [8, 20] },
];

function drawPlaceholder(ctx: CanvasRenderingContext2D, s: number, mode: "head" | "full") {
  const rect = (x: number, y: number, w: number, h: number, c: string) => {
    ctx.fillStyle = c;
    ctx.fillRect(x * s, y * s, w * s, h * s);
  };
  const ox = mode === "head" ? -4 : 0;
  rect(4 + ox, 0, 8, 8, "#C4B5FD");
  rect(5 + ox, 3, 2, 2, "#4C1D95");
  rect(9 + ox, 3, 2, 2, "#4C1D95");
  if (mode === "head") return;
  rect(4, 8, 8, 12, "#8B5CF6");
  rect(0, 8, 4, 12, "#7C3AED");
  rect(12, 8, 4, 12, "#7C3AED");
  rect(4, 20, 4, 12, "#3F3F46");
  rect(8, 20, 4, 12, "#3F3F46");
}

export function SkinPreview({ skin, model = "default", mode, scale, className }: Props) {
  const ref = useRef<HTMLCanvasElement>(null);
  const w = (mode === "head" ? 8 : 16) * scale;
  const h = (mode === "head" ? 8 : 32) * scale;
  const resolvedSkin = skin || defaultSkinUrl(model);

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.imageSmoothingEnabled = false;

    let cancelled = false;
    const img = new Image();
    if (/^https?:\/\//i.test(resolvedSkin)) {
      img.crossOrigin = "anonymous";
    }
    img.onerror = () => {
      if (cancelled) return;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      drawPlaceholder(ctx, scale, mode);
    };
    img.onload = () => {
      if (cancelled) return;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      const modern = img.height >= 64;
      const dx = mode === "head" ? -4 : 0;
      const draw = (p: Part) => {
        if (mode === "head" && p.dst[1] !== 0) return;
        const [sx, sy, sw, sh] = !modern && p.flipFrom ? p.flipFrom : p.src;
        const x = (p.dst[0] + dx) * scale;
        const y = p.dst[1] * scale;
        if (!modern && p.flipFrom) {
          ctx.save();
          ctx.translate(x + sw * scale, y);
          ctx.scale(-1, 1);
          ctx.drawImage(img, sx, sy, sw, sh, 0, 0, sw * scale, sh * scale);
          ctx.restore();
        } else {
          ctx.drawImage(img, sx, sy, sw, sh, x, y, sw * scale, sh * scale);
        }
      };
      BASE.forEach(draw);
      if (modern) OVERLAY.forEach(draw);
      else draw({ src: [40, 8, 8, 8], dst: [4, 0] }); // шапка є й у 64×32
    };
    img.src = resolvedSkin;
    return () => {
      cancelled = true;
    };
  }, [resolvedSkin, mode, scale]);

  return (
    <canvas
      ref={ref}
      width={w}
      height={h}
      className={className}
      style={{ width: w, height: h, imageRendering: "pixelated" }}
    />
  );
}
