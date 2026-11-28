"""Local pre-sorting: the cascade rules, with a fake image model (no PyTorch needed), and the real model opt-in."""

from __future__ import annotations

import numpy as np
import pytest
from test_workflow import fake_claude, run  # noqa: F401  (fixture reused)

from photosift import prefilter as pf
from photosift.jobs import JobManager
from photosift.library import Library


class FakeEmbedder:
    """Every image looks like class `guess` with a confidence set by `scale` (zero-shot softmax)."""

    device = "fake"

    def __init__(self, guess: str = "photo", scale: float = 10.0):
        self.dim = 16
        self.i = pf.CLASSES.index(guess)
        self.logit_scale = scale

    def images(self, imgs):
        v = np.zeros((len(imgs), self.dim), np.float32)
        v[:, self.i] = 1
        return v

    def class_matrix(self):
        return np.eye(len(pf.CLASSES), self.dim, dtype=np.float32)


@pytest.fixture
def local_model(monkeypatch):
    holder = {"embedder": FakeEmbedder()}
    monkeypatch.setattr(pf, "available", lambda: (True, ""))
    monkeypatch.setattr(pf, "get_embedder", lambda: holder["embedder"])
    return holder


def test_level1_settles_ordinary_photos_only(home, library, tmp_path, fake_claude, local_model):  # noqa: F811
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="all", backup="none", prefilter="embeddings")
    assert job.status == "review", job.record.get("error")
    items = {r["rel"]: r for r in manager.context(job).catalog.items()}
    local = {rel for rel, r in items.items() if r["verdict_source"] == "local"}
    assert "DCIM/100APPLE/IMG_1000.JPG" in local, "a sharp camera photo is settled locally"
    for rel in (
        "DCIM/100APPLE/IMG_1100.JPG",
        "DCIM/100APPLE/IMG_1500.JPG",
        "Screenshots/Screenshot 2024-03-02 at 10.11.12.png",
    ):
        assert rel not in local, f"{rel}: flagged by the local analysis, level 1 must not touch it"
    sent = set(fake_claude)
    assert not sent & {items[rel]["id"] for rel in local}, "settled photos are not sent to Claude"
    assert items["DCIM/100APPLE/IMG_1000.JPG"]["decision"] == "keep"
    assert manager.summary(job)["prefilter"]["level1"] == len(local)


def test_unsure_level1_and_level2_agreement(home, library, tmp_path, fake_claude, local_model, monkeypatch):  # noqa: F811
    local_model["embedder"] = FakeEmbedder("photo", scale=1.0)  # best guess "photo", far below the threshold
    monkeypatch.setattr(pf, "ollama_models", lambda host="": ["vlm:test"])
    # the local VLM agrees ("photo") on some images and not on others
    monkeypatch.setattr(pf, "ask_vlm", lambda img, model, host="": "photo" if img.width % 2 == 0 else "meme")
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="all", backup="none", prefilter="embeddings+vlm", local_vlm="vlm:test")
    rows = manager.context(job).catalog.items()
    assert not any(r["verdict_source"] == "local" for r in rows), "an unsure level 1 decides nothing alone"
    by_vlm = [r for r in rows if r["verdict_source"] == "local_vlm"]
    assert by_vlm and all(r["ai_category"] == "photo" for r in by_vlm), "level 2 counts only when it agrees"
    assert not set(fake_claude) & {r["id"] for r in by_vlm}


def test_measure_mode_decides_nothing(home, library, tmp_path, fake_claude, local_model):  # noqa: F811
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="all", backup="none", prefilter="measure")
    rows = manager.context(job).catalog.items()
    assert not any((r["verdict_source"] or "").startswith("local") for r in rows)
    assert any(r["local_category"] for r in rows), "level 1's opinion is still recorded for calibration"


def test_head_learns_from_claude_verdicts_only():
    rng = np.random.default_rng(0)
    centers = rng.normal(size=(len(pf.HEAD_CLASSES), 32))
    labels = rng.integers(0, len(pf.HEAD_CLASSES), 1200)
    emb = centers[labels] + rng.normal(scale=0.6, size=(1200, 32))
    emb /= np.linalg.norm(emb, axis=1, keepdims=True)
    oof = pf.cross_validate(emb.astype(np.float32), labels)
    assert (oof.argmax(axis=1) == labels).mean() > 0.9
    thresholds = pf.calibrate_thresholds(oof, labels)
    assert set(thresholds) == set(pf.DECIDE_ALONE) and all(t <= 1.0 for t in thresholds.values())
    for c, t in thresholds.items():
        i = pf.HEAD_CLASSES.index(c)
        chosen = (oof.argmax(axis=1) == i) & (oof[:, i] >= t)
        assert (labels[chosen] == i).mean() >= pf.TARGET_PRECISION


def test_unreachable_precision_means_never_alone():
    rng = np.random.default_rng(1)
    noise = rng.random((400, len(pf.HEAD_CLASSES))).astype(np.float32)
    labels = rng.integers(0, len(pf.HEAD_CLASSES), 400)
    assert all(t > 1 for t in pf.calibrate_thresholds(noise / noise.sum(1, keepdims=True), labels).values())


def test_training_set_ignores_local_verdicts(tmp_path):
    lib = Library("/photos", root=tmp_path)
    lib.store_verdicts(
        [
            {"sha1": "a", "ai_category": "photo", "verdict_source": "claude"},
            {"sha1": "b", "ai_category": "photo", "verdict_source": "local"},
            {"sha1": "c", "ai_category": "meme", "verdict_source": None},
        ],
        "fr",
    )
    lib.store_embeddings({s: np.ones(4) for s in "abc"}, pf.MODEL_ID)
    sha1s, _ = lib.training_set(pf.MODEL_ID)
    assert sorted(sha1s) == ["a", "c"]


@pytest.mark.gpu
def test_real_siglip_model():
    ok, why = pf.available()
    if not ok:
        pytest.skip(why)
    from sample_library import chat_screenshot, receipt_photo, screen_photo, web_screenshot

    e = pf.get_embedder()
    proba = pf.zero_shot(
        e.images([chat_screenshot(), screen_photo(web_screenshot()), receipt_photo()]), e.class_matrix(), e.logit_scale
    )
    got = [pf.CLASSES[i] for i in proba.argmax(axis=1)]
    assert got == ["screenshot", "screen_photo", "ephemeral"]
    assert proba[0].max() >= pf.DEFAULT_THRESHOLDS["screenshot"], "obvious screenshots are settled locally"


def test_calibration_report_and_learnt_head(tmp_path, local_model):
    from photosift.catalog import Catalog
    from photosift.config import JobSettings, SourceSpec
    from photosift.pipeline import Ctx, calibration_report, refresh_head
    from photosift.sources import LocalSource

    lib = Library(str(tmp_path), root=tmp_path / "home")
    rng = np.random.default_rng(3)
    cats = rng.choice(["photo", "screenshot", "meme", "blurry"], 400, p=[0.7, 0.15, 0.1, 0.05])
    centers = {c: rng.normal(size=16) for c in set(cats)}
    vecs = {f"s{i}": centers[c] + rng.normal(scale=0.3, size=16) for i, c in enumerate(cats)}
    lib.store_embeddings(vecs, pf.MODEL_ID)
    lib.store_verdicts(
        [{"sha1": f"s{i}", "ai_category": c, "verdict_source": "claude"} for i, c in enumerate(cats)], "fr"
    )
    ctx = Ctx(
        "j",
        tmp_path,
        JobSettings(source=SourceSpec(path=str(tmp_path))),
        Catalog(tmp_path / "c.sqlite"),
        LocalSource(tmp_path),
        library=lib,
    )
    report = calibration_report(ctx)
    assert report["verdicts"] == 400 and report["learnt"]["accuracy"] > 0.95
    assert report["learnt"]["decided_share"] > 0.5, "a well-separated library is mostly settled locally"
    assert report["learnt"]["decided_agreement"] >= pf.TARGET_PRECISION
    head, _, _ = refresh_head(ctx, pf)
    assert head is not None and lib.get_meta("prefilter_head")["n"] == 400, "the calibrated head is saved"
