/**
 * Чиста логіка скінів акаунтів: перемикач «Синхронізувати скіни між аккаунтами».
 * sync = true  → спільний скін для всіх акаунтів (зміна застосовується до всіх).
 * sync = false → у кожного акаунта власний скін/модель/плащ.
 */

export type SkinModel = "default" | "slim";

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
