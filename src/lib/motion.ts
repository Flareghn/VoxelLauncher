/**
 * Unified iOS / iPhone-inspired motion physics for Voxel Launcher.
 * Fast initial response with silky deceleration and zero unnecessary bounce.
 * All presets target GPU-composited properties (transform, opacity) only.
 */

export const IOS_EASE = [0.32, 0.72, 0, 1] as const;
export const IOS_EASE_OUT = [0.22, 1, 0.36, 1] as const;

export const IOS_SPRING_SNAPPY = {
  type: "spring",
  stiffness: 420,
  damping: 34,
  mass: 0.8,
} as const;

export const IOS_SPRING_SMOOTH = {
  type: "spring",
  stiffness: 300,
  damping: 30,
  mass: 0.9,
} as const;

export const IOS_SPRING_SHEET = {
  type: "spring",
  stiffness: 340,
  damping: 32,
  mass: 0.85,
} as const;

export const IOS_PAGE_TRANSITION = {
  duration: 0.22,
  ease: IOS_EASE,
} as const;

export const IOS_BACKDROP_TRANSITION = {
  duration: 0.28,
  ease: IOS_EASE,
} as const;

export const IOS_MODAL_TRANSITION = {
  duration: 0.26,
  ease: IOS_EASE,
} as const;

export const IOS_MENU_TRANSITION = {
  duration: 0.2,
  ease: IOS_EASE,
} as const;

export const IOS_PAGE_MOTION = {
  initial: { opacity: 0, y: 6 },
  animate: { opacity: 1, y: 0 },
  transition: IOS_PAGE_TRANSITION,
} as const;

export const IOS_MODAL_MOTION = {
  initial: { opacity: 0, scale: 0.94, y: 8 },
  animate: { opacity: 1, scale: 1, y: 0 },
  exit: { opacity: 0, scale: 0.96, y: 6 },
  transition: IOS_MODAL_TRANSITION,
} as const;
