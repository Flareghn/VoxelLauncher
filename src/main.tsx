import React, { Component, type ErrorInfo, type ReactNode } from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./index.css";

function showFatalOverlay(title: string, detail: string) {
  const root = document.getElementById("root");
  if (!root || root.querySelector("[data-fatal-overlay]")) return;
  const wrap = document.createElement("div");
  wrap.setAttribute("data-fatal-overlay", "true");
  wrap.style.cssText =
    "position:fixed;inset:0;z-index:99999;display:grid;place-items:center;padding:24px;background:#09090b;color:#f4f4f5;font-family:system-ui,sans-serif;";
  const card = document.createElement("div");
  card.style.cssText =
    "max-width:560px;width:100%;border:1px solid rgba(255,255,255,0.12);border-radius:16px;padding:20px;background:#18181b;";
  const h = document.createElement("h2");
  h.textContent = title;
  h.style.cssText = "margin:0 0 8px;font-size:16px;font-weight:700;color:#f87171;";
  const p = document.createElement("pre");
  p.textContent = detail;
  p.style.cssText =
    "margin:0;white-space:pre-wrap;word-break:break-word;font-size:12px;line-height:1.5;color:#d4d4d8;font-family:ui-monospace,monospace;";
  card.append(h, p);
  wrap.appendChild(card);
  root.appendChild(wrap);
}

window.addEventListener("error", (event) => {
  const msg = event.error instanceof Error ? event.error.stack || event.error.message : event.message;
  showFatalOverlay("Startup Error", msg || "Unknown runtime error");
});

window.addEventListener("unhandledrejection", (event) => {
  const reason = event.reason;
  const msg = reason instanceof Error ? reason.stack || reason.message : String(reason);
  if (msg) showFatalOverlay("Unhandled Promise Rejection", msg);
});

class GlobalErrorBoundary extends Component<{ children: ReactNode }, { error: string }> {
  state = { error: "" };

  static getDerivedStateFromError(err: Error) {
    return { error: err?.stack || err?.message || String(err) };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("GlobalErrorBoundary:", error, info);
  }

  render() {
    if (this.state.error) {
      return (
        <div className="grid h-screen place-items-center bg-zinc-950 p-6 text-zinc-100">
          <div className="w-full max-w-xl rounded-2xl border border-red-500/30 bg-zinc-900 p-5">
            <h2 className="mb-2 text-base font-semibold text-red-400">Launcher Render Error</h2>
            <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-words font-mono text-xs text-zinc-300">
              {this.state.error}
            </pre>
            <button
              type="button"
              onClick={() => window.location.reload()}
              className="mt-4 rounded-lg bg-accent px-4 py-1.5 text-xs font-semibold text-white"
            >
              Reload
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <GlobalErrorBoundary>
      <App />
    </GlobalErrorBoundary>
  </React.StrictMode>,
);
