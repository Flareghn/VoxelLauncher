import { useCallback, useEffect, useRef, useState } from "react";
import { Award, Copy, Check, ExternalLink, Heart, RefreshCw, Sparkles, Trophy, Wifi, WifiOff } from "lucide-react";
import { useT } from "../i18n";
import { api, type DonationsState } from "../lib/api";
import { useStore } from "../store";

const PRESET_AMOUNTS = [50, 100, 250, 500, 1000];
const MIN_AMOUNT = 10;
const MAX_AMOUNT = 29999;
const MAX_NICK_LEN = 24;
const POLL_INTERVAL_MS = 15_000;
const FALLBACK_JAR_URL = "https://send.monobank.ua/jar/6i37v8Tp61";

type BoardTab = "all" | "month" | "recent";

function formatUah(val: number, locale: string): string {
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }).format(val) + " ₴";
}

function formatDonationDate(ts: number, locale: string): string {
  if (!ts || ts <= 0) return "";
  return new Intl.DateTimeFormat(locale, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date(ts * 1000));
}

function rankBadge(rank: number) {
  if (rank === 1) return "border-amber-400/40 bg-amber-400/15 text-amber-300";
  if (rank === 2) return "border-zinc-300/40 bg-zinc-300/15 text-zinc-200";
  if (rank === 3) return "border-orange-400/40 bg-orange-400/15 text-orange-300";
  return "border-white/10 bg-white/5 text-muted";
}

export function DonationsView() {
  const { t, locale, fmtError } = useT();
  const activeAccount = useStore((s) => s.config?.active_account ?? "");
  const [data, setData] = useState<DonationsState | null>(null);
  const [loading, setLoading] = useState(true);
  const [tab, setTab] = useState<BoardTab>("all");
  const [amount, setAmount] = useState<string>("100");
  const [nickname, setNickname] = useState<string>(activeAccount);
  const [payError, setPayError] = useState<string>("");
  const [copied, setCopied] = useState(false);
  const seededNick = useRef(Boolean(activeAccount));

  useEffect(() => {
    if (!seededNick.current && activeAccount) {
      seededNick.current = true;
      setNickname(activeAccount.slice(0, MAX_NICK_LEN));
    }
  }, [activeAccount]);

  const refresh = useCallback(async () => {
    try {
      const next = await api.getDonationsLeaderboard();
      setData(next);
    } catch {
      // офлайн-режим: не ламаємо UI
    } finally {
      setLoading(false);
    }
  }, []);

  // Лідерборди оновлюються в онлайні ТІЛЬКИ поки відкрита вкладка «Пожертви»
  useEffect(() => {
    let cancelled = false;
    const tick = async () => {
      if (cancelled || document.visibilityState === "hidden") return;
      try {
        const next = await api.getDonationsLeaderboard();
        if (!cancelled) setData(next);
      } catch {
        // ігноруємо тимчасові збої мережі
      } finally {
        if (!cancelled) setLoading(false);
      }
    };

    void tick();
    const timer = window.setInterval(() => void tick(), POLL_INTERVAL_MS);
    const onVis = () => {
      if (document.visibilityState === "visible") void tick();
    };
    document.addEventListener("visibilitychange", onVis);

    return () => {
      cancelled = true;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, []);

  const activeJarUrl = data?.jar_url || FALLBACK_JAR_URL;
  const parsedAmount = Number(amount);
  const roundedAmount = Number.isFinite(parsedAmount) ? Math.round(parsedAmount) : NaN;
  const isAmountValid =
    amount.trim() !== "" && Number.isFinite(roundedAmount) && roundedAmount >= MIN_AMOUNT && roundedAmount <= MAX_AMOUNT;

  const handleDonate = async () => {
    setPayError("");
    if (!isAmountValid) {
      setPayError(t("donAmountError", { min: MIN_AMOUNT, max: MAX_AMOUNT }));
      return;
    }
    try {
      const payUrl = await api.buildMonobankPayUrl(activeJarUrl, roundedAmount, nickname.trim() || undefined);
      await api.openExternalUrl(payUrl);
    } catch (e) {
      setPayError(fmtError(e));
    }
  };

  const handleCopyJar = async () => {
    try {
      await navigator.clipboard.writeText(activeJarUrl);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // ignore clipboard errors
    }
  };

  const entries = tab === "all" ? (data?.top_all_time ?? []) : tab === "month" ? (data?.top_month ?? []) : [];
  const recent = data?.recent ?? [];
  const goalPct =
    data && data.goal_uah > 0 ? Math.min(100, Math.round((data.collected_uah / data.goal_uah) * 100)) : null;

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-5">
      {/* Header + live status */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="font-display text-xl font-bold tracking-tight flex items-center gap-2">
            <Heart className="text-rose-400" size={20} />
            {t("donHeroTitle")}
          </h1>
          <p className="text-xs text-muted">
            {t("donHeroDesc")}
          </p>
        </div>

        <div className="flex items-center gap-2">
          <span
            className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium ${
              data?.online
                ? "border-emerald-400/30 bg-emerald-400/10 text-emerald-300"
                : "border-white/10 bg-white/5 text-muted"
            }`}
          >
            {data?.online ? (
              <>
                <span className="h-1.5 w-1.5 rounded-full bg-emerald-400 animate-pulse" />
                <Wifi size={12} />
                {t("donOnline")}
              </>
            ) : (
              <>
                <WifiOff size={12} />
                {t("donOffline")}
              </>
            )}
          </span>

          <button
            onClick={() => void refresh()}
            className="btn px-2.5 py-1.5 text-xs"
            title={t("donRefreshNow")}
          >
            <RefreshCw size={13} className={loading ? "animate-spin" : ""} />
            {t("refresh")}
          </button>
        </div>
      </div>

      {/* Monobank jar card */}
      <div className="card p-5 flex flex-col gap-4 border-accent/20">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <div className="inline-flex items-center gap-1.5 rounded-full bg-accent/15 px-2.5 py-0.5 text-[11px] font-semibold text-accent mb-1.5">
              <Sparkles size={11} />
              {t("donMonobankJar")}
            </div>
            <h2 className="text-base font-semibold">{data?.jar_title || t("donJarTitleFallback")}</h2>
          </div>

          <button onClick={() => void handleCopyJar()} className="btn px-2.5 py-1 text-xs">
            {copied ? <Check size={13} className="text-emerald-400" /> : <Copy size={13} />}
            {copied ? t("copied") : t("donCopyJar")}
          </button>
        </div>

        {goalPct !== null && data && (
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between text-xs">
              <span className="text-muted">{t("donCollected")}</span>
              <span className="font-semibold">
                {formatUah(data.collected_uah, locale)} <span className="text-muted">/ {formatUah(data.goal_uah, locale)} ({goalPct}%)</span>
              </span>
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full bg-white/10">
              <div
                className="h-full rounded-full bg-accent transition-all duration-500"
                style={{ width: `${goalPct}%` }}
              />
            </div>
          </div>
        )}

        <div className="grid gap-3 sm:grid-cols-2">
          <div className="flex flex-col gap-1.5">
            <label className="text-[11px] font-medium text-muted">{t("donAmountLabel")}</label>
            <div className="flex flex-wrap gap-1.5">
              {PRESET_AMOUNTS.map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => setAmount(String(preset))}
                  className={`rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors ${
                    amount === String(preset)
                      ? "border-accent bg-accent/20 text-white"
                      : "border-white/10 bg-white/5 text-muted hover:text-white"
                  }`}
                >
                  {preset} ₴
                </button>
              ))}
            </div>
            <input
              type="number"
              min={MIN_AMOUNT}
              max={MAX_AMOUNT}
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              onBlur={() => {
                if (amount.trim() === "") return;
                const v = Math.round(Number(amount));
                if (!Number.isFinite(v)) {
                  setAmount(String(MIN_AMOUNT));
                } else {
                  setAmount(String(Math.min(MAX_AMOUNT, Math.max(MIN_AMOUNT, v))));
                }
              }}
              placeholder={t("donAmountRangeHint", { min: MIN_AMOUNT, max: MAX_AMOUNT })}
              className="field mt-1 text-sm"
            />
            {!isAmountValid && (
              <span className="text-[11px] text-rose-400">
                {t("donAmountRangeErr", { min: MIN_AMOUNT, max: MAX_AMOUNT.toLocaleString(locale) })}
              </span>
            )}
          </div>

          <div className="flex flex-col gap-1.5">
            <label className="text-[11px] font-medium text-muted">{t("donNickLabel")}</label>
            <input
              type="text"
              maxLength={MAX_NICK_LEN}
              value={nickname}
              onChange={(e) => setNickname(e.target.value.slice(0, MAX_NICK_LEN))}
              placeholder={t("donNickPlaceholder")}
              className="field text-sm"
            />
            <p className="text-[11px] text-muted">
              {t("donNickHint")}
            </p>
          </div>
        </div>

        {payError && (
          <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300">
            {payError}
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
          <span className="text-xs text-muted">
            {t("donSecureNote")}
          </span>
          <button
            onClick={() => void handleDonate()}
            disabled={!isAmountValid}
            className="btn-accent px-4 py-2 text-sm font-semibold disabled:opacity-50"
          >
            <ExternalLink size={15} />
            {t("donTopUpBtn")}
          </button>
        </div>
      </div>

      {/* Leaderboards */}
      <div className="card p-5 flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-base font-semibold flex items-center gap-2">
            <Trophy size={17} className="text-amber-400" />
            {t("donBoardTitle")}
          </h2>

          <div className="flex rounded-lg border border-white/10 bg-white/5 p-0.5 text-xs">
            <button
              onClick={() => setTab("all")}
              className={`rounded-md px-3 py-1 font-medium transition-colors ${
                tab === "all" ? "bg-accent text-white" : "text-muted hover:text-white"
              }`}
            >
              {t("donTabAll")}
            </button>
            <button
              onClick={() => setTab("month")}
              className={`rounded-md px-3 py-1 font-medium transition-colors ${
                tab === "month" ? "bg-accent text-white" : "text-muted hover:text-white"
              }`}
            >
              {t("donTabMonth")}
            </button>
            <button
              onClick={() => setTab("recent")}
              className={`rounded-md px-3 py-1 font-medium transition-colors ${
                tab === "recent" ? "bg-accent text-white" : "text-muted hover:text-white"
              }`}
            >
              {t("donTabRecent")}
            </button>
          </div>
        </div>

        {loading && !data ? (
          <div className="py-10 text-center text-xs text-muted">{t("donLoadingBoard")}</div>
        ) : tab !== "recent" ? (
          entries.length === 0 ? (
            <div className="py-10 text-center text-xs text-muted">
              {data?.online ? t("donEmptyOnline") : t("donEmptyOffline")}
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              {entries.map((entry) => (
                <div
                  key={`${entry.rank}-${entry.name}`}
                  className="flex items-center justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.03] px-3.5 py-2.5"
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <span
                      className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border text-xs font-bold ${rankBadge(entry.rank)}`}
                    >
                      {entry.rank <= 3 ? <Award size={14} /> : `#${entry.rank}`}
                    </span>
                    <div className="min-w-0">
                      <div className="truncate text-sm font-semibold">{entry.name}</div>
                    </div>
                  </div>
                  <div className="shrink-0 font-display text-sm font-bold text-emerald-400">
                    {formatUah(entry.amount_uah, locale)}
                  </div>
                </div>
              ))}
            </div>
          )
        ) : recent.length === 0 ? (
          <div className="py-10 text-center text-xs text-muted">
            {data?.online ? t("donRecentEmptyOnline") : t("donRecentEmptyOffline")}
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {recent.map((item, idx) => (
              <div
                key={`${item.name}-${item.created_at}-${idx}`}
                className="flex items-center justify-between gap-3 rounded-xl border border-white/10 bg-white/[0.03] px-3.5 py-2.5"
              >
                <div className="min-w-0">
                  <div className="truncate text-sm font-semibold">{item.name}</div>
                  {item.created_at > 0 && (
                    <div className="truncate text-[11px] text-muted">{formatDonationDate(item.created_at, locale)}</div>
                  )}
                </div>
                <div className="shrink-0 font-display text-sm font-bold text-emerald-400">
                  {formatUah(item.amount_uah, locale)}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
