#!/usr/bin/env python3
"""Download a small, freely licensed test library from the Internet, to try PhotoSift without your own photos.

- Openverse (openly licensed images, mostly hosted on Flickr): camera photos, screenshots, photos of screens,
  receipts, documents, memes, blurry and dark shots, found with its search API. Each kind lands in a folder that looks
  like a real library (DCIM, Screenshots, WhatsApp…). `--source commons` uses Wikimedia Commons instead (1920 px
  renditions; Commons limits bots hard and answers 429 after a few dozen files).
- raw.pixls.us: a few CC0 RAW files from Canon, Nikon and Sony cameras of the last 15 years (checked by SHA-256).

Everything is recorded in `manifest.json` next to the files: source page, licence, author and the category the search
was meant to find (`expected`). That hint comes from a search query, not from a human, so it is a guide for
calibration, not ground truth.

    python3 scripts/fetch_samples.py                    # ~25 images per kind + 9 RAW files into ./samples
    python3 scripts/fetch_samples.py --per-kind 60 --raw 0 --out ~/Pictures/photosift-samples
    python3 scripts/fetch_samples.py --dry-run          # list what would be downloaded

Standard library only. Downloads are throttled (Wikimedia asks for it) and resumable: files already there are kept.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import signal
import json
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

UA = "PhotoSiftSampleFetcher/0.3 (photo-library test set; one request at a time)"
COMMONS = "https://commons.wikimedia.org/w/api.php"
RPU_INDEX = "https://raw.pixls.us/json/getrepository.php?set=all"
THUMB = 1920  # a standard Wikimedia thumbnail width
EXTENSIONS = {"image/jpeg": ".jpg", "image/png": ".png", "image/webp": ".webp", "image/heic": ".heic"}

# kind -> (folder in the test library, Commons searches, expected PhotoSift category, camera metadata wanted)
# camera: True = only real camera shots (EXIF Make), False = only files without camera data, None = either.
KINDS: dict[str, tuple[str, list[str], str, bool | None]] = {
    "people": ("DCIM/100CANON", ["family photo", "friends party", "children playing", "wedding guests"], "photo", True),
    "places": ("DCIM/101CANON", ["mountain landscape", "city street", "beach holiday", "lake sunset"], "photo", True),
    "things": ("DCIM/102CANON", ["cat", "dog", "food plate restaurant", "flower garden"], "photo", True),
    "screenshots": ("Screenshots", ["android screenshot", "iphone screenshot", "smartphone app screenshot"], "screenshot", False),
    "desktop": ("Screenshots/Desktop", ["windows desktop screenshot", "web browser screenshot", "linux desktop screenshot"], "screenshot", False),
    "screen_photos": ("DCIM/103APPLE", ["computer monitor screen", "television screen", "laptop screen"], "screen_photo", True),
    "receipts": ("DCIM/104APPLE", ["receipt", "cash register receipt", "price tag"], "ephemeral", True),
    "timetables": ("DCIM/105APPLE", ["bus timetable", "parking sign", "restaurant menu board"], "ephemeral", True),
    "documents": ("Documents", ["identity card specimen", "handwritten letter", "certificate document"], "document", None),
    "memes": ("WhatsApp/Media/WhatsApp Images", ["internet meme", "image macro meme", "sticker emoji"], "meme", False),
    "blurry": ("DCIM/106APPLE", ["out of focus", "motion blur", "blurred photo"], "blurry", True),
    "dark": ("DCIM/107APPLE", ["underexposed", "dark night photo"], "accidental", True),
}

# (make, model) pairs on raw.pixls.us: one RAW file each, newest first in each brand.
RAW_CAMERAS = [
    ("Canon", "EOS R5"), ("Canon", "EOS 5D Mark IV"), ("Canon", "EOS 7D"),
    ("Nikon", "Z 6"), ("Nikon", "D850"), ("Nikon", "D7000"),
    ("Sony", "ILCE-7M3"), ("Sony", "ILCE-6000"), ("Sony", "NEX-5N"),
]


def get(url: str, params: dict | None = None, retries: int = 6) -> bytes:
    if params:
        url = f"{url}?{urllib.parse.urlencode(params)}"
    delay = 5.0
    for attempt in range(retries):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": UA})
            with urllib.request.urlopen(req, timeout=120) as r:
                return r.read()
        except urllib.error.HTTPError as e:
            if e.code not in (429, 500, 502, 503, 504) or attempt == retries - 1:
                raise
            delay = min(30.0, max(delay, float(e.headers.get("Retry-After") or 0)))
        except (urllib.error.URLError, TimeoutError):
            if attempt == retries - 1:
                raise
        time.sleep(delay)
        delay *= 2
    raise RuntimeError("unreachable")


def commons_search(query: str, limit: int, camera: bool | None) -> list[dict]:
    data = json.loads(
        get(
            COMMONS,
            {
                "action": "query",
                "format": "json",
                "generator": "search",
                "gsrsearch": f"{query} filemime:image/{'jpeg' if camera else 'png' if camera is False else 'jpeg'}"
                if camera is not None
                else f"{query} filetype:bitmap",
                "gsrnamespace": 6,
                "gsrlimit": limit,
                "prop": "imageinfo",
                "iiprop": "url|size|mime|extmetadata|commonmetadata",
                "iiurlwidth": THUMB,
                "iiextmetadatafilter": "LicenseShortName|Artist|DateTimeOriginal",
            },
        )
    )
    out = []
    for page in data.get("query", {}).get("pages", {}).values():
        info = (page.get("imageinfo") or [{}])[0]
        if info.get("mime") not in EXTENSIONS or not info.get("url"):
            continue
        exif = {m.get("name"): m.get("value") for m in info.get("commonmetadata") or []}
        has_camera = bool(exif.get("Make"))
        if camera is not None and has_camera != camera:
            continue
        meta = info.get("extmetadata", {})
        out.append(
            {
                "title": page["title"].removeprefix("File:"),
                "page": info.get("descriptionurl"),
                # Wikimedia serves bots its standard thumbnail sizes only (https://w.wiki/GHai); the original
                # is used when it is already that small.
                "url": standard_url(info),
                "taken": exif.get("DateTimeOriginal") or exif.get("DateTime") or "",
                "camera": f"{exif.get('Make', '')} {exif.get('Model', '')}".strip(),
                "mime": info["mime"],
                "license": meta.get("LicenseShortName", {}).get("value", ""),
                "artist": re.sub(r"<[^>]+>", "", meta.get("Artist", {}).get("value", "")).strip()[:120],
            }
        )
    return out


STANDARD_WIDTHS = (500, 960, 1280, 1920)


OPENVERSE = "https://api.openverse.org/v1/images/"


def openverse_search(query: str, limit: int, camera: bool | None) -> list[dict]:
    """Openverse (openly licensed images, mostly hosted on Flickr): no bot limits on the downloads."""
    data = json.loads(get(OPENVERSE, {"q": query, "page_size": min(limit, 20), "mature": "false"}))
    out = []
    for r in data.get("results", []):
        url = r.get("url") or ""
        ext = url.rsplit(".", 1)[-1].lower()
        mime = {"jpg": "image/jpeg", "jpeg": "image/jpeg", "png": "image/png"}.get(ext)
        if not mime or "wikimedia.org" in url:
            continue
        out.append(
            {
                "title": r.get("title") or r["id"],
                "page": r.get("foreign_landing_url") or url,
                "url": url,
                "mime": mime,
                "license": f"CC {r.get('license', '').upper()} {r.get('license_version') or ''}".strip(),
                "artist": (r.get("creator") or "")[:120],
                "taken": "",
            }
        )
    return out


def standard_url(info: dict) -> str:
    """A thumbnail at a standard width (bots may not fetch originals); a smaller image gets the largest width below
    its own, built with the thumbnail URL pattern since the API hands back the original for those."""
    thumb = info.get("thumburl") or ""
    if thumb and thumb != info["url"]:
        return thumb
    width = info.get("width") or 0
    fits = [w for w in STANDARD_WIDTHS if w < width]
    if not fits or "/commons/" not in info["url"]:
        return info["url"]
    head, name = info["url"].rsplit("/", 1)
    return f"{head.replace('/commons/', '/commons/thumb/', 1)}/{name}/{fits[-1]}px-{name}"


def set_date(path: Path, taken: str) -> None:
    """Thumbnails lose the EXIF block: give the file the capture date as its modification time instead."""
    import datetime

    try:
        t = datetime.datetime.strptime(str(taken)[:19], "%Y:%m:%d %H:%M:%S").timestamp()
    except ValueError:
        return
    os.utime(path, (t, t))


def safe_name(title: str, mime: str) -> str:
    stem = re.sub(r"[^\w.\- ()]+", "_", Path(title).stem).strip(" ._")[:80] or "image"
    return stem + EXTENSIONS[mime]


def fetch_commons(
    out: Path, per_kind: int, dry_run: bool, manifest: dict, delay: float = 1.0, source: str = "openverse"
) -> None:
    search = openverse_search if source == "openverse" else commons_search
    seen: set[str] = {e.get("page") for e in manifest.values()}
    for kind, (folder, queries, expected, camera) in KINDS.items():
        picked: list[dict] = []
        for q in queries:
            if len(picked) >= per_kind * 2:
                break
            for item in search(q, 50, camera):
                if item["page"] in seen or any(p["page"] == item["page"] for p in picked):
                    continue
                picked.append(item)
            time.sleep(1)
        picked = picked[:per_kind]
        print(f"{kind:14} {len(picked):3} → {folder}", flush=True)
        for item in picked:
            rel = f"{folder}/{safe_name(item['title'], item['mime'])}"
            dst = out / rel
            if dry_run:
                continue
            if not dst.exists():
                try:
                    data = get(item["url"], retries=3)
                except (urllib.error.URLError, TimeoutError, RuntimeError) as exc:
                    print(f"   skipped ({exc}): {item['title']}", flush=True)
                    continue
                dst.parent.mkdir(parents=True, exist_ok=True)
                dst.write_bytes(data)
                set_date(dst, item.get("taken", ""))
                print(f"   {rel} ({len(data) / 1e6:.1f} MB)", flush=True)
                time.sleep(delay)
            manifest[rel] = {"expected": expected, "kind": kind, "source": source, **item}
            seen.add(item["page"])


def fetch_raw(out: Path, count: int, dry_run: bool, manifest: dict) -> None:
    rows = json.loads(get(RPU_INDEX))["data"]
    done = 0
    for make, model in RAW_CAMERAS:
        if done >= count:
            break
        for row in rows:
            if row[0] != make or row[1] != model or "publicdomain/zero" not in row[5]:
                continue
            link = re.search(r"href='([^']+)'>([^<]+)</a>", row[7])
            digest = re.search(r"sha256 Checksum'>([0-9a-f]{64})", row[7])
            size = re.search(r"\(([\d.]+)MB\)", row[7])
            if not link or not digest or (size and float(size.group(1)) > 80):
                continue
            url, name = link.groups()
            rel = f"DCIM/RAW/{make}/{re.sub(r'[^\w.\- ()]+', '_', name)}"
            print(f"raw            {make} {model}: {name} ({size.group(1) if size else '?'} MB)", flush=True)
            done += 1
            if dry_run:
                break
            dst = out / rel
            if not dst.exists():
                data = get(urllib.parse.quote(url, safe=":/"))
                if hashlib.sha256(data).hexdigest() != digest.group(1):
                    print("   checksum mismatch, discarded")
                    break
                dst.parent.mkdir(parents=True, exist_ok=True)
                dst.write_bytes(data)
            manifest[rel] = {"expected": "photo", "kind": "raw", "source": "raw.pixls.us", "url": url, "license": "CC0"}
            break


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--out", type=Path, default=Path("samples"), help="destination folder (default: ./samples)")
    ap.add_argument("--per-kind", type=int, default=25, help="images per kind from Wikimedia Commons (default 25)")
    ap.add_argument("--raw", type=int, default=9, help="RAW files from raw.pixls.us (default 9, 0 = none)")
    ap.add_argument(
        "--source",
        choices=["openverse", "commons"],
        default="openverse",
        help="openverse (default; Flickr and other open collections) or commons (Wikimedia, limits bots hard)",
    )
    ap.add_argument("--delay", type=float, default=1.0, help="seconds between downloads (default 1; raise it on 429)")
    ap.add_argument("--dry-run", action="store_true", help="only list what would be downloaded")
    args = ap.parse_args()

    out = args.out.expanduser().resolve()
    out.mkdir(parents=True, exist_ok=True)
    manifest_path = out / "manifest.json"
    manifest = json.loads(manifest_path.read_text()) if manifest_path.exists() else {}
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))  # still write the manifest when stopped
    try:
        if args.per_kind:
            fetch_commons(out, args.per_kind, args.dry_run, manifest, args.delay, args.source)
        if args.raw:
            fetch_raw(out, args.raw, args.dry_run, manifest)
    finally:
        if not args.dry_run:
            manifest_path.write_text(json.dumps(manifest, indent=1, ensure_ascii=False))
    if not args.dry_run:
        size = sum(p.stat().st_size for p in out.rglob("*") if p.is_file())
        print(f"\n{len(manifest)} files in {out} ({size / 1e6:.0f} MB). Licences and sources: {manifest_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
