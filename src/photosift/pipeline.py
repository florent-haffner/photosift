"""The steps of a cleanup, as plain functions over a job context. `graph.py` wires them into LangGraph."""

from __future__ import annotations

import asyncio
import hashlib
import io
import math
import os
import re
import shutil
import tempfile
import time
from collections import Counter, defaultdict
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path, PurePosixPath

import numpy as np
from PIL import Image

from . import backup as backup_mod
from .catalog import Catalog
from .config import JobSettings
from .heuristics import analyse, hamming
from .i18n import tr
from .library import Library
from .media import (
    date_from_name,
    ffmpeg_available,
    kind_of,
    probe_video,
    read_image,
    read_raw_file,
    thumbnail,
    video_frame,
)
from .sources import TRASH_DIR, Entry, Source


class Cancelled(Exception):
    pass


@dataclass
class Ctx:
    job_id: str
    dir: Path
    settings: JobSettings
    catalog: Catalog
    source: Source
    lang: str = "en"
    report: Callable[[str, int, int, str], None] = lambda step, done, total, msg: None
    log: Callable[[str], None] = lambda msg: None
    cancel_flag: list[bool] = field(default_factory=lambda: [False])
    library: Library | None = None

    def t(self, text: str, **kw) -> str:
        return tr(self.lang, text, **kw)

    def cancelled(self) -> bool:
        return self.cancel_flag[0]

    def check(self) -> None:
        if self.cancelled():
            raise Cancelled()

    @property
    def thumbs(self) -> Path:
        path = self.dir / "thumbs"
        path.mkdir(parents=True, exist_ok=True)
        return path


# --- 1. Inventory + backup --------------------------------------------------------------------------------


def inventory(ctx: Ctx) -> dict:
    ctx.report("backup", 0, 0, ctx.t("Listing files…"))
    batch: list[tuple] = []
    count = total = 0
    for entry in ctx.source.walk():
        batch.append((entry.rel, entry.size, entry.mtime))
        count += 1
        total += entry.size
        if len(batch) >= 2000:
            _flush_files(ctx.catalog, batch)
            ctx.report("backup", 0, 0, ctx.t("Listing files… {n}", n=f"{count:,}"))
            ctx.check()
    _flush_files(ctx.catalog, batch)
    ctx.catalog.set_meta("inventory", {"files": count, "bytes": total})
    ctx.log(ctx.t("Found {n} files ({gb} GB) in {src}", n=f"{count:,}", gb=f"{total / 1e9:.2f}", src=ctx.source.label))
    return {"files": count, "bytes": total}


def _flush_files(catalog: Catalog, batch: list[tuple]) -> None:
    with catalog.tx() as db:
        db.executemany("INSERT OR REPLACE INTO files(rel, size, mtime) VALUES (?,?,?)", batch)
    batch.clear()


def run_backup(ctx: Ctx) -> dict:
    existing = ctx.catalog.get_meta("backup")
    if existing and Path(existing.get("path", "")).exists():
        return existing
    if ctx.settings.backup == "changes":
        ctx.log(ctx.t("Targeted backup: the files about to change will be archived right before applying"))
        result = {"deferred": True}
        ctx.catalog.set_meta("backup", result)
        return result
    if ctx.settings.backup == "none":
        ctx.log(ctx.t("Backup skipped (disabled in the settings)"))
        result = {"skipped": True}
        ctx.catalog.set_meta("backup", result)
        return result
    entries = [Entry(r["rel"], r["size"], r["mtime"]) for r in ctx.catalog.query("SELECT * FROM files ORDER BY rel")]
    dest = Path(ctx.settings.backup_dir).expanduser()
    ctx.log(ctx.t("Backing up {n} files to {dest} ({fmt})", n=f"{len(entries):,}", dest=dest, fmt=ctx.settings.backup))

    last = [0.0]

    def progress(done: int, total: int, current: str) -> None:
        if time.time() - last[0] > 0.3 or done == total:
            last[0] = time.time()
            ctx.report("backup", done, total, ctx.t("Verifying the archive…") if current == "verifying" else current)

    result = backup_mod.make_backup(ctx.source, entries, dest, ctx.settings.backup, progress, ctx.cancelled)
    ctx.catalog.set_meta("backup", result)
    ctx.log(
        ctx.t(
            "Backup written and verified: {path} ({gb} GB, {s} s)",
            path=result["path"],
            gb=f"{result['bytes'] / 1e9:.2f}",
            s=result["seconds"],
        )
    )
    return result


# --- 2. Explore --------------------------------------------------------------------------------------------


def explore(ctx: Ctx) -> dict:
    """Understand how the library is organised and register every media file in the catalog."""
    files = ctx.catalog.query("SELECT rel, size, mtime FROM files")
    by_kind: Counter[str] = Counter()
    by_ext: Counter[str] = Counter()
    folders: dict[str, dict] = defaultdict(lambda: {"files": 0, "media": 0, "bytes": 0})
    rows = []
    for f in files:
        rel = PurePosixPath(f["rel"])
        kind = kind_of(rel.name)
        top = rel.parts[0] if len(rel.parts) > 1 else "."
        folders[top]["files"] += 1
        folders[top]["bytes"] += f["size"]
        if kind is None or (kind == "video" and not ctx.settings.include_videos):
            by_kind["other"] += 1
            continue
        folders[top]["media"] += 1
        by_kind[kind] += 1
        by_ext[rel.suffix.lower()] += 1
        rows.append((f["rel"], kind, f["size"], f["mtime"]))
    if ctx.settings.sample and len(rows) > ctx.settings.sample:
        import random

        rows = random.Random(42).sample(sorted(rows), ctx.settings.sample)
    ctx.catalog.add_entries(rows)
    pairs = link_companions(ctx.catalog)

    depth = max((len(PurePosixPath(f["rel"]).parts) for f in files), default=1) - 1
    patterns = _layout_patterns([f["rel"] for f in files])
    summary = {
        "kinds": dict(by_kind),
        "extensions": dict(by_ext.most_common(12)),
        "folders": sorted(({"name": k, **v} for k, v in folders.items()), key=lambda x: -x["media"])[:40],
        "folder_count": len(folders),
        "max_depth": depth,
        "patterns": patterns,
        "raw_pairs": pairs["raw"],
        "live_photos": pairs["live"],
    }
    ctx.catalog.set_meta("structure", summary)
    if pairs["raw"]:
        ctx.log(ctx.t("{n} RAW files are paired with their JPEG: they will be judged together", n=pairs["raw"]))
    if pairs["live"]:
        ctx.log(ctx.t("{n} Live Photos: their video follows the photo", n=pairs["live"]))
    ctx.log(
        ctx.t(
            "Library layout: {patterns}; {img} images, {vid} videos, {raw} RAW, {other} other files",
            patterns=", ".join(ctx.t(p) for p in patterns) or ctx.t("no particular pattern"),
            img=f"{by_kind['image']:,}",
            vid=f"{by_kind['video']:,}",
            raw=f"{by_kind['raw']:,}",
            other=f"{by_kind['other']:,}",
        )
    )
    return summary


def link_companions(catalog: Catalog) -> dict[str, int]:
    """Pair the files a camera writes for one shot (same folder, same name) with their still image:

    - RAW + JPEG/HEIC: one photo in two formats;
    - HEIC/JPEG + MOV: an iPhone Live Photo, whose video half follows the still.
    """
    groups: dict[str, dict[str, list[int]]] = defaultdict(lambda: defaultdict(list))
    for r in catalog.query("SELECT id, rel, kind FROM items"):
        groups[str(PurePosixPath(r["rel"]).with_suffix("")).lower()][r["kind"]].append(r["id"])
    updates = []
    counts = {"raw": 0, "live": 0}
    for kinds in groups.values():
        if not kinds.get("image"):
            continue
        primary = min(kinds["image"])
        updates += [(rid, {"companion_of": primary}) for rid in kinds.get("raw", [])]
        updates += [(vid, {"companion_of": primary}) for vid in kinds.get("video", [])]
        counts["raw"] += len(kinds.get("raw", []))
        counts["live"] += len(kinds.get("video", []))
    catalog.update_many(updates)
    return counts


def _layout_patterns(rels: list[str]) -> list[str]:
    found = []
    tops = {PurePosixPath(r).parts[0] for r in rels if len(PurePosixPath(r).parts) > 1}
    if any(re.fullmatch(r"(19|20)\d{2}", t) for t in tops):
        found.append("year folders")
    if any(re.search(r"(19|20)\d{2}[-_ ]?(0[1-9]|1[0-2])", r.rsplit("/", 1)[0]) for r in rels if "/" in r):
        found.append("dated folders")
    names = " ".join(PurePosixPath(r).name for r in rels[:5000])
    if "DCIM" in " ".join(tops) or re.search(r"\b(IMG|DSC|PXL|DSCN|P\d{3})_?\d{3,}", names):
        found.append("camera roll")
    if "-WA" in names:
        found.append("WhatsApp media")
    if re.search(r"screen ?shot|capture d", names, re.IGNORECASE):
        found.append("screenshots mixed in")
    if not tops:
        found.append("flat folder")
    return found


# --- 3. Analyse ---------------------------------------------------------------------------------------------


def analyse_all(ctx: Ctx, workers: int | None = None) -> dict:
    # Decoding happens in C libraries that release the GIL: threads scale with the cores (measured: 18 threads
    # reach the same throughput as 18 processes on an M5 Pro).
    workers = workers or min(32, os.cpu_count() or 4)
    todo = ctx.catalog.query("SELECT id, rel, kind, size, mtime FROM items WHERE analysed=0 ORDER BY rel")
    total = ctx.catalog.scalar("SELECT COUNT(*) FROM items")
    done = total - len(todo)
    ctx.report("analyse", done, total, ctx.t("Reading photos…"))
    pending: list[tuple[int, dict]] = []

    reused = [0]

    def work(row: dict) -> tuple[int, dict]:
        if ctx.cancelled():
            return row["id"], {}
        if ctx.library and ctx.settings.reuse:
            cached = ctx.library.analysis(row["rel"], row["size"], row["mtime"], ctx.lang)
            if cached and (
                not cached.get("thumb") or ctx.library.restore_thumbs(cached["sha1"], row["id"], ctx.thumbs)
            ):
                reused[0] += 1
                return row["id"], {
                    **cached,
                    "analysed": 1,
                    "thumb": f"{row['id']}.jpg" if cached.get("thumb") else None,
                }
        try:
            return row["id"], analyse_one(ctx, row)
        except Exception as exc:  # unreadable or corrupt file: keep it, report it
            return row["id"], {
                "analysed": 1,
                "error": f"{exc.__class__.__name__}: {exc}"[:300],
                "category": "photo",
                "auto_decision": "keep",
            }

    with ThreadPoolExecutor(max_workers=workers) as pool:
        for item_id, fields in pool.map(work, todo):
            if fields:
                pending.append((item_id, fields))
            done += 1
            if len(pending) >= 50:
                ctx.catalog.update_many(pending)
                pending.clear()
                ctx.report(
                    "analyse",
                    done,
                    total,
                    ctx.t("Reading photos… {done}/{total}", done=f"{done:,}", total=f"{total:,}"),
                )
            ctx.check()
    ctx.catalog.update_many(pending)
    if reused[0]:
        ctx.log(ctx.t("{n} photos already known from an earlier cleanup: not read again", n=f"{reused[0]:,}"))
    errors = ctx.catalog.scalar("SELECT COUNT(*) FROM items WHERE error IS NOT NULL")
    if errors:
        ctx.log(ctx.t("{n} files could not be read; they are kept untouched", n=errors))
    return {"analysed": total, "errors": errors}


SHORT_VIDEO_S = 1.5


def analyse_one(ctx: Ctx, row: dict) -> dict:
    rel, kind = row["rel"], row["kind"]
    name = PurePosixPath(rel).name
    sha = hashlib.sha1()
    fields: dict = {"analysed": 1}
    img: Image.Image | None = None
    if not row["size"]:
        return {
            "analysed": 1,
            "sha1": hashlib.sha1(b"").hexdigest(),
            "taken_at": datetime.fromtimestamp(row["mtime"]).isoformat(),
            "date_source": "mtime",
            "heur_category": "junk",
            "heur_conf": 0.99,
            "heur_reason": ctx.t("empty file (0 bytes)"),
        }

    if kind == "video":
        local = ctx.source.local_path(rel)
        tmp = None
        if local is None and ffmpeg_available():
            with (
                tempfile.NamedTemporaryFile(suffix=PurePosixPath(rel).suffix, delete=False) as tmp,
                ctx.source.open(rel) as src,
            ):  # network share: ffmpeg needs a local copy
                shutil.copyfileobj(src, tmp, 4 * 1024 * 1024)
            local = Path(tmp.name)
        try:
            info = probe_video(local) if local else probe_video(Path("/nonexistent"))
            img = video_frame(local, info.duration) if local else None
            img = img or nas_thumbnail(ctx, rel)
        finally:
            if tmp:
                Path(tmp.name).unlink(missing_ok=True)
        with ctx.source.open(rel) as src:  # hash the first 8 MB + size: enough to catch exact copies
            sha.update(src.read(8 * 1024 * 1024))
        sha.update(str(row["size"]).encode())
        fields.update(duration=info.duration, camera=info.camera, software=info.software)
        if img is not None:
            info.width, info.height = info.width or img.width, info.height or img.height
    else:
        with ctx.source.open(rel) as src:
            data = src.read()
        sha.update(data)
        img, info = read_raw_file(data) if kind == "raw" else read_image(data)
        if img is None:
            img = nas_thumbnail(ctx, rel)
            if img is not None:
                info.width, info.height = info.width or img.width, info.height or img.height
        fields.update(camera=info.camera, software=info.software)

    taken, source = info.taken_at, info.date_source
    if taken is None:
        taken = date_from_name(name)
        source = "name" if taken else "mtime"
    if taken is None:
        taken = datetime.fromtimestamp(row["mtime"])
    fields.update(
        sha1=sha.hexdigest(), width=info.width, height=info.height, taken_at=taken.isoformat(), date_source=source
    )

    if img is not None:
        sig = analyse(img, name, info, ctx.settings.blur_sensitivity, ctx.lang)
        fields.update(
            sharpness=round(sig.sharpness, 1),
            brightness=round(sig.brightness, 1),
            contrast=round(sig.contrast, 1),
            dhash=sig.dhash,
        )
        category, conf, reason = sig.category, sig.confidence, sig.reason
        if kind == "video" and category != "screenshot":
            # A frame says little about a video's blur; screen recordings are caught by their name. What a frame
            # and the duration do say is "started by mistake": proposed for review, never deleted outright.
            duration = fields.get("duration") or 0
            if category == "accidental":
                category, conf, reason = "accidental", 0.55, ctx.t("video that opens on a black or covered frame")
            elif 0 < duration < SHORT_VIDEO_S:
                category, conf = "accidental", 0.55
                reason = ctx.t("very short video ({s} s), often started by mistake", s=f"{duration:.1f}")
            else:
                category, conf, reason = "video", 0.6, ctx.t("video clip")
        thumbnail(img, 360).save(ctx.thumbs / f"{row['id']}.jpg", "JPEG", quality=82)
        thumbnail(img, 1280).save(ctx.thumbs / f"{row['id']}_l.jpg", "JPEG", quality=85)
        fields["thumb"] = f"{row['id']}.jpg"
    else:
        category, conf = ("video", 0.6) if kind == "video" else ("photo", 0.6)
        reason = ctx.t("no preview available (ffmpeg missing)" if kind == "video" else "RAW file, kept as is")
    fields.update(heur_category=category, heur_conf=conf, heur_reason=reason)
    return fields


# --- 4. Duplicates -------------------------------------------------------------------------------------------


NAS_THUMBS = ("SYNOPHOTO_THUMB_XL.jpg", "SYNOPHOTO_THUMB_L.jpg", "SYNOPHOTO_THUMB_M.jpg")


def nas_thumbnail(ctx: Ctx, rel: str) -> Image.Image | None:
    """The preview a Synology NAS already made (`@eaDir/<file>/SYNOPHOTO_THUMB_XL.jpg`), if any."""
    p = PurePosixPath(rel)
    for name in NAS_THUMBS:
        candidate = (p.parent / "@eaDir" / p.name / name).as_posix().removeprefix("./")
        try:
            with ctx.source.open(candidate) as fh:
                img = Image.open(io.BytesIO(fh.read()))
                img.load()
                return img.convert("RGB")
        except OSError, ValueError:
            continue
    return None


def find_duplicates(ctx: Ctx, max_distance: int = 6, window_s: int = 900) -> dict:
    """Exact copies (same bytes) anywhere, and near-identical shots taken within a few minutes."""
    rows = ctx.catalog.query(
        "SELECT id, rel, kind, sha1, dhash, taken_at, sharpness, width, height, size, heur_category, heur_conf "
        "FROM items "
        "WHERE error IS NULL AND sha1 IS NOT NULL AND companion_of IS NULL "
        "AND COALESCE(heur_category, '') != 'junk' ORDER BY taken_at"
    )
    parent = {r["id"]: r["id"] for r in rows}

    def find(x: int) -> int:
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    def union(a: int, b: int) -> None:
        parent[find(a)] = find(b)

    exact: dict[str, int] = {}
    for r in rows:
        if r["sha1"] in exact:
            union(r["id"], exact[r["sha1"]])
        else:
            exact[r["sha1"]] = r["id"]
    images = [r for r in rows if r["dhash"] and r["kind"] != "video"]
    times = [datetime.fromisoformat(r["taken_at"]).timestamp() for r in images]
    for i, a in enumerate(images):
        j = i + 1
        while j < len(images) and times[j] - times[i] <= window_s:
            if hamming(a["dhash"], images[j]["dhash"]) <= max_distance:
                union(a["id"], images[j]["id"])
            j += 1

    groups: dict[int, list[dict]] = defaultdict(list)
    for r in rows:
        groups[find(r["id"])].append(r)
    updates, dup_count = [], 0
    for gid, members in groups.items():
        if len(members) < 2:
            continue
        best = max(members, key=_quality)
        for m in members:
            is_best = m["id"] == best["id"]
            fields = {"dup_group": gid, "best_in_group": int(is_best)}
            already_bad = (
                m["heur_category"] in ("blurry", "accidental", "screenshot", "junk") and (m["heur_conf"] or 0) >= 0.85
            )
            if not is_best and not already_bad:
                same = m["sha1"] == best["sha1"]
                fields.update(
                    heur_category="duplicate",
                    heur_conf=0.99 if same else 0.8,
                    heur_reason=ctx.t(
                        "exact copy of {name}" if same else "near-identical to a sharper shot: {name}",
                        name=PurePosixPath(best["rel"]).name,
                    ),
                )
                dup_count += 1
            updates.append((m["id"], fields))
    ctx.catalog.update_many(updates)
    ctx.log(
        ctx.t(
            "Duplicates: {n} extra copies in {g} groups", n=dup_count, g=sum(1 for g in groups.values() if len(g) > 1)
        )
    )
    return {"duplicates": dup_count}


_COPY_WORDS = re.compile(r"backup|sauvegarde|copy|copie|kopie|\(\d+\)|export|old|ancien", re.IGNORECASE)


def _quality(m: dict) -> tuple:
    """Which member of a duplicate group to keep: sharpest and largest, then the original rather than a copy."""
    pixels = (m["width"] or 1) * (m["height"] or 1)
    return (
        round((m["sharpness"] or 0) * math.log(pixels + 2)),
        m["size"] or 0,
        -len(_COPY_WORDS.findall(m["rel"])),
        -len(m["rel"]),
    )


# --- 5. Local pre-sorting (GPU) ------------------------------------------------------------------------------


def prefilter_candidates(ctx: Ctx) -> list[dict]:
    """Photos level 1 may look at: not flagged by the local analysis, no verdict yet, not the RAW of a pair."""
    return ctx.catalog.query(
        "SELECT id, rel, sha1, heur_category, heur_conf FROM items WHERE error IS NULL AND thumb IS NOT NULL "
        "AND sha1 IS NOT NULL AND ai_category IS NULL AND companion_of IS NULL AND kind IN ('image', 'raw') "
        "AND (heur_category = 'photo' OR (heur_category = 'screenshot' AND heur_conf < 0.95)) ORDER BY id"
    )


def refresh_head(ctx: Ctx, pf) -> tuple[object | None, dict[str, float], dict]:
    """Train the head on this library's Claude verdicts when there are enough of them; else zero-shot."""
    lib = ctx.library
    if not lib:
        return None, dict(pf.DEFAULT_THRESHOLDS), {"mode": "zero-shot"}
    sha1s, cats = lib.training_set(pf.MODEL_ID)
    saved = lib.get_meta("prefilter_head")
    if len(sha1s) < pf.MIN_TRAINING:
        return None, dict(pf.DEFAULT_THRESHOLDS), {"mode": "zero-shot", "verdicts": len(sha1s)}
    if saved and saved.get("n") == len(sha1s):
        return pf.Head.from_json(saved["head"]), saved["thresholds"], saved["metrics"]
    vectors = lib.embeddings(sha1s, pf.MODEL_ID)
    emb = np.stack([vectors[s] for s in sha1s])
    labels = np.array([pf.label_of(c) for c in cats])
    oof = pf.cross_validate(emb, labels)
    thresholds = pf.calibrate_thresholds(oof, labels)
    metrics = head_metrics(pf, oof, labels, thresholds)
    head = pf.train_head(emb, labels)
    lib.set_meta(
        "prefilter_head",
        {"n": len(sha1s), "head": head.to_json(), "thresholds": thresholds, "metrics": metrics},
    )
    ctx.log(ctx.t("Local pre-sorting retrained on {n} Claude verdicts", n=len(sha1s)))
    return head, thresholds, metrics


def head_metrics(pf, proba: np.ndarray, labels: np.ndarray, thresholds: dict[str, float]) -> dict:
    """How often level 1 would decide alone, and how often it would then agree with Claude (out-of-fold)."""
    top = proba.argmax(axis=1)
    decided = np.zeros(len(labels), bool)
    for c, t in thresholds.items():
        i = pf.HEAD_CLASSES.index(c)
        decided |= (top == i) & (proba[:, i] >= t)
    return {
        "mode": "learnt",
        "verdicts": len(labels),
        "accuracy": round(float((top == labels).mean()), 4),
        "decided_share": round(float(decided.mean()), 4),
        "decided_agreement": round(float((top[decided] == labels[decided]).mean()), 4) if decided.any() else None,
        "thresholds": thresholds,
    }


def run_prefilter(ctx: Ctx) -> dict:
    mode = ctx.settings.prefilter
    if mode == "off" or ctx.settings.vision == "off":
        return {"skipped": True}
    from . import prefilter as pf

    ok, why = pf.available()
    if not ok:
        ctx.log(ctx.t("Local pre-sorting unavailable ({why}): Claude looks at everything", why=why))
        return {"skipped": True, "reason": why}
    rows = prefilter_candidates(ctx)
    if not rows:
        return {"candidates": 0}
    total = len(rows)
    ctx.report("prefilter", 0, total, ctx.t("Local pre-sorting on the GPU…"))
    embedder = pf.get_embedder()

    # Embeddings: from the library when known, else computed from the 1280 px previews, in GPU batches.
    known = ctx.library.embeddings([r["sha1"] for r in rows], pf.MODEL_ID) if ctx.library else {}
    todo = [r for r in rows if r["sha1"] not in known]
    for start in range(0, len(todo), 128):
        ctx.check()
        chunk = todo[start : start + 128]
        imgs = []
        for r in chunk:
            with Image.open(ctx.thumbs / f"{r['id']}_l.jpg") as im:
                imgs.append(im.convert("RGB"))
        vecs = embedder.images(imgs)
        fresh = {r["sha1"]: v for r, v in zip(chunk, vecs, strict=True)}
        known.update(fresh)
        if ctx.library:
            ctx.library.store_embeddings(fresh, pf.MODEL_ID)
        ctx.report("prefilter", min(start + 128, len(todo)), total, ctx.t("Local pre-sorting on the GPU…"))
    emb = np.stack([known[r["sha1"]] for r in rows])

    head, thresholds, metrics = refresh_head(ctx, pf)
    if head is not None:
        proba = head.proba(emb)
    else:
        zs = pf.zero_shot(emb, embedder.class_matrix(), embedder.logit_scale)
        proba = np.concatenate([zs, np.zeros((len(zs), 1), np.float32)], axis=1)  # no "other" in zero-shot
    if mode == "measure":
        thresholds = {c: 1.01 for c in thresholds}  # compute everything, decide nothing

    updates, undecided = [], []
    for r, p in zip(rows, proba, strict=True):
        top = pf.HEAD_CLASSES[int(p.argmax())]
        conf = float(p.max())
        fields = {"local_category": top, "local_conf": round(conf, 4)}
        if top in pf.DECIDE_ALONE and conf >= thresholds.get(top, 1.01):
            fields.update(
                ai_category=top,
                ai_conf=round(conf, 3),
                ai_reason=ctx.t("Local pre-sorting: {cat} ({p})", cat=ctx.t(top), p=f"{conf:.2f}"),
                ai_caption="",
                verdict_source="local",
            )
        else:
            undecided.append((r, top))
        updates.append((r["id"], fields))
    ctx.catalog.update_many(updates)
    level1 = total - len(undecided)

    level2 = 0
    if mode == "embeddings+vlm" and undecided:
        level2 = run_local_vlm(ctx, pf, undecided)
    how = ctx.t("learnt on your verdicts") if head is not None else ctx.t("without training yet")
    if mode == "embeddings+vlm":
        ctx.log(
            ctx.t(
                "Local pre-sorting ({how}): {l1} decided by SigLIP, {l2} by {vlm}, {rest} left for Claude",
                how=how,
                l1=level1,
                l2=level2,
                vlm=ctx.settings.local_vlm,
                rest=len(undecided) - level2,
            )
        )
    else:
        ctx.log(
            ctx.t(
                "Local pre-sorting ({how}): {l1} decided by SigLIP, {rest} left for Claude",
                how=how,
                l1=level1,
                rest=len(undecided),
            )
        )
    result = {"candidates": total, "level1": level1, "level2": level2, "metrics": metrics}
    ctx.catalog.set_meta("prefilter", result)
    return result


def run_local_vlm(ctx: Ctx, pf, undecided: list[tuple[dict, str]]) -> int:
    """Level 2: the local vision model settles a photo only when it agrees with level 1's best guess."""
    model = ctx.settings.local_vlm
    if model not in pf.ollama_models():
        ctx.log(ctx.t("Local vision model {m} not found in Ollama: skipped", m=model))
        return 0
    decided = 0
    total = len(undecided)
    with ThreadPoolExecutor(max_workers=2) as pool:

        def ask(item):
            r, top = item
            if ctx.cancelled():
                return r, top, None
            with Image.open(ctx.thumbs / f"{r['id']}_l.jpg") as im:
                return r, top, pf.ask_vlm(im.convert("RGB"), model)

        for n, (r, top, answer) in enumerate(pool.map(ask, undecided), 1):
            if answer and answer == top and answer in pf.CLASSES:
                ctx.catalog.update(
                    r["id"],
                    ai_category=answer,
                    ai_conf=0.8,
                    ai_reason=ctx.t("Local pre-sorting: SigLIP and {m} agree ({cat})", m=model, cat=ctx.t(answer)),
                    ai_caption="",
                    verdict_source="local_vlm",
                )
                decided += 1
            ctx.report("prefilter", n, total, ctx.t("Local vision model on doubtful photos…"))
    ctx.check()
    return decided


def calibration_report(ctx: Ctx) -> dict:
    """Compare level 1 with Claude on this library's verdicts: zero-shot as shipped, and the learnt head."""
    from . import prefilter as pf

    sha1s, cats = ctx.library.training_set(pf.MODEL_ID)
    report: dict = {"verdicts": len(sha1s), "claude_categories": dict(Counter(cats).most_common())}
    if len(sha1s) < 30:
        report["note"] = "not enough Claude verdicts with embeddings"
        return report
    vectors = ctx.library.embeddings(sha1s, pf.MODEL_ID)
    emb = np.stack([vectors[s] for s in sha1s])
    labels = np.array([pf.label_of(c) for c in cats])
    embedder = pf.get_embedder()
    zs = pf.zero_shot(emb, embedder.class_matrix(), embedder.logit_scale)
    zs = np.concatenate([zs, np.zeros((len(zs), 1), np.float32)], axis=1)
    report["zero_shot"] = head_metrics(pf, zs, labels, dict(pf.DEFAULT_THRESHOLDS)) | {"mode": "zero-shot"}
    if len(sha1s) >= pf.MIN_TRAINING:
        ctx.library.set_meta("prefilter_head", None)  # force a fresh training and calibration
        _, _, metrics = refresh_head(ctx, pf)
        report["learnt"] = metrics
    else:
        report["learnt"] = {"note": f"needs {pf.MIN_TRAINING} Claude verdicts, has {len(sha1s)}"}
    return report


# --- 6. Claude vision ---------------------------------------------------------------------------------------


def vision_candidates(ctx: Ctx) -> list[dict]:
    mode = ctx.settings.vision
    if mode == "off":
        return []
    base = (
        "SELECT * FROM items WHERE error IS NULL AND thumb IS NOT NULL AND ai_category IS NULL "
        "AND NOT (heur_category='duplicate' AND heur_conf>=0.99) AND heur_category != 'junk' "
        "AND companion_of IS NULL"
    )
    if mode == "uncertain":
        base += " AND (heur_conf < 0.9 AND NOT (heur_category='photo' AND heur_conf>=0.75))"
    return ctx.catalog.query(base + " ORDER BY taken_at")


def run_vision(ctx: Ctx) -> dict:
    from .vision import Classifier, VisionItem, auth_status

    if ctx.library and ctx.settings.reuse and ctx.settings.vision != "off":
        pending = ctx.catalog.query("SELECT id, sha1 FROM items WHERE ai_category IS NULL AND sha1 IS NOT NULL")
        known = ctx.library.verdicts([r["sha1"] for r in pending], ctx.lang)
        if known:
            ctx.catalog.update_many([(r["id"], known[r["sha1"]]) for r in pending if r["sha1"] in known])
            ctx.log(ctx.t("{n} Claude verdicts reused from earlier cleanups", n=f"{len(known):,}"))
    todo = vision_candidates(ctx)
    if not todo:
        if ctx.settings.vision != "off":
            ctx.log(ctx.t("Claude: nothing left to look at"))
        return {"sent": 0}
    status = auth_status()
    if not status["ok"]:
        ctx.log(ctx.t("Claude unavailable ({reason}): using local analysis only", reason=status["reason"]))
        ctx.catalog.set_meta("vision_error", status["reason"])
        return {"sent": 0, "error": status["reason"]}

    size = max(1, ctx.settings.batch_size)
    total = len(todo)
    ctx.log(
        ctx.t(
            "Claude looks at {n} images in batches of {size} ({how})",
            n=f"{total:,}",
            size=size,
            how=ctx.t("subscription") if status.get("subscription") else status.get("method"),
        )
    )
    batches = []
    for start in range(0, total, size):
        chunk = []
        for r in todo[start : start + size]:
            path = ctx.thumbs / f"{r['id']}_l.jpg"
            if not path.exists():
                continue
            with Image.open(path) as im:
                chunk.append(VisionItem(r["id"], im.copy(), _hint(r)))
        if chunk:
            batches.append(chunk)

    done = [0]
    errors: list[str] = []
    ctx.report("vision", 0, total, ctx.t("Claude is looking at the photos…"))

    def on_batch(batch, verdicts, error):
        if verdicts is None:
            errors.append(error)
            ctx.log(ctx.t("Claude batch failed ({err}); those photos keep the local verdict", err=error[:120]))
        else:
            ctx.catalog.update_many(
                [
                    (
                        v.id,
                        {
                            "ai_category": v.category,
                            "ai_conf": v.confidence,
                            "ai_reason": v.reason[:300],
                            "ai_caption": v.caption[:120],
                            "verdict_source": "claude",
                        },
                    )
                    for v in verdicts
                ]
            )
        done[0] += len(batch)
        ctx.report(
            "vision",
            done[0],
            total,
            ctx.t("Claude is looking at the photos… {done}/{total}", done=f"{done[0]:,}", total=f"{total:,}"),
        )

    classifier = Classifier(ctx.settings.model, ctx.lang, ctx.settings.concurrency)
    asyncio.run(classifier.run(batches, on_batch, ctx.cancelled))
    ctx.check()
    usage = {"calls": classifier.calls, "equivalent_usd": round(classifier.cost_usd, 3), "errors": len(errors)}
    ctx.catalog.set_meta("vision_usage", usage)
    ctx.log(
        ctx.t(
            "Claude done: {calls} requests on the subscription, {failed} failed",
            calls=classifier.calls,
            failed=len(errors),
        )
    )
    return {"sent": total, **usage}


RECEIVED = re.compile(r"whatsapp|messenger|telegram|signal|received|re[çc]us?\b|\bsent\b", re.IGNORECASE)


def _hint(r: dict) -> str:
    bits = [f"file {PurePosixPath(r['rel']).name}"]
    if r["kind"] == "video":
        bits.append(f"VIDEO key frame, {r['duration'] or 0:.0f}s")
    bits.append(f"{r['width']}×{r['height']}")
    bits.append(f"camera: {r['camera']}" if r["camera"] else "no camera metadata")
    if RECEIVED.search(r["rel"]):
        bits.append("its folder suggests it was received from someone, not taken by the owner")
    if r["heur_category"] == "duplicate":
        bits.append("hint: near-identical burst shot, a sharper copy exists")
    elif r["heur_category"] not in ("photo", "video"):
        bits.append(f"local hint: {r['heur_category']} ({r['heur_reason']})")
    return ", ".join(bits)


# --- 6. Organise -----------------------------------------------------------------------------------------------


def period_of(iso: str | None, group_by: str) -> str:
    if not iso:
        return "unknown"
    return {"year": iso[:4], "month": iso[:7], "day": iso[:10]}[group_by]


def combine(row: dict) -> tuple[str, float, str]:
    """Final category from the local signals and Claude's verdict."""
    h_cat, h_conf = row["heur_category"] or "photo", row["heur_conf"] or 0.5
    a_cat, a_conf = row["ai_category"], row["ai_conf"] or 0.0
    h_reason, a_reason = row["heur_reason"] or "", row["ai_reason"] or ""
    if row["kind"] == "video":
        if a_cat == "screenshot" and a_conf >= 0.8:
            return a_cat, a_conf, a_reason
        if a_cat == "accidental" and a_conf >= 0.8:
            # Claude only sees one frame of a video: enough to suspect a mistake, not to delete it.
            return a_cat, 0.55, a_reason
        if h_cat in ("screenshot", "accidental"):
            return h_cat, h_conf, h_reason
        return "video", 0.9, a_reason or h_reason
    if h_cat == "duplicate" or h_conf >= 0.95:
        return h_cat, h_conf, h_reason
    if a_cat:
        if a_cat == "blurry" and h_cat == "photo" and (row["sharpness"] or 0) > 400:
            return "photo", 0.6, a_reason  # Claude saw softness, the pixels say it is sharp: let the user decide
        return a_cat, a_conf, a_reason
    if h_conf >= 0.5:
        return h_cat, h_conf, h_reason
    return "photo", 0.5, h_reason


def organise(ctx: Ctx) -> dict:
    policy = ctx.settings.policy
    rows = ctx.catalog.query("SELECT * FROM items")
    updates = []
    for r in rows:
        period = period_of(r["taken_at"], ctx.settings.group_by)
        if r["error"]:
            updates.append((r["id"], {"period": period, "category": "photo", "auto_decision": "keep"}))
            continue
        category, conf, reason = combine(r)
        decision = policy.get(category, "review")
        if decision == "delete" and conf < 0.6:
            decision = "review"
        updates.append(
            (
                r["id"],
                {
                    "period": period,
                    "category": category,
                    "auto_decision": decision,
                    "heur_reason": r["heur_reason"] if r["ai_reason"] else (reason or r["heur_reason"]),
                },
            )
        )
    ctx.catalog.update_many(updates)
    # RAW files shot together with a JPEG follow the JPEG's verdict: same photo, same fate.
    ctx.catalog.query(
        """UPDATE items SET category = p.category, auto_decision = p.auto_decision,
               heur_reason = p.heur_reason, ai_reason = p.ai_reason, ai_caption = p.ai_caption, period = p.period
           FROM (SELECT id, category, auto_decision, heur_reason, ai_reason, ai_caption, period FROM items) AS p
           WHERE items.companion_of = p.id AND items.kind = 'raw' AND items.error IS NULL"""
    )
    # The video half of a Live Photo goes with a deleted still; with a kept still, the live_motion policy decides.
    live = policy.get("live_motion", "keep")
    ctx.catalog.set_meta("live_policy", live)
    ctx.catalog.query(
        """UPDATE items SET category = 'live_motion', period = p.period, heur_reason = ?,
               auto_decision = CASE WHEN p.auto_decision = 'keep' THEN ? ELSE p.auto_decision END
           FROM (SELECT id, auto_decision, period FROM items) AS p
           WHERE items.companion_of = p.id AND items.kind = 'video' AND items.error IS NULL""",
        (ctx.t("motion part of a Live Photo"), live),
    )
    if ctx.library:
        remember(ctx)
    totals = ctx.catalog.totals()
    ctx.log(
        ctx.t(
            "Proposal: keep {keep}, delete {delete}, check {review} (frees {gb} GB)",
            keep=f"{totals['keep']:,}",
            delete=f"{totals['del']:,}",
            review=f"{totals['review']:,}",
            gb=f"{totals['delete_bytes'] / 1e9:.2f}",
        )
    )
    return totals


# --- 7. Apply -----------------------------------------------------------------------------------------------------


def remember(ctx: Ctx) -> None:
    """Save this run's analyses and verdicts in the library, and restore the user's earlier 'keep' choices."""
    rows = ctx.catalog.query("SELECT * FROM items WHERE analysed=1")
    ctx.library.store_analysis(rows, ctx.lang, ctx.thumbs)
    ctx.library.store_verdicts(rows, ctx.lang)
    if not ctx.settings.reuse:
        return
    candidates = [r for r in rows if r["auto_decision"] != "keep" and r["user_decision"] is None and r["sha1"]]
    kept = ctx.library.kept([r["sha1"] for r in candidates])
    ids = [r["id"] for r in candidates if r["sha1"] in kept]
    if ids:
        ctx.catalog.set_user_decision(ids, "keep")
        ctx.log(ctx.t("{n} photos you kept last time are kept again", n=len(ids)))


def backup_changes(ctx: Ctx, rows: list[dict], reorganise: bool, review_as: str) -> dict | None:
    """Targeted backup: archive only the files this apply is about to move or delete."""
    touched = [r for r in rows if (r["decision"] if r["decision"] != "review" else review_as) == "delete" or reorganise]
    if not touched:
        return None
    entries = [Entry(r["rel"], r["size"] or 0, r["mtime"] or 0) for r in touched]
    ctx.log(ctx.t("Backing up the {n} files about to change", n=len(entries)))
    result = backup_mod.make_backup(
        ctx.source,
        entries,
        Path(ctx.settings.backup_dir).expanduser(),
        "zip",
        lambda d, t, f: ctx.report("apply", d, t, ctx.t("Verifying the archive…") if f == "verifying" else f),
        ctx.cancelled,
    )
    ctx.catalog.set_meta("backup", result)
    ctx.log(
        ctx.t(
            "Backup written and verified: {path} ({gb} GB, {s} s)",
            path=result["path"],
            gb=f"{result['bytes'] / 1e9:.2f}",
            s=result["seconds"],
        )
    )
    return result


def apply(ctx: Ctx, mode: str = "trash", reorganise: bool = False, review_as: str = "keep") -> dict:
    """Carry out the decisions. `mode`: `trash` moves rejects to `_PhotoSift_Trash/` (undoable), `delete` removes.

    Items still marked "review" are treated as `review_as` (keep by default: nothing is lost by accident).
    """
    rows = ctx.catalog.items("error IS NULL AND applied IS NULL")
    if ctx.settings.backup == "changes" and not (ctx.catalog.get_meta("backup") or {}).get("path"):
        backup_changes(ctx, rows, reorganise, review_as)
    total = len(rows)
    moved = deleted = organised = 0
    freed = 0
    taken_names: set[str] = set()
    for i, r in enumerate(rows):
        ctx.check()
        decision = r["decision"] if r["decision"] != "review" else review_as
        try:
            if decision == "delete":
                if mode == "delete":
                    ctx.source.remove(r["rel"])
                    ctx.catalog.update(r["id"], applied="deleted")
                    deleted += 1
                else:
                    dest = _free_name(ctx.source, f"{TRASH_DIR}/{r['rel']}", taken_names)
                    ctx.source.move(r["rel"], dest)
                    ctx.catalog.update(r["id"], applied="trashed", applied_rel=dest)
                    moved += 1
                freed += r["size"] or 0
            elif reorganise and r["taken_at"]:
                t = r["taken_at"]
                dest = f"{t[:4]}/{t[:4]}-{t[5:7]}/{PurePosixPath(r['rel']).name}"
                if dest != r["rel"]:
                    dest = _free_name(ctx.source, dest, taken_names)
                    ctx.source.move(r["rel"], dest)
                    ctx.catalog.update(r["id"], applied="moved", applied_rel=dest)
                    organised += 1
                else:
                    ctx.catalog.update(r["id"], applied="kept")
            else:
                ctx.catalog.update(r["id"], applied="kept")
        except OSError as exc:
            ctx.catalog.update(r["id"], error=f"apply: {exc}"[:300])
        if i % 20 == 0:
            ctx.report("apply", i, total, ctx.t("Applying… {done}/{total}", done=f"{i:,}", total=f"{total:,}"))
    ctx.report("apply", total, total, ctx.t("Done"))
    if ctx.library:
        ctx.library.remember_kept([r for r in rows if r["decision"] == "keep" and r["auto_decision"] != "keep"])
    touched = {str(PurePosixPath(r["rel"]).parent) for r in rows if str(PurePosixPath(r["rel"]).parent) != "."}
    ctx.source.prune_empty(touched)
    result = {"trashed": moved, "deleted": deleted, "reorganised": organised, "freed_bytes": freed, "mode": mode}
    ctx.catalog.set_meta("applied", result)
    ctx.log(
        ctx.t(
            "Applied: {moved} moved to {trash}, {deleted} deleted, {filed} filed by date, {gb} GB freed",
            moved=moved,
            trash=TRASH_DIR,
            deleted=deleted,
            filed=organised,
            gb=f"{freed / 1e9:.2f}",
        )
    )
    return result


def _free_name(source: Source, rel: str, taken: set[str]) -> str:
    path = PurePosixPath(rel)
    candidate, n = rel, 1
    while candidate in taken or source.exists(candidate):
        candidate = str(path.with_name(f"{path.stem} ({n}){path.suffix}"))
        n += 1
    taken.add(candidate)
    return candidate


def undo(ctx: Ctx) -> dict:
    """Put trashed and re-filed files back where they were. Permanently deleted files need the backup."""
    rows = ctx.catalog.query("SELECT * FROM items WHERE applied IN ('trashed', 'moved') ORDER BY id DESC")
    restored, failed = 0, 0
    for r in rows:
        try:
            ctx.source.move(r["applied_rel"], r["rel"])
            ctx.catalog.update(r["id"], applied=None, applied_rel=None)
            restored += 1
        except OSError:
            failed += 1
    ctx.catalog.query("UPDATE items SET applied=NULL WHERE applied='kept'")
    ctx.source.prune_empty({str(PurePosixPath(r["applied_rel"]).parent) for r in rows if r["applied_rel"]})
    ctx.catalog.set_meta("applied", None)
    ctx.log(
        ctx.t("Undo: {restored} files restored, {failed} could not be moved back", restored=restored, failed=failed)
    )
    return {"restored": restored, "failed": failed}


def thumb_bytes(ctx: Ctx, item_id: int, large: bool = False) -> bytes | None:
    path = ctx.thumbs / (f"{item_id}_l.jpg" if large else f"{item_id}.jpg")
    if path.exists():
        return path.read_bytes()
    return None


def image_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, "JPEG", quality=85)
    return buf.getvalue()
