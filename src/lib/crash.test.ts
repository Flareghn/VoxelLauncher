import { describe, expect, it } from "vitest";
import { analyze, GENERIC } from "./crash";

describe("crash.analyze — аналіз журналів збоїв", () => {
  it("OOM-збій розпізнається", () => {
    const log = "java.lang.OutOfMemoryError: Java heap space";
    const f = analyze(log);
    expect(f.map((x) => x.id)).toContain("oom");
  });

  it("конфлікт модулів JPMS розпізнається (в усіх варіантах тексту)", () => {
    for (const log of [
      "java.lang.module.ResolutionException: Module fabric contains package",
      "Module minecraft contains package net.minecraft, module fabric already contains package net.minecraft",
      "Package net.minecraft.client is read from both client.jar and fabric.jar",
      "Module forge reads package net.minecraft.client from both client.jar and forge.jar",
    ]) {
      expect(analyze(log).map((x) => x.id)).toContain("jpms");
    }
  });

  it("OpenGL/драйвер розпізнається", () => {
    const log = "GLFW error 65542: The driver does not appear to support OpenGL";
    expect(analyze(log).map((x) => x.id)).toContain("gl");
  });

  it("стара Java розпізнається", () => {
    const log = "UnsupportedClassVersionError: class file version 65.0";
    expect(analyze(log).map((x) => x.id)).toContain("java-version");
  });

  it("погані аргументи JVM розпізнаються", () => {
    for (const log of [
      "Unrecognized VM option 'UseZGC'",
      "Invalid maximum heap size: -Xmx9999G",
    ]) {
      expect(analyze(log).map((x) => x.id)).toContain("jvm-option");
    }
  });

  it("несумісні моди / залежності розпізнаються", () => {
    const log = "Missing or unsupported mandatory dependencies: mod requires [minecraft@1.21]";
    expect(analyze(log).map((x) => x.id)).toContain("mod-deps");
  });

  it("Mixin-конфлікт розпізнається", () => {
    const log = "org.spongepowered.asm.mixin.transformer.MixinApplyError: Mixin apply failed";
    expect(analyze(log).map((x) => x.id)).toContain("mixin");
  });

  it("відсутній клас розпізнається", () => {
    const log = "java.lang.NoClassDefFoundError: net/minecraft/client/main/Main";
    expect(analyze(log).map((x) => x.id)).toContain("missing-class");
  });

  it("аварія JVM (hs_err) розпізнається", () => {
    const log = "EXCEPTION_ACCESS_VIOLATION (0xc0000005) at pc=0x... ig11icd64.dll";
    expect(analyze(log).map((x) => x.id)).toContain("jvm-crash");
  });

  it("невідомий журнал — порожній список (UI покаже GENERIC)", () => {
    expect(analyze("інший довільний текст без знайомих патернів")).toEqual([]);
  });

  it("кожен знахід має заповнені поля (id, title, cause, steps)", () => {
    const all = analyze(
      ["OutOfMemoryError", "GLFW error", "UnsupportedClassVersionError", "Unrecognized VM option", "MixinApplyError", "NoClassDefFoundError", "hs_err_pid"].join("\n"),
    );
    expect(all.length).toBeGreaterThanOrEqual(5);
    for (const f of all) {
      expect(f.id.length).toBeGreaterThan(0);
      expect(f.title.length).toBeGreaterThan(0);
      expect(f.cause.length).toBeGreaterThan(0);
      expect(f.steps.length).toBeGreaterThanOrEqual(2);
    }
  });

  it("GENERIC має коректну структуру для UI-фолбеку", () => {
    expect(GENERIC.id).toBe("generic");
    expect(GENERIC.steps.length).toBeGreaterThanOrEqual(2);
  });

  it("Smart Crash Fixer пропонує авто-фікси для 5 найчастіших крашів", () => {
    expect(analyze("java.lang.OutOfMemoryError: Java heap space")[0].autoFix?.kind).toBe("increase_ram");
    const javaFix = analyze("UnsupportedClassVersionError: class file version 65.0")[0].autoFix;
    expect(javaFix).toMatchObject({ kind: "switch_java", major: 21 });
    const libFix = analyze("Incompatible mods found! Mod 'sodium-extra' requires cloth-config")[0].autoFix;
    expect(libFix).toMatchObject({ kind: "install_mod", slug: "cloth-config" });
    expect(analyze("DuplicateModsFoundException: Found duplicate mods")[0].autoFix?.kind).toBe("dedupe_mods");
    const conflictFix = analyze("Sodium is incompatible with OptiFine / OptiFabric")[0].autoFix;
    expect(conflictFix).toMatchObject({ kind: "disable_conflict", modHint: "optifine" });
  });
});
