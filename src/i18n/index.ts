import { useCallback } from "react";
import type { Language } from "../lib/api";
import { useStore } from "../store";
import { en } from "./en";
import { uk, type TranslationKey } from "./uk";

export type { Language, TranslationKey };

const DICTS: Record<Language, Record<TranslationKey, string>> = { uk, en };

export function getLocale(lang: Language): "uk-UA" | "en-US" {
  return lang === "en" ? "en-US" : "uk-UA";
}

export function translate(
  lang: Language,
  key: TranslationKey,
  params?: Record<string, string | number>,
): string {
  let text = DICTS[lang]?.[key] ?? uk[key] ?? key;
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      text = text.split(`{${k}}`).join(String(v));
    }
  }
  return text;
}

/**
 * Перекладає сирі системні помилки Windows/Rust (os error 2/5/32/11001, timed out тощо)
 * на грамотне повідомлення активною мовою лаунчера, щоб у UI не просочувалася мова Windows.
 */
export function translateError(raw: unknown, lang: Language): string {
  const s = raw instanceof Error ? raw.message : String(raw ?? "");
  // Структуровані коди помилок мультиакаунтної авторизації (Ely.by / Microsoft / Offline)
  if (s.includes("ELYBY_2FA_REQUIRED")) return translate(lang, "accountElyby2faHint");
  if (s.includes("ELYBY_EMPTY_CREDENTIALS")) return translate(lang, "accountErrElybyEmpty");
  if (s.includes("ELYBY_SESSION_EXPIRED") || s.includes("ELYBY_NO_TOKEN")) return translate(lang, "accountErrElybyExpired");
  if (s.includes("MS_CLIENT_ID_REQUIRED")) return translate(lang, "accountErrMsClientIdRequired");
  if (s.includes("CURSEFORGE_KEY_REQUIRED")) return translate(lang, "errCurseforgeKeyRequired");
  if (s.includes("MS_APP_NOT_APPROVED")) return translate(lang, "accountErrMsNotApproved");
  if (s.includes("MS_NO_MINECRAFT")) return translate(lang, "accountErrMsNoMinecraft");
  if (s.includes("MS_NO_XBOX")) return translate(lang, "accountErrMsNoXbox");
  if (s.includes("MS_CHILD_ACCOUNT")) return translate(lang, "accountErrMsChild");
  if (s.includes("MS_EXPIRED")) return translate(lang, "accountErrMsExpired");
  if (s.includes("MS_DECLINED")) return translate(lang, "accountErrMsDeclined");
  if (s.includes("MS_SESSION_EXPIRED")) return translate(lang, "accountErrMsSessionExpired");
  if (s.includes("MS_CANCELLED")) return "";
  if (s.includes("INVALID_USERNAME")) return translate(lang, "accountNickInvalid");
  if (s.includes("ACCOUNT_EXISTS")) return translate(lang, "accountNickExists");
  if (s.includes("CANNOT_DELETE_LAST_ACCOUNT")) return translate(lang, "accountErrCannotDeleteLast");
  if (/(?:ELYBY|MS|XBL|XSTS|MC_AUTH|MC_PROFILE)_NETWORK/.test(s)) return translate(lang, "errOsNoNetwork");
  // Системні помилки ОС
  if (/os error 2\b|ENOENT|No such file/i.test(s)) return translate(lang, "errOsNotFound");
  if (/os error 5\b|EACCES|EPERM|Access is denied/i.test(s)) return translate(lang, "errOsAccessDenied");
  if (/os error 32\b|EBUSY|being used by another process/i.test(s)) return translate(lang, "errOsFileLocked");
  if (/os error 11001\b|dns error|failed to lookup address|No such host/i.test(s)) return translate(lang, "errOsNoNetwork");
  if (/timed out|timeout/i.test(s)) return translate(lang, "errOsTimeout");
  if (/connection refused|os error 10061/i.test(s)) return translate(lang, "errOsConnRefused");
  return s;
}

export function useT() {
  const lang: Language = useStore((s) => (s.config?.language === "en" ? "en" : "uk"));
  const updateConfig = useStore((s) => s.updateConfig);

  const t = useCallback(
    (key: TranslationKey, params?: Record<string, string | number>) => translate(lang, key, params),
    [lang],
  );

  const setLanguage = useCallback(
    (next: Language) => {
      if (typeof document !== "undefined") {
        document.documentElement.lang = next;
      }
      updateConfig({ language: next });
    },
    [updateConfig],
  );

  const fmtError = useCallback((raw: unknown) => translateError(raw, lang), [lang]);

  return { t, lang, locale: getLocale(lang), setLanguage, fmtError };
}
