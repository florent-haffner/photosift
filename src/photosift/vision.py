"""Claude looks at the photos, through the Claude Agent SDK and the user's Claude subscription.

The Agent SDK drives the Claude Code CLI, which is signed in with a claude.ai account (`photosift login`), so no
API key is needed. `ANTHROPIC_API_KEY` is blanked for the subprocess so the subscription is always what pays.
"""

from __future__ import annotations

import asyncio
import base64
import io
import json
import random
import shutil
import subprocess
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from PIL import Image

from .config import CATEGORIES

VISION_CATEGORIES = [c for c in CATEGORIES if c not in ("video", "live_motion", "junk")]

SCHEMA = {
    "type": "object",
    "properties": {
        "items": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "id": {"type": "integer"},
                    "category": {"type": "string", "enum": VISION_CATEGORIES},
                    "confidence": {"type": "number"},
                    "reason": {"type": "string"},
                    "caption": {"type": "string"},
                },
                "required": ["id", "category", "confidence", "reason", "caption"],
                "additionalProperties": False,
            },
        }
    },
    "required": ["items"],
    "additionalProperties": False,
}

SYSTEM = """You sort a personal photo library. For every image you receive, pick exactly one category:

- photo: a genuine photo or video frame of the real world worth keeping (people, places, pets, food, events,
  objects, landscapes), even if imperfect. When in doubt between photo and anything else, prefer photo.
- screenshot: a capture of a phone, tablet or computer screen made by the device itself: flat pixels, status
  bars, app UI, chat threads, web pages, maps, games, tweets, error dialogs.
- screen_photo: a photo taken *with a camera of* a monitor, TV, laptop, phone or projector screen: moiré,
  glare, perspective, visible bezel or pixels, the room around the screen.
- blurry: so out of focus or motion-blurred that the subject cannot be made out. A soft background behind a
  sharp subject, artistic blur or a slightly soft but usable photo is NOT blurry.
- accidental: pocket shot, black or white frame, finger over the lens, floor or ceiling by mistake.
- duplicate: only use when the hint says it is a near-identical burst shot and this one is clearly worse.
- document: a paper worth archiving: ID card, passport, contract, certificate, prescription or medical paper,
  diploma, letter, a child's drawing or school report kept as a keepsake.
- ephemeral: a throw-away visual note: shop receipt, parking spot or floor number, timetable, price tag,
  product label, menu, slide or whiteboard snapped in a meeting, wifi password, delivery note.
- meme: meme, sticker, greeting card graphic, forwarded image with overlaid text, wallpaper, logo, clip art.

confidence: 0 to 1. reason: one short sentence a non-technical person understands, in {lang}.
caption: at most 8 words describing the image, in {lang}. Answer for every id you received, using that id."""


LANG_NAMES = {"fr": "French", "en": "English", "de": "German", "es": "Spanish", "it": "Italian"}


@dataclass
class VisionItem:
    id: int
    image: Image.Image
    hint: str  # one line of facts: file name, date, camera, size, local signals


@dataclass
class Verdict:
    id: int
    category: str
    confidence: float
    reason: str
    caption: str


class ClaudeUnavailable(RuntimeError):
    pass


def cli_path() -> str | None:
    """The bundled Claude Code CLI shipped with the Agent SDK, else one on PATH."""
    try:
        import claude_agent_sdk

        folder = Path(claude_agent_sdk.__file__).parent / "_bundled"
        for name in ("claude", "claude.exe"):
            if (folder / name).exists():
                return str(folder / name)
    except ImportError:
        pass
    return shutil.which("claude")


def auth_status() -> dict:
    """Whether the Claude CLI is signed in, and how. Never raises."""
    cli = cli_path()
    if not cli:
        return {"ok": False, "reason": "Claude Code CLI not found"}
    try:
        out = subprocess.run([cli, "auth", "status"], capture_output=True, text=True, timeout=20, env=_env_for_cli())
        data = json.loads(out.stdout or "{}")
    except (subprocess.SubprocessError, json.JSONDecodeError, OSError) as exc:
        return {"ok": False, "reason": f"Could not read Claude status: {exc}"}
    ok = bool(data.get("loggedIn"))
    return {
        "ok": ok,
        "method": data.get("authMethod"),
        "subscription": data.get("authMethod") == "claude.ai",
        "account": data.get("email"),
        "expires": data.get("loginExpiresAt"),
        "reason": "" if ok else "Not signed in. Run `photosift login`.",
    }


def _env_for_cli() -> dict[str, str]:
    import os

    env = dict(os.environ)
    env.pop("ANTHROPIC_API_KEY", None)
    return env


def encode(img: Image.Image, size: int = 640) -> str:
    img = img.copy()
    img.thumbnail((size, size), Image.Resampling.LANCZOS)
    if img.mode != "RGB":
        img = img.convert("RGB")
    buf = io.BytesIO()
    img.save(buf, "JPEG", quality=80)
    return base64.b64encode(buf.getvalue()).decode()


class Classifier:
    def __init__(self, model: str = "", lang: str = "en", concurrency: int = 3, retries: int = 3):
        self.model = model or None
        self.lang = LANG_NAMES.get(lang, "English")
        self.sem: asyncio.Semaphore | None = None
        self.concurrency = concurrency
        self.retries = retries
        self.cost_usd = 0.0
        self.calls = 0

    def _options(self):
        from claude_agent_sdk import ClaudeAgentOptions

        return ClaudeAgentOptions(
            system_prompt=SYSTEM.replace("{lang}", self.lang),
            tools=[],
            max_turns=3,
            model=self.model,
            output_format={"type": "json_schema", "schema": SCHEMA},
            setting_sources=[],  # do not load the user's CLAUDE.md, skills or hooks
            env={"ANTHROPIC_API_KEY": ""},
            cli_path=cli_path(),
        )

    async def classify_batch(self, batch: list[VisionItem]) -> list[Verdict]:
        from claude_agent_sdk import ResultMessage

        content: list[dict] = []
        for item in batch:
            content.append({"type": "text", "text": f"id={item.id} — {item.hint}"})
            content.append(
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": encode(item.image)}}
            )
        content.append({"type": "text", "text": f"Classify these {len(batch)} images."})

        async def messages():
            yield {"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": None}

        from claude_agent_sdk import query

        last_error = ""
        for attempt in range(self.retries):
            try:
                result = None
                async for msg in query(prompt=messages(), options=self._options()):
                    if isinstance(msg, ResultMessage):
                        result = msg
                if result is None:
                    raise ClaudeUnavailable("no result from Claude")
                self.calls += 1
                self.cost_usd += result.total_cost_usd or 0.0
                data = result.structured_output
                if data is None and result.result:
                    data = json.loads(result.result)
                if result.is_error and not data:
                    raise ClaudeUnavailable(result.result or result.subtype)
                wanted = {i.id for i in batch}
                verdicts = [
                    Verdict(
                        int(v["id"]),
                        v["category"],
                        max(0.0, min(1.0, float(v["confidence"]))),
                        v.get("reason", ""),
                        v.get("caption", ""),
                    )
                    for v in data.get("items", [])
                    if int(v.get("id", -1)) in wanted and v.get("category") in VISION_CATEGORIES
                ]
                return verdicts
            except Exception as exc:  # the CLI surfaces rate limits and auth problems as generic errors
                last_error = str(exc) or exc.__class__.__name__
                if "login" in last_error.lower() or "auth" in last_error.lower():
                    raise ClaudeUnavailable(last_error) from exc
                await asyncio.sleep((2**attempt) * 3 + random.random() * 2)
        raise ClaudeUnavailable(last_error)

    async def run(
        self,
        batches: list[list[VisionItem]],
        on_batch: Callable[[list[VisionItem], list[Verdict] | None, str], None],
        cancelled: Callable[[], bool],
    ) -> None:
        sem = asyncio.Semaphore(self.concurrency)
        failures = 0

        async def one(batch: list[VisionItem]):
            nonlocal failures
            async with sem:
                if cancelled():
                    return
                try:
                    verdicts = await self.classify_batch(batch)
                    on_batch(batch, verdicts, "")
                except ClaudeUnavailable as exc:
                    failures += 1
                    on_batch(batch, None, str(exc))

        await asyncio.gather(*(one(b) for b in batches))
