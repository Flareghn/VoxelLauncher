# Voxel Launcher

Швидкий, легкий та відкритий лаунчер Minecraft для Windows на базі **Tauri v2 (Rust)** + **React / TypeScript / Tailwind CSS**.

## Основні можливості

- **Мультиакаунтна система:** підтримка **Офлайн (Voxel)**, **Ely.by** (включно з 2FA та скінами) і **Microsoft** (OAuth 2.0 Device Code Flow із власним Azure Client ID).
- **Ізольовані інстанції та всі популярні лоадери:** Vanilla, Fabric, Quilt, Forge, NeoForge — з автоматичним підбором і завантаженням потрібної версії Java (8 / 17 / 21, Adoptium Temurin) та JPMS-дедуплікацією classpath.
- **Локальні сервери Minecraft в 1 клік:** створення й керування серверами **Vanilla, Paper (Fill v3), Purpur, Fabric, Forge** із живою консоллю, візуальним редактором `server.properties` та окремою вкладкою серверних модів і плагінів.
- **Каталог модів, ресурспаків, шейдерів і модпаків:** інтеграція **Modrinth** та **CurseForge**, рекурсивне встановлення залежностей, виявлення конфліктів, імпорт/експорт збірок через `.mrpack` і короткі share-коди (`VX1-...`).
- **Профілі оптимізації під залізо:** пресети «Картопля / Баланс / Ультра» з автоматичним підбором RAM, GC-прапорів та параметрів `options.txt`.
- **Smart Crash Fixer:** автоматичний розбір логів крашу з кнопками виправлення в 1 клік (брак залежностей, невідповідна Java, дублікати модів, OOM).
- **3D-прев'ю скіна та локальний сервер скінів:** інтерактивний 3D-перегляд (`skinview3d`), вибір моделі Steve/Alex та підтримка власних скінів.
- **Кастомізація інтерфейсу та локалізація (`UA | EN`):** світла й темна теми, скляний UI, ручні погодні ефекти на HTML5 `<canvas>` (Сніг, Хуртовина, Дощ, Гроза), позиція меню (зліва / справа / єдиний нижній док із автоприховуванням), повний переклад українською та англійською.
- **Додаткові інструменти:** менеджер світів із резервним копіюванням, галерея скриншотів, очищення кешу/логів, система друзів (opt-in), підтримка проєкту (Monobank) та самооновлення через GitHub Releases.

## Збірка з вихідного коду

Потрібні: **Node.js 18+**, **Rust** (`rustup`, MSVC Build Tools), **WebView2** (вбудовано у Windows 10/11).

```bash
npm install
npm run tauri dev      # запуск у режимі розробки
npm run tauri build    # збірка інсталятора (NSIS) у src-tauri/target/release/bundle
```

### Змінні середовища (опціонально)
- `CURSEFORGE_API_KEY` — API-ключ CurseForge, що вшивається під час компіляції (`option_env!`). Без нього Modrinth працює повністю автономно, а ключ CurseForge користувач може вказати в Налаштуваннях лаунчера.

### Тести та перевірки

```bash
npx tsc --noEmit
npm run test
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --lib --manifest-path src-tauri/Cargo.toml
```

## Структура даних

За замовчуванням `%APPDATA%\Voxeler\` (змінюється в Налаштуваннях):

```text
versions/<версія>/   libraries/   assets/   runtimes/   (спільні)
instances/<id>/      mods/ saves/ config/ logs/latest-game.log   (ізольовані)
servers/<id>/        server.properties / plugins / mods          (локальні сервери)
```

## Ліцензія

Проєкт розповсюджується за ліцензією [MIT](./LICENSE).
