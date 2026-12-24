import { describe, expect, it } from "vitest";
import {
  adaptSlimPixelsForClassic,
  applyModelChange,
  applySkinChange,
  currentModel,
  currentSkin,
  defaultSkinUrl,
  ensureElytraPixelsInCape,
  fromSkinState,
  inferModelFromPixels,
  skinOnAccountSwitch,
  type SkinStorage,
} from "./skins";

const STORAGE: SkinStorage = {
  shared: "data:shared.png",
  per: {
    Steve: "data:steve.png",
    Alex: "data:alex.png",
  },
};

// ---------------------------------------------------------------- sync OFF: індивідуальні скіни

describe("currentSkin — sync OFF", () => {
  it("кожен акаунт бачить свій скін", () => {
    expect(currentSkin(false, "Steve", STORAGE)).toBe("data:steve.png");
    expect(currentSkin(false, "Alex", STORAGE)).toBe("data:alex.png");
  });

  it("акаунт без скіну → null", () => {
    expect(currentSkin(false, "Notch", STORAGE)).toBeNull();
  });
});

// ---------------------------------------------------------------- sync ON: спільний скін

describe("currentSkin — sync ON", () => {
  it("усі акаунти бачать спільний скін", () => {
    expect(currentSkin(true, "Steve", STORAGE)).toBe("data:shared.png");
    expect(currentSkin(true, "Alex", STORAGE)).toBe("data:shared.png");
    expect(currentSkin(true, "Notch", STORAGE)).toBe("data:shared.png");
  });
});

// ---------------------------------------------------------------- застосування скіну

describe("applySkinChange — зміна скіну", () => {
  it("sync ON: змінюється лише спільний скін, індивідуальні не чіпаються", () => {
    const next = applySkinChange(true, "Steve", STORAGE, "data:new.png");
    expect(next.shared).toBe("data:new.png");
    expect(next.per).toEqual(STORAGE.per); // прив'язки збережено
  });

  it("sync OFF: змінюється лише скін активного акаунта", () => {
    const next = applySkinChange(false, "Steve", STORAGE, "data:new.png");
    expect(next.shared).toBe("data:shared.png");
    expect(next.per["Steve"]).toBe("data:new.png");
    expect(next.per["Alex"]).toBe("data:alex.png"); // чужий скін не змінено
  });

  it("скидання (null) працює в обох режимах", () => {
    expect(applySkinChange(true, "Steve", STORAGE, null).shared).toBeNull();
    expect(applySkinChange(false, "Steve", STORAGE, null).per["Steve"]).toBeNull();
  });

  it("оригінальне сховище не мутується", () => {
    applySkinChange(false, "Steve", STORAGE, "data:mutant.png");
    expect(STORAGE.per["Steve"]).toBe("data:steve.png");
  });
});

// ---------------------------------------------------------------- перемикання акаунта

describe("skinOnAccountSwitch — перемикання активного акаунта", () => {
  it("sync OFF: скін змінюється на прив'язаний до нового акаунта", () => {
    const r = skinOnAccountSwitch(false, "Alex", STORAGE);
    expect(r.skin).toBe("data:alex.png");
    expect(r.changed).toBe(true);
  });

  it("sync ON: скін не змінюється (спільний для всіх)", () => {
    const r = skinOnAccountSwitch(true, "Alex", STORAGE);
    expect(r.skin).toBe("data:shared.png");
    expect(r.changed).toBe(false);
  });
});

// ---------------------------------------------------------------- модель Classic/Slim

describe("currentModel / applyModelChange — моделі скіну", () => {
  it("sync OFF: модель береться з акаунта, за замовчуванням default", () => {
    expect(currentModel(false, "Steve", { Steve: "slim" })).toBe("slim");
    expect(currentModel(false, "Alex", { Steve: "slim" })).toBe("default");
    expect(currentModel(false, "Steve", { Steve: "garbage" })).toBe("default");
  });

  it("sync ON: модель береться зі спільного ключа __shared", () => {
    expect(currentModel(true, "Steve", { __shared: "slim", Steve: "default" })).toBe("slim");
    // без __shared — фолбек на модель акаунта
    expect(currentModel(true, "Steve", { Steve: "slim" })).toBe("slim");
  });

  it("sync OFF: зміна моделі стосується лише активного акаунта", () => {
    const next = applyModelChange(false, ["Steve", "Alex"], "Steve", { Alex: "slim" }, "slim");
    expect(next["Steve"]).toBe("slim");
    expect(next["Alex"]).toBe("slim"); // не змінено
  });

  it("sync ON: зміна моделі застосовується до всіх акаунтів + __shared", () => {
    const next = applyModelChange(true, ["Steve", "Alex"], "Steve", { Alex: "slim" }, "default");
    expect(next["Steve"]).toBe("default");
    expect(next["Alex"]).toBe("default"); // перезаписано спільним значенням
    expect(next["__shared"]).toBe("default");
  });
});

// ---------------------------------------------------------------- парсинг стану бекенду

describe("fromSkinState — початковий стан з бекенду", () => {
  it("розкладає відповідь на сховище та поточний скін", () => {
    const r = fromSkinState(
      {
        sync: false,
        shared_skin: "data:shared.png",
        account_skins: { Steve: "data:steve.png" },
      },
      "Steve",
    );
    expect(r.sync).toBe(false);
    expect(r.storage.shared).toBe("data:shared.png");
    expect(r.storage.per["Steve"]).toBe("data:steve.png");
    expect(r.skin).toBe("data:steve.png");
  });

  it("sync ON: поточний скін — спільний", () => {
    const r = fromSkinState(
      {
        sync: true,
        shared_skin: "data:shared.png",
        account_skins: {},
      },
      "Alex",
    );
    expect(r.skin).toBe("data:shared.png");
  });
});

// ---------------------------------------------------------------- дефолтні скіни Steve / Alex

describe("defaultSkinUrl — Classic / Slim", () => {
  it("повертає різні непорожні PNG URL для Steve і Alex", () => {
    const steve = defaultSkinUrl("default");
    const alex = defaultSkinUrl("slim");
    expect(steve.length).toBeGreaterThan(0);
    expect(alex.length).toBeGreaterThan(0);
    expect(steve).not.toBe(alex);
  });
});

describe("inferModelFromPixels — автовизначення Classic / Slim", () => {
  it("визначає default для непрозорого 64×64 скіна з кольоровими 4px-руками", () => {
    const data = new Uint8ClampedArray(64 * 64 * 4);
    for (let i = 0; i < data.length; i += 4) {
      data[i] = 120;
      data[i + 1] = 80;
      data[i + 2] = 60;
      data[i + 3] = 255;
    }
    expect(inferModelFromPixels(64, 64, data)).toBe("default");
  });

  it("визначає slim, коли права 4-та колонка руки (54..55, 20..31) прозора", () => {
    const data = new Uint8ClampedArray(64 * 64 * 4);
    for (let i = 0; i < data.length; i += 4) {
      data[i] = 120;
      data[i + 1] = 80;
      data[i + 2] = 60;
      data[i + 3] = 255;
    }
    for (let x = 54; x < 56; x++) {
      for (let y = 20; y < 32; y++) {
        data[(x + y * 64) * 4 + 3] = 0;
      }
    }
    expect(inferModelFromPixels(64, 64, data)).toBe("slim");
  });

  it("повертає default для 64×32 legacy та порожнього/невалідного буфера", () => {
    const legacy = new Uint8ClampedArray(64 * 32 * 4).fill(255);
    expect(inferModelFromPixels(64, 32, legacy)).toBe("default");
    expect(inferModelFromPixels(0, 0, new Uint8ClampedArray(0))).toBe("default");
    expect(inferModelFromPixels(32, 32, new Uint8ClampedArray(32 * 32 * 4))).toBe("default");
  });

  it("визначає slim для суцільно чорних або білих slim-колонок", () => {
    const fill = (v: number) => {
      const data = new Uint8ClampedArray(64 * 64 * 4);
      for (let i = 0; i < data.length; i += 4) {
        data[i] = 100;
        data[i + 1] = 120;
        data[i + 2] = 140;
        data[i + 3] = 255;
      }
      const paint = (x0: number, y0: number, w: number, h: number) => {
        for (let x = x0; x < x0 + w; x++) {
          for (let y = y0; y < y0 + h; y++) {
            const o = (x + y * 64) * 4;
            data[o] = v;
            data[o + 1] = v;
            data[o + 2] = v;
            data[o + 3] = 255;
          }
        }
      };
      paint(50, 16, 2, 4);
      paint(54, 20, 2, 12);
      paint(42, 48, 2, 4);
      paint(46, 52, 2, 12);
      return data;
    };
    expect(inferModelFromPixels(64, 64, fill(0))).toBe("slim");
    expect(inferModelFromPixels(64, 64, fill(255))).toBe("slim");
  });
});

describe("adaptSlimPixelsForClassic — неруйнівна адаптація рук", () => {
  it("не змінює вже Classic-скін і не чіпає зовнішній шар (overlay)", () => {
    const classic = new Uint8ClampedArray(64 * 64 * 4);
    for (let i = 0; i < classic.length; i += 4) {
      classic[i] = 10;
      classic[i + 1] = 20;
      classic[i + 2] = 30;
      classic[i + 3] = 255;
    }
    // Прозорий зовнішній шар (hat/sleeves) лишається прозорим
    const hatOff = (40 + 8 * 64) * 4;
    classic[hatOff + 3] = 0;
    const sleeveOff = (44 + 36 * 64) * 4;
    classic[sleeveOff + 3] = 0;

    const out = adaptSlimPixelsForClassic(64, 64, classic);
    expect(Array.from(out)).toEqual(Array.from(classic));
    expect(out[hatOff + 3]).toBe(0);
    expect(out[sleeveOff + 3]).toBe(0);
  });

  it("заповнює порожні 4-ті колонки обох slim-рук сусідньою 3-ю колонкою без мутації оригіналу", () => {
    const src = new Uint8ClampedArray(64 * 64 * 4);
    for (let i = 0; i < src.length; i += 4) {
      src[i] = 10;
      src[i + 1] = 20;
      src[i + 2] = 30;
      src[i + 3] = 255;
    }
    // Порожні slim-області обох рук (як у реальних slim-скінах)
    const clear = (x0: number, y0: number, w: number, h: number) => {
      for (let x = x0; x < x0 + w; x++) {
        for (let y = y0; y < y0 + h; y++) {
          const o = (x + y * 64) * 4;
          src[o] = 0;
          src[o + 1] = 0;
          src[o + 2] = 0;
          src[o + 3] = 0;
        }
      }
    };
    clear(50, 16, 2, 4);
    clear(54, 20, 2, 12);
    clear(42, 48, 2, 4);
    clear(46, 52, 2, 12);
    // Зовнішній шар рукава (x=45, y=36) має лишитися прозорим!
    const outerSleeve = (45 + 36 * 64) * 4;
    src[outerSleeve + 3] = 0;

    // Позначимо 3-ю колонку правої руки (x=53, y=20..31) і лівої (x=45, y=52..63) яскравим кольором
    for (let y = 20; y < 32; y++) {
      const o = (53 + y * 64) * 4;
      src[o] = 200;
      src[o + 1] = 100;
      src[o + 2] = 50;
      src[o + 3] = 255;
    }
    for (let y = 52; y < 64; y++) {
      const o = (45 + y * 64) * 4;
      src[o] = 50;
      src[o + 1] = 150;
      src[o + 2] = 220;
      src[o + 3] = 255;
    }

    const out = adaptSlimPixelsForClassic(64, 64, src);

    // Оригінал НЕ мутував (alpha лишається 0)
    expect(src[(54 + 20 * 64) * 4 + 3]).toBe(0);
    expect(src[(46 + 52 * 64) * 4 + 3]).toBe(0);
    // Зовнішній шар рукава не зачеплений
    expect(out[outerSleeve + 3]).toBe(0);

    // Адаптована копія заповнила 4-ті колонки обох рук кольорами 3-ї колонки
    const raOff = (55 + 20 * 64) * 4;
    expect([out[raOff], out[raOff + 1], out[raOff + 2], out[raOff + 3]]).toEqual([200, 100, 50, 255]);
    const laOff = (47 + 52 * 64) * 4;
    expect([out[laOff], out[laOff + 1], out[laOff + 2], out[laOff + 3]]).toEqual([50, 150, 220, 255]);
  });
});

describe("ensureElytraPixelsInCape — реальний силует (альфа-маска) елітр", () => {
  it("копіює кольори плаща всередину маски крила й залишає прозорість поза силуетом і на торцях", () => {
    const src = new Uint8ClampedArray(64 * 32 * 4);
    // Заповнюємо лише плащ (1..11, 1..17) синім кольором
    for (let y = 1; y < 17; y++) {
      for (let x = 1; x < 11; x++) {
        const o = (x + y * 64) * 4;
        src[o] = 38;
        src[o + 1] = 52;
        src[o + 2] = 165;
        src[o + 3] = 255;
      }
    }
    const snapshot = new Uint8ClampedArray(src);
    const out = ensureElytraPixelsInCape(64, 32, src);
    // Оригінал не мутований повністю
    expect(Array.from(src)).toEqual(Array.from(snapshot));
    // Всередині маски крила (shoulder inner pixel: x=33, y=2) — колір плаща
    const inner = (33 + 2 * 64) * 4;
    expect([out[inner], out[inner + 1], out[inner + 2], out[inner + 3]]).toEqual([38, 52, 165, 255]);
    // Поза маскою крила (верхній зовнішній кут x=24, y=2 та нижній кут x=24, y=21) — повна прозорість
    expect(out[(24 + 2 * 64) * 4 + 3]).toBe(0);
    expect(out[(24 + 21 * 64) * 4 + 3]).toBe(0);
    // Бічна/верхня грань (x=22, y=5 та x=26, y=0) — повна прозорість (без товстих блоків)
    expect(out[(22 + 5 * 64) * 4 + 3]).toBe(0);
    expect(out[(26 + 0 * 64) * 4 + 3]).toBe(0);
  });

  it("порожній плащ повертається без змін", () => {
    const empty = new Uint8ClampedArray(64 * 32 * 4);
    const out = ensureElytraPixelsInCape(64, 32, empty);
    expect(Array.from(out)).toEqual(Array.from(empty));
  });

  it("не перезаписує власну текстуру елітр, якщо зона вже заповнена", () => {
    const src = new Uint8ClampedArray(64 * 32 * 4);
    const wing = (26 + 5 * 64) * 4;
    src[wing] = 250;
    src[wing + 1] = 10;
    src[wing + 2] = 20;
    src[wing + 3] = 255;
    const out = ensureElytraPixelsInCape(64, 32, src);
    expect([out[wing], out[wing + 1], out[wing + 2], out[wing + 3]]).toEqual([250, 10, 20, 255]);
  });
});
