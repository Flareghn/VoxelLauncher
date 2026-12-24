import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";

type Handler = (e: { payload: unknown }) => void;

const h = vi.hoisted(() => ({
  handlers: new Map<string, Handler>(),
  invokeImpl: null as null | ((cmd: string, args?: Record<string, unknown>) => Promise<unknown>),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, cb: Handler) => {
    h.handlers.set(name, cb);
    return vi.fn();
  }),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    if (h.invokeImpl) return h.invokeImpl(cmd, args);
    return null;
  }),
}));

const makeHit = (id: string, title: string) => ({
  id,
  slug: id,
  title,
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

describe("DownloadTray: скасування та повтор", () => {
  beforeEach(() => {
    h.handlers.clear();
    h.invokeImpl = null;
    vi.resetModules();
  });

  it("клік «Скасувати» викликає cancel_download і показує «скасовано» + «Повторити»", async () => {
    const cancelCalls: string[] = [];
    let rejectInstall!: (err: unknown) => void;
    h.invokeImpl = async (cmd, args) => {
      if (cmd === "cancel_download") {
        cancelCalls.push(String(args?.id));
        return true;
      }
      if (cmd === "store_install") {
        return new Promise((_res, rej) => {
          rejectInstall = rej;
        });
      }
      return null;
    };

    const { useStore } = await import("../store");
    const { DownloadTray } = await import("./DownloadTray");

    const promise = useStore
      .getState()
      .enqueueStoreDownloads([makeHit("sodium", "Sodium")], target, { maxRetries: 0 });

    render(<DownloadTray />);

    const cancelBtn = await screen.findByRole("button", { name: /Скасувати Sodium/i });
    fireEvent.click(cancelBtn);

    expect(cancelCalls).toEqual(["sodium"]);
    expect(await screen.findByText("скасовано")).toBeTruthy();
    expect(screen.getByRole("button", { name: /Повторити Sodium/i })).toBeTruthy();

    rejectInstall(new Error("DOWNLOAD_CANCELLED"));
    await promise;

    expect(useStore.getState().downloads["sodium"]?.status).toBe("cancelled");
  });

  it("клік «Повторити» на помилковому елементі перезапускає лише його до 100%", async () => {
    const installCalls: string[] = [];
    let failBad = true;
    h.invokeImpl = async (cmd, args) => {
      if (cmd === "store_install") {
        const id = String(args?.projectId);
        installCalls.push(id);
        if (id === "bad-mod" && failBad) throw new Error("HTTP 404");
        return [`${id}.jar`];
      }
      return null;
    };

    const { useStore } = await import("../store");
    const { DownloadTray } = await import("./DownloadTray");

    await useStore
      .getState()
      .enqueueStoreDownloads(
        [makeHit("ok-mod", "OK Mod"), makeHit("bad-mod", "Bad Mod")],
        target,
        { maxRetries: 0, concurrency: 2 },
      );

    render(<DownloadTray />);

    expect(screen.getByText("Bad Mod")).toBeTruthy();
    const retryBtn = screen.getByRole("button", { name: /Повторити Bad Mod/i });

    installCalls.length = 0;
    failBad = false;
    fireEvent.click(retryBtn);

    await waitFor(() => {
      expect(useStore.getState().downloads["bad-mod"]?.status).toBe("done");
    });

    expect(installCalls).toEqual(["bad-mod"]);
    expect(useStore.getState().downloads["bad-mod"]?.percent).toBe(100);
    expect(screen.getAllByText("100%").length).toBeGreaterThanOrEqual(2);
  });
});
