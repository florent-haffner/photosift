"""Settings for one cleanup job, plus the app's data directory."""

from __future__ import annotations

import os
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Literal

# Categories an item can end up in, and what each one means for the keep/delete decision.
CATEGORIES = (
    "photo",  # a real photo worth keeping
    "screenshot",  # a capture of a screen made by the device itself
    "screen_photo",  # a photo taken of a monitor, TV or phone screen
    "blurry",  # out of focus or motion-blurred beyond use
    "accidental",  # pocket shot, black frame, finger over the lens
    "duplicate",  # near-identical to a better shot of the same moment
    "document",  # paper worth archiving: ID, contract, certificate, prescription, diploma, letter
    "ephemeral",  # throw-away visual note: receipt, parking spot, timetable, label, price tag, whiteboard
    "meme",  # received image, sticker, meme, forwarded graphic
    "video",  # a video clip (judged from a key frame)
    "live_motion",  # the short video half of an iPhone Live Photo, next to its still image
    "junk",  # empty file, icon-sized image: not a photo at all
)

Decision = Literal["keep", "delete", "review"]

DEFAULT_POLICY: dict[str, Decision] = {
    "photo": "keep",
    "video": "keep",
    "screenshot": "delete",
    "screen_photo": "delete",
    "blurry": "delete",
    "accidental": "delete",
    "duplicate": "delete",
    "document": "review",
    "ephemeral": "review",
    "meme": "review",
    "live_motion": "keep",  # set to "delete" to keep Live Photos as stills only
    "junk": "delete",
}


def data_dir() -> Path:
    """Where PhotoSift keeps its catalogs, thumbnails and checkpoints (never inside the user's library)."""
    root = os.environ.get("PHOTOSIFT_HOME")
    if root:
        path = Path(root).expanduser()
    elif os.name == "nt":
        path = Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData" / "Local")) / "PhotoSift"
    elif os.uname().sysname == "Darwin":
        path = Path.home() / "Library" / "Application Support" / "PhotoSift"
    else:
        path = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share")) / "photosift"
    path.mkdir(parents=True, exist_ok=True)
    return path


def default_backup_dir() -> Path:
    return Path.home() / "PhotoSift Backups"


@dataclass
class SourceSpec:
    """Where the library lives. `kind` is `local` (any path, including mounted NFS/SMB/UNC shares) or `smb`."""

    kind: Literal["local", "smb"] = "local"
    path: str = ""  # local path, or path inside the share for SMB
    host: str = ""
    share: str = ""
    username: str = ""
    password: str = ""  # SMB only; kept in memory, never written to disk
    port: int = 445

    def label(self) -> str:
        if self.kind == "smb":
            inner = self.path.strip("/\\")
            return f"smb://{self.host}/{self.share}" + (f"/{inner}" if inner else "")
        return self.path

    def public(self) -> dict:
        data = asdict(self)
        data.pop("password")
        return data


@dataclass
class JobSettings:
    source: SourceSpec = field(default_factory=SourceSpec)
    # zip/7z: the whole library before anything; changes: only the files about to move, at apply time
    backup: Literal["zip", "7z", "changes", "none"] = "zip"
    backup_dir: str = field(default_factory=lambda: str(default_backup_dir()))
    group_by: Literal["year", "month", "day"] = "month"
    include_videos: bool = True
    vision: Literal["all", "uncertain", "off"] = "all"
    model: str = ""  # empty = the Claude Code default for the logged-in subscription
    batch_size: int = 8
    concurrency: int = 3
    blur_sensitivity: float = 1.0  # >1 flags more photos as blurry, <1 fewer
    reuse: bool = True  # reuse analyses and Claude verdicts remembered from earlier cleanups of this library
    # Local pre-sorting before Claude (needs the gpu extra): off, embeddings (SigLIP), embeddings+vlm (and a local
    # vision model through Ollama), measure (compute embeddings, decide nothing: used to calibrate)
    prefilter: Literal["off", "embeddings", "embeddings+vlm", "measure"] = "embeddings"
    local_vlm: str = "qwen3.6:27b"
    sample: int = 0  # analyse only a random sample of this many media files (calibration); 0 = all
    policy: dict[str, Decision] = field(default_factory=lambda: dict(DEFAULT_POLICY))

    @classmethod
    def from_dict(cls, data: dict) -> JobSettings:
        data = dict(data)
        source = SourceSpec(**data.pop("source", {}))
        policy = {**DEFAULT_POLICY, **(data.pop("policy", None) or {})}
        known = {k: v for k, v in data.items() if k in cls.__dataclass_fields__}
        return cls(source=source, policy=policy, **known)

    def public(self) -> dict:
        data = asdict(self)
        data["source"] = self.source.public()
        return data
