import { useMemo } from "react";

// Ізометричний кластер кубів — візуальний знак Voxel у hero-блоці.
const HEIGHTS = [
  [3, 2, 1, 0],
  [2, 4, 2, 1],
  [1, 2, 3, 1],
  [0, 1, 1, 2],
];
const A = 38; // пів-ширини верхньої грані
const B = 22; // пів-висоти верхньої грані
const H = 44; // висота ребра

export function VoxelCluster({ className }: { className?: string }) {
  const cubes = useMemo(() => {
    const out: { i: number; j: number; k: number }[] = [];
    HEIGHTS.forEach((row, i) => row.forEach((h, j) => { for (let k = 0; k < h; k++) out.push({ i, j, k }); }));
    return out.sort((a, b) => a.i + a.j - (b.i + b.j) || a.k - b.k);
  }, []);

  const poly = (pts: number[][]) => pts.map((p) => p.join(",")).join(" ");

  return (
    <svg viewBox="-160 -190 320 400" className={className} aria-hidden>
      {cubes.map(({ i, j, k }) => {
        const cx = (i - j) * A;
        const cy = (i + j) * B - (k + 1) * H + 0;
        const top = [[cx, cy - B], [cx + A, cy], [cx, cy + B], [cx - A, cy]];
        const left = [[cx - A, cy], [cx, cy + B], [cx, cy + B + H], [cx - A, cy + H]];
        const right = [[cx + A, cy], [cx, cy + B], [cx, cy + B + H], [cx + A, cy + H]];
        const edge = { stroke: "rgb(0 0 0 / 0.28)", strokeWidth: 1, strokeLinejoin: "round" as const };
        return (
          <g key={`${i}-${j}-${k}`}>
            <polygon points={poly(left)} style={{ fill: "rgb(var(--accent))", ...edge }} />
            <polygon points={poly(right)} style={{ fill: "rgb(var(--accent-dark))", ...edge }} />
            <polygon points={poly(top)} style={{ fill: "color-mix(in srgb, rgb(var(--accent)), white 40%)", ...edge }} />
          </g>
        );
      })}
    </svg>
  );
}
