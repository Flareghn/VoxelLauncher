import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { SkinViewer3D } from "./SkinViewer3D";

const mockLoadSkin = vi.fn(() => Promise.resolve());
const mockLoadCape = vi.fn(() => Promise.resolve());
const mockResetCape = vi.fn();
const mockDispose = vi.fn();
const mockSetSize = vi.fn();

const mockSkinObj = {
  head: { outerLayer: { visible: true } },
  body: { outerLayer: { visible: true } },
  leftArm: { outerLayer: { visible: true } },
  rightArm: { outerLayer: { visible: true } },
  leftLeg: { outerLayer: { visible: true } },
  rightLeg: { outerLayer: { visible: true } },
};

let lastAnimation: any = null;

vi.mock("skinview3d", () => {
  class IdleAnimation {
    kind = "idle";
  }
  class WalkingAnimation {
    kind = "walk";
    speed = 1;
  }
  class RunningAnimation {
    kind = "run";
    speed = 1;
  }
  class SkinViewer {
    renderer = {
      setPixelRatio: vi.fn(),
      setClearColor: vi.fn(),
      forceContextLoss: vi.fn(),
    };
    controls = { enableRotate: true, enableZoom: true, enablePan: false };
    scene = { traverse: vi.fn() };
    playerObject = { skin: mockSkinObj };
    fov = 55;
    zoom = 0.78;
    autoRotate = true;
    autoRotateSpeed = 2.2;
    renderPaused = false;
    set animation(val: any) {
      lastAnimation = val;
    }
    get animation() {
      return lastAnimation;
    }
    loadSkin = mockLoadSkin;
    loadCape = mockLoadCape;
    resetCape = mockResetCape;
    dispose = mockDispose;
    setSize = mockSetSize;
  }
  return { SkinViewer, IdleAnimation, WalkingAnimation, RunningAnimation };
});

vi.mock("../lib/skins", async () => {
  const actual = await vi.importActual<typeof import("../lib/skins")>("../lib/skins");
  return {
    ...actual,
    adaptSlimTextureForClassic: vi.fn(async (url: string) => url),
    composeElytraTextureFromCape: vi.fn(async (url: string) => `${url}#elytra`),
  };
});

describe("SkinViewer3D", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    lastAnimation = null;
    mockSkinObj.head.outerLayer.visible = true;
    mockSkinObj.body.outerLayer.visible = true;
  });

  it("не рендерить кнопку Елітри і дизейблить Плащ, коли cape === null", () => {
    render(<SkinViewer3D skin={null} model="default" cape={null} />);
    const capeBtn = screen.getByRole("button", { name: /плащ|cape/i });
    expect(screen.queryByRole("button", { name: "Елітри" })).toBeNull();
    expect(capeBtn).toBeDisabled();
    expect(mockResetCape).toHaveBeenCalled();
  });

  it("перемикає Плащ (без підміни текстури) і Classic ↔ Slim не скидає його", async () => {
    const capeUrl = "data:image/png;base64,CAPE";
    const { rerender } = render(<SkinViewer3D skin="data:image/png;base64,SKIN" model="slim" cape={capeUrl} />);

    const capeBtn = screen.getByRole("button", { name: /плащ|cape/i });
    expect(screen.queryByRole("button", { name: "Елітри" })).toBeNull();
    expect(capeBtn).toBeEnabled();
    expect(mockLoadCape).toHaveBeenLastCalledWith(capeUrl, { backEquipment: "cape" });

    // Перемикання Classic ↔ Slim не скидає плащ
    rerender(<SkinViewer3D skin="data:image/png;base64,SKIN" model="default" cape={capeUrl} />);
    await waitFor(() =>
      expect(mockLoadCape).toHaveBeenLastCalledWith(capeUrl, { backEquipment: "cape" }),
    );

    // Вимкнення Плаща викликає resetCape, повторний клік повертає оригінальний плащ
    fireEvent.click(capeBtn);
    await waitFor(() => expect(mockResetCape).toHaveBeenCalled());
    fireEvent.click(capeBtn);
    await waitFor(() => expect(mockLoadCape).toHaveBeenLastCalledWith(capeUrl, { backEquipment: "cape" }));
  });

  it("змінює швидкість обертання та анімації слайдером (0.1 .. 3) і зберігає в localStorage", () => {
    const storeMap = new Map<string, string>();
    const fakeStorage = {
      getItem: (k: string) => storeMap.get(k) ?? null,
      setItem: (k: string, v: string) => {
        storeMap.set(k, v);
      },
      removeItem: (k: string) => {
        storeMap.delete(k);
      },
      clear: () => storeMap.clear(),
    };
    const orig = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
    Object.defineProperty(globalThis, "localStorage", { value: fakeStorage, configurable: true });
    try {
      const { unmount } = render(<SkinViewer3D skin={null} model="default" cape={null} />);
      const slider = screen.getByRole("slider", { name: "Швидкість обертання" });
      expect(slider).toHaveAttribute("min", "0.1");
      expect(slider).toHaveAttribute("max", "3");
      expect(slider).toHaveAttribute("step", "0.1");

      fireEvent.change(slider, { target: { value: "2.5" } });
      expect(screen.getByText("2.5x")).toBeInTheDocument();
      expect(fakeStorage.getItem("voxel-skin-rot-speed")).toBe("2.5");
      expect(lastAnimation?.speed).toBeCloseTo(0.45 * 2.5, 4);
      unmount();

      // Повторне монтування відновлює збережене значення
      render(<SkinViewer3D skin={null} model="default" cape={null} />);
      expect(screen.getByText("2.5x")).toBeInTheDocument();
    } finally {
      if (orig) Object.defineProperty(globalThis, "localStorage", orig);
    }
  });

  it("зміна анімації не скидає активний Плащ", async () => {
    const capeUrl = "data:image/png;base64,CAPE";
    render(<SkinViewer3D skin="data:image/png;base64,SKIN" model="default" cape={capeUrl} />);
    await waitFor(() =>
      expect(mockLoadCape).toHaveBeenLastCalledWith(capeUrl, { backEquipment: "cape" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Бігти" }));
    expect(lastAnimation?.kind).toBe("run");
    expect(mockResetCape).not.toHaveBeenCalled();
  });

  it("перемикає анімації Стояти / Йти / Бігти та Другий шар", () => {
    render(<SkinViewer3D skin={null} model="default" cape={null} />);

    fireEvent.click(screen.getByRole("button", { name: "Стояти" }));
    expect(lastAnimation?.kind).toBe("idle");

    fireEvent.click(screen.getByRole("button", { name: "Бігти" }));
    expect(lastAnimation?.kind).toBe("run");

    fireEvent.click(screen.getByRole("button", { name: "Йти" }));
    expect(lastAnimation?.kind).toBe("walk");

    const outerBtn = screen.getByRole("button", { name: "Другий шар" });
    fireEvent.click(outerBtn);
    expect(mockSkinObj.head.outerLayer.visible).toBe(false);
    expect(mockSkinObj.body.outerLayer.visible).toBe(false);
    fireEvent.click(outerBtn);
    expect(mockSkinObj.head.outerLayer.visible).toBe(true);
  });

  it("перемикання classic ↔ slim передає коректну model у loadSkin", async () => {
    const skinUrl = "data:image/png;base64,SKIN";
    const { rerender } = render(<SkinViewer3D skin={skinUrl} model="default" cape={null} />);
    await waitFor(() => expect(mockLoadSkin).toHaveBeenLastCalledWith(skinUrl, { model: "default" }));

    rerender(<SkinViewer3D skin={skinUrl} model="slim" cape={null} />);
    await waitFor(() => expect(mockLoadSkin).toHaveBeenLastCalledWith(skinUrl, { model: "slim" }));

    rerender(<SkinViewer3D skin={skinUrl} model="default" cape={null} />);
    await waitFor(() => expect(mockLoadSkin).toHaveBeenLastCalledWith(skinUrl, { model: "default" }));
  });
});
