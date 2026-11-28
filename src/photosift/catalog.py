"""Per-job SQLite catalog of every media file, its signals, Claude's verdict and the user's decision.

The LangGraph state only carries counters; the item list lives here so a 50 000-photo library does not get
serialised into every checkpoint.
"""

from __future__ import annotations

import json
import sqlite3
import threading
from collections.abc import Iterable, Iterator
from contextlib import contextmanager
from pathlib import Path

SCHEMA = """
CREATE TABLE IF NOT EXISTS items (
    id INTEGER PRIMARY KEY,
    rel TEXT UNIQUE NOT NULL,
    kind TEXT NOT NULL,
    size INTEGER, mtime REAL, sha1 TEXT,
    width INTEGER, height INTEGER, duration REAL,
    taken_at TEXT, date_source TEXT, period TEXT,
    camera TEXT, software TEXT,
    sharpness REAL, brightness REAL, contrast REAL, dhash TEXT,
    heur_category TEXT, heur_conf REAL, heur_reason TEXT,
    ai_category TEXT, ai_conf REAL, ai_reason TEXT, ai_caption TEXT,
    category TEXT, auto_decision TEXT, user_decision TEXT,
    dup_group INTEGER, best_in_group INTEGER DEFAULT 0,
    thumb TEXT, analysed INTEGER DEFAULT 0, error TEXT,
    applied TEXT, applied_rel TEXT,
    companion_of INTEGER,
    verdict_source TEXT, local_category TEXT, local_conf REAL
);
CREATE INDEX IF NOT EXISTS items_period ON items(period);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS files (rel TEXT PRIMARY KEY, size INTEGER, mtime REAL);
"""

COLUMNS = (
    "id",
    "rel",
    "kind",
    "size",
    "mtime",
    "sha1",
    "width",
    "height",
    "duration",
    "taken_at",
    "date_source",
    "period",
    "camera",
    "software",
    "sharpness",
    "brightness",
    "contrast",
    "dhash",
    "heur_category",
    "heur_conf",
    "heur_reason",
    "ai_category",
    "ai_conf",
    "ai_reason",
    "ai_caption",
    "category",
    "auto_decision",
    "user_decision",
    "dup_group",
    "best_in_group",
    "thumb",
    "analysed",
    "error",
    "applied",
    "applied_rel",
    "companion_of",
    "verdict_source",
    "local_category",
    "local_conf",
)

DECISION_SQL = "COALESCE(user_decision, auto_decision, 'review')"


class Catalog:
    def __init__(self, path: Path):
        self.path = path
        self._lock = threading.RLock()
        self._db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        self._db.row_factory = sqlite3.Row
        self._db.execute("PRAGMA journal_mode=WAL")
        self._db.executescript(SCHEMA)
        have = {r[1] for r in self._db.execute("PRAGMA table_info(items)")}
        for column, decl in (
            ("companion_of", "INTEGER"),
            ("verdict_source", "TEXT"),
            ("local_category", "TEXT"),
            ("local_conf", "REAL"),
        ):  # catalogs created by older versions
            if column not in have:
                self._db.execute(f"ALTER TABLE items ADD COLUMN {column} {decl}")

    def close(self) -> None:
        with self._lock:
            self._db.close()

    @contextmanager
    def tx(self) -> Iterator[sqlite3.Connection]:
        with self._lock:
            self._db.execute("BEGIN")
            try:
                yield self._db
                self._db.execute("COMMIT")
            except BaseException:
                self._db.execute("ROLLBACK")
                raise

    def query(self, sql: str, params: Iterable = ()) -> list[dict]:
        with self._lock:
            return [dict(r) for r in self._db.execute(sql, tuple(params)).fetchall()]

    def scalar(self, sql: str, params: Iterable = ()):
        with self._lock:
            row = self._db.execute(sql, tuple(params)).fetchone()
            return row[0] if row else None

    # --- items -------------------------------------------------------------------------------------------

    def add_entries(self, rows: Iterable[tuple[str, str, int, float]]) -> None:
        with self.tx() as db:
            db.executemany("INSERT OR IGNORE INTO items(rel, kind, size, mtime) VALUES (?,?,?,?)", rows)

    def update(self, item_id: int, **fields) -> None:
        if not fields:
            return
        bad = set(fields) - set(COLUMNS)
        if bad:
            raise KeyError(f"Unknown columns: {bad}")
        sets = ", ".join(f"{k}=?" for k in fields)
        with self._lock:
            self._db.execute(f"UPDATE items SET {sets} WHERE id=?", (*fields.values(), item_id))

    def update_many(self, updates: list[tuple[int, dict]]) -> None:
        with self.tx():
            for item_id, fields in updates:
                self.update(item_id, **fields)

    def item(self, item_id: int) -> dict | None:
        rows = self.query(f"SELECT *, {DECISION_SQL} AS decision FROM items WHERE id=?", (item_id,))
        return rows[0] if rows else None

    def items(
        self,
        where: str = "1=1",
        params: Iterable = (),
        order: str = "taken_at, rel",
        limit: int | None = None,
        offset: int = 0,
    ) -> list[dict]:
        page = f" LIMIT {int(limit)} OFFSET {int(offset)}" if limit else ""
        return self.query(
            f"SELECT *, {DECISION_SQL} AS decision FROM items WHERE {where} ORDER BY {order}{page}", params
        )

    def set_user_decision(self, ids: list[int], decision: str | None) -> int:
        if decision not in ("keep", "delete", "review", None):
            raise ValueError(decision)
        with self.tx() as db:
            q = ",".join("?" * len(ids))
            # A RAW and its JPEG are one photo: a decision on either applies to both.
            changed = db.execute(
                f"UPDATE items SET user_decision=? WHERE id IN ({q}) "
                f"OR (kind='raw' AND companion_of IN ({q})) "
                f"OR id IN (SELECT companion_of FROM items WHERE kind='raw' AND id IN ({q}))",
                (decision, *ids, *ids, *ids),
            ).rowcount
            # A Live Photo's video goes with a deleted still; a kept still keeps it only if the policy says so.
            live = {"delete": "delete", "review": "review", None: None}.get(
                decision, self.get_meta("live_policy", "keep")
            )
            changed += db.execute(
                f"UPDATE items SET user_decision=? WHERE kind='video' AND companion_of IN ({q}) AND id NOT IN ({q})",
                (live, *ids, *ids),
            ).rowcount
            return changed

    # --- meta --------------------------------------------------------------------------------------------

    def set_meta(self, key: str, value) -> None:
        with self._lock:
            self._db.execute("INSERT OR REPLACE INTO meta(key, value) VALUES (?, ?)", (key, json.dumps(value)))

    def get_meta(self, key: str, default=None):
        raw = self.scalar("SELECT value FROM meta WHERE key=?", (key,))
        return json.loads(raw) if raw is not None else default

    # --- summaries ---------------------------------------------------------------------------------------

    def periods(self) -> list[dict]:
        return self.query(
            f"""SELECT COALESCE(period, 'unknown') AS period, COUNT(*) AS total,
                       SUM({DECISION_SQL}='keep') AS keep, SUM({DECISION_SQL}='delete') AS del,
                       SUM({DECISION_SQL}='review') AS review,
                       SUM(CASE WHEN {DECISION_SQL}='delete' THEN size ELSE 0 END) AS delete_bytes
                FROM items WHERE error IS NULL GROUP BY 1 ORDER BY 1 DESC"""
        )

    def totals(self) -> dict:
        row = self.query(
            f"""SELECT COUNT(*) AS total, COALESCE(SUM(size), 0) AS bytes,
                       COALESCE(SUM({DECISION_SQL}='keep'), 0) AS keep,
                       COALESCE(SUM({DECISION_SQL}='delete'), 0) AS del,
                       COALESCE(SUM({DECISION_SQL}='review'), 0) AS review,
                       COALESCE(SUM(CASE WHEN {DECISION_SQL}='delete' THEN size ELSE 0 END), 0) AS delete_bytes,
                       COALESCE(SUM(error IS NOT NULL), 0) AS errors
                FROM items"""
        )[0]
        row["categories"] = {
            r["category"]: r["n"]
            for r in self.query(
                "SELECT COALESCE(category, 'pending') AS category, COUNT(*) AS n FROM items "
                "WHERE error IS NULL GROUP BY 1"
            )
        }
        return row
