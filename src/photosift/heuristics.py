"""Cheap local signals computed before (or instead of) asking Claude: screenshots, blur, accidental shots,
near-duplicates. Each returns a category hint and a confidence in [0, 1]."""

from __future__ import annotations

import re
from dataclasses import dataclass

import numpy as np
from PIL import Image

from .i18n import tr
from .media import MediaInfo

SCREENSHOT_NAME = re.compile(
    r"screen ?shot|screenshot|screen[ _-]?recording|capture[ _-]?d['’ _-]?[ée]cran"
    r"|enregistrement[ _-]de[ _-]l.?[ée]cran|bildschirmfoto|schermata|captura[ _-]de[ _-]pantalla"
    r"|scrnli|snip|截屏|スクリーンショット",
    re.IGNORECASE,
)

# Native screen sizes (portrait). Matching one exactly, with no camera metadata, is a strong screenshot hint.
SCREEN_SIZES = {
    (640, 1136),
    (750, 1334),
    (828, 1792),
    (1080, 1920),
    (1125, 2436),
    (1170, 2532),
    (1179, 2556),
    (1206, 2622),
    (1242, 2208),
    (1242, 2688),
    (1284, 2778),
    (1290, 2796),
    (1320, 2868),
    (720, 1600),
    (1080, 2280),
    (1080, 2340),
    (1080, 2400),
    (1440, 3040),
    (1440, 3088),
    (1440, 3200),
    (1440, 2960),
    (1366, 768),
    (1440, 900),
    (1536, 864),
    (1680, 1050),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (2560, 1600),
    (2880, 1800),
    (2940, 1912),
    (3024, 1964),
    (3360, 2100),
    (3456, 2234),
    (3840, 2160),
    (5120, 2880),
    (1536, 2048),
    (1620, 2160),
    (1640, 2360),
    (1668, 2224),
    (1668, 2388),
    (2048, 2732),
}
SCREEN_SIZES |= {(h, w) for w, h in SCREEN_SIZES}


@dataclass
class Signals:
    sharpness: float = 0.0  # Laplacian variance of the sharpest regions (higher = sharper)
    brightness: float = 0.0
    contrast: float = 0.0
    dhash: str = ""
    category: str = "photo"
    confidence: float = 0.5
    reason: str = ""


def _gray(img: Image.Image, size: int = 512) -> np.ndarray:
    g = img.convert("L")
    g.thumbnail((size, size), Image.Resampling.BILINEAR)
    return np.asarray(g, dtype=np.float32)


def sharpness(gray: np.ndarray) -> float:
    """Variance of the Laplacian over the sharpest tiles of a 4x4 grid.

    Taking the best tiles instead of the whole frame keeps portraits with a blurred background (sharp subject)
    from being flagged as blurry.
    """
    if gray.shape[0] < 8 or gray.shape[1] < 8:
        return 0.0
    lap = -4 * gray[1:-1, 1:-1] + gray[:-2, 1:-1] + gray[2:, 1:-1] + gray[1:-1, :-2] + gray[1:-1, 2:]
    h, w = lap.shape
    tiles = [
        lap[i * h // 4 : (i + 1) * h // 4, j * w // 4 : (j + 1) * w // 4].var() for i in range(4) for j in range(4)
    ]
    tiles.sort(reverse=True)
    return float(np.mean(tiles[:3]))


def dhash(img: Image.Image, size: int = 8) -> str:
    g = img.convert("L").resize((size + 1, size), Image.Resampling.BILINEAR)
    px = np.asarray(g, dtype=np.int16)
    bits = (px[:, 1:] > px[:, :-1]).flatten()
    return f"{int(''.join('1' if b else '0' for b in bits), 2):016x}"


def hamming(a: str, b: str) -> int:
    return (int(a, 16) ^ int(b, 16)).bit_count()


TINY = 256  # longest side in pixels under which an image is an icon, not a photo


def screenshot_score(name: str, info: MediaInfo, lang: str = "en") -> tuple[float, str]:
    if SCREENSHOT_NAME.search(name):
        return 0.97, tr(lang, "file name says screenshot")
    if "screenshot" in info.user_comment.lower():
        return 0.98, tr(lang, "metadata marks it as a screenshot")
    no_camera = not info.camera
    if no_camera and (info.width, info.height) in SCREEN_SIZES:
        return (0.85 if info.fmt == "png" else 0.7), tr(
            lang, "exact screen size {w}×{h}, no camera data", w=info.width, h=info.height
        )
    if no_camera and info.fmt == "png" and info.date_source != "exif":
        return 0.55, tr(lang, "PNG without camera metadata")
    return 0.0, ""


def analyse(img: Image.Image, name: str, info: MediaInfo, blur_sensitivity: float = 1.0, lang: str = "en") -> Signals:
    gray = _gray(img)
    sig = Signals(
        sharpness=sharpness(gray),
        brightness=float(gray.mean()),
        contrast=float(gray.std()),
        dhash=dhash(img),
    )
    longest = max(info.width or img.width, info.height or img.height)
    if longest < TINY:
        sig.category, sig.confidence = "junk", 0.96
        sig.reason = tr(lang, "tiny image ({w}×{h}): icon, sticker or leftover thumbnail", w=img.width, h=img.height)
        return sig
    shot, why = screenshot_score(name, info, lang)
    if shot >= 0.5:
        sig.category, sig.confidence, sig.reason = "screenshot", shot, why
        return sig
    if sig.contrast < 6 and (sig.brightness < 25 or sig.brightness > 245):
        sig.category, sig.confidence, sig.reason = (
            "accidental",
            0.85,
            tr(lang, "almost uniform frame (black, white or covered)"),
        )
        return sig
    # Thresholds measured on 512 px grayscale: real photos sit well above 150, missed-focus shots below 25.
    hard, soft = 18 * blur_sensitivity, 45 * blur_sensitivity
    if sig.sharpness < hard:
        sig.category, sig.confidence, sig.reason = (
            "blurry",
            0.85,
            tr(lang, "very low sharpness ({s})", s=f"{sig.sharpness:.0f}"),
        )
    elif sig.sharpness < soft:
        sig.category, sig.confidence, sig.reason = (
            "blurry",
            0.55,
            tr(lang, "low sharpness ({s})", s=f"{sig.sharpness:.0f}"),
        )
    else:
        confident = bool(info.camera) and info.date_source == "exif"
        sig.category, sig.confidence = "photo", 0.75 if confident else 0.5
        sig.reason = tr(lang, "camera photo, sharp" if confident else "no strong signal")
    return sig
