import { useEffect, useRef } from "react";
import type { WeatherMode } from "../lib/api";
import { useStore } from "../store";

const MAX_PARTICLES = 260;
// 6 значень на частинку у Float32Array: [x, y, size, baseSpeed, phase, depth(0|1)]
const STRIDE = 6;

// Попередньо виділений буфер сегментів гіллястої блискавки (Zero-GC): [x1, y1, x2, y2]
const MAX_BOLT_SEGS = 48;
const BOLT_STRIDE = 4;

function normalizeWeatherMode(raw: string | undefined, winterTheme: boolean): WeatherMode {
  if (raw === "snow" || raw === "blizzard" || raw === "rain" || raw === "thunderstorm" || raw === "off") {
    return raw;
  }
  if (raw === "storm") return "thunderstorm";
  if (raw === "auto") return "off";
  return winterTheme ? "snow" : "off";
}

/**
 * Подвійний короткий спалах блискавки за 350 мс:
 * 0 -> 0.28 -> 0.08 -> 0.22 -> 0
 */
function lightningEnvelope(t: number): number {
  if (t <= 0 || t >= 0.35) return 0;
  if (t < 0.055) return (t / 0.055) * 0.28;
  if (t < 0.14) return 0.28 - ((t - 0.055) / 0.085) * 0.2;
  if (t < 0.195) return 0.08 + ((t - 0.14) / 0.055) * 0.14;
  return 0.22 * (1 - (t - 0.195) / 0.155);
}

/**
 * Легкий HTML5 <canvas> рендерер ручних режимів погоди (сніг / хуртовина / дощ / гроза):
 * - Float32Array без алокацій об'єктів у циклі кадру (Zero-GC)
 * - DPR <= 1.5, обмежувач 30/60 FPS, пауза при document.hidden
 * - Без колізій із DOM і без мережевих запитів
 */
export function WeatherCanvas() {
  const config = useStore((s) => s.config);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  const mode = normalizeWeatherMode(config?.weather_mode, config?.winter_theme ?? true);

  const targetRef = useRef({
    mode: mode as WeatherMode,
    density: 55,
    speed: 1.0,
    wind: 0.15,
    opacity: 0.85,
    fps: 30 as 30 | 60,
  });

  targetRef.current = {
    mode,
    density: Math.max(10, Math.min(200, Math.round(config?.weather_density ?? 55))),
    speed: Math.max(0.3, Math.min(2.5, config?.weather_speed ?? 1.0)),
    wind: Math.max(-1.0, Math.min(1.0, config?.weather_wind ?? 0.15)),
    opacity: Math.max(0.15, Math.min(1.0, config?.weather_opacity ?? 0.85)),
    fps: config?.weather_fps === 60 ? 60 : 30,
  };

  const active = mode !== "off";

  useEffect(() => {
    if (!active) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d", { alpha: true });
    if (!ctx) return;

    const reducedMotion =
      typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    let w = Math.max(1, window.innerWidth);
    let h = Math.max(1, window.innerHeight);
    let dpr = Math.min(window.devicePixelRatio || 1, 1.5);
    let skyFlashGrad = ctx.createLinearGradient(0, 0, 0, h * 0.62);

    const rebuildSkyGradient = () => {
      skyFlashGrad = ctx.createLinearGradient(0, 0, 0, h * 0.62);
      skyFlashGrad.addColorStop(0, "rgba(219, 234, 254, 1)");
      skyFlashGrad.addColorStop(0.55, "rgba(186, 214, 252, 0.45)");
      skyFlashGrad.addColorStop(1, "rgba(186, 214, 252, 0)");
    };

    const resize = () => {
      w = Math.max(1, window.innerWidth);
      h = Math.max(1, window.innerHeight);
      dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      rebuildSkyGradient();
    };
    resize();

    const buf = new Float32Array(MAX_PARTICLES * STRIDE);
    for (let i = 0; i < MAX_PARTICLES; i++) {
      const off = i * STRIDE;
      // Перемішуємо дальній (0) і ближній (1) шари рівномірно (~55%/45%), щоб обидва шари працювали при будь-якій щільності
      const depth = i % 9 < 5 ? 0 : 1;
      buf[off] = Math.random() * w;
      buf[off + 1] = Math.random() * h;
      buf[off + 2] = depth === 0 ? 1.1 + Math.random() * 1.4 : 2.3 + Math.random() * 2.2;
      buf[off + 3] = depth === 0 ? 0.55 + Math.random() * 0.45 : 1.0 + Math.random() * 0.65;
      buf[off + 4] = Math.random() * Math.PI * 2;
      buf[off + 5] = depth;
    }

    // Попередньо виділений буфер гіллястої блискавки (без алокацій у rAF)
    const boltBuf = new Float32Array(MAX_BOLT_SEGS * BOLT_STRIDE);
    const boltBranchMask = new Uint8Array(MAX_BOLT_SEGS);
    let boltSegCount = 0;

    const generateLightningBolt = () => {
      boltSegCount = 0;
      let cx = w * (0.14 + Math.random() * 0.72);
      let cy = 0;
      const targetY = h * (0.38 + Math.random() * 0.34);
      const mainSteps = 10 + Math.floor(Math.random() * 6);
      const stepY = targetY / mainSteps;

      for (let i = 0; i < mainSteps && boltSegCount < MAX_BOLT_SEGS; i++) {
        const nx = cx + (Math.random() - 0.5) * 44;
        const ny = cy + stepY * (0.75 + Math.random() * 0.45);
        const off = boltSegCount * BOLT_STRIDE;
        boltBuf[off] = cx;
        boltBuf[off + 1] = cy;
        boltBuf[off + 2] = nx;
        boltBuf[off + 3] = ny;
        boltBranchMask[boltSegCount] = 0;
        boltSegCount++;

        // Тонка бічна гілка блискавки
        if (i >= 2 && i < mainSteps - 2 && Math.random() < 0.36 && boltSegCount + 3 <= MAX_BOLT_SEGS) {
          let bx = nx;
          let by = ny;
          const dir = Math.random() < 0.5 ? -1 : 1;
          const bSteps = 2 + Math.floor(Math.random() * 2);
          for (let b = 0; b < bSteps && boltSegCount < MAX_BOLT_SEGS; b++) {
            const bnx = bx + dir * (14 + Math.random() * 24);
            const bny = by + stepY * (0.55 + Math.random() * 0.35);
            const boff = boltSegCount * BOLT_STRIDE;
            boltBuf[boff] = bx;
            boltBuf[boff + 1] = by;
            boltBuf[boff + 2] = bnx;
            boltBuf[boff + 3] = bny;
            boltBranchMask[boltSegCount] = 1;
            boltSegCount++;
            bx = bnx;
            by = bny;
          }
        }

        cx = nx;
        cy = ny;
      }
    };

    let curSpeed = targetRef.current.speed;
    let curWind = targetRef.current.wind;
    let curOpacity = targetRef.current.opacity;

    let flashElapsed = -1; // -1 = немає активного спалаху
    let nextFlashAt = performance.now() + 6000 + Math.random() * 8000;

    let rafId: number | null = null;
    let lastFrameTime = performance.now();
    let elapsed = 0;

    const step = (now: number) => {
      rafId = null;
      if (document.hidden) return;

      const t = targetRef.current;
      const frameInterval = 1000 / t.fps;
      const dtMs = now - lastFrameTime;

      if (dtMs >= frameInterval - 1) {
        const dt = Math.min(Math.max(0, dtMs * 0.001), 0.05);
        lastFrameTime = now;
        elapsed += dt;

        const smooth = Math.min(1, dt * 8);
        curSpeed += (t.speed - curSpeed) * smooth;
        curWind += (t.wind - curWind) * smooth;
        curOpacity += (t.opacity - curOpacity) * smooth;

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, w, h);

        const curMode = t.mode;
        const isRain = curMode === "rain" || curMode === "thunderstorm";
        const isThunder = curMode === "thunderstorm";
        const isBlizzard = curMode === "blizzard";

        if (isRain) {
          // 1. Періодичний подвійний спалах і тонка гілляста блискавка на задньому плані (вимкнено при reducedMotion)
          if (isThunder && !reducedMotion) {
            if (flashElapsed < 0 && now >= nextFlashAt) {
              flashElapsed = 0;
              generateLightningBolt();
              nextFlashAt = now + 6000 + Math.random() * 8000;
            }
            if (flashElapsed >= 0) {
              flashElapsed += dt;
              const env = lightningEnvelope(flashElapsed);
              if (env > 0.002) {
                // М'яке підсвічування верхньої частини неба
                ctx.globalAlpha = env * Math.min(1, curOpacity + 0.1);
                ctx.fillStyle = skyFlashGrad;
                ctx.fillRect(0, 0, w, h * 0.62);

                // Тонка гілляста блискавка на задньому плані
                ctx.lineCap = "round";
                ctx.beginPath();
                for (let s = 0; s < boltSegCount; s++) {
                  if (boltBranchMask[s] !== 0) continue;
                  const off = s * BOLT_STRIDE;
                  ctx.moveTo(boltBuf[off], boltBuf[off + 1]);
                  ctx.lineTo(boltBuf[off + 2], boltBuf[off + 3]);
                }
                ctx.lineWidth = 1.6;
                ctx.strokeStyle = `rgba(224, 242, 254, ${(env * 2.4).toFixed(3)})`;
                ctx.stroke();

                ctx.beginPath();
                for (let s = 0; s < boltSegCount; s++) {
                  if (boltBranchMask[s] !== 1) continue;
                  const off = s * BOLT_STRIDE;
                  ctx.moveTo(boltBuf[off], boltBuf[off + 1]);
                  ctx.lineTo(boltBuf[off + 2], boltBuf[off + 3]);
                }
                ctx.lineWidth = 0.9;
                ctx.strokeStyle = `rgba(186, 230, 253, ${(env * 1.6).toFixed(3)})`;
                ctx.stroke();
                ctx.globalAlpha = 1;
              }
              if (flashElapsed >= 0.35) {
                flashElapsed = -1;
              }
            }
          } else {
            flashElapsed = -1;
          }

          // 2. Косий дощ або інтенсивна злива
          const count = isThunder ? Math.min(MAX_PARTICLES, Math.round(t.density * 1.35)) : t.density;
          const speedMul = isThunder ? 680 : 460;
          const windBase = isThunder && Math.abs(curWind) < 0.25 ? (curWind < 0 ? -0.35 : 0.35) : curWind;
          const windVx = windBase * (isThunder ? 380 : 240);
          ctx.lineCap = "round";

          for (let layer = 0; layer <= 1; layer++) {
            ctx.beginPath();
            ctx.lineWidth = layer === 0 ? 1.0 : isThunder ? 1.8 : 1.5;
            const alpha = (layer === 0 ? 0.28 : isThunder ? 0.62 : 0.54) * curOpacity;
            ctx.strokeStyle = `rgba(147, 197, 253, ${alpha.toFixed(3)})`;

            for (let i = 0; i < count; i++) {
              const off = i * STRIDE;
              if (buf[off + 5] !== layer) continue;

              const vy = buf[off + 3] * speedMul * curSpeed;
              const vx = windVx * (layer === 0 ? 0.72 : 1.15);
              let x = buf[off] + vx * dt;
              let y = buf[off + 1] + vy * dt;

              if (y > h + 28) {
                y = -20 - Math.random() * 45;
                x = Math.random() * w;
              }
              if (x > w + 48) x -= w + 96;
              else if (x < -48) x += w + 96;

              buf[off] = x;
              buf[off + 1] = y;

              const len = (layer === 0 ? 11 : isThunder ? 22 : 17) * (0.7 + curSpeed * 0.35);
              const slant = (vx / Math.max(vy, 1)) * len;
              ctx.moveTo(x, y);
              ctx.lineTo(x + slant, y + len);
            }
            ctx.stroke();
          }
        } else if (isBlizzard) {
          // Хуртовина: щільніший, швидший потік із поривами вітру, турбулентністю та розтягуванням швидких частинок
          const count = Math.min(MAX_PARTICLES, Math.round(t.density * 1.45));
          const windDir = curWind < -0.05 ? -1 : 1;
          const windMag = Math.max(0.55, Math.abs(curWind));
          const gust = 1 + 0.38 * Math.sin(elapsed * 0.85) + 0.16 * Math.cos(elapsed * 2.1);
          const baseWindVx = windDir * windMag * 290 * gust;

          for (let layer = 0; layer <= 1; layer++) {
            const alpha = (layer === 0 ? 0.34 : 0.78) * curOpacity;

            if (layer === 1) {
              // Ближній шар: легке розтягування швидких сніжинок по вектору руху
              ctx.lineCap = "round";
              ctx.strokeStyle = `rgba(241, 245, 255, ${alpha.toFixed(3)})`;
              ctx.beginPath();
              for (let i = 0; i < count; i++) {
                const off = i * STRIDE;
                if (buf[off + 5] !== 1) continue;

                const phase = buf[off + 4];
                const turb = Math.sin(elapsed * 3.8 + phase) * 58 + Math.cos(elapsed * 2.3 + phase * 1.7) * 28;
                const vy = buf[off + 3] * 145 * curSpeed + Math.sin(elapsed * 2.6 + phase) * 18;
                const vx = baseWindVx * 1.15 + turb;

                let x = buf[off] + vx * dt;
                let y = buf[off + 1] + vy * dt;

                if (y > h + 16) {
                  y = -12 - Math.random() * 28;
                  x = Math.random() * w;
                }
                if (x > w + 28) x -= w + 56;
                else if (x < -28) x += w + 56;

                buf[off] = x;
                buf[off + 1] = y;

                const streak = 0.024 * (0.75 + curSpeed * 0.35);
                ctx.lineWidth = Math.max(1.4, buf[off + 2] * 0.72);
                ctx.moveTo(x, y);
                ctx.lineTo(x + vx * streak, y + vy * streak);
              }
              ctx.stroke();
            } else {
              // Дальній шар: дрібна завірюха
              ctx.fillStyle = `rgba(255, 255, 255, ${alpha.toFixed(3)})`;
              ctx.beginPath();
              for (let i = 0; i < count; i++) {
                const off = i * STRIDE;
                if (buf[off + 5] !== 0) continue;

                const phase = buf[off + 4];
                const turb = Math.sin(elapsed * 3.1 + phase) * 36;
                const vy = buf[off + 3] * 105 * curSpeed;
                const vx = baseWindVx * 0.72 + turb;

                let x = buf[off] + vx * dt;
                let y = buf[off + 1] + vy * dt;

                if (y > h + 14) {
                  y = -10 - Math.random() * 24;
                  x = Math.random() * w;
                }
                if (x > w + 24) x -= w + 48;
                else if (x < -24) x += w + 48;

                buf[off] = x;
                buf[off + 1] = y;

                const r = buf[off + 2] * 0.9;
                ctx.moveTo(x + r, y);
                ctx.arc(x, y, r, 0, Math.PI * 2);
              }
              ctx.fill();
            }
          }
        } else {
          // Спокійний сніг (2 шари глибини)
          const count = t.density;
          for (let layer = 0; layer <= 1; layer++) {
            const alpha = (layer === 0 ? 0.36 : 0.82) * curOpacity;
            ctx.fillStyle = `rgba(255, 255, 255, ${alpha.toFixed(3)})`;
            ctx.beginPath();

            for (let i = 0; i < count; i++) {
              const off = i * STRIDE;
              if (buf[off + 5] !== layer) continue;

              const phase = buf[off + 4];
              const vy = buf[off + 3] * 58 * curSpeed;
              const sway = Math.sin(elapsed * 1.4 + phase) * 22;
              const vx = (curWind * 85 + sway) * (layer === 0 ? 0.65 : 1.05);

              let x = buf[off] + vx * dt;
              let y = buf[off + 1] + vy * dt;

              if (y > h + 12) {
                y = -10 - Math.random() * 24;
                x = Math.random() * w;
              }
              if (x > w + 20) x -= w + 40;
              else if (x < -20) x += w + 40;

              buf[off] = x;
              buf[off + 1] = y;

              const r = buf[off + 2];
              ctx.moveTo(x + r, y);
              ctx.arc(x, y, r, 0, Math.PI * 2);
            }
            ctx.fill();
          }
        }
      }

      rafId = window.requestAnimationFrame(step);
    };

    const startLoop = () => {
      if (rafId === null && !document.hidden) {
        lastFrameTime = performance.now();
        rafId = window.requestAnimationFrame(step);
      }
    };

    const onVisibility = () => {
      if (document.hidden) {
        if (rafId !== null) {
          window.cancelAnimationFrame(rafId);
          rafId = null;
        }
      } else {
        startLoop();
      }
    };

    window.addEventListener("resize", resize);
    document.addEventListener("visibilitychange", onVisibility);
    startLoop();

    return () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      window.removeEventListener("resize", resize);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [active]);

  if (!active) return null;

  return (
    <canvas
      ref={canvasRef}
      aria-hidden
      className="pointer-events-none fixed inset-0 z-10 h-full w-full"
    />
  );
}
