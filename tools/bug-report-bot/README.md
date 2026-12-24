# Voxel Launcher — Telegram Bug-Report Bot

Ізольований Telegram-бот для прийому баг-репортів від користувачів Voxel Launcher (Python, `aiogram` 3.x, SQLite, long polling). Не входить у збірку Tauri.

## 1. Створення бота
1. Відкрийте [@BotFather](https://t.me/BotFather) у Telegram.
2. Надішліть `/newbot`, задайте назву та `username` (наприклад, `voxel_launcher_bugs_bot`).
3. Скопіюйте отриманий `BOT_TOKEN`.

## 2. Як дізнатися свій `ADMIN_CHAT_ID`
1. Відкрийте [@userinfobot](https://t.me/userinfobot) (або `@getmyid_bot`) і натисніть `/start`.
2. Скопіюйте ваш числовий `Id` (наприклад, `123456789`).
3. Обов'язково натисніть `/start` у **вашому** новому боті, щоб він міг надсилати вам повідомлення.

## 3. Встановлення та запуск
```powershell
cd tools/bug-report-bot
python -m venv .venv
.\.venv\Scripts\Activate.ps1
pip install -r requirements.txt
Copy-Item .env.example .env
# Заповніть BOT_TOKEN та ADMIN_CHAT_ID у файлі .env
python bot.py
```

## 4. Підключення до лаунчера
Вкажіть `username` бота (без `@`) у змінній середовища `VITE_BUG_BOT_USERNAME` перед збіркою / запуском Vite:
```env
VITE_BUG_BOT_USERNAME=your_bug_bot_username
```
Або змініть дефолтний плейсхолдер у `src/components/BugReportModal.tsx` (`YOUR_BUG_BOT_USERNAME`) і в `.github/ISSUE_TEMPLATE/config.yml`.

## 5. Команди
- `/start` або `/start bug` — почати оформлення баг-репорту.
- `/cancel` — скасувати поточний діалог.
- `/reply <user_id> <текст>` — (тільки для `ADMIN_CHAT_ID`) відповісти автору баг-репорту напряму через бота.
