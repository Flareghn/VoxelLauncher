import { describe, expect, it } from "vitest";
import {
  applyModelChange,
  applySkinChange,
  currentModel,
  currentSkin,
  fromSkinState,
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
