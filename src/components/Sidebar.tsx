import { useEffect, useRef, useState } from "react";
import {
  AnimatePresence,
  motion,
  useMotionValue,
  useReducedMotion,
  useSpring,
  useTransform,
  type MotionValue,
} from "framer-motion";
import {
  Camera,
  FolderOpen,
  Globe,
  Heart,
  Home,
  Layers,
  Loader2,
  Package,
  Play,
  Server,
  Settings,
  Share2,
  Shirt,
  Square,
  Terminal,
  Users,
  type LucideIcon,
} from "lucide-react";
import { api } from "../lib/api";
import { IOS_EASE, IOS_SPRING_SNAPPY } from "../lib/motion";
import { useT, type TranslationKey } from "../i18n";
import { useStore, type View } from "../store";
import { InstanceSelect } from "./LaunchBar";
import { LogoMark } from "./Logo";

const ITEMS: { id: View; labelKey: TranslationKey; icon: LucideIcon }[] = [
  { id: "home", labelKey: "navHome", icon: Home },
  { id: "instances", labelKey: "navInstances", icon: Layers },
  { id: "modstore", labelKey: "navModstore", icon: Package },
  { id: "servers", labelKey: "navServers", icon: Server },
  { id: "gallery", labelKey: "navGalleryShort", icon: Camera },
  { id: "saves", labelKey: "navSavesShort", icon: Globe },
  { id: "skins", labelKey: "navSkins", icon: Shirt },
  { id: "donations", labelKey: "navDonations", icon: Heart },
  { id: "settings", labelKey: "navSettings", icon: Settings },
];

const DOCK_BASE_SIZE = 36;
const DOCK_MAX_SIZE = 46;
const DOCK_ICON_BASE = 17;
const DOCK_ICON_MAX = 21;
const DOCK_DISTANCE = 110;
const DOCK_SPRING = { stiffness: 360, damping: 26, mass: 0.6 };

interface DockIconProps {
  mouseX: MotionValue<number>;
  reducedMotion: boolean;
  onClick: () => void;
  title: string;
  ariaLabel: string;
  active?: boolean;
  icon: LucideIcon;
  badge?: number;
  dataFriendsToggle?: boolean;
  activeLayoutId?: string;
}

function DockIconButton({
  mouseX,
  reducedMotion,
  onClick,
  title,
  ariaLabel,
  active = false,
  icon: Icon,
  badge,
  dataFriendsToggle,
  activeLayoutId,
}: DockIconProps) {
  const ref = useRef<HTMLButtonElement>(null);

  const distance = useTransform(mouseX, (val) => {
    if (reducedMotion || !Number.isFinite(val)) return Infinity;
    const bounds = ref.current?.getBoundingClientRect();
    if (!bounds) return Infinity;
    return val - (bounds.left + bounds.width / 2);
  });

  const targetSize = useTransform(
    distance,
    [-DOCK_DISTANCE, 0, DOCK_DISTANCE],
    [DOCK_BASE_SIZE, DOCK_MAX_SIZE, DOCK_BASE_SIZE],
  );
  const size = useSpring(targetSize, DOCK_SPRING);

  const targetIconSize = useTransform(
    size,
    [DOCK_BASE_SIZE, DOCK_MAX_SIZE],
    [DOCK_ICON_BASE, DOCK_ICON_MAX],
  );

  return (
    <motion.button
      ref={ref}
      type="button"
      data-friends-toggle={dataFriendsToggle ? "" : undefined}
      onClick={onClick}
      title={title}
      aria-label={ariaLabel}
      style={{ width: size, height: size }}
      whileTap={reducedMotion ? undefined : { scale: 0.88, y: 2 }}
      transition={DOCK_SPRING}
      className={`relative flex shrink-0 items-center justify-center rounded-xl transition-colors hover:z-20 ${
        active
          ? dataFriendsToggle
            ? "z-10 bg-accent/20 text-accent"
            : "z-10 text-white"
          : "text-muted hover:bg-white/10 hover:text-white"
      }`}
    >
      {active && activeLayoutId && (
        <motion.span
          layoutId={activeLayoutId}
          className="absolute inset-0 rounded-xl border border-accent/35 bg-accent/25 shadow-glow-sm"
          transition={IOS_SPRING_SNAPPY}
        />
      )}
      <motion.span
        style={{ width: targetIconSize, height: targetIconSize }}
        className="relative z-10 flex items-center justify-center"
      >
        <Icon className={`h-full w-full ${active && activeLayoutId ? "text-accent" : ""}`} />
      </motion.span>
      {badge !== undefined && badge > 0 && (
        <span className="absolute right-0.5 top-0.5 z-20 rounded-full bg-accent px-1 text-[9px] font-bold leading-3 text-white">
          {badge}
        </span>
      )}
    </motion.button>
  );
}

export function Sidebar() {
  const { t, fmtError } = useT();
  const view = useStore((s) => s.view);
  const setView = useStore((s) => s.setView);
  const setSocialOpen = useStore((s) => s.setSocialOpen);
  const socialOpen = useStore((s) => s.socialOpen);
  const setExporterOpen = useStore((s) => s.setExporterOpen);
  const friends = useStore((s) => s.friends);
  const onlineCount = useStore((s) => s.onlineCount);
  const config = useStore((s) => s.config);
  const phase = useStore((s) => s.phase);
  const progress = useStore((s) => s.progress);
  const message = useStore((s) => s.message);
  const launch = useStore((s) => s.launch);
  const stop = useStore((s) => s.stop);
  const consoleOpen = useStore((s) => s.consoleOpen);
  const setConsoleOpen = useStore((s) => s.setConsoleOpen);

  const position = config?.sidebar_position ?? "left";
  const compact = config?.sidebar_compact ?? false;
  const friendsHidden = config?.friends_position === "hidden";
  const winter = config?.winter_theme ?? true;

  const [dockHidden, setDockHidden] = useState(false);
  const [dockHovered, setDockHovered] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const mouseX = useMotionValue<number>(Infinity);
  const reducedMotion = Boolean(useReducedMotion());

  // Скидаємо автоприховування доку при перемиканні вкладки або зміні позиції меню
  useEffect(() => {
    setDockHidden(false);
  }, [view, position]);

  // Автоприховування нижнього доку лише коли sidebar_position === "bottom" і користувач дійшов до самого низу
  useEffect(() => {
    if (position !== "bottom") {
      setDockHidden(false);
      return;
    }
    // При зміні вкладки завжди повертаємо док у видимий стан
    setDockHidden(false);

    const scrollEl = document.querySelector<HTMLElement>('[data-main-scroll="true"]');
    if (!scrollEl) return;

    let observedInner: Element | null = null;

    const evaluate = () => {
      const distanceToBottom = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight;
      const isScrollable = scrollEl.scrollHeight > scrollEl.clientHeight + 32;
      if (!isScrollable) {
        setDockHidden(false);
      } else if (distanceToBottom <= 24) {
        setDockHidden(true);
      } else if (distanceToBottom > 48) {
        setDockHidden(false);
      }
    };

    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(evaluate) : null;
    ro?.observe(scrollEl);

    const syncInnerObserver = () => {
      const nextInner = scrollEl.querySelector('[data-main-scroll-inner="true"]') ?? scrollEl.firstElementChild;
      if (nextInner && nextInner !== observedInner) {
        if (observedInner) ro?.unobserve(observedInner);
        observedInner = nextInner;
        ro?.observe(nextInner);
      }
      evaluate();
    };

    syncInnerObserver();
    scrollEl.addEventListener("scroll", evaluate, { passive: true });
    const mo = typeof MutationObserver !== "undefined" ? new MutationObserver(syncInnerObserver) : null;
    mo?.observe(scrollEl, { childList: true });

    return () => {
      scrollEl.removeEventListener("scroll", evaluate);
      ro?.disconnect();
      mo?.disconnect();
    };
  }, [position, view]);

  if (position === "bottom") {
    const busy = phase === "checking" || phase === "launching";
    const running = phase === "running";
    const canLaunch = !!config?.active_instance;
    const showPill = (busy && !!message) || (phase === "error" && !!message);
    const effectiveHidden = dockHidden && !menuOpen && !dockHovered;

    return (
      <>
        {effectiveHidden && (
          <div
            aria-hidden="true"
            className="fixed bottom-0 left-1/2 z-40 h-4 w-80 max-w-[80vw] -translate-x-1/2"
            onMouseEnter={() => setDockHovered(true)}
          />
        )}
        <div className="pointer-events-none fixed bottom-3 left-1/2 z-40 w-max max-w-[calc(100vw-24px)] -translate-x-1/2">
        <nav
          aria-label={t("navDockAria")}
          data-testid="unified-bottom-dock"
          onMouseEnter={() => setDockHovered(true)}
          onMouseLeave={() => setDockHovered(false)}
          className={`glass relative flex items-center gap-2 overflow-visible border border-white/10 px-2.5 py-1.5 shadow-glow ${
            effectiveHidden ? "pointer-events-none" : "pointer-events-auto"
          }`}
          style={{
            borderRadius: "var(--radius-card)",
            transform: effectiveHidden ? "translateY(calc(100% + 24px))" : "translateY(0)",
            opacity: effectiveHidden ? 0 : 1,
            transition:
              "transform 260ms cubic-bezier(0.32, 0.72, 0, 1), opacity 260ms cubic-bezier(0.32, 0.72, 0, 1)",
          }}
        >
          {/* Тонкий анімований прогрес-бар уздовж нижнього краю капсули */}
          {(busy || running) && (
            <div
              className="pointer-events-none absolute inset-0 overflow-hidden"
              style={{ borderRadius: "var(--radius-card)" }}
            >
              <motion.div
                className="absolute bottom-0 left-0 h-[2.5px] w-full origin-left bg-accent shadow-glow-sm"
                initial={{ scaleX: 0 }}
                animate={{ scaleX: (running ? 100 : progress) / 100 }}
                transition={{ duration: 0.28, ease: IOS_EASE }}
              />
            </div>
          )}

          {/* 1. Ліва зона — вибір інстанції / версії */}
          <div className="shrink-0">
            <InstanceSelect compact onOpenChange={setMenuOpen} />
          </div>

          <span className="h-6 w-px shrink-0 bg-white/10" />

          {/* 2. Центральна зона — macOS Dock із пружною магніфікацією */}
          <div
            onMouseMove={(e) => {
              if (!reducedMotion) mouseX.set(e.clientX);
            }}
            onMouseLeave={() => mouseX.set(Infinity)}
            className="flex h-9 min-w-0 items-end gap-2 overflow-visible px-1"
          >
            {ITEMS.map(({ id, labelKey, icon }) => {
              const label = t(labelKey);
              return (
                <DockIconButton
                  key={id}
                  mouseX={mouseX}
                  reducedMotion={reducedMotion}
                  onClick={() => setView(id)}
                  title={label}
                  ariaLabel={label}
                  active={view === id}
                  icon={icon}
                  activeLayoutId="dock-nav-pill"
                />
              );
            })}
            <span className="mx-0.5 mb-2 h-5 w-px shrink-0 bg-white/10" />
            {!friendsHidden && (
              <DockIconButton
                mouseX={mouseX}
                reducedMotion={reducedMotion}
                onClick={() => setSocialOpen(!socialOpen)}
                title={t("navFriendsTitle")}
                ariaLabel={t("navFriends")}
                active={socialOpen}
                icon={Users}
                badge={friends.length}
                dataFriendsToggle
              />
            )}
            <DockIconButton
              mouseX={mouseX}
              reducedMotion={reducedMotion}
              onClick={() => setExporterOpen(true)}
              title={t("navSharePacks")}
              ariaLabel={t("navSharePacks")}
              icon={Share2}
            />
            <DockIconButton
              mouseX={mouseX}
              reducedMotion={reducedMotion}
              onClick={() => void api.openFolder()}
              title={t("navGameFolder")}
              ariaLabel={t("navGameFolder")}
              icon={FolderOpen}
            />
          </div>

          <span className="h-6 w-px shrink-0 bg-white/10" />

          {/* 3. Права зона — консоль і запуск */}
          <div className="relative flex shrink-0 items-center gap-1.5">
            <AnimatePresence>
              {showPill && (
                <motion.div
                  key={phase === "error" ? "dock-err" : "dock-status"}
                  initial={{ opacity: 0, y: 6, scale: 0.94 }}
                  animate={{ opacity: 1, y: 0, scale: 1 }}
                  exit={{ opacity: 0, y: 6, scale: 0.94 }}
                  transition={IOS_SPRING_SNAPPY}
                  className={`pointer-events-none absolute bottom-full right-0 mb-2.5 max-w-[280px] truncate rounded-full border px-3 py-1 text-[11px] font-medium shadow-glow backdrop-blur-xl ${
                    phase === "error"
                      ? "border-red-500/40 bg-red-950/90 text-red-200"
                      : "border-white/15 bg-surface/95 text-zinc-200"
                  }`}
                >
                  {phase === "error" ? fmtError(message) : message}
                </motion.div>
              )}
            </AnimatePresence>

            <button
              onClick={() => setConsoleOpen(!consoleOpen)}
              className={`btn h-9 w-9 shrink-0 !p-0 ${
                consoleOpen || running ? "!border-accent/40 !bg-accent/15 text-accent" : ""
              }`}
              title={t("consoleTitle")}
              aria-label={t("consoleTitle")}
            >
              <Terminal size={15} />
            </button>

            {running ? (
              <motion.button
                whileTap={{ scale: 0.965 }}
                transition={IOS_SPRING_SNAPPY}
                onClick={() => void stop()}
                className="flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-xl border border-red-500/40 bg-red-500/15 px-3.5 text-xs font-semibold tracking-wide text-red-300 transition-colors hover:bg-red-500/25"
              >
                <Square size={12} fill="currentColor" />
                {t("launchStop")}
              </motion.button>
            ) : (
              <motion.button
                whileHover={{ scale: busy || !canLaunch ? 1 : 1.025 }}
                whileTap={{ scale: busy || !canLaunch ? 1 : 0.965 }}
                transition={IOS_SPRING_SNAPPY}
                disabled={busy || !canLaunch}
                onClick={() => void launch()}
                className={`flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-xl px-4 text-xs font-bold tracking-wide text-white shadow-glow transition-[filter] hover:brightness-110 disabled:opacity-50 disabled:shadow-none ${
                  winter
                    ? "bg-gradient-to-r from-[#9f1239] via-[#fbbf24] to-[#f97316]"
                    : "bg-accent"
                }`}
              >
                {busy ? <Loader2 size={14} className="animate-spin" /> : <Play size={14} fill="currentColor" />}
                {busy ? (progress > 0 ? `${progress}%` : t("launchBtnBusy")) : t("launchBtnText")}
              </motion.button>
            )}
          </div>
        </nav>
      </div>
      </>
    );
  }

  return (
    <aside
      className={`flex shrink-0 flex-col gap-0.5 pb-3 pt-1.5 ${
        compact ? "w-16 items-center px-1.5" : "w-56 px-2.5"
      }`}
    >
      <div className={`mb-3 flex items-center py-1.5 ${compact ? "justify-center px-0" : "gap-2.5 px-2.5"}`}>
        <LogoMark size={30} glow festive={winter} />
        {!compact && (
          <>
            <div className="leading-tight">
              <div className="font-display text-sm font-semibold tracking-tight">Voxel</div>
              <div className="text-[10px] text-muted">Launcher</div>
            </div>
            {onlineCount !== null && onlineCount > 0 && (
              <span
                className="ml-auto flex items-center gap-1 rounded-full bg-emerald-400/10 px-1.5 py-0.5 text-[9px] font-semibold text-emerald-400"
                title={t("onlineUsersTitle")}
              >
                <span className="h-1.5 w-1.5 rounded-full bg-emerald-400 animate-pulse" />
                {onlineCount}
              </span>
            )}
          </>
        )}
      </div>

      <nav className={`flex flex-col gap-0.5 ${compact ? "w-full items-center" : ""}`}>
        {ITEMS.map(({ id, labelKey, icon: Icon }) => {
          const label = t(labelKey);
          const active = view === id;
          return (
            <button
              key={id}
              onClick={() => setView(id)}
              title={compact ? label : undefined}
              aria-label={label}
              className={`ios-ease relative flex items-center rounded-lg text-[13px] font-medium transition-transform duration-[240ms] active:scale-[0.97] ${
                compact ? "h-10 w-10 justify-center" : "gap-2.5 px-2.5 py-1.5"
              } ${active ? "text-white" : "text-muted hover:bg-white/5 hover:text-zinc-200"}`}
            >
              {active && (
                <motion.span
                  layoutId="sidebar-nav-pill"
                  className="absolute inset-0 rounded-lg border border-accent/30 bg-accent/15 shadow-glow-sm"
                  transition={IOS_SPRING_SNAPPY}
                />
              )}
              <Icon size={16} className={`relative ${active ? "text-accent" : ""}`} />
              {!compact && <span className="relative">{label}</span>}
            </button>
          );
        })}
      </nav>

      {!friendsHidden && (
        <button
          data-friends-toggle
          onClick={() => setSocialOpen(!socialOpen)}
          className={`flex items-center rounded-lg text-[13px] text-muted transition-colors hover:bg-white/5 hover:text-zinc-200 ${
            compact ? "h-10 w-10 justify-center" : "gap-2.5 px-2.5 py-1.5"
          } ${socialOpen ? "!text-accent" : ""}`}
          title={t("navFriendsTitle")}
        >
          <Users size={16} />
          {!compact && (
            <>
              {t("navFriends")}
              {friends.length > 0 && <span className="ml-auto rounded-full bg-white/10 px-1.5 text-[10px]">{friends.length}</span>}
            </>
          )}
        </button>
      )}

      <button
        onClick={() => setExporterOpen(true)}
        className={`flex items-center rounded-lg text-[13px] text-muted transition-colors hover:bg-white/5 hover:text-zinc-200 ${
          compact ? "h-10 w-10 justify-center" : "gap-2.5 px-2.5 py-1.5"
        }`}
        title={t("navSharePacksTitle")}
      >
        <Share2 size={16} />
        {!compact && t("navSharePacks")}
      </button>

      <button
        onClick={() => void api.openFolder()}
        title={compact ? t("navGameFolder") : undefined}
        className={`mt-auto flex items-center rounded-lg text-[13px] text-muted transition-colors hover:bg-white/5 hover:text-zinc-200 ${
          compact ? "h-10 w-10 justify-center" : "gap-2.5 px-2.5 py-1.5"
        }`}
      >
        <FolderOpen size={16} />
        {!compact && t("navGameFolder")}
      </button>
    </aside>
  );
}
