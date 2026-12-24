import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { ArrowLeft, Check, Copy, ExternalLink, KeyRound, Loader2, Plus, ShieldCheck, Trash2, User, X } from "lucide-react";
import { useT } from "../i18n";
import { api, type AccountPublic, type AccountType, type MsDeviceCode } from "../lib/api";
import { IOS_BACKDROP_TRANSITION, IOS_SPRING_SHEET, IOS_SPRING_SNAPPY } from "../lib/motion";
import { useStore } from "../store";
import { SkinPreview } from "./SkinPreview";

const NICK = /^[A-Za-z0-9_]{3,16}$/;

const BADGE_STYLE: Record<AccountType, string> = {
  offline: "border-white/15 bg-white/10 text-zinc-300",
  elyby: "border-emerald-400/35 bg-emerald-400/15 text-emerald-300",
  microsoft: "border-sky-400/35 bg-sky-400/15 text-sky-300",
};

export function AccountDrawer() {
  const { t, fmtError } = useT();
  const { accountsOpen, setAccountsOpen, config, accounts, skin, switchAccount, removeAccount, refreshAccounts, updateConfig } = useStore();

  const [adding, setAdding] = useState(false);
  const [tab, setTab] = useState<AccountType>("offline");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [msClientIdInput, setMsClientIdInput] = useState("");
  const [msNeedsClientId, setMsNeedsClientId] = useState(false);

  // Offline form
  const [nick, setNick] = useState("");

  // Ely.by form
  const [elyLogin, setElyLogin] = useState("");
  const [elyPassword, setElyPassword] = useState("");
  const [ely2faNeeded, setEly2faNeeded] = useState(false);
  const [elyTotp, setElyTotp] = useState("");

  // Microsoft Device Code flow
  const [msCode, setMsCode] = useState<MsDeviceCode | null>(null);
  const [msCopied, setMsCopied] = useState(false);
  const msActiveRef = useRef(false);

  const cancelMicrosoftFlow = () => {
    if (msActiveRef.current) {
      msActiveRef.current = false;
      void api.authMicrosoftCancel().catch(() => {});
    }
    setMsCode(null);
  };

  useEffect(() => {
    if (!accountsOpen) {
      cancelMicrosoftFlow();
      setAdding(false);
      setError("");
      setBusy(false);
      setEly2faNeeded(false);
      setElyTotp("");
      setMsNeedsClientId(false);
    } else {
      setMsClientIdInput(config?.microsoft_client_id ?? "");
    }
  }, [accountsOpen, config?.microsoft_client_id]);

  // Закриття по Escape
  useEffect(() => {
    if (!accountsOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        cancelMicrosoftFlow();
        setAdding(false);
        setAccountsOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [accountsOpen, setAccountsOpen]);

  useEffect(() => {
    return () => {
      if (msActiveRef.current) {
        msActiveRef.current = false;
        void api.authMicrosoftCancel().catch(() => {});
      }
    };
  }, []);

  if (!config) return null;

  // Fallback list when accounts haven't loaded yet (e.g. unit tests)
  const list: AccountPublic[] =
    accounts.length > 0
      ? accounts
      : config.accounts.map((name) => ({
          id: name,
          account_type: "offline" as const,
          username: name,
          uuid: "",
          expires_at: null,
          skin_url: null,
          active: name === config.active_account,
        }));

  const typeLabel = (type: AccountType) =>
    type === "microsoft"
      ? t("accountTypeMicrosoft")
      : type === "elyby"
        ? t("accountTypeElyby")
        : t("accountTypeOffline");

  const resetForms = () => {
    setError("");
    setNick("");
    setElyLogin("");
    setElyPassword("");
    setEly2faNeeded(false);
    setElyTotp("");
    cancelMicrosoftFlow();
  };

  const closeDrawer = () => {
    resetForms();
    setAdding(false);
    setAccountsOpen(false);
  };

  const handleAddOffline = async () => {
    if (busy) return;
    const n = nick.trim();
    if (!NICK.test(n)) return setError(t("accountNickInvalid"));
    setBusy(true);
    setError("");
    try {
      await api.accountsAddOffline(n);
      await refreshAccounts();
      resetForms();
      setAdding(false);
    } catch (e) {
      setError(fmtError(e));
    } finally {
      setBusy(false);
    }
  };

  const handleElybyLogin = async () => {
    if (busy) return;
    if (!elyLogin.trim() || !elyPassword) {
      setError(t("accountErrElybyEmpty"));
      return;
    }
    setBusy(true);
    setError("");
    try {
      await api.authElybyLogin(elyLogin.trim(), elyPassword, ely2faNeeded ? elyTotp.trim() : undefined);
      await refreshAccounts();
      resetForms();
      setAdding(false);
    } catch (e) {
      const raw = e instanceof Error ? e.message : String(e);
      if (raw.includes("ELYBY_2FA_REQUIRED")) {
        setEly2faNeeded(true);
      }
      setError(fmtError(e));
    } finally {
      setBusy(false);
    }
  };

  const handleMicrosoftStart = async () => {
    if (busy) return;
    setBusy(true);
    setError("");
    setMsCode(null);
    msActiveRef.current = true;
    try {
      const dc = await api.authMicrosoftStart();
      if (!msActiveRef.current) return;
      setMsCode(dc);
      void api.openExternalUrl(dc.verification_uri).catch(() => {});
      await api.authMicrosoftPoll(dc.device_code, dc.interval, dc.expires_in);
      if (!msActiveRef.current) return;
      msActiveRef.current = false;
      await refreshAccounts();
      setMsCode(null);
      resetForms();
      setAdding(false);
    } catch (e) {
      msActiveRef.current = false;
      const raw = e instanceof Error ? e.message : String(e);
      if (raw.includes("MS_CLIENT_ID_REQUIRED")) {
        setMsNeedsClientId(true);
      }
      const msg = fmtError(e);
      if (msg) setError(msg);
      setMsCode(null);
    } finally {
      setBusy(false);
    }
  };

  const handleSaveMsClientId = async () => {
    const clean = msClientIdInput.trim();
    if (!clean) return;
    setError("");
    await updateConfig({ microsoft_client_id: clean });
    setMsNeedsClientId(false);
  };

  const handleMicrosoftCancel = () => {
    cancelMicrosoftFlow();
    setBusy(false);
  };

  const handleCopyCode = async (code: string) => {
    try {
      await navigator.clipboard.writeText(code);
      setMsCopied(true);
      window.setTimeout(() => setMsCopied(false), 1800);
    } catch {
      /* ignore clipboard error */
    }
  };

  const handleRemove = async (acc: AccountPublic) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await removeAccount(acc.id);
    } catch (e) {
      setError(fmtError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <AnimatePresence>
      {accountsOpen && (
        <>
          <motion.div
            className="fixed inset-0 z-40 bg-black/40 backdrop-blur-[2px]"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={IOS_BACKDROP_TRANSITION}
            onClick={closeDrawer}
          />
          <motion.aside
            className="glass fixed right-4 top-16 z-50 flex max-h-[calc(100vh-96px)] w-[370px] max-w-[92vw] origin-top-right flex-col overflow-hidden rounded-[28px] border border-white/10 bg-surface/95 p-5 shadow-glow backdrop-blur-xl"
            initial={{ x: 44, y: -12, opacity: 0, scale: 0.96 }}
            animate={{ x: 0, y: 0, opacity: 1, scale: 1 }}
            exit={{ x: 44, y: -12, opacity: 0, scale: 0.96 }}
            transition={IOS_SPRING_SHEET}
          >
            <div className="mb-4 flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                {adding && (
                  <button
                    className="btn !p-1.5"
                    onClick={() => {
                      resetForms();
                      setAdding(false);
                    }}
                    aria-label={t("accountBackToList")}
                    title={t("accountBackToList")}
                  >
                    <ArrowLeft size={15} />
                  </button>
                )}
                <h2 className="font-display text-lg font-semibold">
                  {adding ? t("accountAddBtn") : t("accountsTitle")}
                </h2>
              </div>
              <button className="btn !px-2 !py-1.5" onClick={closeDrawer} aria-label={t("close")}>
                <X size={16} />
              </button>
            </div>

            {!adding ? (
              <>
                <ul className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-0.5">
                  {list.map((acc) => {
                    const previewSkin = acc.active ? skin : acc.skin_url;
                    return (
                      <li
                        key={acc.id}
                        className={`flex items-center gap-3 rounded-2xl border p-2.5 transition-colors ${
                          acc.active ? "border-accent/40 bg-accent/15" : "border-white/10 bg-white/5 hover:bg-white/10"
                        }`}
                      >
                        <span className="grid h-9 w-9 shrink-0 place-items-center overflow-hidden rounded-xl bg-bg/70">
                          <SkinPreview skin={previewSkin} mode="head" scale={3} />
                        </span>
                        <button
                          className="min-w-0 flex-1 text-left"
                          onClick={() => void switchAccount(acc.id)}
                        >
                          <span className="flex items-center gap-1.5">
                            <span className="truncate text-sm font-medium">{acc.username}</span>
                            <span
                              className={`shrink-0 rounded-md border px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide ${BADGE_STYLE[acc.account_type]}`}
                            >
                              {typeLabel(acc.account_type)}
                            </span>
                          </span>
                          <span className="block text-[11px] text-muted">
                            {acc.active ? t("accountActive") : t("accountClickToSwitch")}
                          </span>
                        </button>
                        {list.length > 1 && (
                          <button
                            className="btn !p-1.5 text-red-300 hover:text-red-200"
                            onClick={() => void handleRemove(acc)}
                            aria-label={t("delete")}
                            title={t("delete")}
                          >
                            <Trash2 size={14} />
                          </button>
                        )}
                      </li>
                    );
                  })}
                </ul>

                {error && <p className="mt-2 text-xs text-red-400">{error}</p>}

                <div className="mt-4 border-t border-white/10 pt-3">
                  <button
                    className="btn-accent w-full justify-center"
                    onClick={() => {
                      resetForms();
                      setAdding(true);
                    }}
                  >
                    <Plus size={15} />
                    {t("accountAddBtn")}
                  </button>
                </div>
              </>
            ) : (
              <div className="flex flex-col gap-3">
                {/* 3 вкладки типів акаунтів */}
                <div className="grid grid-cols-3 gap-1 rounded-xl border border-white/10 bg-white/5 p-1">
                  {(
                    [
                      { id: "offline", label: t("accountTabOffline") },
                      { id: "elyby", label: t("accountTabElyby") },
                      { id: "microsoft", label: t("accountTabMicrosoft") },
                    ] as { id: AccountType; label: string }[]
                  ).map((tb) => {
                    const active = tab === tb.id;
                    return (
                      <button
                        key={tb.id}
                        type="button"
                        disabled={busy}
                        onClick={() => {
                          if (msCode) handleMicrosoftCancel();
                          setError("");
                          setTab(tb.id);
                        }}
                        className={`relative rounded-lg py-1.5 text-xs font-medium transition-colors active:scale-95 ${
                          active ? "text-white" : "text-zinc-400 hover:text-zinc-200"
                        }`}
                      >
                        {active && (
                          <motion.span
                            layoutId="account-type-pill"
                            className="absolute inset-0 rounded-lg bg-accent"
                            transition={IOS_SPRING_SNAPPY}
                          />
                        )}
                        <span className="relative z-10">{tb.label}</span>
                      </button>
                    );
                  })}
                </div>

                {/* Вкладка 1: Офлайн */}
                {tab === "offline" && (
                  <div className="flex flex-col gap-2.5">
                    <div className="flex gap-2">
                      <input
                        className="field min-w-0 flex-1 text-xs"
                        placeholder={t("accountNickPlaceholder")}
                        maxLength={16}
                        value={nick}
                        onChange={(e) => setNick(e.target.value)}
                        onKeyDown={(e) => e.key === "Enter" && void handleAddOffline()}
                      />
                      <button
                        className="btn-accent shrink-0 !px-3"
                        disabled={busy}
                        onClick={() => void handleAddOffline()}
                        aria-label={t("add")}
                      >
                        {busy ? <Loader2 size={14} className="animate-spin" /> : <User size={14} />}
                        {t("add")}
                      </button>
                    </div>
                  </div>
                )}

                {/* Вкладка 2: Ely.by */}
                {tab === "elyby" && (
                  <form
                    className="flex flex-col gap-2.5"
                    onSubmit={(e) => {
                      e.preventDefault();
                      void handleElybyLogin();
                    }}
                  >
                    <input
                      className="field text-xs"
                      type="text"
                      autoComplete="username"
                      placeholder={t("accountElybyLoginPlaceholder")}
                      value={elyLogin}
                      disabled={busy}
                      onChange={(e) => setElyLogin(e.target.value)}
                    />
                    <input
                      className="field text-xs"
                      type="password"
                      autoComplete="current-password"
                      placeholder={t("accountElybyPasswordPlaceholder")}
                      value={elyPassword}
                      disabled={busy}
                      onChange={(e) => setElyPassword(e.target.value)}
                    />
                    {ely2faNeeded && (
                      <div className="flex flex-col gap-1 rounded-xl border border-amber-400/30 bg-amber-400/10 p-2.5">
                        <label className="text-[11px] font-medium text-amber-300">
                          {t("accountElyby2faLabel")}
                        </label>
                        <input
                          className="field font-mono text-sm tracking-widest"
                          inputMode="numeric"
                          maxLength={6}
                          autoFocus
                          placeholder={t("accountElyby2faPlaceholder")}
                          value={elyTotp}
                          disabled={busy}
                          onChange={(e) => setElyTotp(e.target.value.replace(/\D/g, "").slice(0, 6))}
                        />
                      </div>
                    )}
                    <button
                      type="submit"
                      className="btn-accent w-full justify-center"
                      disabled={busy}
                    >
                      {busy ? <Loader2 size={15} className="animate-spin" /> : <KeyRound size={15} />}
                      {busy ? t("accountSigningIn") : t("accountElybySubmit")}
                    </button>
                  </form>
                )}

                {/* Вкладка 3: Microsoft (Device Code Flow) */}
                {tab === "microsoft" && (
                  <div className="flex flex-col gap-3">
                    {!msCode ? (
                      <>
                        <p className="text-xs leading-relaxed text-muted">{t("accountMsDesc")}</p>
                        {(msNeedsClientId || !config.microsoft_client_id?.trim() || config.microsoft_client_id.trim() === "00000000402b5328") && (
                          <div className="flex flex-col gap-2 rounded-xl border border-amber-400/30 bg-amber-400/10 p-3">
                            <p className="text-[11px] leading-relaxed text-amber-200">
                              {t("accountMsClientIdHint")}
                            </p>
                            <div className="flex gap-1.5">
                              <input
                                className="field min-w-0 flex-1 font-mono text-xs"
                                placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
                                value={msClientIdInput}
                                disabled={busy}
                                onChange={(e) => setMsClientIdInput(e.target.value)}
                                onKeyDown={(e) => e.key === "Enter" && void handleSaveMsClientId()}
                              />
                              <button
                                type="button"
                                className="btn shrink-0 !px-2.5 text-xs"
                                disabled={busy || !msClientIdInput.trim()}
                                onClick={() => void handleSaveMsClientId()}
                              >
                                {t("save")}
                              </button>
                            </div>
                          </div>
                        )}
                        <button
                          type="button"
                          className="btn-accent w-full justify-center"
                          disabled={busy}
                          onClick={() => void handleMicrosoftStart()}
                        >
                          {busy ? <Loader2 size={15} className="animate-spin" /> : <ShieldCheck size={15} />}
                          {busy ? t("accountSigningIn") : t("accountMsStartBtn")}
                        </button>
                      </>
                    ) : (
                      <div className="flex flex-col gap-3 rounded-2xl border border-sky-400/30 bg-sky-400/10 p-3.5 text-center">
                        <span className="text-xs text-sky-200">{t("accountMsCodeLabel")}</span>
                        <button
                          type="button"
                          onClick={() => void handleCopyCode(msCode.user_code)}
                          className="light-dark-surface light-keep-white mx-auto flex items-center gap-2 rounded-xl border border-white/15 bg-black/30 px-4 py-2 font-mono text-xl font-bold tracking-[0.2em] text-white transition-colors hover:bg-black/45"
                          title={t("copy")}
                        >
                          <span>{msCode.user_code}</span>
                          {msCopied ? <Check size={16} className="text-emerald-400" /> : <Copy size={16} className="text-sky-300" />}
                        </button>
                        <button
                          type="button"
                          onClick={() => void api.openExternalUrl(msCode.verification_uri).catch(() => {})}
                          className="btn mx-auto text-xs"
                        >
                          <ExternalLink size={14} />
                          {t("accountMsOpenBrowser")}
                        </button>
                        <div className="flex items-center justify-center gap-2 text-xs text-muted">
                          <Loader2 size={13} className="animate-spin text-sky-300" />
                          <span>{t("accountMsWaiting")}</span>
                        </div>
                        <button
                          type="button"
                          className="text-xs text-zinc-400 underline hover:text-zinc-200"
                          onClick={handleMicrosoftCancel}
                        >
                          {t("accountMsCancel")}
                        </button>
                      </div>
                    )}
                  </div>
                )}

                {error && <p className="text-xs leading-relaxed text-red-400">{error}</p>}
              </div>
            )}
          </motion.aside>
        </>
      )}
    </AnimatePresence>
  );
}
