import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

type Handler = (e: { payload: unknown }) => void;

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
  handlers: new Map<string, (e: { payload: unknown }) => void>(),
  unlisten: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: h.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: Handler) => {
    h.handlers.set(name, cb);
    return h.unlisten;
  }),
}));

import { useStore } from "../store";
import { StoreCatalog } from "./StoreCatalog";

const CONFIG = { active_instance: "", language: "uk", instances: [] };

const hit = (n: number, source = "modrinth") => ({
  id: `m${n}`,
  slug: `m${n}`,
  title: `Pack ${n}`,
  description: `desc ${n}`,
  icon_url: null,
  downloads: 100,
  author: "a",
  source,
});
const range = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => hit(from + i));

/** Аргументи усіх викликів catalog_modpacks_page. */
const pageCalls = () => h.invoke.mock.calls.filter((c) => c[0] === "catalog_modpacks_page").map((c) => c[1]);

async function openModpacks() {
  render(<StoreCatalog kind="mod" />);
  await userEvent.click(screen.getByRole("button", { name: "Збірки" }));
}

beforeEach(() => {
  h.invoke.mockReset();
  h.unlisten.mockReset();
  h.handlers.clear();
  localStorage?.clear();
  useStore.getState().resetDownloadsState();
  useStore.setState({ config: CONFIG as never, servers: [] });
  h.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "store_search") return { hits: [], total: 0 };
    if (cmd === "curseforge_categories") return [];
    if (cmd === "catalog_modpacks_page") return { hits: [], total: 0 };
    return null;
  });
});

describe("StoreCatalog: зміна джерела", () => {
  it("скидає category та сортування follows (CurseForge не підтримує follows)", async () => {
    h.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "catalog_modpacks_page") return { hits: [hit(1)], total: 1 };
      if (cmd === "curseforge_categories") return [];
      return null;
    });
    const { container } = render(<StoreCatalog kind="mod" />);
    await userEvent.click(screen.getByRole("button", { name: "Збірки" }));
    await screen.findByText("Pack 1");

    const sortSelect = container.querySelector('option[value="follows"]')!.parentElement as HTMLSelectElement;
    await userEvent.selectOptions(sortSelect, "follows");
    await userEvent.click(screen.getByRole("button", { name: "Пригоди" }));
    await waitFor(() => {
      const last = pageCalls().slice(-1)[0] as Record<string, unknown>;
      expect(last).toMatchObject({ source: "modrinth", category: "adventure", sort: "follows" });
    });

    await userEvent.click(screen.getByRole("button", { name: "CurseForge" }));

    await waitFor(() => {
      const last = pageCalls().slice(-1)[0] as Record<string, unknown>;
      expect(last).toMatchObject({ source: "curseforge", category: "", sort: "downloads" });
    });
    expect(container.querySelector('option[value="follows"]')).toBeNull();
    expect(sortSelect.value).toBe("downloads");
  });
});

describe("StoreCatalog: «Завантажити ще»", () => {
  it("докидає наступну сторінку (36+) і дедуплікує за source+id", async () => {
    h.invoke.mockImplementation(async (cmd: string, args: { offset?: number }) => {
      if (cmd === "catalog_modpacks_page") {
        return args.offset === 0 ? { hits: range(0, 36), total: 80 } : { hits: range(30, 66), total: 80 };
      }
      return null;
    });
    await openModpacks();
    await screen.findByText("Pack 0");
    expect(screen.getAllByText(/^Pack \d+$/)).toHaveLength(36);

    await userEvent.click(screen.getByRole("button", { name: /Завантажити ще/ }));

    await waitFor(() => expect(screen.getAllByText(/^Pack \d+$/)).toHaveLength(66));
    expect(pageCalls().slice(-1)[0]).toMatchObject({ offset: 36, limit: 36 });
    expect(screen.getAllByText("Pack 35")).toHaveLength(1); // дублікат не з'явився
    expect(screen.getByText(/66 \/ 80/)).toBeInTheDocument();
  });
});

describe("StoreCatalog: modpack-progress", () => {
  const install = async () => {
    await openModpacks();
    await screen.findByText("Pack 1");
    const row = screen.getByText("Pack 1").closest("div.flex.items-center")!.parentElement!;
    await userEvent.click(within(row as HTMLElement).getByRole("button", { name: "Встановити" }));
    await waitFor(() => expect(h.handlers.has("modpack-progress")).toBe(true));
  };
  const emit = (percent: number) =>
    act(() => {
      h.handlers.get("modpack-progress")!({
        payload: { id: "m1", stage: "downloading", percent, current: 0, total: 0, unit: "bytes", message: "" },
      });
    });

  beforeEach(() => {
    h.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "catalog_modpacks_page") return { hits: [hit(1)], total: 1 };
      return null;
    });
  });

  it("показує прогрес 0→100% і прибирає його після успіху", async () => {
    let finish!: (v: unknown) => void;
    h.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "catalog_modpacks_page") return { hits: [hit(1)], total: 1 };
      if (cmd === "install_modpack") return new Promise((r) => (finish = r));
      if (cmd === "get_config") return CONFIG;
      return null;
    });
    await install();
    expect(screen.getAllByText("0%").length).toBeGreaterThan(0);

    emit(50);
    expect(await screen.findAllByText("50%")).not.toHaveLength(0);
    emit(100);
    expect(await screen.findAllByText("100%")).not.toHaveLength(0);

    await act(async () => {
      finish({ instance: { name: "Pack 1" }, installed: 3, failed: [] });
    });
    await waitFor(() => expect(screen.queryByText("100%")).toBeNull());
    expect(screen.getByRole("button", { name: "Встановити" })).toBeEnabled();
    expect(h.unlisten).toHaveBeenCalled();
  });

  it("скидає прогрес при помилці встановлення", async () => {
    let fail!: (e: unknown) => void;
    h.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "catalog_modpacks_page") return { hits: [hit(1)], total: 1 };
      if (cmd === "install_modpack") return new Promise((_, rej) => (fail = rej));
      return null;
    });
    await install();
    emit(40);
    expect(await screen.findAllByText("40%")).not.toHaveLength(0);

    await act(async () => {
      fail("install-failed");
    });

    expect(await screen.findByText("install-failed")).toBeInTheDocument();
    expect(screen.queryByText("40%")).toBeNull();
    expect(screen.getByRole("button", { name: "Встановити" })).toBeEnabled();
    expect(h.unlisten).toHaveBeenCalled();
  });
});

describe("StoreCatalog: пакетне завантаження між сторінками", () => {
  it("не губить моди, вибрані на попередній сторінці, і встановлює всю пачку", async () => {
    const inst = { id: "i1", name: "Test", mc_version: "1.21.1", loader: "fabric", loader_version: "", version_id: "" };
    useStore.setState({
      config: { active_instance: "i1", language: "uk", instances: [inst] } as never,
      servers: [],
    });

    const installedIds: string[] = [];
    h.invoke.mockImplementation(async (cmd: string, args: { offset?: number; projectId?: string }) => {
      if (cmd === "store_search") {
        if ((args.offset ?? 0) === 0) {
          return { hits: [hit(1), hit(2)], total: 40 };
        }
        return { hits: [hit(21), hit(22)], total: 40 };
      }
      if (cmd === "store_list_installed") return [];
      if (cmd === "store_install") {
        installedIds.push(String(args.projectId));
        return [`${args.projectId}.jar`];
      }
      return null;
    });

    render(<StoreCatalog kind="mod" />);
    await screen.findByText("Pack 1");

    // Вибираємо мод на сторінці 1
    const row1 = screen.getByText("Pack 1").closest("li")!;
    await userEvent.click(within(row1).getByRole("checkbox"));

    // Переходимо на сторінку 2
    await userEvent.click(screen.getByRole("button", { name: "Вперед" }));
    await screen.findByText("Pack 21");

    // Вибираємо ще один мод на сторінці 2
    const row21 = screen.getByText("Pack 21").closest("li")!;
    await userEvent.click(within(row21).getByRole("checkbox"));

    // Кнопка показує обидва вибрані моди
    expect(screen.getByText("Вибрано: 2")).toBeInTheDocument();

    // Натискаємо «Завантажити пачкою»
    await userEvent.click(screen.getByRole("button", { name: "Завантажити пачкою" }));

    await waitFor(() => {
      expect(installedIds.sort()).toEqual(["m1", "m21"]);
    });
    expect(await screen.findByText(/Встановлено 2\/2/)).toBeInTheDocument();
  });
});
