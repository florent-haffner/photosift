"""Reading media: type detection, capture date, EXIF facts, thumbnails and video key frames."""

from __future__ import annotations

import io
import json
import re
import shutil
import subprocess
import tempfile
from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path, PurePosixPath

from PIL import ExifTags, Image, ImageOps

from .raw import RAW_FORMATS, camera_name, read_raw

try:
    from pillow_heif import register_heif_opener

    register_heif_opener()
    HEIF = True
except ImportError:  # pragma: no cover - optional
    HEIF = False

Image.MAX_IMAGE_PIXELS = 400_000_000

IMAGE_EXT = {".jpg", ".jpeg", ".png", ".heic", ".heif", ".webp", ".gif", ".bmp", ".tif", ".tiff", ".avif"}
RAW_EXT = set(RAW_FORMATS)
VIDEO_EXT = {".mp4", ".mov", ".m4v", ".avi", ".mkv", ".3gp", ".mts", ".m2ts", ".webm", ".wmv"}


def kind_of(name: str) -> str | None:
    ext = PurePosixPath(name).suffix.lower()
    if ext in IMAGE_EXT:
        return "image"
    if ext in RAW_EXT:
        return "raw"
    if ext in VIDEO_EXT:
        return "video"
    return None


def is_media(name: str) -> bool:
    return kind_of(name) is not None


def ffmpeg_available() -> bool:
    return shutil.which("ffmpeg") is not None and shutil.which("ffprobe") is not None


# --- Dates ----------------------------------------------------------------------------------------------

_NAME_DATE = [
    # IMG_20230514_181530, VID-20230514-WA0001, PXL_20230514_181530123, Screenshot_2023-05-14-18-15-30
    re.compile(
        r"(?<!\d)(20\d{2}|19\d{2})[-_.]?(0[1-9]|1[0-2])[-_.]?(0[1-9]|[12]\d|3[01])"
        r"(?:[-_ T.]?([01]\d|2[0-3])[-_.h:]?([0-5]\d)[-_.m:]?([0-5]\d)\d{0,3})?(?!\d)"
    ),
]


def date_from_name(name: str) -> datetime | None:
    stem = PurePosixPath(name).stem
    for pattern in _NAME_DATE:
        m = pattern.search(stem)
        if not m:
            continue
        y, mo, d, h, mi, s = m.groups()
        try:
            dt = datetime(int(y), int(mo), int(d), int(h or 0), int(mi or 0), int(s or 0))
        except ValueError:
            continue
        if 1990 <= dt.year <= datetime.now().year + 1:
            return dt
    return None


def _parse_exif_date(value) -> datetime | None:
    if not value:
        return None
    text = str(value).strip().replace("\x00", "")
    for fmt in ("%Y:%m:%d %H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y:%m:%d %H:%M", "%Y-%m-%dT%H:%M:%S"):
        try:
            dt = datetime.strptime(text[:19], fmt)
        except ValueError:
            continue
        if dt.year >= 1980:
            return dt
    return None


# --- Images ---------------------------------------------------------------------------------------------


@dataclass
class MediaInfo:
    width: int = 0
    height: int = 0
    taken_at: datetime | None = None
    date_source: str = "mtime"  # exif | video | name | mtime
    camera: str = ""
    software: str = ""
    user_comment: str = ""
    has_gps: bool = False
    duration: float = 0.0
    fmt: str = ""
    extra: dict = field(default_factory=dict)


# Largest preview we ever need (the 1280 px viewer image); analysis works on 512 px.
WORKING_SIZE = 1280


def read_image(data: bytes) -> tuple[Image.Image, MediaInfo]:
    """Open an image from bytes, applying EXIF orientation, and extract what we need from its metadata.

    JPEGs are decoded directly at reduced scale (DCT scaling: 1/2, 1/4 or 1/8, never below WORKING_SIZE), which
    halves the time per photo on 12 MP files. The reported width and height stay those of the original.
    """
    img = Image.open(io.BytesIO(data))
    info = MediaInfo(fmt=(img.format or "").lower())
    original = img.size
    if img.format == "JPEG":
        img.draft(img.mode, (WORKING_SIZE, WORKING_SIZE))
    try:
        exif = img.getexif()
    except Exception:
        exif = None
    if exif:
        base = {ExifTags.TAGS.get(k, k): v for k, v in exif.items()}
        try:
            sub = {ExifTags.TAGS.get(k, k): v for k, v in exif.get_ifd(ExifTags.IFD.Exif).items()}
        except Exception:
            sub = {}
        try:
            info.has_gps = bool(exif.get_ifd(ExifTags.IFD.GPSInfo))
        except Exception:
            info.has_gps = False
        info.taken_at = (
            _parse_exif_date(sub.get("DateTimeOriginal"))
            or _parse_exif_date(sub.get("DateTimeDigitized"))
            or _parse_exif_date(base.get("DateTime"))
        )
        if info.taken_at:
            info.date_source = "exif"
        make, model = str(base.get("Make", "")).strip("\x00 "), str(base.get("Model", "")).strip("\x00 ")
        info.camera = camera_name(make, model)
        info.software = str(base.get("Software", "")).strip("\x00 ")
        comment = sub.get("UserComment", b"")
        if isinstance(comment, bytes):
            comment = comment.replace(b"\x00", b"").decode("ascii", "ignore")
        info.user_comment = str(comment).replace("ASCII", "").strip()
    # PNG text chunks: macOS writes "XML:com.adobe.xmp" with "Screenshot" in UserComment
    xmp = img.info.get("XML:com.adobe.xmp") or img.info.get("xmp") or b""
    if isinstance(xmp, bytes):
        xmp = xmp.decode("utf-8", "ignore")
    if "Screenshot" in xmp:
        info.user_comment = (info.user_comment + " Screenshot").strip()
    if img.info.get("Software") and not info.software:
        info.software = str(img.info["Software"])
    img = ImageOps.exif_transpose(img)
    w, h = original
    if (img.width > img.height) != (w > h):  # rotated by its EXIF orientation
        w, h = h, w
    info.width, info.height = w, h
    return img, info


def thumbnail(img: Image.Image, size: int) -> Image.Image:
    img = img.copy()
    if img.mode in ("RGBA", "LA", "P"):
        img = img.convert("RGBA")
        bg = Image.new("RGB", img.size, (255, 255, 255))
        bg.paste(img, mask=img.split()[-1])
        img = bg
    elif img.mode != "RGB":
        img = img.convert("RGB")
    img.thumbnail((size, size), Image.Resampling.LANCZOS)
    return img


# --- Videos ---------------------------------------------------------------------------------------------


def probe_video(path: Path) -> MediaInfo:
    info = MediaInfo(date_source="mtime")
    if not ffmpeg_available():
        return info
    try:
        out = subprocess.run(
            ["ffprobe", "-v", "quiet", "-print_format", "json", "-show_format", "-show_streams", str(path)],
            capture_output=True,
            text=True,
            timeout=30,
        ).stdout
        meta = json.loads(out or "{}")
    except subprocess.SubprocessError, json.JSONDecodeError, OSError:
        return info
    fmt = meta.get("format", {})
    info.duration = float(fmt.get("duration") or 0)
    tags = {k.lower(): v for k, v in (fmt.get("tags") or {}).items()}
    for stream in meta.get("streams", []):
        if stream.get("codec_type") == "video":
            info.width, info.height = int(stream.get("width") or 0), int(stream.get("height") or 0)
            rotation = str((stream.get("tags") or {}).get("rotate", ""))
            for side in stream.get("side_data_list") or []:
                rotation = str(side.get("rotation", rotation))
            if rotation.strip("-") in ("90", "270"):
                info.width, info.height = info.height, info.width
            tags.update({k.lower(): v for k, v in (stream.get("tags") or {}).items() if k.lower() not in tags})
            break
    created = tags.get("com.apple.quicktime.creationdate") or tags.get("creation_time")
    if created:
        try:
            dt = datetime.fromisoformat(created.replace("Z", "+00:00"))
            if dt.tzinfo:
                dt = dt.astimezone().replace(tzinfo=None)
            if dt.year >= 1990:
                info.taken_at, info.date_source = dt, "video"
        except ValueError:
            pass
    info.camera = tags.get("com.apple.quicktime.model", "") or tags.get("model", "")
    info.software = tags.get("com.apple.quicktime.software", "") or tags.get("encoder", "")
    info.fmt = (fmt.get("format_name") or "").split(",")[0]
    return info


def video_frame(path: Path, duration: float) -> Image.Image | None:
    """A representative frame (10% in, at most 3 s) for thumbnails and for Claude to look at."""
    if not ffmpeg_available():
        return None
    at = max(0.0, min(duration * 0.1, 3.0)) if duration else 0.0
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "frame.jpg"
        try:
            subprocess.run(
                [
                    "ffmpeg",
                    "-v",
                    "quiet",
                    "-y",
                    "-ss",
                    f"{at:.2f}",
                    "-i",
                    str(path),
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale='min(1024,iw)':-2",
                    str(out),
                ],
                capture_output=True,
                timeout=60,
                check=False,
            )
            if out.exists():
                with Image.open(out) as frame:
                    return frame.convert("RGB").copy()
        except subprocess.SubprocessError, OSError:
            return None
    return None


def read_raw_file(data: bytes) -> tuple[Image.Image | None, MediaInfo]:
    """RAW counterpart of `read_image`: preview from the embedded JPEG, metadata from the RAW itself."""
    img, meta = read_raw(data)
    info = MediaInfo(fmt="raw", camera=camera_name(meta["make"], meta["model"]))
    if meta["taken_at"]:
        info.taken_at, info.date_source = meta["taken_at"], "exif"
    if img is not None:
        info.width, info.height = img.size
    return img, info
