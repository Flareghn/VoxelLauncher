import asyncio
import logging
import os
import sqlite3
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Optional

from aiogram import Bot, Dispatcher, F
from aiogram.filters import Command, CommandStart
from aiogram.fsm.context import FSMContext
from aiogram.fsm.state import State, StatesGroup
from aiogram.fsm.storage.memory import MemoryStorage
from aiogram.types import CallbackQuery, InlineKeyboardButton, InlineKeyboardMarkup, Message
from dotenv import load_dotenv

BASE_DIR = Path(__file__).resolve().parent
load_dotenv(BASE_DIR / ".env")

BOT_TOKEN = os.getenv("BOT_TOKEN", "").strip()
ADMIN_CHAT_ID_RAW = os.getenv("ADMIN_CHAT_ID", "").strip()
COOLDOWN_SECONDS = max(0, int(os.getenv("COOLDOWN_SECONDS", "60") or "60"))

MAX_DESCRIPTION_LEN = 3500
MAX_ATTACHMENT_BYTES = 5 * 1024 * 1024  # 5 MB
ALLOWED_DOC_EXTS = {".log", ".txt"}
DB_PATH = BASE_DIR / "tickets.db"

if not BOT_TOKEN:
    raise RuntimeError("Не задано BOT_TOKEN у .env або змінних середовища.")
if not ADMIN_CHAT_ID_RAW.lstrip("-").isdigit():
    raise RuntimeError("ADMIN_CHAT_ID має бути числовим Telegram ID (задайте у .env).")
ADMIN_CHAT_ID = int(ADMIN_CHAT_ID_RAW)

logging.basicConfig(level=logging.INFO, format="%(asctime)s [%(levelname)s] %(name)s: %(message)s")
logger = logging.getLogger("bug-report-bot")

_last_submit: dict[int, float] = {}


class BugReportForm(StatesGroup):
    waiting_description = State()
    waiting_attachment = State()


def init_db() -> None:
    with sqlite3.connect(DB_PATH) as conn:
        conn.execute(
            """
            CREATE TABLE IF NOT EXISTS tickets (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL,
                username TEXT,
                full_name TEXT,
                created_at TEXT NOT NULL,
                description TEXT NOT NULL,
                attachment_type TEXT,
                attachment_file_id TEXT
            )
            """
        )
        conn.commit()


def create_ticket(
    user_id: int,
    username: Optional[str],
    full_name: str,
    description: str,
    attachment_type: Optional[str] = None,
    attachment_file_id: Optional[str] = None,
) -> tuple[int, str]:
    created_at = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC")
    with sqlite3.connect(DB_PATH) as conn:
        cur = conn.execute(
            """
            INSERT INTO tickets (user_id, username, full_name, created_at, description, attachment_type, attachment_file_id)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            """,
            (user_id, username, full_name, created_at, description, attachment_type, attachment_file_id),
        )
        conn.commit()
        return int(cur.lastrowid), created_at


def skip_keyboard() -> InlineKeyboardMarkup:
    return InlineKeyboardMarkup(
        inline_keyboard=[
            [InlineKeyboardButton(text="Пропустити і надіслати", callback_data="skip_attachment")]
        ]
    )


def cooldown_remaining(user_id: int) -> int:
    if COOLDOWN_SECONDS <= 0:
        return 0
    last = _last_submit.get(user_id)
    if last is None:
        return 0
    rem = int(COOLDOWN_SECONDS - (time.monotonic() - last))
    return max(0, rem)


def format_admin_card(
    ticket_id: int,
    user_id: int,
    username: Optional[str],
    full_name: str,
    created_at: str,
    description: str,
    attachment_note: str,
) -> str:
    handle = f"@{username}" if username else "(без username)"
    header = (
        f"Баг-репорт #{ticket_id}\n"
        f"Від: {full_name} {handle}\n"
        f"user_id: {user_id}\n"
        f"Дата: {created_at}\n"
        f"Вкладення: {attachment_note}\n"
        f"------------------------\n"
    )
    body = header + description
    # Telegram message text limit is 4096 chars
    if len(body) > 4000:
        body = body[:3997] + "..."
    return body


async def finalize_ticket(
    bot: Bot,
    user_id: int,
    username: Optional[str],
    full_name: str,
    description: str,
    state: FSMContext,
    reply_target: Message,
    attachment_type: Optional[str] = None,
    attachment_file_id: Optional[str] = None,
    attachment_name: Optional[str] = None,
) -> None:
    rem = cooldown_remaining(user_id)
    if rem > 0:
        await reply_target.answer(
            f"Зачекайте {rem} с перед відправкою наступного баг-репорту.",
            parse_mode=None,
        )
        return

    ticket_id, created_at = create_ticket(
        user_id=user_id,
        username=username,
        full_name=full_name,
        description=description,
        attachment_type=attachment_type,
        attachment_file_id=attachment_file_id,
    )

    if attachment_type == "photo":
        att_note = "фото/скріншот"
    elif attachment_type == "document":
        att_note = f"файл ({attachment_name or 'attachment'})"
    else:
        att_note = "немає"

    card = format_admin_card(
        ticket_id=ticket_id,
        user_id=user_id,
        username=username,
        full_name=full_name,
        created_at=created_at,
        description=description,
        attachment_note=att_note,
    )

    try:
        # Send plain text card (parse_mode=None) so < > & in logs never break formatting
        await bot.send_message(chat_id=ADMIN_CHAT_ID, text=card, parse_mode=None)
        if attachment_type == "photo" and attachment_file_id:
            await bot.send_photo(
                chat_id=ADMIN_CHAT_ID,
                photo=attachment_file_id,
                caption=f"Скріншот до заявки #{ticket_id} (user_id: {user_id})",
                parse_mode=None,
            )
        elif attachment_type == "document" and attachment_file_id:
            await bot.send_document(
                chat_id=ADMIN_CHAT_ID,
                document=attachment_file_id,
                caption=f"Лог до заявки #{ticket_id} (user_id: {user_id})",
                parse_mode=None,
            )
    except Exception:
        logger.exception("Не вдалося переслати заявку #%s адміну", ticket_id)
        await state.clear()
        await reply_target.answer(
            f"Заявку #{ticket_id} збережено, але виникла помилка під час доставки розробнику. Спробуйте пізніше.",
            parse_mode=None,
        )
        return

    _last_submit[user_id] = time.monotonic()
    await state.clear()
    await reply_target.answer(
        f"Дякуємо! Ваш баг-репорт отримано. Номер заявки: #{ticket_id}.\n"
        f"Якщо знадобиться уточнення, розробник відповість вам прямо в цьому чаті.",
        parse_mode=None,
    )


async def cmd_start(message: Message, state: FSMContext) -> None:
    if not message.from_user:
        return
    rem = cooldown_remaining(message.from_user.id)
    if rem > 0:
        await message.answer(
            f"Зачекайте {rem} с перед створенням нової заявки.",
            parse_mode=None,
        )
        return

    await state.clear()
    await state.set_state(BugReportForm.waiting_description)
    await message.answer(
        "Вітаємо у боті баг-репортів Voxel Launcher!\n\n"
        "Крок 1/2: Надішліть опис бага або просто вставте звіт, скопійований із лаунчера.\n"
        "Щоб скасувати — надішліть /cancel.",
        parse_mode=None,
    )


async def cmd_cancel(message: Message, state: FSMContext) -> None:
    cur = await state.get_state()
    if cur is None:
        await message.answer("Активного діалогу немає. Надішліть /start, щоб повідомити про баг.", parse_mode=None)
        return
    await state.clear()
    await message.answer("Створення баг-репорту скасовано. Надішліть /start, коли захочете спробувати знову.", parse_mode=None)


async def cmd_reply(message: Message, bot: Bot) -> None:
    if not message.from_user or message.from_user.id != ADMIN_CHAT_ID:
        return
    parts = (message.text or "").split(maxsplit=2)
    if len(parts) < 3 or not parts[1].lstrip("-").isdigit():
        await message.answer("Використання: /reply <user_id> <текст>", parse_mode=None)
        return
    target_user_id = int(parts[1])
    reply_text = parts[2].strip()
    if not reply_text:
        await message.answer("Текст відповіді не може бути порожнім.", parse_mode=None)
        return
    try:
        await bot.send_message(
            chat_id=target_user_id,
            text=f"Відповідь розробника:\n{reply_text}",
            parse_mode=None,
        )
        await message.answer(f"Відповідь надіслано користувачу {target_user_id}.", parse_mode=None)
    except Exception as exc:
        logger.exception("Не вдалося надіслати відповідь користувачу %s", target_user_id)
        await message.answer(f"Помилка відправки користувачу {target_user_id}: {exc}", parse_mode=None)


async def cmd_stats(message: Message) -> None:
    if not message.from_user or message.from_user.id != ADMIN_CHAT_ID:
        return
    with sqlite3.connect(DB_PATH) as conn:
        total = int(conn.execute("SELECT COUNT(*) FROM tickets").fetchone()[0])
        with_att = int(
            conn.execute(
                "SELECT COUNT(*) FROM tickets WHERE attachment_type IS NOT NULL AND attachment_file_id IS NOT NULL"
            ).fetchone()[0]
        )
    await message.answer(
        f"Статистика баг-репортів:\nУсього тікетів: {total}\nІз вкладенням: {with_att}",
        parse_mode=None,
    )


async def cmd_ticket(message: Message, bot: Bot) -> None:
    if not message.from_user or message.from_user.id != ADMIN_CHAT_ID:
        return
    parts = (message.text or "").split(maxsplit=1)
    if len(parts) < 2 or not parts[1].strip().isdigit():
        await message.answer("Використання: /ticket <id>", parse_mode=None)
        return
    ticket_id = int(parts[1].strip())
    with sqlite3.connect(DB_PATH) as conn:
        row = conn.execute(
            """
            SELECT id, user_id, username, full_name, created_at, description, attachment_type, attachment_file_id
            FROM tickets WHERE id = ?
            """,
            (ticket_id,),
        ).fetchone()
    if not row:
        await message.answer(f"Тікет #{ticket_id} не знайдено.", parse_mode=None)
        return
    tid, user_id, username, full_name, created_at, description, att_type, att_file_id = row
    att_note = "фото/скріншот" if att_type == "photo" else ("файл" if att_type == "document" else "немає")
    card = format_admin_card(
        ticket_id=tid,
        user_id=user_id,
        username=username,
        full_name=full_name or "",
        created_at=created_at,
        description=description,
        attachment_note=att_note,
    )
    await message.answer(card, parse_mode=None)
    if att_type == "photo" and att_file_id:
        await bot.send_photo(
            chat_id=ADMIN_CHAT_ID,
            photo=att_file_id,
            caption=f"Скріншот до заявки #{tid} (user_id: {user_id})",
            parse_mode=None,
        )
    elif att_type == "document" and att_file_id:
        await bot.send_document(
            chat_id=ADMIN_CHAT_ID,
            document=att_file_id,
            caption=f"Лог до заявки #{tid} (user_id: {user_id})",
            parse_mode=None,
        )


async def handle_description(message: Message, state: FSMContext) -> None:
    text = (message.text or "").strip()
    if not text:
        await message.answer(
            "Будь ласка, надішліть текстовий опис бага (не порожнє повідомлення).",
            parse_mode=None,
        )
        return
    if len(text) > MAX_DESCRIPTION_LEN:
        await message.answer(
            f"Текст занадто довгий ({len(text)} символів). Максимум — {MAX_DESCRIPTION_LEN} символів. "
            "Скоротіть опис або надішліть повний лог файлом на наступному кроці.",
            parse_mode=None,
        )
        return

    await state.update_data(description=text)
    await state.set_state(BugReportForm.waiting_attachment)
    await message.answer(
        "Крок 2/2 (необов'язково): Прикріпіть скріншот або лог-файл (.log / .txt, до 5 МБ), "
        "або натисніть кнопку нижче.",
        reply_markup=skip_keyboard(),
        parse_mode=None,
    )


async def handle_skip_attachment(callback: CallbackQuery, state: FSMContext, bot: Bot) -> None:
    await callback.answer()
    data = await state.get_data()
    description = (data.get("description") or "").strip()
    if not description or not isinstance(callback.message, Message):
        await state.clear()
        return
    user = callback.from_user
    await finalize_ticket(
        bot=bot,
        user_id=user.id,
        username=user.username,
        full_name=user.full_name,
        description=description,
        state=state,
        reply_target=callback.message,
    )


async def handle_attachment(message: Message, state: FSMContext, bot: Bot) -> None:
    if not message.from_user:
        return
    data = await state.get_data()
    description = (data.get("description") or "").strip()
    if not description:
        await state.clear()
        await message.answer("Сесія закінчилась. Надішліть /start, щоб почати заново.", parse_mode=None)
        return

    if message.photo:
        photo = message.photo[-1]
        if photo.file_size and photo.file_size > MAX_ATTACHMENT_BYTES:
            await message.answer("Зображення перевищує ліміт 5 МБ. Надішліть менший файл або пропустіть крок.", parse_mode=None)
            return
        await finalize_ticket(
            bot=bot,
            user_id=message.from_user.id,
            username=message.from_user.username,
            full_name=message.from_user.full_name,
            description=description,
            state=state,
            reply_target=message,
            attachment_type="photo",
            attachment_file_id=photo.file_id,
        )
        return

    if message.document:
        doc = message.document
        filename = doc.file_name or "file"
        ext = Path(filename).suffix.lower()
        if ext not in ALLOWED_DOC_EXTS:
            await message.answer(
                "Дозволені лише зображення або лог-файли .log / .txt. Спробуйте ще раз або натисніть «Пропустити і надіслати».",
                reply_markup=skip_keyboard(),
                parse_mode=None,
            )
            return
        if doc.file_size and doc.file_size > MAX_ATTACHMENT_BYTES:
            await message.answer(
                "Файл перевищує ліміт 5 МБ. Надішліть менший файл або натисніть «Пропустити і надіслати».",
                reply_markup=skip_keyboard(),
                parse_mode=None,
            )
            return
        await finalize_ticket(
            bot=bot,
            user_id=message.from_user.id,
            username=message.from_user.username,
            full_name=message.from_user.full_name,
            description=description,
            state=state,
            reply_target=message,
            attachment_type="document",
            attachment_file_id=doc.file_id,
            attachment_name=filename,
        )
        return

    await message.answer(
        "Надішліть скріншот, файл (.log / .txt) до 5 МБ або натисніть «Пропустити і надіслати».",
        reply_markup=skip_keyboard(),
        parse_mode=None,
    )


async def main() -> None:
    init_db()
    bot = Bot(token=BOT_TOKEN)
    dp = Dispatcher(storage=MemoryStorage())

    dp.message.register(cmd_start, CommandStart())
    dp.message.register(cmd_cancel, Command("cancel"))
    dp.message.register(cmd_reply, Command("reply"))
    dp.message.register(cmd_stats, Command("stats"))
    dp.message.register(cmd_ticket, Command("ticket"))
    dp.message.register(handle_description, BugReportForm.waiting_description)
    dp.callback_query.register(handle_skip_attachment, BugReportForm.waiting_attachment, F.data == "skip_attachment")
    dp.message.register(handle_attachment, BugReportForm.waiting_attachment)

    logger.info("Bug-report bot запущено (long polling). ADMIN_CHAT_ID=%s", ADMIN_CHAT_ID)
    await dp.start_polling(bot)


if __name__ == "__main__":
    asyncio.run(main())
