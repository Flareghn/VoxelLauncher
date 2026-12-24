import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  invoke: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: h.invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => vi.fn()) }));

import { useStore } from "../store";
import { SavesManagerView } from "./SavesManagerView";

const BACKUP_DIR = "C:\\Users\\me\\.voxel\\instances\\inst1\\backups";

function setup(openImpl: () => Promise<unknown>) {
  h.invoke.mockImplementation(async (cmd: string) => {
    switch (cmd) {
      case "list_worlds":
      case "list_world_backups":
        return [];
      case "world_backups_dir":
        return BACKUP_DIR;
      case "open_world_backups_folder":
        return openImpl();
      default:
        return null;
    }
  });
  useStore.setState({ config: { active_instance: "inst1", language: "uk", instances: [] } as never });
  return render(<SavesManagerView />);
}

describe("SavesManagerView: теку бекапів", () => {
  beforeEach(() => {
    h.invoke.mockReset();
  });

  it("показує шлях до теки бекапів", async () => {
    setup(async () => undefined);
    expect(await screen.findByText(BACKUP_DIR)).toBeInTheDocument();
  });

  it("викликає openWorldBackupsFolder з id інстанції", async () => {
    setup(async () => undefined);
    await screen.findByText(BACKUP_DIR);
    await userEvent.click(screen.getByRole("button", { name: "Відкрити теку" }));
    await waitFor(() =>
      expect(h.invoke).toHaveBeenCalledWith("open_world_backups_folder", { instanceId: "inst1" }),
    );
  });

  it("показує помилку і скидає openingFolder", async () => {
    let reject!: (e: unknown) => void;
    setup(() => new Promise((_, rej) => (reject = rej)));
    await screen.findByText(BACKUP_DIR);

    const btn = screen.getByRole("button", { name: "Відкрити теку" });
    await userEvent.click(btn);
    expect(btn).toBeDisabled(); // openingFolder = true

    reject("boom-open-failed");
    expect(await screen.findByText("boom-open-failed")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Відкрити теку" })).toBeEnabled());
  });
});
