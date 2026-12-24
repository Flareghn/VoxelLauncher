import { Component, type ErrorInfo, type ReactNode, lazy, Suspense, useCallback, useEffect, useState } from "react";
import { MotionConfig } from "framer-motion";
import { TitleBar } from "./components/TitleBar";
import { Sidebar } from "./components/Sidebar";
import { Header } from "./components/Header";
import { LaunchBar } from "./components/LaunchBar";
import { ConsolePanel } from "./components/ConsolePanel";
import { CrashAnalyzerModal } from "./components/CrashAnalyzerModal";
import { ConflictWarningModal } from "./components/ConflictWarningModal";
import { ModpackExporterModal } from "./components/ModpackExporterModal";
import { ImportWarningModal } from "./components/ImportWarningModal";
import { SocialSidebar } from "./components/SocialSidebar";
import { AccountDrawer } from "./components/AccountDrawer";
import { DownloadTray } from "./components/DownloadTray";
import { WeatherCanvas } from "./components/WeatherCanvas";
import { DashboardView } from "./views/DashboardView";
import { InstancesView } from "./views/InstancesView";
import { SettingsView } from "./views/SettingsView";
import { api } from "./lib/api";
import { applyThemeMode, loadThemeMode } from "./lib/themeMode";
import { useStore, type View } from "./store";
import { useT } from "./i18n";

// Важкі вкладки вантажимо ліниво (code-splitting), щоб не тримати їх у RAM на старті
const ModstoreView = lazy(() => import("./views/ModstoreView").then((m) => ({ default: m.ModstoreView })));
const ResourcepacksView = lazy(() => import("./views/ResourcepacksView").then((m) => ({ default: m.ResourcepacksView })));
const ShadersView = lazy(() => import("./views/ShadersView").then((m) => ({ default: m.ShadersView })));
const CatalogView = lazy(() => import("./views/CatalogView").then((m) => ({ default: m.CatalogView })));
const SkinsView = lazy(() => import("./views/SkinsView").then((m) => ({ default: m.SkinsView })));
const SavesManagerView = lazy(() => import("./views/SavesManagerView").then((m) => ({ default: m.SavesManagerView })));
const GalleryView = lazy(() => import("./views/GalleryView").then((m) => ({ default: m.GalleryView })));
const ServersView = lazy(() => import("./views/ServersView").then((m) => ({ default: m.ServersView })));
const DonationsView = lazy(() => import("./views/DonationsView").then((m) => ({ default: m.DonationsView })));

const VIEWS: Record<View, React.ComponentType> = {
  home: DashboardView,
  instances: InstancesView,
  modstore: ModstoreView,
  resourcepacks: ResourcepacksView,
  shaders: ShadersView,
  servers: ServersView,
  catalog: CatalogView,
  gallery: GalleryView,
  saves: SavesManagerView,
  skins: SkinsView,
  donations: DonationsView,
  settings: SettingsView,
};

interface BoundaryProps {
  resetKey: string;
  title: string;
  retryLabel: string;
  children: ReactNode;
}
interface BoundaryState {
  hasError: boolean;
  message: string;
}

class ViewErrorBoundary extends Component<BoundaryProps, BoundaryState> {
  state: BoundaryState = { hasError: false, message: "" };

  static getDerivedStateFromError(error: Error): BoundaryState {
    return { hasError: true, message: error?.message || String(error) };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("View render error:", error, info);
  }

  componentDidUpdate(prev: BoundaryProps) {
    if (prev.resetKey !== this.props.resetKey && this.state.hasError) {
      this.setState({ hasError: false, message: "" });
    }
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="grid min-h-[240px] flex-1 place-items-center px-6 text-center">
          <div className="card flex max-w-md flex-col items-center gap-3 p-6">
            <p className="text-sm font-semibold text-red-400">{this.props.title}</p>
            <p className="break-words text-xs text-muted">{this.state.message}</p>
            <button
              type="button"
              className="btn-accent text-xs"
              onClick={() => this.setState({ hasError: false, message: "" })}
            >
              {this.props.retryLabel}
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

export default function App() {
  const { ready, initError, view, init, config } = useStore();
  const { t, fmtError } = useT();
  const [error, setError] = useState("");

  const runInit = useCallback(() => {
    setError("");
    init()
      .then(() => api.frontendReady().catch(() => {}))
      .catch((e) => setError(String(e)));
  }, [init]);

  useEffect(() => {
    applyThemeMode(loadThemeMode());
    runInit();
  }, [runInit]);

  const View = VIEWS[view];
  const sidebarPos = config?.sidebar_position ?? "left";
  const fatalError = error || initError;

  return (
    <MotionConfig reducedMotion="user">
    <div
      className="flex h-full flex-col"
      style={{ background: "radial-gradient(900px 480px at 18% -8%, rgb(var(--accent) / 0.16), transparent 60%)" }}
    >
      <WeatherCanvas />
      <TitleBar />
      {fatalError ? (
        <div className="grid flex-1 place-items-center px-10 text-center">
          <div className="card flex max-w-md flex-col items-center gap-3 p-6">
            <p className="text-sm font-semibold text-red-400">{t("initErrorTitle")}</p>
            <p className="break-words text-xs text-muted">{fmtError(fatalError)}</p>
            <button type="button" className="btn-accent text-xs" onClick={runInit}>
              {t("retry")}
            </button>
          </div>
        </div>
      ) : !ready ? (
        <div className="grid flex-1 place-items-center text-sm text-muted">{t("loading")}</div>
      ) : (
        <>
          <div className={`flex min-h-0 flex-1 ${sidebarPos === "right" ? "flex-row-reverse" : ""}`}>
            {sidebarPos !== "bottom" && <Sidebar />}
            <main className="relative flex min-w-0 flex-1 flex-col">
              <Header />
              <div data-main-scroll="true" className="min-h-0 flex-1 overflow-y-auto px-4">
                <ViewErrorBoundary
                  resetKey={view}
                  title={t("viewCrashTitle")}
                  retryLabel={t("retry")}
                >
                  <Suspense fallback={<div className="grid h-48 place-items-center text-sm text-muted">{t("loading")}</div>}>
                    <div
                      data-main-scroll-inner="true"
                      key={view}
                      className="animate-page-enter flex min-h-full w-full flex-col pb-24"
                    >
                      <View />
                    </div>
                  </Suspense>
                </ViewErrorBoundary>
              </div>
              <ConsolePanel />
              {sidebarPos !== "bottom" && <LaunchBar />}
            </main>
          </div>
          {sidebarPos === "bottom" && <Sidebar />}
          <SocialSidebar />
        </>
      )}
      <AccountDrawer />
      <DownloadTray />
      <CrashAnalyzerModal />
      <ConflictWarningModal />
      <ModpackExporterModal />
      <ImportWarningModal />
    </div>
    </MotionConfig>
  );
}
