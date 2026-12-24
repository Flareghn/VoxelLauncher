/**
 * Чиста логіка скінів акаунтів: перемикач «Синхронізувати скіни між аккаунтами».
 * sync = true  → спільний скін для всіх акаунтів (зміна застосовується до всіх).
 * sync = false → у кожного акаунта власний скін/модель/плащ.
 */

import defaultAlexPng from "../assets/alex.png";
import defaultStevePng from "../assets/steve.png";

export type SkinModel = "default" | "slim";

/** Вбудований дефолтний PNG-скін за моделлю: Classic → Steve, Slim → Alex. */
export function defaultSkinUrl(model: SkinModel): string {
  return model === "slim" ? defaultAlexPng : defaultStevePng;
}

/**
 * Визначає модель скіна (`slim` / `default`) за RGBA-пікселями 64×64+ PNG
 * (той самий алгоритм, що й у Minecraft та `skinview-utils::inferModelType`).
 */
export function inferModelFromPixels(width: number, height: number, data: Uint8ClampedArray): SkinModel {
  if (width < 64 || height < 64 || width !== height) return "default";
  const scale = width / 64;

  const isTransparent = (x0: number, y0: number, w: number, h: number) => {
    const sx = Math.floor(x0 * scale);
    const sy = Math.floor(y0 * scale);
    const sw = Math.floor(w * scale);
    const sh = Math.floor(h * scale);
    for (let x = sx; x < sx + sw; x++) {
      for (let y = sy; y < sy + sh; y++) {
        const off = (x + y * width) * 4;
        if (data[off + 3] !== 0) return false;
      }
    }
    return true;
  };

  const isSolidColor = (x0: number, y0: number, w: number, h: number, v: number) => {
    const sx = Math.floor(x0 * scale);
    const sy = Math.floor(y0 * scale);
    const sw = Math.floor(w * scale);
    const sh = Math.floor(h * scale);
    for (let x = sx; x < sx + sw; x++) {
      for (let y = sy; y < sy + sh; y++) {
        const off = (x + y * width) * 4;
        if (data[off] !== v || data[off + 1] !== v || data[off + 2] !== v || data[off + 3] !== 255) {
          return false;
        }
      }
    }
    return true;
  };

  const isSlim =
    isTransparent(50, 16, 2, 4) ||
    isTransparent(54, 20, 2, 12) ||
    isTransparent(42, 48, 2, 4) ||
    isTransparent(46, 52, 2, 12) ||
    (isSolidColor(50, 16, 2, 4, 0) &&
      isSolidColor(54, 20, 2, 12, 0) &&
      isSolidColor(42, 48, 2, 4, 0) &&
      isSolidColor(46, 52, 2, 12, 0)) ||
    (isSolidColor(50, 16, 2, 4, 255) &&
      isSolidColor(54, 20, 2, 12, 255) &&
      isSolidColor(42, 48, 2, 4, 255) &&
      isSolidColor(46, 52, 2, 12, 255));

  return isSlim ? "slim" : "default";
}

/** Асинхронне автовизначення моделі (`default` / `slim`) із PNG data URL. */
export function detectSkinModel(dataUrl: string): Promise<SkinModel> {
  return new Promise((resolve) => {
    if (typeof Image === "undefined" || typeof document === "undefined") {
      resolve("default");
      return;
    }
    const img = new Image();
    img.onload = () => {
      try {
        if (img.width < 64 || img.height < 64 || img.width !== img.height) {
          resolve("default");
          return;
        }
        const canvas = document.createElement("canvas");
        canvas.width = img.width;
        canvas.height = img.height;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) {
          resolve("default");
          return;
        }
        ctx.drawImage(img, 0, 0);
        const rgba = ctx.getImageData(0, 0, img.width, img.height).data;
        resolve(inferModelFromPixels(img.width, img.height, rgba));
      } catch {
        resolve("default");
      }
    };
    img.onerror = () => resolve("default");
    img.src = dataUrl;
  });
}

/**
 * Неруйнівна адаптація slim-текстури (3 px руки) під Classic-модель (4 px руки).
 * Не змінює вихідний буфер і НЕ чіпає зовнішній шар (sleeves / hat / jacket / pants).
 * Повертає нову копію RGBA-масиву (або ту саму копію без правок, якщо скін уже Classic).
 */
export function adaptSlimPixelsForClassic(width: number, height: number, src: Uint8ClampedArray): Uint8ClampedArray {
  const out = new Uint8ClampedArray(src);
  if (width < 64 || height < 64 || width !== height) return out;
  if (inferModelFromPixels(width, height, src) !== "slim") return out;

  const scale = width / 64;
  const copyPx = (sx: number, sy: number, dx: number, dy: number) => {
    const so = (sx + sy * width) * 4;
    const do_ = (dx + dy * width) * 4;
    out[do_] = src[so];
    out[do_ + 1] = src[so + 1];
    out[do_ + 2] = src[so + 2];
    out[do_ + 3] = src[so + 3];
  };

  const adaptArm = (ox: number, oy: number) => {
    const x0 = Math.floor(ox * scale);
    const yTop = Math.floor(oy * scale);
    const hTop = Math.floor(4 * scale);
    const ySide = Math.floor((oy + 4) * scale);
    const hSide = Math.floor(12 * scale);

    // Top & Bottom row (ox+4..ox+12, oy..oy+4):
    // slim: top [4..7), bottom [7..10) -> classic: top [4..8), bottom [8..12)
    for (let dy = 0; dy < hTop; dy++) {
      const y = yTop + dy;
      const sx4 = x0 + Math.floor(4 * scale);
      const w3 = Math.floor(3 * scale);
      const w1 = Math.floor(1 * scale);
      // top: copy 3px + duplicate 3rd px into 4th col
      for (let i = 0; i < w3; i++) copyPx(sx4 + i, y, sx4 + i, y);
      for (let i = 0; i < w1; i++) copyPx(sx4 + w3 - 1, y, sx4 + w3 + i, y);
      // bottom: shift 3px right by 1px + duplicate 3rd px into 4th col
      const sx7 = x0 + Math.floor(7 * scale);
      const dx8 = x0 + Math.floor(8 * scale);
      for (let i = 0; i < w3; i++) copyPx(sx7 + i, y, dx8 + i, y);
      for (let i = 0; i < w1; i++) copyPx(sx7 + w3 - 1, y, dx8 + w3 + i, y);
    }

    // Side row (ox..ox+16, oy+4..oy+16):
    // slim: right [0..4), front [4..7), left [7..11), back [11..14)
    // classic: right [0..4), front [4..8), left [8..12), back [12..16)
    const w1 = Math.floor(1 * scale);
    const w3 = Math.floor(3 * scale);
    const w4 = Math.floor(4 * scale);
    for (let dy = 0; dy < hSide; dy++) {
      const y = ySide + dy;
      // right [0..4) stays in place
      // front [4..7) + duplicate col 6 -> 7
      const fSrc = x0 + Math.floor(4 * scale);
      for (let i = 0; i < w1; i++) copyPx(fSrc + w3 - 1, y, fSrc + w3 + i, y);
      // left [7..11) shifts to [8..12)
      const lSrc = x0 + Math.floor(7 * scale);
      const lDst = x0 + Math.floor(8 * scale);
      for (let i = 0; i < w4; i++) copyPx(lSrc + i, y, lDst + i, y);
      // back [11..14) shifts to [12..15) + duplicate col 13 -> 15
      const bSrc = x0 + Math.floor(11 * scale);
      const bDst = x0 + Math.floor(12 * scale);
      for (let i = 0; i < w3; i++) copyPx(bSrc + i, y, bDst + i, y);
      for (let i = 0; i < w1; i++) copyPx(bSrc + w3 - 1, y, bDst + w3 + i, y);
    }
  };

  // Right arm (inner layer 1) at (40, 16)
  adaptArm(40, 16);
  // Left arm (inner layer 1) at (32, 48)
  adaptArm(32, 48);

  return out;
}

/**
 * Повертає адаптований data URL для `Classic (Steve)` прев'ю (не змінюючи файл на диску).
 * Якщо скін уже Classic або canvas недоступний — повертає оригінальний `dataUrl`.
 */
export function adaptSlimTextureForClassic(dataUrl: string): Promise<string> {
  return new Promise((resolve) => {
    if (typeof Image === "undefined" || typeof document === "undefined") {
      resolve(dataUrl);
      return;
    }
    let settled = false;
    const finish = (result: string) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(result);
    };
    const timer = setTimeout(() => finish(dataUrl), 1500);
    const img = new Image();
    img.onload = () => {
      try {
        if (img.width < 64 || img.height < 64 || img.width !== img.height) {
          finish(dataUrl);
          return;
        }
        const canvas = document.createElement("canvas");
        canvas.width = img.width;
        canvas.height = img.height;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) {
          finish(dataUrl);
          return;
        }
        ctx.drawImage(img, 0, 0);
        const imgData = ctx.getImageData(0, 0, img.width, img.height);
        if (inferModelFromPixels(img.width, img.height, imgData.data) !== "slim") {
          finish(dataUrl);
          return;
        }
        const adapted = adaptSlimPixelsForClassic(img.width, img.height, imgData.data);
        ctx.putImageData(new ImageData(new Uint8ClampedArray(adapted), img.width, img.height), 0, 0);
        finish(canvas.toDataURL("image/png"));
      } catch {
        finish(dataUrl);
      }
    };
    img.onerror = () => finish(dataUrl);
    img.src = dataUrl;
  });
}

/**
 * Стандартна альфа-маска крила елітр Minecraft (10×20, область front `x=24..33, y=2..21`).
 * `0` (.) — повна прозорість поза силуетом крила; `1` (X) — піксель крила,
 * заповнюється кольорами користувацького плаща (`x=1..11, y=1..17`).
 *
 * Колонка `0` — зовнішній край крила, колонка `9` — внутрішній (біля спини).
 */
const ELYTRA_WING_MASK: readonly string[] = [
  "......XXXX", // y=0  (shoulder mount)
  "....XXXXXX", // y=1
  "...XXXXXXX", // y=2
  "..XXXXXXXX", // y=3
  "..XXXXXXXX", // y=4
  ".XXXXXXXXX", // y=5
  ".XXXXXXXXX", // y=6
  ".XXXXXXXXX", // y=7
  "XXXXXXXXXX", // y=8
  "XXXXXXXXXX", // y=9
  "XXXXXXXXXX", // y=10
  "XXXXXXXXX.", // y=11
  "XXXXXXXXX.", // y=12
  ".XXXXXXXX.", // y=13
  ".XXXXXXX..", // y=14
  "..XXXXXX..", // y=15
  "..XXXXXX..", // y=16
  "...XXXXX..", // y=17
  "....XXXX..", // y=18
  ".....XX...", // y=19 (tip)
];

/**
 * Неруйнівне накладання малюнка плаща (`x=1..11, y=1..17`) всередину реального
 * силуету (альфа-маски) крил елітр Minecraft (`x=22..46, y=0..22`).
 * Поза силуетом крила зберігається повна прозорість (`alpha = 0`), без товстих
 * прямокутних блоків і розтягнутих бічних граней.
 * Якщо в зоні елітр уже є власна текстура — повертає копію без змін.
 */
export function composeElytraPixelsFromCape(width: number, height: number, src: Uint8ClampedArray): Uint8ClampedArray {
  const out = new Uint8ClampedArray(src);
  if (width < 64 || height < 32) return out;
  const scale = width / 64;
  if (Math.floor(22 * scale) > height || Math.floor(46 * scale) > width) return out;

  const ex0 = Math.floor(22 * scale);
  const ey0 = 0;
  const ew = Math.floor(24 * scale);
  const eh = Math.floor(22 * scale);

  // Якщо користувач уже має власну текстуру елітр — не перезаписуємо її
  for (let y = ey0; y < ey0 + eh; y++) {
    for (let x = ex0; x < ex0 + ew; x++) {
      if (src[(x + y * width) * 4 + 3] > 0) {
        return out;
      }
    }
  }

  // Перевіряємо, що в основній зоні плаща (1..11, 1..17) є малюнок
  const cx0 = Math.floor(1 * scale);
  const cy0 = Math.floor(1 * scale);
  const cw = Math.max(1, Math.floor(10 * scale));
  const ch = Math.max(1, Math.floor(16 * scale));

  let hasCape = false;
  for (let y = cy0; y < cy0 + ch && !hasCape; y++) {
    for (let x = cx0; x < cx0 + cw; x++) {
      if (src[(x + y * width) * 4 + 3] > 0) {
        hasCape = true;
        break;
      }
    }
  }
  if (!hasCape) return out;

  // Спочатку очищуємо всю зону елітр (включно з товстими бічними/верхніми гранями) до alpha=0
  for (let y = ey0; y < ey0 + eh; y++) {
    for (let x = ex0; x < ex0 + ew; x++) {
      const o = (x + y * width) * 4;
      out[o] = 0;
      out[o + 1] = 0;
      out[o + 2] = 0;
      out[o + 3] = 0;
    }
  }

  const setPxFrom = (dx: number, dy: number, sx: number, sy: number) => {
    const so = (sx + sy * width) * 4;
    const do_ = (dx + dy * width) * 4;
    out[do_] = src[so];
    out[do_ + 1] = src[so + 1];
    out[do_ + 2] = src[so + 2];
    out[do_ + 3] = src[so + 3];
  };

  // Переносимо малюнок плаща всередину маски (front: x=24..34, back дзеркально: x=36..46, y=2..22)
  const w10 = Math.max(1, Math.floor(10 * scale));
  const h20 = Math.max(1, Math.floor(20 * scale));
  const fX = Math.floor(24 * scale);
  const bX = Math.floor(36 * scale);
  const yFace = Math.floor(2 * scale);

  for (let dy = 0; dy < h20; dy++) {
    const my = Math.min(19, Math.floor((dy * 20) / h20));
    const sy = cy0 + Math.min(ch - 1, Math.floor((dy * ch) / h20));
    const rowMask = ELYTRA_WING_MASK[my];
    for (let dx = 0; dx < w10; dx++) {
      const mx = Math.min(9, Math.floor((dx * 10) / w10));
      if (rowMask[mx] !== "X") continue;
      const sx = cx0 + Math.min(cw - 1, Math.floor((dx * cw) / w10));
      // Зовнішня грань крила
      setPxFrom(fX + dx, yFace + dy, sx, sy);
      // Внутрішня (задня) грань крила — дзеркально по X, щоб силует збігався
      setPxFrom(bX + (w10 - 1 - dx), yFace + dy, sx, sy);
    }
  }

  return out;
}

/**
 * Повертає data URL текстури елітр із накладеним малюнком плаща всередину реального
 * силуету крил Minecraft (не змінюючи файл плаща на диску).
 */
export function composeElytraTextureFromCape(capeUrl: string): Promise<string> {
  return new Promise((resolve) => {
    if (typeof Image === "undefined" || typeof document === "undefined") {
      resolve(capeUrl);
      return;
    }
    let settled = false;
    const finish = (result: string) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(result);
    };
    const timer = setTimeout(() => finish(capeUrl), 1500);
    const img = new Image();
    img.onload = () => {
      try {
        if (img.width < 64 || img.height < 32) {
          finish(capeUrl);
          return;
        }
        const canvas = document.createElement("canvas");
        canvas.width = img.width;
        canvas.height = img.height;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) {
          finish(capeUrl);
          return;
        }
        ctx.drawImage(img, 0, 0);
        const imgData = ctx.getImageData(0, 0, img.width, img.height);
        const next = composeElytraPixelsFromCape(img.width, img.height, imgData.data);
        ctx.putImageData(new ImageData(new Uint8ClampedArray(next), img.width, img.height), 0, 0);
        finish(canvas.toDataURL("image/png"));
      } catch {
        finish(capeUrl);
      }
    };
    img.onerror = () => finish(capeUrl);
    img.src = capeUrl;
  });
}

// Збережені аліаси для зворотної сумісності
export const ensureElytraPixelsInCape = composeElytraPixelsFromCape;
export const ensureElytraInCapeUrl = composeElytraTextureFromCape;

/** Вміст «сховища» скінів: спільний скін + скін кожного акаунта. */
export interface SkinStorage {
  /** спільний синхронізований скін */
  shared: string | null;
  /** індивідуальний скін кожного акаунта */
  per: Record<string, string | null>;
}

/** Скін, який бачить даний акаунт у поточному режимі sync. */
export function currentSkin(syncOn: boolean, account: string, s: SkinStorage): string | null {
  if (syncOn) return s.shared;
  return s.per[account] ?? null;
}

/** Застосування нового скіну в поточному режимі sync (повертає нове сховище). */
export function applySkinChange(syncOn: boolean, account: string, s: SkinStorage, url: string | null): SkinStorage {
  if (syncOn) {
    // спільний скін: бачать усі акаунти
    return { ...s, shared: url };
  }
  return { ...s, per: { ...s.per, [account]: url } };
}

/** При перемиканні акаунта скін змінюється лише при sync OFF (індивідуальна прив'язка). */
export function skinOnAccountSwitch(
  syncOn: boolean,
  newAccount: string,
  s: SkinStorage,
): { skin: string | null; changed: boolean } {
  const target = currentSkin(syncOn, newAccount, s);
  return { skin: target, changed: !syncOn };
}

/** Модель скіну акаунта (Classic/Slim) з урахуванням sync. */
export function currentModel(syncOn: boolean, account: string, models: Record<string, string>): SkinModel {
  const m = syncOn ? models["__shared"] ?? models[account] : models[account];
  return m === "slim" ? "slim" : "default";
}

/** Застосування нової моделі: sync ON — усім акаунтам, sync OFF — лише активному. */
export function applyModelChange(
  syncOn: boolean,
  accounts: string[],
  account: string,
  models: Record<string, string>,
  model: SkinModel,
): Record<string, string> {
  const next = { ...models, [account]: model };
  if (syncOn) {
    next["__shared"] = model;
    for (const a of accounts) next[a] = model;
  }
  return next;
}

/** Початковий стан сховища з відповіді бекенду. */
export function fromSkinState(
  state: { sync: boolean; shared_skin: string | null; account_skins: Record<string, string | null> },
  activeAccount: string,
): { sync: boolean; storage: SkinStorage; skin: string | null } {
  const storage: SkinStorage = { shared: state.shared_skin, per: { ...state.account_skins } };
  return { sync: state.sync, storage, skin: currentSkin(state.sync, activeAccount, storage) };
}
