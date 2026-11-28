"""Camera RAW files: metadata and a preview image, without full demosaicing.

Covers the formats of the last 15 years from the three big brands, plus the other common ones:

- Canon: CR2 (2004–2018 bodies, still current on some), CR3 (EOS M50 / R and later, 2018+), CRW (older)
- Nikon: NEF (DSLRs and Z mirrorless), NRW (Coolpix)
- Sony: ARW (α / NEX / RX), SR2 and SRF (early bodies)
- also DNG, ORF, RW2, RAF, PEF

Metadata comes from our own small reader (TIFF structure for CR2/NEF/ARW/…, ISO-BMFF boxes for CR3), so dates and
camera names do not depend on LibRaw. The preview is the JPEG the camera embeds in every RAW (full size or close on
modern bodies), extracted with LibRaw (`rawpy`); if LibRaw is missing or does not know the body yet, we fall back to
scanning the file for the largest embedded JPEG, and only then to a half-size demosaic.
"""

from __future__ import annotations

import io
import struct
from datetime import datetime

from PIL import ExifTags, Image, ImageOps

RAW_FORMATS = {
    ".cr2": "Canon",
    ".cr3": "Canon",
    ".crw": "Canon",
    ".nef": "Nikon",
    ".nrw": "Nikon",
    ".arw": "Sony",
    ".sr2": "Sony",
    ".srf": "Sony",
    ".dng": "",
    ".orf": "Olympus",
    ".rw2": "Panasonic",
    ".raf": "Fujifilm",
    ".pef": "Pentax",
}

CANON_UUID = bytes.fromhex("85c0b687820f11e08111f4ce462b6a48")
_CONTAINERS = {b"moov", b"trak", b"mdia", b"minf", b"stbl", b"uuid"}


def camera_name(make: str, model: str) -> str:
    """'NIKON CORPORATION' + 'NIKON Z 6_2' -> 'NIKON Z 6_2'; 'Canon' + 'Canon EOS R5' -> 'Canon EOS R5'."""
    make, model = make.strip("\x00 "), model.strip("\x00 ")
    if not make:
        return model
    if not model:
        return make
    brand = make.split()[0].lower()
    return model if model.lower().startswith(brand) else f"{make.split()[0].title()} {model}"


def _exif_date(value) -> datetime | None:
    if not value:
        return None
    try:
        dt = datetime.strptime(str(value).strip("\x00 ")[:19], "%Y:%m:%d %H:%M:%S")
    except ValueError:
        return None
    return dt if dt.year >= 1990 else None


# --- metadata ----------------------------------------------------------------------------------------------


def _tiff_exif(tiff: bytes) -> Image.Exif | None:
    exif = Image.Exif()
    try:
        exif.load(tiff)
    except Exception:
        return None
    return exif


def _cr3_boxes(data: bytes, start: int = 0, end: int | None = None, depth: int = 0) -> dict[bytes, bytes]:
    """Collect the Canon CMT1..CMT4 metadata boxes of a CR3 (ISO base media file)."""
    end = len(data) if end is None else end
    found: dict[bytes, bytes] = {}
    pos = start
    while pos + 8 <= end and depth < 6:
        size, kind = struct.unpack(">I4s", data[pos : pos + 8])
        header = 8
        if size == 1:
            size = struct.unpack(">Q", data[pos + 8 : pos + 16])[0]
            header = 16
        elif size == 0:
            size = end - pos
        if size < header or pos + size > end:
            break
        body = pos + header
        if kind in (b"CMT1", b"CMT2", b"CMT3", b"CMT4"):
            found[kind] = data[body : pos + size]
        elif kind == b"uuid":
            if data[body : body + 16] == CANON_UUID:
                found.update(_cr3_boxes(data, body + 16, pos + size, depth + 1))
        elif kind in _CONTAINERS:
            found.update(_cr3_boxes(data, body, pos + size, depth + 1))
        pos += size
    return found


def read_metadata(data: bytes) -> dict:
    """Make, model, capture date and orientation of a RAW file, from its own metadata."""
    out = {"make": "", "model": "", "taken_at": None, "orientation": 1}
    base: dict = {}
    sub: dict = {}
    if data[:4] in (b"II*\x00", b"MM\x00*", b"IIRO", b"IIU\x00"):  # TIFF family: CR2, NEF, ARW, DNG, ORF, RW2…
        exif = _tiff_exif(data[:4].replace(b"IIRO", b"II*\x00").replace(b"IIU\x00", b"II*\x00") + data[4:])
        if exif:
            base = dict(exif.items())
            try:
                sub = dict(exif.get_ifd(ExifTags.IFD.Exif).items())
            except Exception:
                sub = {}
    elif data[4:8] == b"ftyp" and data[8:12] in (b"crx ", b"cr3 "):  # Canon CR3
        boxes = _cr3_boxes(data[: 4 * 1024 * 1024])
        if b"CMT1" in boxes and (exif := _tiff_exif(boxes[b"CMT1"])):
            base = dict(exif.items())
        if b"CMT2" in boxes and (exif := _tiff_exif(boxes[b"CMT2"])):
            sub = dict(exif.items())
    elif data[:4] == b"FUJI":  # RAF: an embedded JPEG carries the EXIF
        pass
    out["make"] = str(base.get(ExifTags.Base.Make, "")).strip("\x00 ")
    out["model"] = str(base.get(ExifTags.Base.Model, "")).strip("\x00 ")
    out["taken_at"] = (
        _exif_date(sub.get(ExifTags.Base.DateTimeOriginal))
        or _exif_date(sub.get(ExifTags.Base.DateTimeDigitized))
        or _exif_date(base.get(ExifTags.Base.DateTime))
    )
    try:
        out["orientation"] = int(base.get(ExifTags.Base.Orientation, 1) or 1)
    except (TypeError, ValueError):
        out["orientation"] = 1
    return out


# --- preview -----------------------------------------------------------------------------------------------


def _largest_embedded_jpeg(data: bytes) -> Image.Image | None:
    best, best_px = None, 0
    pos = data.find(b"\xff\xd8\xff")
    tries = 0
    while pos != -1 and tries < 64:
        tries += 1
        try:
            candidate = Image.open(io.BytesIO(data[pos:]))
            if candidate.format == "JPEG":
                px = candidate.width * candidate.height
                if px > best_px:
                    best, best_px = pos, px
        except Exception:
            pass
        pos = data.find(b"\xff\xd8\xff", pos + 3)
    if best is None:
        return None
    img = Image.open(io.BytesIO(data[best:]))
    img.load()
    return img


def _with_rawpy(data: bytes) -> Image.Image | None:
    try:
        import rawpy
    except ImportError:
        return None
    try:
        with rawpy.imread(io.BytesIO(data)) as raw:
            try:
                thumb = raw.extract_thumb()
                if thumb.format == rawpy.ThumbFormat.JPEG:
                    img = Image.open(io.BytesIO(thumb.data))
                    img.load()
                    return img
                return Image.fromarray(thumb.data)
            except (rawpy.LibRawNoThumbnailError, rawpy.LibRawUnsupportedThumbnailError):
                rgb = raw.postprocess(half_size=True, use_camera_wb=True, output_bps=8)
                return Image.fromarray(rgb)
    except Exception:  # unknown body, truncated file…
        return None


def read_raw(data: bytes) -> tuple[Image.Image | None, dict]:
    """Return (upright preview or None, metadata dict)."""
    meta = read_metadata(data)
    img = _with_rawpy(data) or _largest_embedded_jpeg(data)
    if img is None:
        return None, meta
    # Embedded previews often carry no orientation of their own: use the RAW's.
    try:
        own = img.getexif().get(ExifTags.Base.Orientation)
    except Exception:
        own = None
    if own:
        img = ImageOps.exif_transpose(img)
    elif meta["orientation"] in (3, 6, 8):
        img = img.transpose(
            {3: Image.Transpose.ROTATE_180, 6: Image.Transpose.ROTATE_270, 8: Image.Transpose.ROTATE_90}[
                meta["orientation"]
            ]
        )
    if img.mode != "RGB":
        img = img.convert("RGB")
    return img, meta
