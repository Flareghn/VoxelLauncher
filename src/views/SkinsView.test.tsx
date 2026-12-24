import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { SkinsView } from "./SkinsView";
import { useStore } from "../store";

const mockSkinLibraryList = vi.fn();
const mockSkinLibrarySelect = vi.fn();
const mockSkinLibraryDelete = vi.fn();

vi.mock("../lib/api", async () => {
  const actual = await vi.importActual<typeof import("../lib/api")>("../lib/api");
  return {
    ...actual,
    api: {
      ...actual.api,
      skinLibraryList: () => mockSkinLibraryList(),
      skinLibrarySelect: (id: string) => mockSkinLibrarySelect(id),
      skinLibraryDelete: (id: string) => mockSkinLibraryDelete(id),
      saveConfig: vi.fn(() => Promise.resolve()),
    },
  };
});

vi.mock("../components/SkinViewer3D", () => ({
  SkinViewer3D: ({ skin, model, cape }: { skin: string | null; model: string; cape?: string | null }) => (
    <div data-testid="mock-viewer3d" data-skin={skin ?? "null"} data-model={model} data-cape={cape ?? "null"} />
  ),
}));

vi.mock("../components/SkinPreview", () => ({
  SkinPreview: ({ skin, model }: { skin: string | null; model?: string }) => (
    <div data-testid="mock-preview2d" data-skin={skin ?? "null"} data-model={model ?? "default"} />
  ),
}));

describe("SkinsView", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockSkinLibraryList.mockResolvedValue([
      {
        id: "skin_a",
        name: "SkinA",
        model: "default",
        added_at: 100,
        data_url: "data:image/png;base64,AAA",
      },
      {
        id: "skin_b",
        name: "SkinB",
        model: "default",
        added_at: 200,
        data_url: "data:image/png;base64,BBB",
      },
    ]);
    mockSkinLibrarySelect.mockImplementation(async (id: string) =>
      id === "skin_b" ? "data:image/png;base64,BBB" : "data:image/png;base64,AAA",
    );
    mockSkinLibraryDelete.mockResolvedValue(undefined);

    useStore.setState({
      config: {
        instances: [],
        active_instance: "",
        root_dir: "C:\\Voxeler",
        java_path: "",
        ram_min_mb: 2048,
        ram_max_mb: 4096,
        jvm_args: "",
        width: 0,
        height: 0,
        accounts: ["Player"],
        active_account: "Player",
        accent: "#7d29c2",
        oled: true,
        winter_theme: false,
        weather_mode: "off",
        weather_density: 0,
        weather_speed: 1,
        weather_wind: 0,
        weather_opacity: 1,
        weather_fps: 30,
        sidebar_position: "left",
        sidebar_compact: false,
        friends_position: "hidden",
        accent_color: "#7d29c2",
        card_opacity: 1,
        glass_blur: 0,
        border_radius: 16,
        dashboard_blocks: [],
        performance_profile: "",
        language: "uk",
        gpu_mode: "auto",
        drp_enabled: false,
        social_enabled: false,
        news_url: "",
        cleaner_auto: false,
        cleaner_logs_days: 7,
        cleaner_cache_max_mb: 1024,
        friend_id: 10000,
        friends: [],
        curseforge_api_key: "",
        microsoft_client_id: "",
        online_url: "",
        skin_sync: false,
        account_models: { Player: "default" },
        servers: [],
      } as any,
      accounts: [
        {
          id: "acc-1",
          account_type: "offline",
          username: "Player",
          uuid: "0000",
          expires_at: null,
          skin_url: null,
          active: true,
        },
      ],
      skin: "data:image/png;base64,AAA",
      cape: "data:image/png;base64,CAPE_A",
      skinSync: false,
      skinStorage: { shared: null, per: { Player: "data:image/png;base64,AAA" } },
      skinError: "",
    });
  });

  it("перемикає скін A → B із бібліотеки, не перемикаючи примусово Classic на Slim", async () => {
    render(<SkinsView />);
    await waitFor(() => expect(screen.getByText("SkinB")).toBeInTheDocument());

    const viewer = screen.getByTestId("mock-viewer3d");
    expect(viewer).toHaveAttribute("data-skin", "data:image/png;base64,AAA");
    expect(viewer).toHaveAttribute("data-model", "default");

    fireEvent.click(screen.getByText("SkinB"));
    await waitFor(() => expect(mockSkinLibrarySelect).toHaveBeenCalledWith("skin_b"));
    await waitFor(() => expect(screen.getByTestId("mock-viewer3d")).toHaveAttribute("data-skin", "data:image/png;base64,BBB"));
    expect(screen.getByTestId("mock-viewer3d")).toHaveAttribute("data-model", "default");
  });

  it("оновлює плащ A → B у 3D-прев'ю без залипання старого", () => {
    const { rerender } = render(<SkinsView />);
    expect(screen.getByTestId("mock-viewer3d")).toHaveAttribute("data-cape", "data:image/png;base64,CAPE_A");

    useStore.setState({ cape: "data:image/png;base64,CAPE_B" });
    rerender(<SkinsView />);
    expect(screen.getByTestId("mock-viewer3d")).toHaveAttribute("data-cape", "data:image/png;base64,CAPE_B");
  });
});
