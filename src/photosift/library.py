"""What PhotoSift remembers about a photo library between cleanups.

A big library (a Synology share with years of family photos) is not sorted once: it is maintained. Each new cleanup
of the same location reuses what earlier ones learnt, so only new photos cost time and Claude requests:

- local analysis, keyed by file name + size + modification time (survives the Year/Month re-filing, which keeps
  both), with its thumbnails;
- Claude's verdict, keyed by content hash, so it survives moves and renames;
- photos the user chose to keep against the suggestion, so they are not proposed again.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import sqlite3
import threading
from pathlib import Path, PurePosixPath

import numpy as np

from .config import data_dir

ANALYSIS_FIELDS = (
    "sha1",
    "width",
    "height",
    "duration",
    "taken_at",
    "date_source",
    "camera",
    "software",
    "sharpness",
    "brightness",
    "contrast",
    "dhash",
    "heur_category",
    "heur_conf",
    "heur_reason",
    "thumb",
)
AI_FIELDS = ("ai_category", "ai_conf", "ai_reason", "ai_caption", "verdict_source")

SCHEMA = """
CREATE TABLE IF NOT EXISTS analysis (key TEXT PRIMARY KEY, sha1 TEXT, fields TEXT, lang TEXT);
CREATE TABLE IF NOT EXISTS verdicts (sha1 TEXT PRIMARY KEY, fields TEXT, lang TEXT);
CREATE TABLE IF NOT EXISTS kept (sha1 TEXT PRIMARY KEY, rel TEXT, at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS embeddings (sha1 TEXT, model TEXT, vec BLOB, PRIMARY KEY (sha1, model));
"""


def library_key(label: str) -> str:
    return hashlib.sha1(label.rstrip("/\\").encode()).hexdigest()[:16]


def file_key(rel: str, size: int, mtime: float) -> str:
    return f"{PurePosixPath(rel).name.lower()}|{size}|{int(mtime)}"


class Library:
    def __init__(self, label: str, root: Path | None = None):
        self.label = label
        self.dir = (root or data_dir()) / "libraries" / library_key(label)
        (self.dir / "thumbs").mkdir(parents=True, exist_ok=True)
        self._lock = threading.RLock()
        self._db = sqlite3.connect(self.dir / "library.sqlite", check_same_thread=False, isolation_level=None)
        self._db.execute("PRAGMA journal_mode=WAL")
        self._db.executescript(SCHEMA)
        self._db.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('label', ?)", (json.dumps(label),))

    def close(self) -> None:
        with self._lock:
            self._db.close()

    # --- analysis ------------------------------------------------------------------------------------------

    def analysis(self, rel: str, size: int, mtime: float, lang: str) -> dict | None:
        with self._lock:
            row = self._db.execute(
                "SELECT fields, lang FROM analysis WHERE key=?", (file_key(rel, size, mtime),)
            ).fetchone()
        if not row or row[1] != lang:
            return None
        return json.loads(row[0])

    def store_analysis(self, rows: list[dict], lang: str, thumbs: Path) -> int:
        """Remember analysed items and copy their thumbnails into the library."""
        stored = 0
        with self._lock:
            self._db.execute("BEGIN")
            for r in rows:
                if not r.get("sha1") or r.get("error"):
                    continue
                fields = {k: r.get(k) for k in ANALYSIS_FIELDS}
                if r.get("thumb"):
                    for suffix in ("", "_l"):
                        src = thumbs / f"{r['id']}{suffix}.jpg"
                        dst = self.dir / "thumbs" / f"{r['sha1']}{suffix}.jpg"
                        if src.exists() and not dst.exists():
                            _link_or_copy(src, dst)
                self._db.execute(
                    "INSERT OR REPLACE INTO analysis(key, sha1, fields, lang) VALUES (?,?,?,?)",
                    (file_key(r["rel"], r["size"], r["mtime"]), r["sha1"], json.dumps(fields), lang),
                )
                stored += 1
            self._db.execute("COMMIT")
        return stored

    def restore_thumbs(self, sha1: str, item_id: int, thumbs: Path) -> bool:
        ok = False
        for suffix in ("", "_l"):
            src = self.dir / "thumbs" / f"{sha1}{suffix}.jpg"
            if src.exists():
                _link_or_copy(src, thumbs / f"{item_id}{suffix}.jpg")
                ok = True
        return ok

    # --- Claude's verdicts ---------------------------------------------------------------------------------

    def verdicts(self, sha1s: list[str], lang: str) -> dict[str, dict]:
        out: dict[str, dict] = {}
        with self._lock:
            for start in range(0, len(sha1s), 500):
                chunk = sha1s[start : start + 500]
                marks = ",".join("?" * len(chunk))
                for sha1, fields, row_lang in self._db.execute(
                    f"SELECT sha1, fields, lang FROM verdicts WHERE sha1 IN ({marks})", chunk
                ):
                    if row_lang == lang:
                        out[sha1] = json.loads(fields)
        return out

    def store_verdicts(self, rows: list[dict], lang: str) -> None:
        with self._lock:
            self._db.execute("BEGIN")
            for r in rows:
                if r.get("sha1") and r.get("ai_category"):
                    self._db.execute(
                        "INSERT OR REPLACE INTO verdicts(sha1, fields, lang) VALUES (?,?,?)",
                        (r["sha1"], json.dumps({k: r.get(k) for k in AI_FIELDS}), lang),
                    )
            self._db.execute("COMMIT")

    # --- the user's own choices ----------------------------------------------------------------------------

    def remember_kept(self, rows: list[dict]) -> None:
        with self._lock:
            self._db.execute("BEGIN")
            for r in rows:
                if r.get("sha1"):
                    self._db.execute("INSERT OR REPLACE INTO kept(sha1, rel) VALUES (?,?)", (r["sha1"], r["rel"]))
            self._db.execute("COMMIT")

    def kept(self, sha1s: list[str]) -> set[str]:
        out: set[str] = set()
        with self._lock:
            for start in range(0, len(sha1s), 500):
                chunk = sha1s[start : start + 500]
                marks = ",".join("?" * len(chunk))
                out |= {r[0] for r in self._db.execute(f"SELECT sha1 FROM kept WHERE sha1 IN ({marks})", chunk)}
        return out

    # --- image embeddings and the learnt pre-sorting head --------------------------------------------------

    def embeddings(self, sha1s: list[str], model: str) -> dict[str, np.ndarray]:
        out = {}
        with self._lock:
            for start in range(0, len(sha1s), 500):
                chunk = sha1s[start : start + 500]
                marks = ",".join("?" * len(chunk))
                for sha1, vec in self._db.execute(
                    f"SELECT sha1, vec FROM embeddings WHERE model=? AND sha1 IN ({marks})", (model, *chunk)
                ):
                    out[sha1] = np.frombuffer(vec, dtype=np.float16).astype(np.float32)
        return out

    def store_embeddings(self, vectors: dict[str, np.ndarray], model: str) -> None:
        with self._lock:
            self._db.execute("BEGIN")
            self._db.executemany(
                "INSERT OR REPLACE INTO embeddings(sha1, model, vec) VALUES (?,?,?)",
                [(s, model, np.asarray(v, np.float16).tobytes()) for s, v in vectors.items()],
            )
            self._db.execute("COMMIT")

    def training_set(self, model: str) -> tuple[list[str], list[str]]:
        """(sha1, category) of Claude's own verdicts that have an embedding. Local verdicts are never used."""
        with self._lock:
            rows = self._db.execute(
                "SELECT v.sha1, v.fields FROM verdicts v JOIN embeddings e ON e.sha1 = v.sha1 AND e.model = ?",
                (model,),
            ).fetchall()
        sha1s, cats = [], []
        for sha1, fields in rows:
            data = json.loads(fields)
            if data.get("verdict_source") in (None, "claude") and data.get("ai_category"):
                sha1s.append(sha1)
                cats.append(data["ai_category"])
        return sha1s, cats

    def get_meta(self, key: str, default=None):
        with self._lock:
            row = self._db.execute("SELECT value FROM meta WHERE key=?", (key,)).fetchone()
        return json.loads(row[0]) if row else default

    def set_meta(self, key: str, value) -> None:
        with self._lock:
            self._db.execute("INSERT OR REPLACE INTO meta(key, value) VALUES (?, ?)", (key, json.dumps(value)))

    def stats(self) -> dict:
        with self._lock:
            return {
                "analysed": self._db.execute("SELECT COUNT(*) FROM analysis").fetchone()[0],
                "verdicts": self._db.execute("SELECT COUNT(*) FROM verdicts").fetchone()[0],
                "kept": self._db.execute("SELECT COUNT(*) FROM kept").fetchone()[0],
            }


def _link_or_copy(src: Path, dst: Path) -> None:
    dst.unlink(missing_ok=True)
    try:
        os.link(src, dst)
    except OSError:
        shutil.copy2(src, dst)
