"""Real Claude through the local subscription. Opt-in: `uv run pytest -m claude` (or `make test-claude`)."""

from __future__ import annotations

import asyncio

import pytest
from PIL import Image
from sample_library import chat_screenshot, meme, receipt_photo, screen_photo, web_screenshot

from photosift.vision import Classifier, VisionItem, auth_status

pytestmark = pytest.mark.claude


def test_claude_sorts_the_hard_cases(library):
    if not auth_status()["ok"]:
        pytest.skip("Claude is not signed in (photosift login)")
    with Image.open(library / "DCIM/100APPLE/IMG_1001.JPG") as im:
        owl = im.copy()
    cases = {
        1: (owl, "photo"),
        2: (chat_screenshot(), "screenshot"),
        3: (screen_photo(web_screenshot()), "screen_photo"),
        4: (receipt_photo(), "ephemeral"),
        5: (meme(), "meme"),
    }
    items = [VisionItem(i, img, f"file IMG_{i}.JPG, camera: iPhone") for i, (img, _) in cases.items()]
    verdicts = asyncio.run(Classifier(lang="fr").classify_batch(items))
    got = {v.id: v.category for v in verdicts}
    assert got == {i: cat for i, (_, cat) in cases.items()}
    assert all(v.reason for v in verdicts)
