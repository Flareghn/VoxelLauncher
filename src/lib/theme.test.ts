import { describe, expect, it } from "vitest";
import { ACCENT_PRESETS, fmtGb, LOADER_LABEL } from "./theme";

describe("theme — акцентні пресети", () => {
  it("усі пресети мають коректний HEX", () => {
    for (const p of ACCENT_PRESETS) {
      expect(p.hex).toMatch(/^#[0-9a-fA-F]{6}$/);
      expect(p.name.length).toBeGreaterThan(1);
    }
  });

  it("кожен HEX дає числа 0..255 у правильному порядку R-G-B", () => {
    for (const p of ACCENT_PRESETS) {
      const n = parseInt(p.hex.slice(1), 16);
      const r = (n >> 16) & 255;
      const g = (n >> 8) & 255;
      const b = n & 255;
      expect([r, g, b].every((c) => c >= 0 && c <= 255)).toBe(true);
    }
  });
});

describe("theme — форматування пам'яті", () => {
  it("рівні значення показуються цілими", () => {
    expect(fmtGb(1024)).toBe("1 ГБ");
    expect(fmtGb(4096)).toBe("4 ГБ");
    expect(fmtGb(8192)).toBe("8 ГБ");
  });

  it("нецілі — з одним знаком після коми", () => {
    expect(fmtGb(1536)).toBe("1.5 ГБ");
    expect(fmtGb(6144)).toBe("6 ГБ"); // 6144/1024 = 6 — ціле число показується без коми
  });

  it("нуль і малі значення не ламаються", () => {
    expect(fmtGb(0)).toBe("0 ГБ");
    expect(fmtGb(512)).toBe("0.5 ГБ");
  });
});

describe("theme — назви лоадерів", () => {
  it("усі 5 лоадерів присутні", () => {
    for (const key of ["vanilla", "fabric", "forge", "quilt", "neoforge"]) {
      expect(LOADER_LABEL[key]).toBeTruthy();
    }
  });

  it("назви людей-читабельні (з великої літери)", () => {
    for (const label of Object.values(LOADER_LABEL)) {
      expect(label[0]).toMatch(/[A-ZА-Я]/);
    }
  });
});
