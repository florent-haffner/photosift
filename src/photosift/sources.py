"""File access for a library: a local path (including mounted NFS/SMB/UNC shares) or a direct SMB share.

Everything above this module talks in *relative* POSIX paths (`2023/IMG_0001.jpg`), so the rest of the app
does not care where the bytes live.
"""

from __future__ import annotations

import os
import platform
import shutil
import string
import subprocess
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import BinaryIO, Protocol

from .config import SourceSpec

# Folders PhotoSift creates or that hold OS metadata: never scanned, never backed up.
TRASH_DIR = "_PhotoSift_Trash"
SKIP_DIRS = {
    TRASH_DIR,
    ".photosift",
    "@eaDir",
    ".Trashes",
    ".Spotlight-V100",
    ".fseventsd",
    "$RECYCLE.BIN",
    "System Volume Information",
    ".thumbnails",
    "#recycle",
    "#snapshot",  # Synology Btrfs snapshots
    "@Recycle",  # QNAP recycle bin
    "@Recently-Snapshot",
    ".@__thumb",  # QNAP thumbnails
    "@__thumb",
    ".git",
}


@dataclass
class Entry:
    rel: str  # POSIX relative path
    size: int
    mtime: float


class Source(Protocol):
    label: str

    def walk(self) -> Iterator[Entry]: ...
    def open(self, rel: str) -> BinaryIO: ...
    def local_path(self, rel: str) -> Path | None: ...
    def move(self, rel: str, new_rel: str) -> None: ...
    def remove(self, rel: str) -> None: ...
    def exists(self, rel: str) -> bool: ...
    def prune_empty(self, rel_dirs: set[str]) -> int: ...


def _skip(name: str) -> bool:
    return name in SKIP_DIRS or name.startswith("._")


class LocalSource:
    def __init__(self, root: str | Path):
        self.root = Path(root).expanduser().resolve()
        if not self.root.is_dir():
            raise FileNotFoundError(f"Not a folder: {self.root}")
        self.label = str(self.root)

    def _abs(self, rel: str) -> Path:
        path = (self.root / PurePosixPath(rel)).resolve()
        if path != self.root and self.root not in path.parents:
            raise ValueError(f"Path escapes the library: {rel}")
        return path

    def walk(self) -> Iterator[Entry]:
        for dirpath, dirnames, filenames in os.walk(self.root):
            dirnames[:] = sorted(d for d in dirnames if not _skip(d) and not d.startswith("."))
            for name in sorted(filenames):
                if _skip(name) or name.startswith("."):
                    continue
                full = Path(dirpath) / name
                try:
                    st = full.stat()
                except OSError:
                    continue
                yield Entry(full.relative_to(self.root).as_posix(), st.st_size, st.st_mtime)

    def open(self, rel: str) -> BinaryIO:
        return open(self._abs(rel), "rb")

    def local_path(self, rel: str) -> Path | None:
        return self._abs(rel)

    def move(self, rel: str, new_rel: str) -> None:
        dst = self._abs(new_rel)
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(self._abs(rel), dst)

    def remove(self, rel: str) -> None:
        self._abs(rel).unlink()

    def exists(self, rel: str) -> bool:
        return self._abs(rel).exists()

    def prune_empty(self, rel_dirs: set[str]) -> int:
        """Remove folders our moves left empty, walking up to (never including) the library root."""
        removed = 0
        for rel in sorted(rel_dirs, key=lambda r: -len(PurePosixPath(r).parts)):
            path = self._abs(rel)
            while path != self.root and path.is_dir():
                if any(p for p in path.iterdir() if p.name not in (".DS_Store", "Thumbs.db")):
                    break
                for junk in path.iterdir():
                    junk.unlink()
                path.rmdir()
                removed += 1
                path = path.parent
        return removed


class SMBSource:
    """Direct SMB2/3 access with `smbprotocol`, for shares that are not mounted on this machine."""

    def __init__(self, spec: SourceSpec):
        import smbclient  # imported lazily: only needed for SMB

        self._smb = smbclient
        self.spec = spec
        smbclient.register_session(
            spec.host, username=spec.username or None, password=spec.password or None, port=spec.port
        )
        inner = spec.path.strip("/\\").replace("/", "\\")
        self.root = f"\\\\{spec.host}\\{spec.share}" + (f"\\{inner}" if inner else "")
        if not smbclient.path.isdir(self.root):
            raise FileNotFoundError(f"Not a folder on the share: {spec.label()}")
        self.label = spec.label()

    def _abs(self, rel: str) -> str:
        parts = PurePosixPath(rel).parts
        if ".." in parts:
            raise ValueError(f"Path escapes the library: {rel}")
        return self.root + ("\\" + "\\".join(parts) if parts else "")

    def walk(self) -> Iterator[Entry]:
        stack = [""]
        while stack:
            rel_dir = stack.pop()
            try:
                entries = sorted(self._smb.scandir(self._abs(rel_dir)), key=lambda e: e.name)
            except OSError:
                continue
            for entry in entries:
                if _skip(entry.name) or entry.name.startswith("."):
                    continue
                rel = f"{rel_dir}/{entry.name}" if rel_dir else entry.name
                if entry.is_dir():
                    stack.append(rel)
                else:
                    st = entry.stat()
                    yield Entry(rel, st.st_size, st.st_mtime)

    def open(self, rel: str) -> BinaryIO:
        return self._smb.open_file(self._abs(rel), mode="rb")

    def local_path(self, rel: str) -> Path | None:
        return None

    def move(self, rel: str, new_rel: str) -> None:
        dst = self._abs(new_rel)
        self._smb.makedirs(dst.rsplit("\\", 1)[0], exist_ok=True)
        self._smb.rename(self._abs(rel), dst)

    def remove(self, rel: str) -> None:
        self._smb.remove(self._abs(rel))

    def exists(self, rel: str) -> bool:
        return self._smb.path.exists(self._abs(rel))

    def prune_empty(self, rel_dirs: set[str]) -> int:
        removed = 0
        for rel in sorted(rel_dirs, key=lambda r: -len(PurePosixPath(r).parts)):
            parts = list(PurePosixPath(rel).parts)
            while parts:
                path = self._abs("/".join(parts))
                try:
                    if any(True for _ in self._smb.scandir(path)):
                        break
                    self._smb.rmdir(path)
                except OSError:
                    break
                removed += 1
                parts.pop()
        return removed


def open_source(spec: SourceSpec) -> Source:
    if spec.kind == "smb":
        return SMBSource(spec)
    return LocalSource(spec.path)


# --- Helpers for the folder picker ----------------------------------------------------------------------

NETWORK_FS = {"nfs", "nfs4", "smbfs", "cifs", "smb3", "afpfs", "webdav", "fuse.sshfs", "9p", "davfs"}


def places() -> list[dict]:
    """Shortcuts shown in the folder picker: home, pictures, drives and mounted network shares."""
    home = Path.home()
    items = [{"label": "Home", "path": str(home), "kind": "home"}]
    for name in ("Pictures", "Images", "Photos", "Desktop", "Downloads"):
        if (home / name).is_dir():
            items.append({"label": name, "path": str(home / name), "kind": "folder"})
    system = platform.system()
    if system == "Windows":
        for letter in string.ascii_uppercase:
            root = f"{letter}:\\"
            if os.path.exists(root):
                items.append({"label": root, "path": root, "kind": "drive"})
    else:
        items.extend(_mounts(system))
    return items


def _mounts(system: str) -> list[dict]:
    found: list[dict] = []
    try:
        if system == "Linux":
            lines = Path("/proc/mounts").read_text().splitlines()
            for line in lines:
                device, mountpoint, fstype, *_ = line.split()
                mountpoint = mountpoint.replace("\\040", " ")
                if fstype in NETWORK_FS or mountpoint.startswith(("/media/", "/mnt/", "/run/media/")):
                    kind = "network" if fstype in NETWORK_FS else "drive"
                    found.append(
                        {
                            "label": f"{Path(mountpoint).name or mountpoint} ({fstype})",
                            "path": mountpoint,
                            "kind": kind,
                            "device": device,
                        }
                    )
        else:  # macOS / BSD: `mount` prints "device on /path (fstype, ...)"
            out = subprocess.run(["mount"], capture_output=True, text=True, timeout=5).stdout
            for line in out.splitlines():
                if " on " not in line or "(" not in line:
                    continue
                device, rest = line.split(" on ", 1)
                mountpoint, opts = rest.rsplit(" (", 1)
                fstype = opts.split(",")[0].strip(")")
                if fstype in NETWORK_FS or (mountpoint.startswith("/Volumes/") and "nobrowse" not in opts):
                    kind = "network" if fstype in NETWORK_FS else "drive"
                    found.append(
                        {
                            "label": f"{Path(mountpoint).name} ({fstype})",
                            "path": mountpoint,
                            "kind": kind,
                            "device": device,
                        }
                    )
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    return found


def list_dir(path: str) -> dict:
    """Sub-folders of `path` plus a count of the media files directly inside, for the picker."""
    from .media import is_media

    root = Path(path).expanduser()
    if not root.is_dir():
        raise FileNotFoundError(str(root))
    dirs, media = [], 0
    try:
        for child in sorted(root.iterdir(), key=lambda p: p.name.lower()):
            if child.name.startswith(".") or _skip(child.name):
                continue
            try:
                if child.is_dir():
                    dirs.append({"name": child.name, "path": str(child)})
                elif is_media(child.name):
                    media += 1
            except OSError:
                continue
    except PermissionError as exc:
        raise PermissionError(f"Permission denied: {root}") from exc
    parent = str(root.parent) if root.parent != root else None
    return {"path": str(root.resolve()), "parent": parent, "dirs": dirs, "media_here": media}
