import { describe, expect, it } from "vitest";
import {
  DEFAULT_PAGE_SIZE,
  PAGE_SIZES,
  SORT_OPTIONS,
  SERVER_CORES,
  categoriesFor,
  curseforgeSortField,
  detectModpackLoader,
  modrinthIndex,
  pageList,
  pageToOffset,
  pickCompatibleVersion,
  totalPages,
} from "./store-catalog";

// ---------------------------------------------------------------- сортування

describe("modrinthIndex — мапінг сортування на параметр index Modrinth", () => {
  it("relevance при активному запиті залишається relevance", () => {
    expect(modrinthIndex("relevance", true)).toBe("relevance");
  });

  it("relevance без запиту безглуздий → сортуємо за завантаженнями", () => {
    expect(modrinthIndex("relevance", false)).toBe("downloads");
  });

  it("решта режимів проходять як є", () => {
    expect(modrinthIndex("downloads", true)).toBe("downloads");
    expect(modrinthIndex("downloads", false)).toBe("downloads");
    expect(modrinthIndex("newest", false)).toBe("newest");
    expect(modrinthIndex("updated", false)).toBe("updated");
  });
});

describe("curseforgeSortField — числовий sortField CurseForge", () => {
  it("relevance → Popularity (2) як фолбек", () => {
    expect(curseforgeSortField("relevance")).toBe(2);
  });

  it("downloads → TotalDownloads (6)", () => {
    expect(curseforgeSortField("downloads")).toBe(6);
  });

  it("newest → ReleasedDate (11)", () => {
    expect(curseforgeSortField("newest")).toBe(11);
  });

  it("updated → LastUpdated (3)", () => {
    expect(curseforgeSortField("updated")).toBe(3);
  });
});

describe("SORT_OPTIONS — панель «Сортувати за»", () => {
  it("містить усі чотири режими з українськими підписами", () => {
    expect(SORT_OPTIONS.map((o) => o.id)).toEqual(["relevance", "downloads", "newest", "updated"]);
    expect(SORT_OPTIONS.map((o) => o.label)).toEqual([
      "Релевантність",
      "Завантаження",
      "Дата публікації",
      "Дата оновлення",
    ]);
  });
});

// ---------------------------------------------------------------- пагінація

describe("pageToOffset — offset (Modrinth) / index (CurseForge)", () => {
  it("сторінка 1 завжди починається з 0", () => {
    expect(pageToOffset(1, 10)).toBe(0);
    expect(pageToOffset(1, 20)).toBe(0);
    expect(pageToOffset(1, 50)).toBe(0);
  });

  it("offset = (page - 1) * pageSize", () => {
    expect(pageToOffset(2, 10)).toBe(10);
    expect(pageToOffset(3, 20)).toBe(40);
    expect(pageToOffset(5, 50)).toBe(200);
    expect(pageToOffset(100, 20)).toBe(1980);
  });

  it("захист від некоректних вхідних даних", () => {
    expect(pageToOffset(0, 20)).toBe(0);
    expect(pageToOffset(-3, 20)).toBe(0);
    // нульовий розмір сторінки неможливий → clamp до 1
    expect(pageToOffset(2, 0)).toBe(1);
  });
});

describe("totalPages — кількість сторінок", () => {
  it("ceil(total / pageSize)", () => {
    expect(totalPages(0, 20)).toBe(1); // порожній результат — все одно 1 сторінка
    expect(totalPages(1, 20)).toBe(1);
    expect(totalPages(20, 20)).toBe(1);
    expect(totalPages(21, 20)).toBe(2);
    expect(totalPages(79485, 20)).toBe(3975);
  });

  it("нульовий розмір сторінки clamp-иться до 1", () => {
    expect(totalPages(100, 0)).toBe(100);
    expect(totalPages(-5, 20)).toBe(1);
  });
});

describe("pageList — список сторінок у стилі Modrinth", () => {
  it("мала кількість сторінок — усі поспіль", () => {
    expect(pageList(1, 5)).toEqual([1, 2, 3, 4, 5]);
    expect(pageList(3, 7)).toEqual([1, 2, 3, 4, 5, 6, 7]);
  });

  it("велика кількість: активна, сусідні, «...», остання", () => {
    expect(pageList(1, 3972)).toEqual([1, 2, "...", 3971, 3972]);
    expect(pageList(2, 3972)).toEqual([1, 2, 3, "...", 3971, 3972]);
    expect(pageList(50, 3972)).toEqual([1, 2, "...", 49, 50, 51, "...", 3971, 3972]);
    expect(pageList(3972, 3972)).toEqual([1, 2, "...", 3971, 3972]);
  });

  it("поточна сторінка завжди присутня у списку", () => {
    for (const p of [1, 25, 100, 3972]) {
      expect(pageList(p, 3972)).toContain(p);
    }
  });
});

// ---------------------------------------------------------------- розміри сторінки та категорії

describe("PAGE_SIZES — селектор «Перегляд»", () => {
  it("10 / 20 / 50 за замовчуванням 20", () => {
    expect([...PAGE_SIZES]).toEqual([10, 20, 50]);
    expect(DEFAULT_PAGE_SIZE).toBe(20);
  });
});

describe("categoriesFor — категорії за типом контенту", () => {
  it("ресурспаки мають CurseForge id з classId=12, перевірені через API", () => {
    const cats = categoriesFor("resourcepack");
    expect(cats[0]).toMatchObject({ id: "all", curseforge: 0, modrinth: null });
    const realistic = cats.find((c) => c.id === "realistic");
    expect(realistic?.curseforge).toBe(400); // Photo Realistic
    const simplistic = cats.find((c) => c.id === "simplistic");
    expect(simplistic?.curseforge).toBe(403); // Traditional
    const themed = cats.find((c) => c.id === "themed");
    expect(themed?.curseforge).toBe(401); // Modern
  });

  it("шейдери мають лише Modrinth-категорії", () => {
    const cats = categoriesFor("shader");
    expect(cats[0]?.id).toBe("all");
    expect(cats.find((c) => c.id === "fantasy")?.modrinth).toBe("fantasy");
    expect(cats.find((c) => c.id === "potato")?.modrinth).toBe("potato");
    // CF-шейдери недоступні (403) — усі невалідні id = 0
    expect(cats.every((c) => c.curseforge === 0 || c.id === "all")).toBe(true);
  });

  it("моди використовують окремий список MOD_CATEGORIES", () => {
    expect(categoriesFor("mod")).toEqual([]);
  });
});

describe("SERVER_CORES — ядра локальних серверів", () => {
  it("усі 5 ядер, Paper/Purpur використовують plugins/", () => {
    expect(SERVER_CORES.map((c) => c.id)).toEqual(["vanilla", "paper", "purpur", "fabric", "forge"]);
    expect(SERVER_CORES.find((c) => c.id === "paper")?.files).toBe("plugins");
    expect(SERVER_CORES.find((c) => c.id === "purpur")?.files).toBe("plugins");
    expect(SERVER_CORES.find((c) => c.id === "fabric")?.files).toBe("mods");
  });
});

describe("pickCompatibleVersion — фільтрація версій у модалці деталей", () => {
  const versions = [
    { id: "v-latest-neo", game_versions: ["1.21.4"], loaders: ["neoforge"] },
    { id: "v-1201-forge", game_versions: ["1.20.1"], loaders: ["forge"] },
    { id: "v-1201-fabric", game_versions: ["1.20.1"], loaders: ["fabric"] },
  ];

  it("підбирає точну версію за MC-версією і лоадером інстанції", () => {
    const res = pickCompatibleVersion(versions, "1.20.1", "fabric", "mod");
    expect(res.exactMatch).toBe(true);
    expect(res.version?.id).toBe("v-1201-fabric");
  });

  it("для ресурспаків і шейдерів ігнорує лоадер", () => {
    const res = pickCompatibleVersion(versions, "1.20.1", "fabric", "shader");
    expect(res.exactMatch).toBe(true);
    expect(res.version?.id).toBe("v-1201-forge");
  });

  it("позначає exactMatch=false, якщо точного збігу немає", () => {
    const res = pickCompatibleVersion(versions, "1.18.2", "quilt", "mod");
    expect(res.exactMatch).toBe(false);
    expect(res.version?.id).toBe("v-latest-neo");
  });
});

describe("detectModpackLoader — динамічне визначення лоадера модпака", () => {
  it("визначає forge/neoforge з категорій, а не хардкодить fabric", () => {
    expect(detectModpackLoader({ categories: ["adventure", "forge"], title: "RLCraft" })).toBe("forge");
    expect(detectModpackLoader({ categories: ["neoforge"], title: "ATM10" })).toBe("neoforge");
    expect(detectModpackLoader({ categories: [], title: "Simply Optimized" }, "quilt")).toBe("quilt");
  });
});
