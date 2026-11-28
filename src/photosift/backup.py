"""Full backup of the library before anything is touched: a .zip (fast, opens everywhere) or a .7z."""

from __future__ import annotations

import re
import shutil
import tempfile
import time
import zipfile
from collections.abc import Callable
from datetime import datetime
from pathlib import Path

from .sources import Entry, Source

Progress = Callable[[int, int, str], None]  # (bytes_done, bytes_total, current file)


class BackupError(RuntimeError):
    pass


def archive_name(label: str, fmt: str) -> str:
    base = re.sub(r"[^\w.-]+", "_", Path(label.rstrip("/\\")).name or "library").strip("_") or "library"
    return f"{base}_{datetime.now():%Y%m%d-%H%M%S}.{fmt}"


def check_space(dest_dir: Path, needed: int) -> None:
    dest_dir.mkdir(parents=True, exist_ok=True)
    free = shutil.disk_usage(dest_dir).free
    if free < needed * 1.05 + 50_000_000:
        raise BackupError(
            f"Not enough free space in {dest_dir}: {free / 1e9:.1f} GB free, about {needed / 1e9:.1f} GB needed."
        )


def make_backup(
    source: Source,
    entries: list[Entry],
    dest_dir: Path,
    fmt: str,
    progress: Progress,
    cancelled: Callable[[], bool] = lambda: False,
) -> dict:
    """Write every entry into one archive in `dest_dir`; return its path, size and file count."""
    total = sum(e.size for e in entries)
    check_space(dest_dir, total)
    target = dest_dir / archive_name(source.label, fmt)
    partial = target.with_name(target.name + ".part")
    done = 0
    started = time.time()
    try:
        if fmt == "zip":
            # Photos and videos are already compressed: storing them is ~as small and many times faster.
            with zipfile.ZipFile(partial, "w", compression=zipfile.ZIP_STORED, allowZip64=True) as zf:
                for e in entries:
                    if cancelled():
                        raise BackupError("Backup cancelled")
                    progress(done, total, e.rel)
                    info = zipfile.ZipInfo(e.rel, date_time=_zip_time(e.mtime))
                    info.compress_type = zipfile.ZIP_STORED
                    with source.open(e.rel) as src, zf.open(info, "w", force_zip64=e.size > 2**31) as dst:
                        shutil.copyfileobj(src, dst, 4 * 1024 * 1024)
                    done += e.size
        elif fmt == "7z":
            import py7zr

            filters = [{"id": py7zr.FILTER_LZMA2, "preset": 1}]  # fast preset: media barely compresses
            with py7zr.SevenZipFile(partial, "w", filters=filters) as zf:
                for e in entries:
                    if cancelled():
                        raise BackupError("Backup cancelled")
                    progress(done, total, e.rel)
                    local = source.local_path(e.rel)
                    if local is not None:
                        zf.write(local, arcname=e.rel)
                    else:  # network source without a local path: spool to a temp file first
                        # delete=False: Windows cannot reopen a file that is still open by name
                        with tempfile.NamedTemporaryFile(delete=False) as tmp, source.open(e.rel) as src:
                            shutil.copyfileobj(src, tmp, 4 * 1024 * 1024)
                        try:
                            zf.write(tmp.name, arcname=e.rel)
                        finally:
                            Path(tmp.name).unlink(missing_ok=True)
                    done += e.size
        else:
            raise BackupError(f"Unknown archive format: {fmt}")
        progress(total, total, "verifying")
        count = verify(partial, fmt)
        if count != len(entries):
            raise BackupError(f"Archive check failed: {count} files inside, {len(entries)} expected")
        partial.rename(target)
    except BaseException:
        partial.unlink(missing_ok=True)
        raise
    return {
        "path": str(target),
        "bytes": target.stat().st_size,
        "files": len(entries),
        "seconds": round(time.time() - started, 1),
    }


def verify(path: Path, fmt: str) -> int:
    if fmt == "zip":
        with zipfile.ZipFile(path) as zf:
            names = zf.namelist()
            # CRC check of stored members is a full read; it is what makes the backup trustworthy.
            bad = zf.testzip()
            if bad:
                raise BackupError(f"Corrupted member in archive: {bad}")
            return len(names)
    import py7zr

    with py7zr.SevenZipFile(path, "r") as zf:
        if zf.testzip() not in (None, []):
            raise BackupError("Corrupted 7z archive")
        return len([f for f in zf.list() if not f.is_directory])


def _zip_time(mtime: float) -> tuple[int, int, int, int, int, int]:
    t = datetime.fromtimestamp(max(mtime, 315532800))  # zip cannot store dates before 1980
    return (t.year, t.month, t.day, t.hour, t.minute, t.second)
