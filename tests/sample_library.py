"""Build a small but realistic messy photo library for tests and demos.

    uv run python tests/sample_library.py /tmp/demo-library

Real photos come from the sample pictures macOS ships (`/Library/User Pictures`) when available, otherwise
from procedurally generated scenes. Every file's expected category is written to `expected.json`.
"""

from __future__ import annotations

import io
import json
import os
import random
import shutil
import struct
import subprocess
import sys
from datetime import datetime, timedelta
from pathlib import Path

import numpy as np
from PIL import ExifTags, Image, ImageDraw, ImageFilter, ImageFont

try:
    from pillow_heif import register_heif_opener

    register_heif_opener()
except ImportError:  # pragma: no cover
    pass

MAC_SAMPLES = Path("/Library/User Pictures")


def font(size: int) -> ImageFont.ImageFont:
    return ImageFont.load_default(size=size)


def exif_for(when: datetime, make: str = "Apple", model: str = "iPhone 15 Pro") -> Image.Exif:
    exif = Image.Exif()
    exif[ExifTags.Base.Make] = make
    exif[ExifTags.Base.Model] = model
    exif[ExifTags.Base.DateTime] = when.strftime("%Y:%m:%d %H:%M:%S")
    sub = exif.get_ifd(ExifTags.IFD.Exif)
    sub[ExifTags.Base.DateTimeOriginal] = when.strftime("%Y:%m:%d %H:%M:%S")
    return exif


def scene(seed: int, size=(1600, 1200)) -> Image.Image:
    """A synthetic outdoor-ish photo: sky gradient, hills, textured ground and objects with sharp edges."""
    rng = np.random.default_rng(seed)
    w, h = size
    y = np.linspace(0, 1, h)[:, None]
    sky = np.stack([120 + 80 * y, 160 + 60 * y, 230 - 40 * y], -1) * np.ones((1, w, 1))
    img = Image.fromarray(sky.clip(0, 255).astype(np.uint8))
    d = ImageDraw.Draw(img)
    for i in range(3):
        pts = [(x, int(h * (0.45 + 0.1 * i) + 60 * np.sin(x / (120 + 40 * i) + seed))) for x in range(0, w + 40, 40)]
        d.polygon([*pts, (w, h), (0, h)], fill=(40 + 30 * i, 110 - 20 * i, 50 + 10 * i))
    for _ in range(14):
        x, yy, r = rng.integers(0, w), rng.integers(h // 2, h), rng.integers(20, 90)
        d.ellipse([x - r, yy - r, x + r, yy + r], fill=tuple(int(c) for c in rng.integers(30, 230, 3)))
    noise = rng.normal(0, 9, (h, w, 3))
    return Image.fromarray((np.asarray(img, dtype=np.float32) + noise).clip(0, 255).astype(np.uint8))


def real_photos() -> list[Image.Image]:
    files = sorted(MAC_SAMPLES.glob("*/*.heic")) if MAC_SAMPLES.exists() else []
    out = []
    for f in files:
        try:
            with Image.open(f) as im:
                out.append(im.convert("RGB").copy())
        except Exception:
            continue
    return out


def chat_screenshot(size=(1170, 2532), seed: int = 0) -> Image.Image:
    rng = random.Random(seed)
    img = Image.new("RGB", size, (255, 255, 255))
    d = ImageDraw.Draw(img)
    w, h = size
    d.rectangle([0, 0, w, 140], fill=(247, 247, 247))
    d.text((60, 50), "9:41", fill="black", font=font(44))
    d.text((w - 220, 50), "5G  87%", fill="black", font=font(40))
    d.rectangle([0, 140, w, 300], fill=(240, 240, 245))
    d.text((w // 2 - 120, 200), "Camille", fill="black", font=font(52))
    y = 380
    msgs = [
        "On se retrouve à quelle heure ?",
        "Vers 19h devant le cinéma",
        "Parfait, je prends les billets",
        "Tu peux m'envoyer l'adresse ?",
        "12 rue des Lilas, 2e étage",
        "Merci !! À ce soir 😀",
    ]
    for i, m in enumerate(msgs * 2):
        mine = (i + rng.randint(0, 1)) % 2 == 0
        bw = 60 + 26 * len(m)
        x0 = w - bw - 50 if mine else 50
        d.rounded_rectangle([x0, y, x0 + bw, y + 120], 40, fill=(10, 132, 255) if mine else (229, 229, 234))
        d.text((x0 + 36, y + 36), m, fill="white" if mine else "black", font=font(44))
        y += 170
        if y > h - 300:
            break
    d.rounded_rectangle([40, h - 200, w - 40, h - 90], 50, outline=(200, 200, 200), width=4)
    return img


def web_screenshot(size=(2880, 1800)) -> Image.Image:
    img = Image.new("RGB", size, (250, 250, 252))
    d = ImageDraw.Draw(img)
    w, _ = size
    d.rectangle([0, 0, w, 110], fill=(225, 225, 230))
    for i, c in enumerate([(255, 95, 87), (254, 188, 46), (40, 200, 64)]):
        d.ellipse([30 + i * 50, 35, 70 + i * 50, 75], fill=c)
    d.rounded_rectangle([400, 25, w - 400, 85], 18, fill="white")
    d.text((440, 38), "https://www.example-news.com/article/2024/budget", fill=(90, 90, 90), font=font(36))
    d.text((300, 220), "Le budget 2024 adopté après un long débat", fill="black", font=font(90))
    for i in range(18):
        d.text(
            (300, 420 + i * 70),
            "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod "
            "tempor incididunt ut labore et dolore magna aliqua.",
            fill=(60, 60, 60),
            font=font(40),
        )
    return img


def screen_photo(ui: Image.Image, seed: int = 0) -> Image.Image:
    """Simulate photographing a monitor: room background, bezel, perspective, moiré, glare and noise."""
    rng = np.random.default_rng(seed)
    w, h = 1600, 1200
    room = Image.fromarray(np.full((h, w, 3), (58, 50, 44), np.uint8))
    d = ImageDraw.Draw(room)
    d.rectangle([0, int(h * 0.78), w, h], fill=(110, 82, 60))  # desk
    d.rectangle([680, 860, 920, 960], fill=(30, 30, 30))  # monitor stand
    screen = ui.resize((1120, 700)).convert("RGB")
    arr = np.asarray(screen, dtype=np.float32)
    yy, xx = np.mgrid[0:700, 0:1120]
    moire = 18 * np.sin(xx * 0.9 + yy * 0.35) * np.sin(yy * 0.8 - xx * 0.1)
    arr = arr * 0.85 + moire[..., None]
    screen = Image.fromarray(arr.clip(0, 255).astype(np.uint8))
    bezel = Image.new("RGB", (1180, 760), (18, 18, 20))
    bezel.paste(screen, (30, 30))
    coeffs = _perspective_coeffs(
        [(0, 0), (1180, 0), (1180, 760), (0, 760)], [(40, 30), (1140, 0), (1180, 760), (0, 720)]
    )
    bezel = bezel.transform(
        (1180, 760), Image.Transform.PERSPECTIVE, coeffs, Image.Resampling.BICUBIC, fillcolor=(58, 50, 44)
    )
    room.paste(bezel, (210, 110))
    arr = np.asarray(room, dtype=np.float32)
    glare = 60 * np.exp(-(((np.mgrid[0:h, 0:w][1] - 1100) / 260) ** 2 + ((np.mgrid[0:h, 0:w][0] - 300) / 180) ** 2))
    arr = arr + glare[..., None] + rng.normal(0, 7, arr.shape)
    return Image.fromarray(arr.clip(0, 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(0.6))


def _perspective_coeffs(src, dst):
    matrix = []
    for (x, y), (u, v) in zip(dst, src, strict=True):
        matrix.append([x, y, 1, 0, 0, 0, -u * x, -u * y])
        matrix.append([0, 0, 0, x, y, 1, -v * x, -v * y])
    a = np.array(matrix, dtype=np.float64)
    b = np.array(src, dtype=np.float64).reshape(8)
    return np.linalg.solve(a, b).tolist()


def receipt_photo(seed: int = 0) -> Image.Image:
    bg = scene(seed + 99, (1200, 1600)).filter(ImageFilter.GaussianBlur(8))
    paper = Image.new("RGB", (620, 1100), (246, 244, 236))
    d = ImageDraw.Draw(paper)
    d.text((170, 40), "SUPERMARCHÉ DU CENTRE", fill="black", font=font(34))
    lines = [
        ("Baguette", "1,20"),
        ("Lait demi-écrémé", "1,05"),
        ("Tomates 1kg", "3,49"),
        ("Café moulu", "4,90"),
        ("Pâtes 500g", "0,99"),
        ("Fromage râpé", "2,35"),
        ("Pommes", "2,80"),
    ]
    for i, (a, p) in enumerate(lines):
        d.text((50, 160 + i * 70), a, fill="black", font=font(32))
        d.text((480, 160 + i * 70), p, fill="black", font=font(32))
    d.text((50, 720), "TOTAL EUR            16,78", fill="black", font=font(40))
    d.text((50, 820), "CB  **** 4821   14/05/2024 18:12", fill="black", font=font(28))
    paper = paper.rotate(7, expand=True, fillcolor=(0, 0, 0))
    mask = paper.convert("L").point(lambda v: 255 if v > 10 else 0)
    bg.paste(paper, (300, 250), mask)
    return bg


def meme(seed: int = 0) -> Image.Image:
    img = Image.new("RGB", (1080, 1080), (255, 200, 40))
    d = ImageDraw.Draw(img)
    d.ellipse([290, 260, 790, 760], fill=(255, 235, 120), outline="black", width=12)
    d.ellipse([420, 420, 470, 490], fill="black")
    d.ellipse([610, 420, 660, 490], fill="black")
    d.arc([400, 480, 680, 660], 20, 160, fill="black", width=14)
    d.text((140, 60), "QUAND C'EST ENFIN VENDREDI", fill="black", font=font(64), stroke_width=3, stroke_fill="white")
    d.text((240, 900), "Bon week-end à tous !!", fill="black", font=font(60), stroke_width=3, stroke_fill="white")
    return img


def save_jpeg(img: Image.Image, path: Path, when: datetime | None, **kw) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if when:
        img.save(path, "JPEG", quality=90, exif=exif_for(when, **kw))
    else:
        img.save(path, "JPEG", quality=90)


# --- Synthetic camera RAW files -------------------------------------------------------------------------------
# Real RAW sensor data cannot be faked, but the containers can: what PhotoSift reads (metadata, embedded preview)
# sits exactly where the cameras put it.

RAW_CAMERAS = {
    ".CR2": ("Canon", "Canon EOS 5D Mark III"),  # 2012
    ".CR3": ("Canon", "Canon EOS R6"),  # 2020
    ".NEF": ("NIKON CORPORATION", "NIKON D750"),  # 2014
    ".NRW": ("NIKON", "COOLPIX P7800"),  # 2013
    ".ARW": ("SONY", "ILCE-7M3"),  # 2018
    ".SR2": ("SONY", "DSLR-A900"),  # 2008
}


def _preview_jpeg(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, "JPEG", quality=88)
    return buf.getvalue()


def _box(kind: bytes, payload: bytes) -> bytes:
    return struct.pack(">I4s", 8 + len(payload), kind) + payload


def raw_bytes(img: Image.Image, ext: str, when: datetime, orientation: int = 1) -> bytes:
    """A RAW-shaped file: TIFF container (CR2/NEF/ARW/…) or ISO-BMFF (CR3) with EXIF and an embedded preview."""
    make, model = RAW_CAMERAS[ext.upper()]
    exif = exif_for(when, make=make, model=model)
    exif[ExifTags.Base.Orientation] = orientation
    stored = img
    if orientation == 6:  # cameras store the sensor-oriented preview and flag the rotation
        stored = img.transpose(Image.Transpose.ROTATE_90)
    if ext.upper() == ".CR3":
        ifd0 = Image.Exif()
        for tag in (ExifTags.Base.Make, ExifTags.Base.Model, ExifTags.Base.Orientation, ExifTags.Base.DateTime):
            ifd0[tag] = exif[tag]
        sub = Image.Exif()
        sub[ExifTags.Base.DateTimeOriginal] = when.strftime("%Y:%m:%d %H:%M:%S")
        canon = (
            _box(b"CNCV", b"CanonCR3_001/00.10.00/00.00.00")
            + _box(b"CMT1", ifd0.tobytes()[6:])
            + _box(b"CMT2", sub.tobytes()[6:])
            + _box(b"THMB", b"\x00" * 16 + _preview_jpeg(stored.resize((160, 120))))
        )
        moov = _box(b"moov", _box(b"uuid", bytes.fromhex("85c0b687820f11e08111f4ce462b6a48") + canon))
        prvw = _box(b"PRVW", b"\x00" * 16 + _preview_jpeg(stored))
        preview = _box(b"uuid", bytes.fromhex("eaf42b5e1c984b88b9fbb7dc406e4d16") + b"\x00" * 8 + prvw)
        return _box(b"ftyp", b"crx \x00\x00\x00\x01crx isom") + moov + preview + _box(b"mdat", os.urandom(4096))
    buf = io.BytesIO()
    stored.resize((160, 120)).save(buf, "TIFF", exif=exif)  # IFD0 thumbnail + EXIF, like the real thing
    return buf.getvalue() + _preview_jpeg(stored) + os.urandom(4096)  # then the large preview and "sensor data"


def save_raw(img: Image.Image, path: Path, when: datetime, orientation: int = 1) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(raw_bytes(img, path.suffix, when, orientation))


def build(root: Path) -> dict[str, str]:
    if root.exists():
        shutil.rmtree(root)
    root.mkdir(parents=True)
    expected: dict[str, str] = {}
    photos = real_photos() or [scene(i) for i in range(8)]
    photos = [
        p if max(p.size) >= 1000 else p.resize((p.width * 2, p.height * 2), Image.Resampling.LANCZOS) for p in photos
    ]
    base = datetime(2023, 7, 14, 10, 0, 0)

    # Camera roll photos spread over 2023–2024
    for i, img in enumerate(photos[:10]):
        when = base + timedelta(days=37 * i, hours=i)
        rel = f"DCIM/100APPLE/IMG_{1000 + i}.JPG"
        save_jpeg(img, root / rel, when)
        expected[rel] = "photo"
    for i in range(3):  # synthetic landscapes with a different camera, in a holiday folder
        when = datetime(2023, 8, 2 + i, 15, 30)
        rel = f"2023/Vacances Bretagne/DSC_{4200 + i}.jpg"
        save_jpeg(scene(10 + i), root / rel, when, make="SONY", model="ILCE-7M3")
        expected[rel] = "photo"

    # Blurry shots
    for i, radius in enumerate((7, 12)):
        when = base + timedelta(days=37 * i, hours=i, seconds=40)
        rel = f"DCIM/100APPLE/IMG_{1100 + i}.JPG"
        save_jpeg(photos[i].filter(ImageFilter.GaussianBlur(radius)), root / rel, when)
        expected[rel] = "blurry"

    # Burst near-duplicate (a few seconds later, slightly brighter and shifted) and an exact copy
    burst = photos[2].crop((6, 4, photos[2].width, photos[2].height)).point(lambda v: min(255, int(v * 1.04)))
    rel = "DCIM/100APPLE/IMG_1202.JPG"
    save_jpeg(burst.filter(ImageFilter.GaussianBlur(1.2)), root / rel, base + timedelta(days=74, hours=2, seconds=3))
    expected[rel] = "duplicate"
    rel = "Backup téléphone/IMG_1003.JPG"
    (root / rel).parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(root / "DCIM/100APPLE/IMG_1003.JPG", root / rel)
    expected[rel] = "duplicate"

    # Screenshots: named, iOS-style unnamed PNG, macOS web capture
    rel = "Screenshots/Screenshot 2024-03-02 at 10.11.12.png"
    (root / rel).parent.mkdir(parents=True, exist_ok=True)
    chat_screenshot(seed=1).save(root / rel)
    expected[rel] = "screenshot"
    rel = "DCIM/100APPLE/IMG_1300.PNG"
    chat_screenshot((1290, 2796), seed=2).save(root / rel)
    expected[rel] = "screenshot"
    rel = "Capture d'écran 2024-01-20 à 09.30.00.png"
    web_screenshot().save(root / rel)
    expected[rel] = "screenshot"

    # Photo of a screen (camera EXIF, looks like a photo to simple heuristics)
    rel = "DCIM/100APPLE/IMG_1400.JPG"
    save_jpeg(screen_photo(web_screenshot()), root / rel, datetime(2024, 2, 11, 21, 5))
    expected[rel] = "screen_photo"

    # Accidental pocket shot
    rel = "DCIM/100APPLE/IMG_1500.JPG"
    dark = np.random.default_rng(5).normal(8, 3, (1200, 1600, 3)).clip(0, 255).astype(np.uint8)
    save_jpeg(Image.fromarray(dark), root / rel, datetime(2024, 4, 1, 12, 0, 5))
    expected[rel] = "accidental"

    # Receipt and meme
    rel = "DCIM/100APPLE/IMG_1600.JPG"
    save_jpeg(receipt_photo(), root / rel, datetime(2024, 5, 14, 18, 13))
    expected[rel] = "ephemeral"
    rel = "WhatsApp Images/IMG-20240105-WA0003.jpg"
    save_jpeg(meme(), root / rel, None)
    expected[rel] = "meme"

    # Camera RAW: Canon (CR2/CR3 with its JPEG companion), Nikon, Sony; one blurry and one shot in portrait
    save_raw(photos[3 % len(photos)], root / "DCIM/100CANON/IMG_2001.CR3", datetime(2024, 7, 2, 9, 15))
    save_jpeg(
        photos[3 % len(photos)],
        root / "DCIM/100CANON/IMG_2001.JPG",
        datetime(2024, 7, 2, 9, 15),
        make="Canon",
        model="Canon EOS R6",
    )
    expected["DCIM/100CANON/IMG_2001.CR3"] = "photo"
    expected["DCIM/100CANON/IMG_2001.JPG"] = "photo"
    save_raw(scene(21), root / "RAW/2012/_MG_0420.CR2", datetime(2012, 9, 8, 16, 40))
    expected["RAW/2012/_MG_0420.CR2"] = "photo"
    save_raw(scene(22), root / "RAW/2016/DSC_0815.NEF", datetime(2016, 5, 4, 10, 20, 30), orientation=6)
    expected["RAW/2016/DSC_0815.NEF"] = "photo"
    save_raw(scene(23).filter(ImageFilter.GaussianBlur(10)), root / "RAW/2019/DSC01234.ARW", datetime(2019, 3, 3, 12))
    expected["RAW/2019/DSC01234.ARW"] = "blurry"
    save_raw(scene(24), root / "RAW/2013/DSCN0007.NRW", datetime(2013, 6, 1, 8, 0))
    expected["RAW/2013/DSCN0007.NRW"] = "photo"
    save_raw(scene(25), root / "RAW/2009/DSC00042.SR2", datetime(2009, 12, 24, 20, 0))
    expected["RAW/2009/DSC00042.SR2"] = "photo"

    # Videos (when ffmpeg is present)
    if shutil.which("ffmpeg"):
        rel = "DCIM/100APPLE/IMG_1700.MOV"
        _video(root / rel, "testsrc2=size=1280x720:rate=30", "2024-06-21T19:30:00Z")
        expected[rel] = "video"
        rel = "Screenshots/ScreenRecording_2024-06-02.mp4"
        _video(root / rel, "smptebars=size=1170x2532:rate=30", None)
        expected[rel] = "screenshot"
        # an iPhone Live Photo: the still and its short video, same name
        still = root / "DCIM/100APPLE/IMG_1800.HEIC"
        photos[4 % len(photos)].save(still, "HEIF", quality=85, exif=exif_for(datetime(2024, 8, 15, 11, 0)))
        expected["DCIM/100APPLE/IMG_1800.HEIC"] = "photo"
        _video(root / "DCIM/100APPLE/IMG_1800.MOV", "testsrc2=size=1280x720:rate=30", "2024-08-15T09:00:00Z")
        expected["DCIM/100APPLE/IMG_1800.MOV"] = "live_motion"
        # a one-second video started by mistake
        _video(root / "DCIM/100APPLE/IMG_1801.MOV", "testsrc2=size=1280x720:rate=30", "2024-08-15T09:05:00Z", 1)
        expected["DCIM/100APPLE/IMG_1801.MOV"] = "accidental"

    # Technical junk: an empty file and a sticker-sized image
    (root / "DCIM/100APPLE/IMG_1802.JPG").write_bytes(b"")
    expected["DCIM/100APPLE/IMG_1802.JPG"] = "junk"
    meme().resize((128, 128)).save(root / "WhatsApp Images/STK-20240105-WA0007.webp")
    expected["WhatsApp Images/STK-20240105-WA0007.webp"] = "junk"

    (root / "notes.txt").write_text("not a photo")
    (root / "expected.json").write_text(json.dumps(expected, indent=1, ensure_ascii=False))
    return expected


def _video(path: Path, src: str, created: str | None, seconds: float = 2) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    cmd = ["ffmpeg", "-v", "quiet", "-y", "-f", "lavfi", "-i", src, "-t", str(seconds), "-pix_fmt", "yuv420p"]
    if created:
        cmd += ["-metadata", f"creation_time={created}"]
    subprocess.run([*cmd, str(path)], check=True, timeout=120)


if __name__ == "__main__":
    out = Path(sys.argv[1] if len(sys.argv) > 1 else "sample-library")
    exp = build(out)
    print(f"{len(exp)} media files in {out}")
