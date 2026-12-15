import { useEffect, useRef, useState } from "react";
import * as skinview3d from "skinview3d";
import { useT } from "../i18n";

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
  const [capeOn, setCapeOn] = useState(() => {
    const initial = capeProp ?? (typeof localStorage !== "undefined" ? localStorage.getItem("voxel-cape-url") : null);
    return Boolean(initial);
  });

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
    if (skin) {
      void viewer.loadSkin(skin, { model }).catch(() => {});
    } else {
      viewer.resetSkin();
    }
  }, [skin, model]);

  useEffect(() => {
    const capeUrl = capeProp ?? (typeof localStorage !== "undefined" ? localStorage.getItem("voxel-cape-url") : null);
    setCapeOn(Boolean(capeUrl));
  }, [capeProp]);

  // єдиний ефект завантаження/скидання плаща (без подвійного loadCape при монтуванні)
  useEffect(() => {
    const viewer = viewerRef.current;
    if (!viewer) return;
    const capeUrl = capeProp ?? (typeof localStorage !== "undefined" ? localStorage.getItem("voxel-cape-url") : null);
    if (capeOn && capeUrl) {
      void viewer.loadCape(capeUrl).catch(() => {});
    } else {
      viewer.resetCape();
    }
  }, [capeOn, capeProp]);

  const capeUrl = capeProp ?? (typeof localStorage !== "undefined" ? localStorage.getItem("voxel-cape-url") : null);

  return (
    <div ref={wrapRef} className="flex w-full flex-col items-center gap-3 overflow-hidden">
      <canvas ref={ref} className="max-h-[420px] max-w-full cursor-grab active:cursor-grabbing" />
      <div className="flex items-center gap-2 text-xs text-muted">
        <span>{t("skins3dHint")}</span>
        {capeUrl && (
          <button
            className={`rounded-lg border px-2 py-1 transition-colors ${capeOn ? "border-accent/50 bg-accent/15 text-white" : "border-white/10 text-zinc-400 hover:bg-white/5"}`}
            onClick={() => setCapeOn((v) => !v)}
          >
            {t("skinsCapeToggle")}
          </button>
        )}
      </div>
    </div>
  );
}
