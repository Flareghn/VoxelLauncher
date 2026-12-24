import { beforeEach, describe, expect, it, vi } from "vitest";

type Handler = (e: { payload: unknown }) => void;

const h = vi.hoisted(() => ({
  handlers: new Map<string, (e: { payload: unknown }) => void>(),
  unlistens: new Map<string, () => void>(),
  invokeImpl: null as null | ((cmd: string, args?: Record<string, unknown>) => Promise<unknown>),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: Handler) => {
    h.handlers.set(name, cb);
    const un = vi.fn();
    h.unlistens.set(name, un);
    return un;
  }),
}));

vi.mock("@tauri-apps/api/core", () => ({
  // get_config падає → init() іде в гілку catch, яка викликає всі unlisten
  invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (h.invokeImpl) return h.invokeImpl(cmd, args);
    if (cmd === "get_config") throw new Error("boom");
    return null;
  }),
}));

describe("store: подія java-updated", () => {
  beforeEach(() => {
    h.handlers.clear();
    h.unlistens.clear();
    h.invokeImpl = null;
    vi.resetModules();
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  it("оновлює java та javaChecked, а unlisten викликається при завершенні init", async () => {
    const { useStore } = await import("./store");
    expect(useStore.getState().javaChecked).toBe(false);

    await useStore.getState().init();

    const java = [{ path: "C:\\java\\bin\\java.exe", version: "21.0.1", major: 21 }];
    h.handlers.get("java-updated")!({ payload: java });

    expect(useStore.getState().java).toEqual(java);
    expect(useStore.getState().javaChecked).toBe(true);
    expect(h.unlistens.get("java-updated")).toHaveBeenCalledTimes(1);
  });
});

describe("store: глобальна черга завантажень", () => {
  const makeHit = (id: string) => ({
    id,
    slug: id,
    title: `Mod ${id}`,
    description: "",
    icon_url: null,
    downloads: 100,
    author: "dev",
    source: "modrinth" as const,
  });

  const target = {
    mode: "instance" as const,
    instanceId: "inst-1",
    kind: "mod" as const,
    mc: "1.21.1",
    loader: "fabric",
  };

  beforeEach(() => {
    h.handlers.clear();
    h.unlistens.clear();
    h.invokeImpl = null;
    vi.resetModules();
  });

  it("додає всі N модів без втрат і обмежує конкурентність", async () => {
    let active = 0;
    let maxActive = 0;
    const seen: string[] = [];
    h.invokeImpl = async (cmd, args) => {
      if (cmd === "store_install") {
        active++;
        maxActive = Math.max(maxActive, active);
        seen.push(String(args?.projectId));
        await new Promise((r) => setTimeout(r, 15));
        active--;
        return [`${args?.projectId}.jar`];
      }
      return null;
    };

    const { useStore } = await import("./store");
    const items = ["a", "b", "c", "d", "e", "f"].map(makeHit);
    const summary = await useStore.getState().enqueueStoreDownloads(items, target, {
      concurrency: 3,
      maxRetries: 0,
    });

    expect(summary.total).toBe(6);
    expect(summary.ok).toBe(6);
    expect(summary.failed).toBe(0);
    expect(seen).toHaveLength(6);
    expect(maxActive).toBeLessThanOrEqual(3);
    expect(maxActive).toBeGreaterThanOrEqual(2);
    for (const id of ["a", "b", "c", "d", "e", "f"]) {
      expect(useStore.getState().downloads[id]?.status).toBe("done");
      expect(useStore.getState().downloads[id]?.percent).toBe(100);
    }
  });

  it("помилка одного елемента не ламає решту, а тимчасовий збій ретраїться", async () => {
    const attempts: Record<string, number> = {};
    h.invokeImpl = async (cmd, args) => {
      if (cmd === "store_install") {
        const id = String(args?.projectId);
        attempts[id] = (attempts[id] ?? 0) + 1;
        if (id === "bad") throw new Error("network reset");
        if (id === "flaky" && attempts[id] === 1) throw new Error("HTTP 502");
        return [`${id}.jar`];
      }
      return null;
    };

    const { useStore } = await import("./store");
    const summary = await useStore
      .getState()
      .enqueueStoreDownloads([makeHit("ok1"), makeHit("bad"), makeHit("flaky"), makeHit("ok2")], target, {
        maxRetries: 2,
        retryBaseMs: 1,
        concurrency: 2,
      });

    expect(summary.total).toBe(4);
    expect(summary.ok).toBe(3);
    expect(summary.failed).toBe(1);
    expect(summary.errors[0]?.id).toBe("bad");
    expect(attempts["bad"]).toBe(3);
    expect(attempts["flaky"]).toBe(2);
    expect(useStore.getState().downloads["bad"]?.status).toBe("error");
    expect(useStore.getState().downloads["flaky"]?.status).toBe("done");
    expect(useStore.getState().downloads["ok1"]?.status).toBe("done");
    expect(useStore.getState().downloads["ok2"]?.status).toBe("done");
  });

  it("оновлює % прогресу та не скидається при зміні вкладки", async () => {
    let finish!: (v: unknown) => void;
    h.invokeImpl = async (cmd) => {
      if (cmd === "store_install") return new Promise((r) => (finish = r));
      return null;
    };

    const { useStore } = await import("./store");
    const promise = useStore.getState().enqueueStoreDownloads([makeHit("sodium")], target, {
      maxRetries: 0,
    });

    await new Promise((r) => setTimeout(r, 10));
    h.handlers.get("download-progress")!({
      payload: {
        id: "sodium",
        name: "Mod sodium",
        type: "mod",
        status: "downloading",
        downloadedBytes: 512,
        totalBytes: 1024,
        percent: 50,
      },
    });

    expect(useStore.getState().downloads["sodium"]?.percent).toBe(50);

    // Перехід на іншу вкладку — прогрес і стан завантаження зберігаються
    useStore.getState().setView("skins");
    expect(useStore.getState().view).toBe("skins");
    expect(useStore.getState().downloads["sodium"]?.status).toBe("downloading");
    expect(useStore.getState().downloads["sodium"]?.percent).toBe(50);

    // Захист від переповнення > 100%
    h.handlers.get("download-progress")!({
      payload: {
        id: "sodium",
        name: "Mod sodium",
        type: "mod",
        status: "downloading",
        downloadedBytes: 2048,
        totalBytes: 1024,
        percent: 150,
      },
    });
    expect(useStore.getState().downloads["sodium"]?.percent).toBe(100);

    finish(["sodium.jar"]);
    await promise;
    expect(useStore.getState().downloads["sodium"]?.status).toBe("done");
    expect(useStore.getState().downloads["sodium"]?.percent).toBe(100);
  });

  it("скасовує активне та поставлене в чергу завантаження", async () => {
    const cancelledCalls: string[] = [];
    const started: string[] = [];
    let rejectFirst!: (err: unknown) => void;
    h.invokeImpl = async (cmd, args) => {
      if (cmd === "cancel_download") {
        cancelledCalls.push(String(args?.id));
        return true;
      }
      if (cmd === "store_install") {
        const id = String(args?.projectId);
        started.push(id);
        return new Promise((_res, rej) => {
          rejectFirst = rej;
        });
      }
      return null;
    };

    const { useStore } = await import("./store");
    const promise = useStore
      .getState()
      .enqueueStoreDownloads([makeHit("first"), makeHit("second")], target, {
        concurrency: 1,
        maxRetries: 2,
        retryBaseMs: 1,
      });

    await new Promise((r) => setTimeout(r, 10));
    expect(started).toEqual(["first"]);
    expect(useStore.getState().downloads["second"]?.status).toBe("queued");

    useStore.getState().cancelDownload("second");
    useStore.getState().cancelDownload("first");

    expect(cancelledCalls).toContain("second");
    expect(cancelledCalls).toContain("first");
    expect(useStore.getState().downloads["first"]?.status).toBe("cancelled");
    expect(useStore.getState().downloads["second"]?.status).toBe("cancelled");

    rejectFirst(new Error("DOWNLOAD_CANCELLED"));
    const summary = await promise;

    expect(started).toEqual(["first"]);
    expect(summary.ok).toBe(0);
    expect(summary.failed).toBe(0);
    expect(useStore.getState().downloads["first"]?.status).toBe("cancelled");
    expect(useStore.getState().downloads["second"]?.status).toBe("cancelled");
  });

  it("retryDownload перезапускає лише помилковий елемент без повторного запуску решти", async () => {
    const calls: string[] = [];
    let failBad = true;
    h.invokeImpl = async (cmd, args) => {
      if (cmd === "store_install") {
        const id = String(args?.projectId);
        calls.push(id);
        if (id === "bad" && failBad) throw new Error("HTTP 404");
        return [`${id}.jar`];
      }
      return null;
    };

    const { useStore } = await import("./store");
    await useStore
      .getState()
      .enqueueStoreDownloads([makeHit("ok"), makeHit("bad")], target, {
        concurrency: 2,
        maxRetries: 0,
      });

    expect(useStore.getState().downloads["ok"]?.status).toBe("done");
    expect(useStore.getState().downloads["bad"]?.status).toBe("error");

    calls.length = 0;
    failBad = false;
    useStore.getState().retryDownload("bad");
    await new Promise((r) => setTimeout(r, 30));

    expect(calls).toEqual(["bad"]);
    expect(useStore.getState().downloads["bad"]?.status).toBe("done");
    expect(useStore.getState().downloads["bad"]?.percent).toBe(100);
    expect(useStore.getState().downloads["ok"]?.status).toBe("done");
  });
});
