import { useEffect, useRef, useState } from "react";
import * as skinview3d from "skinview3d";
import { useT } from "../i18n";
import { adaptSlimTextureForClassic, defaultSkinUrl } from "../lib/skins";

interface Props {
  skin: string | null;
  model: "default" | "slim";
  /** плащ (data URL або null) */
  cape?: string | null;
}

/**
 * Інтерактивний 3D-перегляд скіна (skinview3d + Three.js):
 * обертання мишкою, idle-анімація, моделі Classic (Steve) / Slim (Alex),
 * авто-детект плаща зсередини скіна (ярлик cape у localStorage) —
 * якщо плащ відсутній, сітка cape просто не додається.
 */
export function SkinViewer3D({ skin, model, cape: capeProp }: Props) {
  const { t } = useT();
  const wrapRef = useRef<HTMLDivElement>(null);
  const ref = useRef<HTMLCanvasElement>(null);
  const viewerRef = useRef<skinview3d.SkinViewer | null>(null);
  const resolveCapeUrl = (prop: string | null | undefined) =>
    prop !== undefined ? prop : typeof localStorage !== "undefined" ? localStorage.getItem("voxel-cape-url") : null;
  const capeUrl = resolveCapeUrl(capeProp);

  const [anim, setAnim] = useState<"idle" | "walk" | "run">("walk");
  const [outerLayer, setOuterLayer] = useState(true);
  const [rotSpeed, setRotSpeed] = useState<number>(() => {
    try {
      const saved = typeof localStorage !== "undefined" ? Number(localStorage.getItem("voxel-skin-rot-speed")) : NaN;
      if (Number.isFinite(saved)) return Math.min(3, Math.max(0.1, Number(saved.toFixed(1))));
    } catch {
      /* ignore storage errors */
    }
    return 1.0;
  });
  const [capeOn, setCapeOn] = useState(() => Boolean(resolveCapeUrl(capeProp)));

  useEffect(() => {
    if (!ref.current) return;
    const initialW = wrapRef.current?.clientWidth || 340;
    const initialSize = Math.max(220, Math.min(420, Math.floor(initialW)));
    const viewer = new skinview3d.SkinViewer({
      canvas: ref.current,
      width: initialSize,
      height: initialSize,
      renderPaused: document.hidden,
      enableControls: true,
    });
    viewerRef.current = viewer;
    viewer.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.5));
    viewer.fov = 55;
    viewer.zoom = 0.78;
    // плавна idle-анімація + авто-обертання
    viewer.autoRotate = true;
    viewer.autoRotateSpeed = 2.2;
    const walk = new skinview3d.WalkingAnimation();
    walk.speed = 0.45;
    viewer.animation = walk;
    // керування мишкою: обертання + зум
    viewer.controls.enableRotate = true;
    viewer.controls.enableZoom = true;
    viewer.controls.enablePan = false;
    // світло краще за дефолт
    viewer.renderer.setClearColor(0, 0);

    // Адаптивний розмір під контейнер без обрізання на 1280×720 / 1180×700
    const ro =
      typeof ResizeObserver !== "undefined" && wrapRef.current
        ? new ResizeObserver((entries) => {
            const w = entries[0]?.contentRect.width ?? 0;
            if (w <= 0) return;
            const next = Math.max(220, Math.min(420, Math.floor(w)));
            viewer.setSize(next, next);
          })
        : null;
    if (ro && wrapRef.current) ro.observe(wrapRef.current);

    // зупиняємо цикл requestAnimationFrame, коли вікно згорнуте або приховане
    const syncPaused = () => {
      viewer.renderPaused = document.hidden;
    };
    document.addEventListener("visibilitychange", syncPaused);

    return () => {
      ro?.disconnect();
      document.removeEventListener("visibilitychange", syncPaused);
      viewer.renderPaused = true;
      // очищення геометрій, матеріалів і примусове звільнення WebGL-контексту
      viewer.scene.traverse((obj: any) => {
        if (obj.geometry?.dispose) obj.geometry.dispose();
        if (Array.isArray(obj.material)) {
          obj.material.forEach((m: any) => m?.dispose?.());
        } else if (obj.material?.dispose) {
          obj.material.dispose();
        }
      });
      try {
        viewer.renderer.forceContextLoss();
      } catch {
        // ігноруємо в тестовому середовищі без WebGL
      }
      viewer.dispose();
      viewerRef.current = null;
    };
  }, []);

  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer) return;
    const resolvedModel: "default" | "slim" = model === "slim" ? "slim" : "default";
    const src = skin || defaultSkinUrl(resolvedModel);
    if (resolvedModel === "slim") {
      void viewer.loadSkin(src, { model: "slim" }).catch(() => {});
      return;
    }
    let cancelled = false;
    void adaptSlimTextureForClassic(src).then((adapted) => {
      if (!cancelled) {
        void viewer.loadSkin(adapted, { model: "default" }).catch(() => {});
      }
    });
    return () => {
      cancelled = true;
    };
  }, [skin, model]);

  useEffect(() => {
    const nextUrl = capeProp !== undefined ? capeProp : typeof localStorage !== "undefined" ? localStorage.getItem("voxel-cape-url") : null;
    setCapeOn(Boolean(nextUrl));
  }, [capeProp]);

  // Перемикання анімації (Стояти / Йти / Бігти) і швидкості обертання/анімації
  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer) return;
    if (anim === "idle") {
      const idle = new skinview3d.IdleAnimation();
      idle.speed = rotSpeed;
      viewer.animation = idle;
    } else if (anim === "run") {
      const run = new skinview3d.RunningAnimation();
      run.speed = 0.7 * rotSpeed;
      viewer.animation = run;
    } else {
      const walk = new skinview3d.WalkingAnimation();
      walk.speed = 0.45 * rotSpeed;
      viewer.animation = walk;
    }
  }, [anim, rotSpeed]);

  // Збереження й застосування швидкості обертання (0.1 .. 3.0)
  useEffect(() => {
    try {
      if (typeof localStorage !== "undefined") {
        localStorage.setItem("voxel-skin-rot-speed", String(rotSpeed));
      }
    } catch {
      /* ignore storage errors */
    }
    const viewer = viewerRef.current;
    if (viewer) {
      viewer.autoRotateSpeed = 2.2 * rotSpeed;
      if (viewer.animation) {
        const base = anim === "run" ? 0.7 : anim === "walk" ? 0.45 : 1.0;
        viewer.animation.speed = base * rotSpeed;
      }
    }
  }, [rotSpeed, anim]);

  // Перемикання другого (зовнішнього) шару скіна
  useEffect(() => {
    const viewer = viewerRef.current;
    const s = viewer?.playerObject?.skin;
    if (!s) return;
    s.head.outerLayer.visible = outerLayer;
    s.body.outerLayer.visible = outerLayer;
    s.leftArm.outerLayer.visible = outerLayer;
    s.rightArm.outerLayer.visible = outerLayer;
    s.leftLeg.outerLayer.visible = outerLayer;
    s.rightLeg.outerLayer.visible = outerLayer;
  }, [outerLayer, skin, model]);

  // єдиний ефект завантаження/скидання плаща (без підміни чи обрізання текстури елітр)
  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer) return;
    if (!capeOn || !capeUrl) {
      viewer.resetCape();
      return;
    }
    void viewer.loadCape(capeUrl, { backEquipment: "cape" }).catch(() => {});
  }, [capeOn, capeUrl]);

  const pillCls = (on: boolean, disabled = false) =>
    `rounded-lg border px-2 py-1 text-[11px] font-medium transition-colors ${
      disabled
        ? "cursor-not-allowed border-white/5 text-zinc-600 opacity-60"
        : on
          ? "border-accent/50 bg-accent/15 text-white"
          : "border-white/10 text-zinc-400 hover:bg-white/5 hover:text-zinc-200"
    }`;

  const handleToggleCape = () => {
    if (!capeUrl) return;
    setCapeOn((prev) => !prev);
  };

  return (
    <div ref={wrapRef} className="flex w-full flex-col items-center gap-2.5 overflow-hidden">
      <canvas ref={ref} className="max-h-[420px] max-w-full cursor-grab active:cursor-grabbing" />
      <div className="flex flex-wrap items-center justify-center gap-1.5 text-xs">
        <button type="button" className={pillCls(anim === "idle")} onClick={() => setAnim("idle")}>
          Стояти
        </button>
        <button type="button" className={pillCls(anim === "walk")} onClick={() => setAnim("walk")}>
          Йти
        </button>
        <button type="button" className={pillCls(anim === "run")} onClick={() => setAnim("run")}>
          Бігти
        </button>
        <span className="mx-0.5 h-4 w-px bg-white/10" />
        <button type="button" className={pillCls(outerLayer)} onClick={() => setOuterLayer((v) => !v)}>
          Другий шар
        </button>
        <button
          type="button"
          disabled={!capeUrl}
          className={pillCls(Boolean(capeUrl) && capeOn, !capeUrl)}
          onClick={handleToggleCape}
        >
          {t("skinsCapeToggle")}
        </button>
      </div>
      <label className="flex w-full max-w-[260px] items-center gap-2 px-1 text-[11px] text-zinc-400">
        <span className="shrink-0">Швидкість обертання</span>
        <input
          type="range"
          min={0.1}
          max={3}
          step={0.1}
          value={rotSpeed}
          onChange={(e) => setRotSpeed(Number(e.target.value))}
          aria-label="Швидкість обертання"
          className="h-1 flex-1 cursor-pointer accent-accent"
        />
        <span className="w-8 shrink-0 text-right tabular-nums text-zinc-200">{rotSpeed.toFixed(1)}x</span>
      </label>
      <span className="text-[11px] text-muted">{t("skins3dHint")}</span>
    </div>
  );
}
