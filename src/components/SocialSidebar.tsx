import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { Check, Copy, Gamepad2, Globe2, MessageSquare, Search, Send, Trash2, UserPlus, Users, X } from "lucide-react";
import { api, type Friend, type FriendSearchResult, type Peer } from "../lib/api";
import { IOS_SPRING_SHEET, IOS_SPRING_SNAPPY } from "../lib/motion";
import { useStore } from "../store";
import { useT, type TranslationKey } from "../i18n";

const STATUS_DOT: Record<string, string> = {
  online: "bg-emerald-400",
  lobby: "bg-emerald-400",
  playing: "bg-emerald-400",
  offline: "bg-zinc-600",
  pending: "bg-amber-400",
  unknown: "bg-zinc-600",
};

type TFn = (key: TranslationKey, params?: Record<string, string | number>) => string;

function formatPlayDuration(startedAtSec: number, nowMs: number, t: TFn): string {
  const diffSec = Math.max(0, Math.floor(nowMs / 1000) - startedAtSec);
  const mins = Math.floor(diffSec / 60);
  if (mins < 1) return t("friendsPlayingLessMin");
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  if (hours === 0) return t("friendsPlayingMins", { m: mins });
  return remMins > 0 ? t("friendsPlayingHoursMins", { h: hours, m: remMins }) : t("friendsPlayingHours", { h: hours });
}

function friendStatusText(f: Friend, nowMs: number, t: TFn): string {
  if (f.status === "playing") {
    const place = f.server_address ? t("friendsStatusServer", { addr: f.server_address }) : t("friendsStatusSingle");
    const dur = f.session_started_at ? ` · ${formatPlayDuration(f.session_started_at, nowMs, t)}` : "";
    return `${place}${dur}`;
  }
  if (f.status === "lobby" || f.status === "online") return t("friendsStatusLobby");
  if (f.status === "pending") return t("friendsStatusPending");
  return t("friendsStatusOffline");
}

function ChatPanel({ peer }: { peer: Peer }) {
  const { chat, sendPeerMsg, setActivePeer } = useStore();
  const { t } = useT();
  const [text, setText] = useState("");
  const msgs = chat[peer.id] ?? [];

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 border-b border-white/10 px-3 py-2">
        <button className="btn !p-1.5" onClick={() => setActivePeer(null)} aria-label={t("friendsChatBack")}>
          <X size={14} />
        </button>
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{peer.name}</span>
        <span className={`h-2 w-2 rounded-full ${peer.online ? "bg-emerald-400" : "bg-zinc-600"}`} />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2">
        {msgs.length === 0 && <p className="text-center text-xs text-muted">{t("friendsChatEmpty")}</p>}
        {msgs.map((m, i) => (
          <div key={i} className={`mb-1.5 flex ${m.mine ? "justify-end" : "justify-start"}`}>
            <span
              className={`max-w-[85%] rounded-xl px-2.5 py-1.5 text-xs leading-relaxed ${
                m.mine ? "bg-accent/25 text-white" : m.from === "sys" ? "bg-red-400/10 text-red-300" : "bg-white/10 text-zinc-200"
              }`}
            >
              {m.text}
            </span>
          </div>
        ))}
      </div>
      <form
        className="flex gap-2 border-t border-white/10 p-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (!text.trim()) return;
          void sendPeerMsg(peer, text.trim());
          setText("");
        }}
      >
        <input className="field min-w-0 flex-1 text-xs" placeholder={t("friendsChatPlaceholder")} value={text} onChange={(e) => setText(e.target.value)} />
        <button className="btn-accent !px-2.5" type="submit" aria-label={t("friendsChatSend")}>
          <Send size={14} />
        </button>
      </form>
    </div>
  );
}

function HostWorld() {
  const { t, fmtError } = useT();
  const [port, setPort] = useState("25565");
  const [invite, setInvite] = useState("");
  const [hint, setHint] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);

  return (
    <div className="border-t border-white/10 p-3">
      <div className="mb-2 flex items-center gap-2 text-xs font-medium text-muted">
        <Globe2 size={14} />
        {t("friendsHostTitle")}
      </div>
      <div className="flex gap-2">
        <input
          className="field w-20 text-xs"
          inputMode="numeric"
          value={port}
          onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))}
          aria-label={t("friendsHostPortAria")}
        />
        <button
          className="btn min-w-0 flex-1 text-xs"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            setInvite("");
            setHint("");
            try {
              const r = await api.hostWorldStart(parseInt(port, 10) || 25565);
              setInvite(r.invite);
              setHint(r.upnp ? t("friendsHostUpnpOk") : r.hint);
            } catch (e) {
              setHint(fmtError(e));
            } finally {
              setBusy(false);
            }
          }}
        >
          {busy ? t("friendsHostOpening") : t("friendsHostStart")}
        </button>
        {invite && (
          <button
            className="btn text-xs"
            onClick={async () => {
              try {
                await api.hostWorldStop(parseInt(port, 10) || 25565);
                setInvite("");
                setHint(t("friendsHostClosed"));
              } catch (e) {
                setHint(fmtError(e));
              }
            }}
          >
            {t("close")}
          </button>
        )}
      </div>
      {invite && (
        <button
          className="mt-2 w-full rounded-lg border border-accent/40 bg-accent/10 p-2 text-left font-mono text-[10px] break-all text-accent"
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(invite);
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1500);
            } catch (e) {
              setHint(fmtError(e));
            }
          }}
          title={t("friendsClickCopy")}
        >
          {copied ? t("copied") : invite}
        </button>
      )}
      {hint && <p className="mt-1.5 text-[10px] leading-relaxed text-muted">{hint}</p>}
    </div>
  );
}

function FriendsTab() {
  const {
    myFriendId,
    myFriendCode,
    friends,
    friendRequests,
    incomingCodeRequests,
    outgoingCodeRequests,
    friendsError,
    removeFriend,
    respondFriend,
    refreshFriendRequests,
  } = useStore();
  const { t, fmtError } = useT();
  const [input, setInput] = useState("");
  const [searching, setSearching] = useState(false);
  const [found, setFound] = useState<FriendSearchResult | null>(null);
  const [copied, setCopied] = useState(false);
  const [notice, setNotice] = useState("");
  const [nowMs, setNowMs] = useState(() => Date.now());

  const ownCode = myFriendCode || String(myFriendId);

  useEffect(() => {
    void refreshFriendRequests();
    void api.friendHeartbeatNow?.().catch(() => {});
    const timer = window.setInterval(() => {
      void refreshFriendRequests();
    }, 20000);
    const tick = window.setInterval(() => setNowMs(Date.now()), 15000);
    return () => {
      window.clearInterval(timer);
      window.clearInterval(tick);
    };
  }, [refreshFriendRequests]);

  const doSearch = async () => {
    const code = input.trim().toUpperCase();
    setNotice("");
    setFound(null);
    if (!code) return;
    setSearching(true);
    try {
      const r = await api.friendSearch(code);
      setFound(r);
    } catch (e) {
      setNotice(fmtError(e));
    } finally {
      setSearching(false);
    }
  };

  const sendRequest = async (code: string) => {
    setNotice("");
    try {
      const r = await api.friendRequest(code);
      setFound(null);
      setInput("");
      setNotice(r.accepted ? t("friendsAddedNotice", { code }) : t("friendsReqSentNotice", { code }));
      void api.friendHeartbeatNow?.().catch(() => {});
    } catch (e) {
      setNotice(fmtError(e));
    }
  };

  const handleRespondCode = async (code: string, accept: boolean) => {
    setNotice("");
    try {
      await api.friendRespondCode(code, accept);
      void api.friendHeartbeatNow?.().catch(() => {});
    } catch (e) {
      setNotice(fmtError(e));
    }
  };

  const handleDeleteFriend = async (f: Friend) => {
    setNotice("");
    try {
      if (f.code) {
        await api.friendDeleteCode(f.code);
        void api.friendHeartbeatNow?.().catch(() => {});
      } else {
        await removeFriend(f.id);
      }
    } catch (e) {
      setNotice(fmtError(e));
    }
  };

  const copyId = async () => {
    try {
      await navigator.clipboard.writeText(ownCode);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      /* ignore clipboard errors */
    }
  };

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2">
      <div className="mb-3 rounded-xl border border-accent/30 bg-accent/10 p-2.5">
        <div className="text-[10px] uppercase tracking-wide text-muted">{t("friendsMyCode")}</div>
        <button
          onClick={() => void copyId()}
          className="mt-0.5 flex w-full items-center justify-between gap-2 text-left"
          title={t("friendsClickCopy")}
        >
          <span className="font-display text-xl font-bold tabular-nums tracking-wider text-white">{ownCode}</span>
          <span className="flex items-center gap-1 text-[11px] text-accent">
            {copied ? <Check size={13} className="text-emerald-400" /> : <Copy size={13} />}
            {copied ? t("friendsCopiedLower") : t("friendsCopyLower")}
          </span>
        </button>
      </div>

      <div className="mb-3">
        <div className="flex gap-1.5">
          <input
            className="field min-w-0 flex-1 text-xs uppercase"
            maxLength={12}
            placeholder={t("friendsSearchPlaceholder")}
            value={input}
            onChange={(e) => setInput(e.target.value.toUpperCase().replace(/[^A-Z0-9-]/g, "").slice(0, 12))}
            onKeyDown={(e) => e.key === "Enter" && void doSearch()}
          />
          <button
            className="btn shrink-0 !px-2.5"
            disabled={searching || !input.trim()}
            onClick={() => void doSearch()}
            aria-label={t("friendsFindBtn")}
            title={t("friendsFindTitle")}
          >
            <Search size={14} />
          </button>
          <button
            className="btn-accent shrink-0 !px-2.5"
            disabled={!input.trim()}
            onClick={() => void sendRequest(input.trim().toUpperCase())}
            aria-label={t("friendsAddBtn")}
            title={t("friendsSendReqTitle")}
          >
            <UserPlus size={14} />
          </button>
        </div>

        {found && (
          <div className="mt-2 flex items-center justify-between gap-2 rounded-xl border border-accent/30 bg-white/5 px-2.5 py-2">
            <div className="min-w-0">
              <div className="truncate text-xs font-semibold">{found.name}</div>
              <div className="truncate text-[10px] text-muted">
                {found.code} · {friendStatusText({ id: 0, ...found }, nowMs, t)}
              </div>
            </div>
            <button
              className="btn-accent shrink-0 !px-2 !py-1 text-[11px]"
              onClick={() => void sendRequest(found.code)}
            >
              {t("add")}
            </button>
          </div>
        )}
      </div>

      {notice && <p className="mb-2 text-[11px] text-amber-300">{notice}</p>}
      {friendsError && <p className="mb-2 text-[11px] text-red-400">{friendsError}</p>}

      {incomingCodeRequests.length > 0 && (
        <div className="mb-3 rounded-xl border border-amber-400/30 bg-amber-400/10 p-2.5">
          <p className="mb-1.5 text-[11px] font-medium text-amber-300">
            {t("friendsIncoming", { count: incomingCodeRequests.length })}
          </p>
          <ul className="flex flex-col gap-1.5">
            {incomingCodeRequests.map((req) => (
              <li key={req.code} className="flex items-center gap-2">
                <span className="min-w-0 flex-1 truncate text-xs font-medium">
                  {req.name} <span className="text-[10px] text-muted">({req.code})</span>
                </span>
                <button
                  className="btn !p-1.5 !text-emerald-400"
                  title={t("friendsAccept")}
                  aria-label={t("friendsAccept")}
                  onClick={() => void handleRespondCode(req.code, true)}
                >
                  <Check size={13} />
                </button>
                <button
                  className="btn !p-1.5 hover:!text-red-400"
                  title={t("friendsDecline")}
                  aria-label={t("friendsDecline")}
                  onClick={() => void handleRespondCode(req.code, false)}
                >
                  <X size={13} />
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {friendRequests.incoming.length > 0 && (
        <div className="mb-3 rounded-xl border border-amber-400/30 bg-amber-400/10 p-2.5">
          <p className="mb-1.5 text-[11px] font-medium text-amber-300">{t("friendsLegacyIncoming", { count: friendRequests.incoming.length })}</p>
          <ul className="flex flex-col gap-1.5">
            {friendRequests.incoming.map((id) => (
              <li key={id} className="flex items-center gap-2">
                <span className="min-w-0 flex-1 truncate text-xs font-medium">{t("friendsPlayerId", { id })}</span>
                <button
                  className="btn !p-1.5 !text-emerald-400"
                  title={t("friendsAccept")}
                  aria-label={t("friendsAccept")}
                  onClick={() => void respondFriend(id, true)}
                >
                  <Check size={13} />
                </button>
                <button
                  className="btn !p-1.5 hover:!text-red-400"
                  title={t("friendsDecline")}
                  aria-label={t("friendsDecline")}
                  onClick={() => void respondFriend(id, false)}
                >
                  <X size={13} />
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {outgoingCodeRequests.length > 0 && (
        <div className="mb-3 rounded-xl border border-white/10 bg-white/5 p-2.5">
          <p className="mb-1 text-[10px] uppercase tracking-wide text-muted">
            {t("friendsOutgoing", { count: outgoingCodeRequests.length })}
          </p>
          <ul className="flex flex-col gap-1">
            {outgoingCodeRequests.map((req) => (
              <li key={req.code} className="flex items-center justify-between gap-2 text-xs">
                <span className="truncate">{req.name}</span>
                <span className="shrink-0 text-[10px] text-amber-300">{req.code} · {t("friendsPendingTag")}</span>
              </li>
            ))}
          </ul>
        </div>
      )}

      <p className="mb-1.5 text-[10px] uppercase tracking-wide text-muted">{t("friendsListHeader", { count: friends.length })}</p>
      {friends.length === 0 ? (
        <p className="px-1 py-2 text-xs leading-relaxed text-muted">
          {t("friendsListEmpty")}
        </p>
      ) : (
        <ul className="flex flex-col gap-1">
          {friends.map((f) => {
            const isOnline = f.status === "lobby" || f.status === "online" || f.status === "playing";
            return (
              <li
                key={f.code ?? f.id}
                className="group flex items-center gap-2 rounded-xl px-2 py-1.5 transition-colors hover:bg-white/5"
              >
                <span
                  className={`h-2 w-2 shrink-0 rounded-full ${STATUS_DOT[f.status] ?? "bg-zinc-600"} ${
                    isOnline ? "animate-pulse" : ""
                  }`}
                />
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-1 truncate text-xs font-medium">
                    {f.status === "playing" && <Gamepad2 size={11} className="shrink-0 text-accent" />}
                    <span className="truncate">{f.name}</span>
                  </span>
                  <span className="block truncate text-[10px] text-muted">{friendStatusText(f, nowMs, t)}</span>
                </span>
                <button
                  className="btn !p-1.5 opacity-0 transition-opacity hover:!text-red-400 group-hover:opacity-100"
                  title={t("friendsRemoveTitle")}
                  aria-label={t("friendsRemoveTitle")}
                  onClick={() => void handleDeleteFriend(f)}
                >
                  <Trash2 size={12} />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <div className="h-2" />
    </div>
  );
}

export function SocialSidebar() {
  const { socialOpen, setSocialOpen, config, toggleSocial, socialPeers, activePeer, setActivePeer } = useStore();
  const { t } = useT();
  const [tab, setTab] = useState<"friends" | "lan">("friends");
  const active = socialPeers.find((p) => p.id === activePeer);
  const enabled = config?.social_enabled ?? false;
  const friendsPos = config?.friends_position ?? "right";
  const isLeft = friendsPos === "left";
  const islandRef = useRef<HTMLElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!socialOpen) return;
    const close = (e: MouseEvent) => {
      const target = e.target as Node;
      if (target instanceof Element && target.closest("[data-friends-toggle]")) return;
      if (!islandRef.current?.contains(target) && !triggerRef.current?.contains(target)) setSocialOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setSocialOpen(false);
    };
    document.addEventListener("mousedown", close);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [socialOpen, setSocialOpen]);

  if (friendsPos === "hidden") return null;

  return (
    <>
      <button
        ref={triggerRef}
        data-testid="social-trigger"
        data-friends-toggle
        onClick={() => setSocialOpen(!socialOpen)}
        title={socialOpen ? t("friendsCollapse") : t("friendsTitle")}
        aria-expanded={socialOpen}
        className={`fixed top-1/2 z-30 flex -translate-y-1/2 flex-col items-center gap-1.5 border border-white/10 bg-surface/70 py-3.5 text-muted shadow-glow-sm backdrop-blur-xl transition-colors hover:text-zinc-200 ${
          isLeft
            ? "left-0 rounded-r-[18px] border-l-0 pl-1.5 pr-2"
            : "right-0 rounded-l-[18px] border-r-0 pl-2 pr-1.5"
        }`}
      >
        <Users size={16} className={socialPeers.some((p) => p.online) ? "text-emerald-400" : ""} />
        {socialPeers.length > 0 && <span className="rounded-full bg-white/10 px-1.5 text-[10px] leading-4">{socialPeers.length}</span>}
      </button>

      <AnimatePresence>
        {socialOpen && (
          <motion.aside
            ref={islandRef}
            data-testid="friends-island"
            initial={{ x: isLeft ? "-110%" : "110%", y: "-50%", opacity: 0 }}
            animate={{ x: 0, y: "-50%", opacity: 1 }}
            exit={{ x: isLeft ? "-110%" : "110%", y: "-50%", opacity: 0 }}
            transition={IOS_SPRING_SHEET}
            className={`fixed top-1/2 z-30 flex h-[560px] max-h-[calc(100vh-96px)] w-[272px] flex-col overflow-hidden rounded-[20px] border border-white/10 bg-surface/70 shadow-glow backdrop-blur-xl ${
              isLeft ? "left-3" : "right-3"
            }`}
          >
            <div className="flex items-center gap-2 border-b border-white/10 px-3 py-2.5">
              <Users size={15} className={socialPeers.some((p) => p.online) ? "text-emerald-400" : "text-accent"} />
              <span className="flex-1 text-sm font-medium">{t("friendsTitle")}</span>
              {socialPeers.length > 0 && (
                <span className="rounded-full bg-white/10 px-1.5 text-[10px] leading-4">{socialPeers.length}</span>
              )}
              <button className="btn !p-1.5" onClick={() => setSocialOpen(false)} aria-label={t("close")}>
                <X size={14} />
              </button>
            </div>

            <div className="mx-3 mb-2 mt-2 grid grid-cols-2 gap-1 rounded-xl bg-white/5 p-1">
              {(
                [
                  { id: "friends", label: t("friendsTabFriends") },
                  { id: "lan", label: t("friendsTabLan") },
                ] as const
              ).map((item) => {
                const isActive = tab === item.id;
                return (
                  <button
                    key={item.id}
                    onClick={() => setTab(item.id)}
                    className={`relative rounded-lg py-1 text-xs font-medium transition-colors active:scale-95 ${
                      isActive ? "text-white" : "text-muted hover:text-zinc-200"
                    }`}
                  >
                    {isActive && (
                      <motion.span
                        layoutId="social-tab-pill"
                        className="absolute inset-0 rounded-lg bg-accent/25"
                        transition={IOS_SPRING_SNAPPY}
                      />
                    )}
                    <span className="relative z-10">{item.label}</span>
                  </button>
                );
              })}
            </div>

            {tab === "friends" && <FriendsTab />}

            {tab === "lan" && (
              <>
                <div className="flex items-center justify-between px-3 pb-2">
                  <span className="text-[10px] text-muted">{t("friendsLanNetwork")}</span>
                  <button
                    role="switch"
                    aria-checked={enabled}
                    onClick={() => void toggleSocial(!enabled)}
                    className={`ios-switch-track relative flex h-5 w-9 shrink-0 items-center rounded-full px-0.5 ${enabled ? "bg-accent" : "bg-[var(--control-bg)] ring-1 ring-inset ring-[var(--control-border)]"}`}
                    title={enabled ? t("friendsLanToggleOff") : t("friendsLanToggleOn")}
                  >
                    <span className={`ios-switch-thumb h-4 w-4 rounded-full bg-white shadow-sm ${enabled ? "translate-x-4" : "translate-x-0"}`} />
                  </button>
                </div>

                {active ? (
                  <ChatPanel peer={active} />
                ) : (
                  <div className="min-h-0 flex-1 overflow-y-auto px-2">
                    {!enabled && <p className="px-1 py-3 text-xs leading-relaxed text-muted">{t("friendsLanHintOff")}</p>}
                    {enabled && socialPeers.length === 0 && <p className="px-1 py-3 text-xs leading-relaxed text-muted">{t("friendsLanSearching")}</p>}
                    {socialPeers.map((p) => (
                      <button
                        key={p.id}
                        onClick={() => setActivePeer(p.id)}
                        className="mb-1 flex w-full items-center gap-2 rounded-xl px-2 py-2 text-left transition-colors hover:bg-white/5"
                      >
                        <span className={`h-2 w-2 shrink-0 rounded-full ${p.online ? "bg-emerald-400" : "bg-zinc-600"}`} />
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-xs font-medium">{p.name}</span>
                          <span className="block truncate text-[10px] text-muted">{p.status}</span>
                        </span>
                        <MessageSquare size={13} className="text-muted" />
                      </button>
                    ))}
                    {enabled && <HostWorld />}
                  </div>
                )}
              </>
            )}
          </motion.aside>
        )}
      </AnimatePresence>
    </>
  );
}
