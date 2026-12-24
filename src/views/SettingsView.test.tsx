import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  listen: vi.fn(async () => vi.fn()),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: h.invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: h.listen }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn(async () => "0.1.9") }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { useStore } from "../store";
import { hasRequiredJava, SettingsView } from "./SettingsView";

const baseConfig = {
  instances: [
    { id: "mc26", name: "MC 26.4", mc_version: "26.4", loader: "vanilla", loader_version: "", version_id: "26.4" },
  ],
  active_instance: "mc26",
  root_dir: "C:\\Voxeler",
  java_path: "",
  java_runtimes: {},
  ram_min_mb: 2048,
  ram_max_mb: 4096,
  jvm_args: "",
  width: 1280,
  height: 720,
  accounts: ["Player"],
  active_account: "Player",
  accent: "violet",
  oled: false,
  winter_theme: false,
  weather_mode: "off",
  weather_density: 50,
  weather_speed: 1,
  weather_wind: 0,
  weather_opacity: 0.8,
  weather_fps: 30,
  sidebar_position: "left",
  sidebar_compact: false,
  friends_position: "right",
  accent_color: "#7d29c2",
  card_opacity: 0.78,
  glass_blur: 10,
  border_radius: 16,
  dashboard_blocks: [],
  language: "uk",
  gpu_mode: "auto",
  drp_enabled: false,
  social_enabled: false,
  news_url: "",
  cleaner_auto: false,
  cleaner_logs_days: 7,
  cleaner_cache_max_mb: 500,
  friend_id: 10001,
  friends: [],
  curseforge_api_key: "",
  online_url: "",
  skin_sync: false,
  account_models: {},
  servers: [],
};

describe("SettingsView: Java status та оновлення", () => {
  beforeEach(() => {
    h.invoke.mockReset();
    h.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "java_required_major") return 25;
      if (cmd === "monitor_resolution") return [1920, 1080];
      if (cmd === "list_gpus") return [];
      if (cmd === "cpu_name") return "CPU";
      if (cmd === "check_java_installation") return [{ path: "C:\\Voxeler\\runtimes\\java-25\\bin\\java.exe", version: "25.0.1", major: 25 }];
      if (cmd === "install_java_runtime") return "C:\\Voxeler\\runtimes\\java-25\\bin\\java.exe";
      if (cmd === "get_config") return baseConfig;
      return null;
    });
    useStore.setState({
      config: baseConfig as never,
      java: [],
      javaChecked: true,
      systemRamMb: 16384,
      saved: true,
    });
  });

  it("hasRequiredJava коректно зіставляє версії 8/17/21/25", () => {
    expect(hasRequiredJava([{ major: 25 }], 25)).toBe(true);
    expect(hasRequiredJava([{ major: 21 }], 25)).toBe(false);
    expect(hasRequiredJava([{ major: 21 }], 21)).toBe(true);
    expect(hasRequiredJava([{ major: 25 }], 21)).toBe(true);
    expect(hasRequiredJava([{ major: 17 }], 17)).toBe(true);
    expect(hasRequiredJava([{ major: 8 }], 8)).toBe(true);
    expect(hasRequiredJava([{ major: 21 }], 8)).toBe(false);
  });

  it("показує 'Потрібна Java вже встановлена' і кнопку 'Завантажити заново' з force=true", async () => {
    useStore.setState({
      java: [{ path: "C:\\Voxeler\\runtimes\\java-25\\bin\\java.exe", version: "25.0.1", major: 25 }],
      javaChecked: true,
    });

    render(<SettingsView />);

    expect(await screen.findByText("Потрібна Java вже встановлена")).toBeInTheDocument();
    const btn = screen.getByRole("button", { name: "Завантажити заново" });
    await userEvent.click(btn);

    await waitFor(() => {
      expect(h.invoke).toHaveBeenCalledWith("install_java_runtime", { major: 25, force: true });
    });
  });

  it("показує помилку та 'Встановити Java 25', коли потрібна Java відсутня", async () => {
    useStore.setState({
      java: [{ path: "C:\\java\\21\\bin\\java.exe", version: "21.0.4", major: 21 }],
      javaChecked: true,
    });

    render(<SettingsView />);

    expect(await screen.findByText("Для версії 26.4 потрібна Java 25.")).toBeInTheDocument();
    const btn = screen.getByRole("button", { name: "Встановити Java 25" });
    await userEvent.click(btn);

    await waitFor(() => {
      expect(h.invoke).toHaveBeenCalledWith("install_java_runtime", { major: 25, force: false });
    });
  });

  it("показує кнопку 'Оновити' для NSIS installer_url, коли портативного exe немає", async () => {
    h.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "java_required_major") return 25;
      if (cmd === "monitor_resolution") return [1920, 1080];
      if (cmd === "list_gpus") return [];
      if (cmd === "cpu_name") return "CPU";
      if (cmd === "check_github_update") {
        return {
          has_update: true,
          current_version: "0.1.9",
          latest_version: "0.2.0",
          release_notes: "",
          download_url: "",
          asset_size: 0,
          expected_sha256: "",
          installer_url: "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.2.0/Voxel.Launcher_0.2.0_x64-setup.exe",
          installer_size: 3000000,
          installer_sha256: "a".repeat(64),
        };
      }
      if (cmd === "install_nsis_update") return null;
      return null;
    });

    render(<SettingsView />);
    await userEvent.click(screen.getByRole("button", { name: "Перевірити оновлення" }));
    const updateBtn = await screen.findByRole("button", { name: "Оновити" });
    await userEvent.click(updateBtn);

    await waitFor(() => {
      expect(h.invoke).toHaveBeenCalledWith("install_nsis_update", {
        installerUrl: "https://github.com/Flareghn/VoxelLauncher/releases/download/v0.2.0/Voxel.Launcher_0.2.0_x64-setup.exe",
        expectedSize: 3000000,
        expectedSha256: "a".repeat(64),
      });
    });
  });
});
