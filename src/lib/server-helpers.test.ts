import { describe, expect, it } from "vitest";
import {
  PROP_FIELDS,
  STATUS_LABEL,
  fmtRam,
  fmtStats,
  mapToProps,
  propsToMap,
  statusFromLogLine,
  xmxArg,
} from "./server-helpers";

// ---------------------------------------------------------------- статус з логу

describe("statusFromLogLine — визначення «онлайн» з логу сервера", () => {
  it("рядок «Done (…)!» усіх ядер → online", () => {
    expect(statusFromLogLine('[12:00:01] [Server thread/INFO]: Done (3.542s)! For help, type "help"')).toBe("online");
    expect(statusFromLogLine("Done (12.345s)!")).toBe("online");
  });

  it("інші рядки логу не змінюють статус", () => {
    expect(statusFromLogLine("[INFO] Starting minecraft server version 1.21.1")).toBeNull();
    expect(statusFromLogLine("Preparing spawn area: 45%")).toBeNull();
    expect(statusFromLogLine("")).toBeNull();
    expect(statusFromLogLine("Stopping server")).toBeNull();
  });
});

describe("STATUS_LABEL — людиночитаємі статуси", () => {
  it("офлайн / запускається / онлайн", () => {
    expect(STATUS_LABEL.offline.text).toBe("Офлайн");
    expect(STATUS_LABEL.starting.text).toBe("Запускається…");
    expect(STATUS_LABEL.online.text).toBe("Онлайн");
    // індикатори різних кольорів
    expect(STATUS_LABEL.online.dot).not.toBe(STATUS_LABEL.offline.dot);
  });
});

// ---------------------------------------------------------------- RAM

describe("xmxArg — аргумент пам'яті Java", () => {
  it("RAM у МБ перетворюється на -Xmx", () => {
    expect(xmxArg(2048)).toBe("-Xmx2048M");
    expect(xmxArg(4096)).toBe("-Xmx4096M");
    expect(xmxArg(8192)).toBe("-Xmx8192M");
  });

  it("мінімум 512 МБ", () => {
    expect(xmxArg(100)).toBe("-Xmx512M");
    expect(xmxArg(0)).toBe("-Xmx512M");
  });
});

describe("fmtRam / fmtStats — форматування для UI", () => {
  it("МБ → ГБ", () => {
    expect(fmtRam(1024)).toBe("1 ГБ");
    expect(fmtRam(4096)).toBe("4 ГБ");
    expect(fmtRam(8192)).toBe("8 ГБ");
  });

  it("статистика процесу: RAM + CPU", () => {
    expect(fmtStats(3072, 12.4)).toBe("3.0 ГБ RAM · 12% CPU");
  });
});

// ---------------------------------------------------------------- server.properties

describe("propsToMap / mapToProps — форма редактора server.properties", () => {
  it("пари key=value → об'єкт і назад", () => {
    const pairs: [string, string][] = [
      ["motd", "Привіт"],
      ["online-mode", "false"],
      ["server-port", "25565"],
    ];
    const map = propsToMap(pairs);
    expect(map).toEqual({ motd: "Привіт", "online-mode": "false", "server-port": "25565" });
    expect(mapToProps(map)).toEqual(pairs);
  });

  it("порожні вхідні дані не ламають форму", () => {
    expect(propsToMap([])).toEqual({});
    expect(mapToProps({})).toEqual([]);
  });
});

describe("PROP_FIELDS — поля візуального редактора", () => {
  it("містить ключові налаштування піратського сервера", () => {
    const keys = PROP_FIELDS.map((f) => f.key);
    expect(keys).toContain("motd");
    expect(keys).toContain("online-mode");
    expect(keys).toContain("gamemode");
    expect(keys).toContain("difficulty");
    expect(keys).toContain("max-players");
    expect(keys).toContain("server-port");
    expect(keys).toContain("white-list");
  });

  it("select-поля мають варіанти, toggle-поля — ні", () => {
    for (const f of PROP_FIELDS) {
      if (f.type === "select") {
        expect((f.options ?? []).length).toBeGreaterThan(0);
      } else {
        expect(f.options).toBeUndefined();
      }
    }
  });
});
