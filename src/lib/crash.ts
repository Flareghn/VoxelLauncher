export type AutoFixAction =
  | { kind: "install_mod"; slug: string; name: string; label: string }
  | { kind: "switch_java"; major: number; label: string }
  | { kind: "dedupe_mods"; label: string }
  | { kind: "disable_conflict"; modHint: string; label: string }
  | { kind: "increase_ram"; label: string };

export interface Finding {
  id: string;
  title: string;
  cause: string;
  steps: string[];
  autoFix?: AutoFixAction;
}

type Lang = "uk" | "en";

interface LocalizedRule {
  id: string;
  test: RegExp;
  uk: { title: string; cause: string; steps: string[] };
  en: { title: string; cause: string; steps: string[] };
  fix?: (log: string, lang: Lang) => AutoFixAction | undefined;
}

const KNOWN_LIBS: { re: RegExp; slug: string; name: string }[] = [
  { re: /fabric-api|fabric api|\brequires\b[^.\n]*\bfabric\b|fabric-resource-loader|fabric-lifecycle-events/i, slug: "fabric-api", name: "Fabric API" },
  { re: /cloth-config|cloth_config|cloth config|me\.shedaniel\.cloth/i, slug: "cloth-config", name: "Cloth Config" },
  { re: /architectury/i, slug: "architectury-api", name: "Architectury API" },
  { re: /geckolib/i, slug: "geckolib", name: "GeckoLib" },
  { re: /fabric-language-kotlin/i, slug: "fabric-language-kotlin", name: "Fabric Language Kotlin" },
  { re: /kotlinforforge|kotlin-for-forge/i, slug: "kotlin-for-forge", name: "Kotlin for Forge" },
  { re: /\bindium\b/i, slug: "indium", name: "Indium" },
  { re: /\bcollective\b/i, slug: "collective", name: "Collective" },
  { re: /\bbalm\b/i, slug: "balm", name: "Balm" },
  { re: /\bcurios\b/i, slug: "curios", name: "Curios API" },
  { re: /\bpatchouli\b/i, slug: "patchouli", name: "Patchouli" },
  { re: /yet_another_config_lib|yacl/i, slug: "yacl", name: "YetAnotherConfigLib" },
];

function detectMissingLib(log: string, lang: Lang): AutoFixAction | undefined {
  for (const lib of KNOWN_LIBS) {
    if (lib.re.test(log)) {
      return {
        kind: "install_mod",
        slug: lib.slug,
        name: lib.name,
        label: lang === "en" ? `Install ${lib.name} automatically` : `Встановити ${lib.name} автоматично`,
      };
    }
  }
  return undefined;
}

function detectRequiredJava(log: string, lang: Lang): AutoFixAction {
  const m = /class file version (\d+)/i.exec(log);
  const ver = m ? parseInt(m[1], 10) : 0;
  let major = 21;
  if (ver >= 65) major = 21;
  else if (ver >= 61) major = 17;
  else if (ver > 0 && ver <= 52) major = 8;
  return {
    kind: "switch_java",
    major,
    label: lang === "en" ? `Switch to Java ${major}` : `Перемкнути на Java ${major}`,
  };
}

function detectSodiumIrisConflict(log: string, lang: Lang): AutoFixAction {
  if (/optifine|optifabric/i.test(log)) {
    return {
      kind: "disable_conflict",
      modHint: "optifine",
      label: lang === "en" ? "Disable OptiFine / OptiFabric" : "Вимкнути OptiFine / OptiFabric",
    };
  }
  if (/rubidium/i.test(log) && /embeddium|sodium/i.test(log)) {
    return {
      kind: "disable_conflict",
      modHint: "rubidium",
      label: lang === "en" ? "Disable Rubidium (conflicts with Embeddium/Sodium)" : "Вимкнути Rubidium (конфлікт з Embeddium/Sodium)",
    };
  }
  if (/iris/i.test(log)) {
    return {
      kind: "disable_conflict",
      modHint: "iris",
      label: lang === "en" ? "Disable Iris Shaders" : "Вимкнути Iris Shaders",
    };
  }
  return {
    kind: "disable_conflict",
    modHint: "sodium",
    label: lang === "en" ? "Disable Sodium" : "Вимкнути Sodium",
  };
}

const RULES: LocalizedRule[] = [
  {
    id: "jpms",
    test: /java\.lang\.module\.ResolutionException|reads package .* from both|is read from both|contains package .*, module .* (?:already )?(?:contains|exports) package/i,
    uk: {
      title: "Конфлікт модулів JPMS (split package)",
      cause:
        "Один і той самий пакет потрапив у два модулі — зазвичай коли разом із srg-версією клієнта Forge/NeoForge в classpath опинився slim.jar або ванільний jar.",
      steps: [
        "Видали теку versions/<версія Forge>/ разом із libraries/net/minecraft/client/ і перевстанови лоадер, створивши інстанцію заново.",
        "Переконайся, що в інстанції не лежить зайвий vanilla-jar у mods/.",
        "Якщо помилка лишається — натисни «Копіювати журнал» і перевір, який саме модуль названо в ResolutionException.",
      ],
    },
    en: {
      title: "JPMS module conflict (split package)",
      cause:
        "The same Java package appeared in two modules — usually when slim.jar or a vanilla jar ended up on the classpath alongside Forge/NeoForge srg client.",
      steps: [
        "Delete versions/<Forge version>/ and libraries/net/minecraft/client/, then recreate the instance to reinstall the loader.",
        "Make sure there is no stray vanilla jar inside mods/.",
        "If the error persists, click Copy log and check which module is named in ResolutionException.",
      ],
    },
  },
  {
    id: "oom",
    test: /java\.lang\.OutOfMemoryError|GC overhead limit exceeded|There is insufficient memory/i,
    uk: {
      title: "Не вистачає оперативної пам'яті",
      cause: "Java вичерпала виділену пам'ять (-Xmx), або в системі немає вільної RAM.",
      steps: [
        "Відкрий «Налаштування → Пам'ять» і збільш максимум (для збірок з модами — 6–8 ГБ).",
        "Закрий важкі програми у фоні (браузер, інші ігри).",
        "Не став максимум більше, ніж 70% від усієї RAM комп'ютера.",
      ],
    },
    en: {
      title: "Out of memory (RAM)",
      cause: "Java exhausted the allocated heap (-Xmx) or the system ran out of free RAM.",
      steps: [
        "Open Settings → Memory and increase maximum RAM (6–8 GB recommended for modded packs).",
        "Close heavy background apps (browsers, other games).",
        "Avoid allocating more than 70% of your total system RAM.",
      ],
    },
    fix: (_log, lang) => ({
      kind: "increase_ram",
      label: lang === "en" ? "Increase memory (-Xmx) automatically" : "Збільшити пам'ять (-Xmx) автоматично",
    }),
  },
  {
    id: "gl",
    test: /GLFW error|pixel format|org\.lwjgl\.opengl\.OpenGLException|GLFW_API_UNAVAILABLE|OpenGL.*(?:not supported|error)|EXCEPTION_ACCESS_VIOLATION.*(?:ig\d+icd|nvoglv|atio6axx)|failed to create window/i,
    uk: {
      title: "Збій графічного драйвера (OpenGL)",
      cause: "Драйвер відеокарти не підтримує потрібну версію OpenGL або «упав» під час створення вікна.",
      steps: [
        "Оновити драйвер відеокарти (NVIDIA, AMD або Intel) з офіційного сайту виробника.",
        "На ноутбуці з двома відеокартами запусти Java через дискретну (Параметри Windows → Графіка).",
        "Вимкни оверлеї (Discord, MSI Afterburner, NVIDIA Overlay) і спробуй ще раз.",
      ],
    },
    en: {
      title: "Graphics driver crash (OpenGL)",
      cause: "Your GPU driver does not support the required OpenGL version or crashed while creating the game window.",
      steps: [
        "Update your GPU driver (NVIDIA, AMD, or Intel) from the official vendor website.",
        "On dual-GPU laptops, force Java to use the dedicated GPU (Windows Settings → Graphics).",
        "Disable overlays (Discord, MSI Afterburner, NVIDIA Overlay) and try again.",
      ],
    },
  },
  {
    id: "java-version",
    test: /UnsupportedClassVersionError|class file version \d+|has been compiled by a more recent version of the Java Runtime/i,
    uk: {
      title: "Невідповідна версія Java",
      cause: "Гру або мод зібрано під новішу Java, ніж та, що запускає процес.",
      steps: [
        "В «Налаштування → Java» залиш поле порожнім — лаунчер сам підбере чи завантажить Java під версію гри.",
        "Якщо шлях заданий вручну, вкажи Java 17 для 1.18–1.20.4 та Java 21 для 1.20.5+.",
      ],
    },
    en: {
      title: "Incompatible Java version",
      cause: "Minecraft or a mod was compiled for a newer Java runtime than the one currently used.",
      steps: [
        "Leave the Java path empty in Settings → Java so the launcher automatically picks or downloads the right runtime.",
        "If set manually, use Java 17 for 1.18–1.20.4 and Java 21 for 1.20.5+.",
      ],
    },
    fix: detectRequiredJava,
  },
  {
    id: "jvm-option",
    test: /Unrecognized VM option|Could not create the Java Virtual Machine|Invalid maximum heap size|Error occurred during initialization of VM/i,
    uk: {
      title: "Java не прийняла аргументи JVM",
      cause: "У налаштуваннях є прапор, якого ця версія Java не знає, або завелике значення пам'яті.",
      steps: [
        "Відкрий «Налаштування → Аргументи JVM» і натисни «Типові аргументи».",
        "Прапори ZGC потребують Java 15+, Generational ZGC — Java 21+.",
        "Зменш максимум RAM, якщо Java повідомляє про некоректний розмір купи.",
      ],
    },
    en: {
      title: "Java rejected JVM arguments",
      cause: "Your settings contain a flag unsupported by this Java version or an invalid heap size.",
      steps: [
        "Open Settings → JVM arguments and click Default arguments.",
        "ZGC flags require Java 15+, Generational ZGC requires Java 21+.",
        "Lower maximum RAM if Java reports an invalid heap size.",
      ],
    },
  },
  {
    id: "duplicate-mods",
    test: /DuplicateModsFoundException|Found duplicate mods|Duplicate mod|ModResolutionException.*Duplicate/i,
    uk: {
      title: "Дублікат JAR-файлу в mods/",
      cause: "У теці mods/ опинилися дві версії одного й того самого мода.",
      steps: [
        "Натисни «Виправити автоматично», щоб лаунчер вимкнув старіший дублікат у mods/.",
        "Або відкрий теку mods/ вручну та залиш лише одну версію мода.",
      ],
    },
    en: {
      title: "Duplicate mod JAR in mods/",
      cause: "Two versions of the same mod were found in the mods/ folder.",
      steps: [
        "Click Fix automatically so the launcher disables the older duplicate in mods/.",
        "Or open mods/ manually and keep only a single copy of the mod.",
      ],
    },
    fix: (_log, lang) => ({
      kind: "dedupe_mods",
      label: lang === "en" ? "Remove duplicates in mods/" : "Прибрати дублікати в mods/",
    }),
  },
  {
    id: "sodium-iris-conflict",
    test: /(?:sodium|iris|rubidium|embeddium).*(?:incompatible|conflict|MixinApplyError|optifine|optifabric)|(?:optifine|optifabric).*(?:sodium|iris|rubidium|embeddium)|net\.coderbot\.iris|me\.jellysquid\.mods\.sodium.*Mixin/i,
    uk: {
      title: "Конфлікт рендер-модів (Sodium / Iris / OptiFine)",
      cause: "Одночасно встановлені несумісні рушії рендерингу або невідповідні версії Sodium та Iris.",
      steps: [
        "Вимкни конфліктний рендер-мод (OptiFine не сумісний із Sodium/Iris, Rubidium не сумісний з Embeddium).",
        "Переконайся, що версії Sodium та Iris відповідають одне одному.",
      ],
    },
    en: {
      title: "Render mod conflict (Sodium / Iris / OptiFine)",
      cause: "Incompatible rendering engines or mismatched Sodium and Iris versions are installed together.",
      steps: [
        "Disable the conflicting render mod (OptiFine conflicts with Sodium/Iris; Rubidium conflicts with Embeddium).",
        "Ensure your Sodium and Iris versions match each other.",
      ],
    },
    fix: detectSodiumIrisConflict,
  },
  {
    id: "mod-deps",
    test: /Missing or unsupported mandatory dependencies|Incompatible mods found|Mod .* requires/i,
    uk: {
      title: "Не вистачає залежностей модів або моди несумісні",
      cause: "Один або кілька модів потребують іншої версії Minecraft/лоадера чи іншого моду.",
      steps: [
        "Знайди в журналі рядок із назвою мода й тим, що саме потрібно.",
        "Встанови відсутній мод через «Мод-стор» — залежності ставляться автоматично.",
        "Видали з mods/ моди для іншої версії Minecraft або іншого лоадера.",
      ],
    },
    en: {
      title: "Missing mod dependencies or incompatible mods",
      cause: "One or more mods require a different Minecraft/loader version or a missing library mod.",
      steps: [
        "Check the log line naming the mod and its required dependency.",
        "Install the missing dependency via Mod Store — required dependencies are installed automatically.",
        "Remove any mods built for a different Minecraft version or loader from mods/.",
      ],
    },
    fix: detectMissingLib,
  },
  {
    id: "mixin-injection",
    test: /failed injection check|Scanned 0 target\(s\)|No refMap loaded|Mixin transformation of .* failed/i,
    uk: {
      title: "Mixin не вдалося застосувати (конфлікт модів)",
      cause:
        "Мод намагається змінити код гри (Mixin), але цільовий клас не знайдено або не підходить під цю версію Minecraft. Зазвичай це означає, що мод зібраний під іншу версію гри або конфліктує з іншим модом.",
      steps: [
        "Подивись у журналі рядок «from mod <назва> failed injection check» — названий там мод видали або онови.",
        "Видали/перейменуй його .jar у mods/ (додай .disabled) і спробуй запустити знову.",
        "Перевір, що всі моди відповідають версії Minecraft та лоадеру інстанції.",
        "Онови проблемний мод до останньої версії з Modrinth/CurseForge.",
      ],
    },
    en: {
      title: "Mixin injection failed (mod conflict)",
      cause:
        "A mod tried to patch game code (Mixin) but the target class was not found or does not match this Minecraft version. Usually caused by a wrong MC version or mod conflict.",
      steps: [
        "Look for 'from mod <name> failed injection check' in the log and remove or update that mod.",
        "Disable its .jar in mods/ (append .disabled) and try launching again.",
        "Verify all mods match your instance's Minecraft version and loader.",
        "Update the affected mod to the latest release on Modrinth/CurseForge.",
      ],
    },
  },
  {
    id: "mixin",
    test: /MixinApplyError|Mixin apply .* failed|InvalidMixinException|Mixin transformation of .* failed/i,
    uk: {
      title: "Помилка Mixin — конфлікт модів",
      cause: "Два моди намагаються змінити той самий код, або мод не підходить до цієї версії гри.",
      steps: [
        "Подивись у журналі, який мод названо в рядку Mixin — спробуй його вимкнути у «Мод-сторі».",
        "Онови всі моди до останніх версій для твого Minecraft.",
        "Вимикай моди по половині, щоб знайти винуватця.",
      ],
    },
    en: {
      title: "Mixin error — mod conflict",
      cause: "Two mods are trying to patch the same method, or a mod is incompatible with this Minecraft version.",
      steps: [
        "Find the mod mentioned in the Mixin error line and try disabling it in Mod Store.",
        "Update all mods to the latest versions for your Minecraft release.",
        "Disable half of your mods at a time to narrow down the culprit.",
      ],
    },
  },
  {
    id: "missing-class",
    test: /NoClassDefFoundError|ClassNotFoundException|NoSuchMethodError|NoSuchFieldError/i,
    uk: {
      title: "Відсутній клас або бібліотека",
      cause: "Бракує бібліотеки в libraries/ або мод скомпільовано під іншу версію API.",
      steps: [
        "Запусти гру ще раз — лаунчер завантажить відсутні бібліотеки.",
        "Перевір, що моди відповідають версії Minecraft та лоадеру інстанції.",
      ],
    },
    en: {
      title: "Missing class or library",
      cause: "A library is missing from libraries/ or a mod was compiled against a different API version.",
      steps: [
        "Launch the game again so the launcher can download missing libraries.",
        "Make sure your mods match your instance's Minecraft version and loader.",
      ],
    },
  },
  {
    id: "jvm-crash",
    test: /EXCEPTION_ACCESS_VIOLATION|hs_err_pid|A fatal error has been detected by the Java Runtime Environment/i,
    uk: {
      title: "Аварія самої Java (JVM crash)",
      cause: "Нативний збій: драйвер, пошкоджена бібліотека, несправна RAM або конфлікт з оверлеєм.",
      steps: [
        "Онови драйвер відеокарти й вимкни оверлеї.",
        "Спробуй інший рантайм Java (Temurin 17/21) або видали теку runtimes/ — лаунчер завантажить її наново.",
        "Знайди файл hs_err_pid*.log у теці інстанції — у ньому вказано модуль, що спричинив збій.",
      ],
    },
    en: {
      title: "Java Virtual Machine crash (JVM)",
      cause: "Native crash caused by a GPU driver, corrupted library, faulty RAM, or overlay conflict.",
      steps: [
        "Update your GPU driver and disable third-party overlays.",
        "Try another Java runtime (Temurin 17/21) or delete runtimes/ so the launcher re-downloads it.",
        "Inspect hs_err_pid*.log in the instance folder to see which native module caused the crash.",
      ],
    },
  },
];

export function analyze(log: string, lang: Lang = "uk"): Finding[] {
  const found: Finding[] = [];
  for (const rule of RULES) {
    if (rule.test.test(log)) {
      const loc = lang === "en" ? rule.en : rule.uk;
      const autoFix = rule.fix ? rule.fix(log, lang) : undefined;
      found.push(autoFix ? { id: rule.id, ...loc, autoFix } : { id: rule.id, ...loc });
    }
  }
  return found;
}

export const GENERIC: Finding = {
  id: "generic",
  title: "Гра завершилась із помилкою",
  cause: "У журналі немає впізнаваної причини.",
  steps: [
    "Відкрий журнал і прогорни до першого рядка з ERROR або Exception — зазвичай саме він показує причину.",
    "Спробуй запустити інстанцію без модів, щоб виключити їх вплив.",
    "Скопіюй журнал і надішли його тому, хто допомагає з налагодженням.",
  ],
};

export const GENERIC_EN: Finding = {
  id: "generic",
  title: "Game exited with an error",
  cause: "No recognized crash pattern was found in the log.",
  steps: [
    "Open the log and scroll to the first ERROR or Exception line — it usually reveals the root cause.",
    "Try launching the instance without mods to rule out mod conflicts.",
    "Copy the log and share it when asking for troubleshooting help.",
  ],
};

export function getGenericFinding(lang: Lang = "uk"): Finding {
  return lang === "en" ? GENERIC_EN : GENERIC;
}
