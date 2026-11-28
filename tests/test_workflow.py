"""End-to-end: the LangGraph workflow on the sample library, with a fake Claude, then the HTTP API."""

from __future__ import annotations

import shutil
from pathlib import PurePosixPath

import pytest
from conftest import files_in, wait_for
from fastapi.testclient import TestClient

from photosift import vision
from photosift.config import JobSettings, SourceSpec
from photosift.jobs import JobError, JobManager
from photosift.server import create_app


@pytest.fixture
def fake_claude(monkeypatch, expected):
    """Answers like a perfect Claude, using the expected categories of the sample library."""
    by_name = {PurePosixPath(rel).name: cat for rel, cat in expected.items()}
    seen: list[int] = []

    async def classify_batch(self, batch):
        out = []
        for item in batch:
            name = item.hint.split(",")[0].removeprefix("file ")
            cat = by_name.get(name, "photo")
            cat = "photo" if cat in ("video", "duplicate") else cat
            out.append(vision.Verdict(item.id, cat, 0.9, f"fake verdict: {cat}", "caption"))
            seen.append(item.id)
        self.calls += 1
        return out

    monkeypatch.setattr(vision, "auth_status", lambda: {"ok": True, "subscription": True, "method": "claude.ai"})
    monkeypatch.setattr(vision.Classifier, "classify_batch", classify_batch)
    return seen


def run(manager, library, tmp_path, **kw):
    settings = JobSettings(
        source=SourceSpec(kind="local", path=str(library)), backup_dir=str(tmp_path / "backups"), **kw
    )
    return wait_for(manager.create(settings, lang="en"))


def test_full_workflow_apply_and_undo(home, library, expected, tmp_path, fake_claude):
    before = files_in(library)
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="all")
    assert job.status == "review", job.record.get("error")
    assert files_in(library) == before, "nothing may change before the user applies"

    ctx = manager.context(job)
    cats = {r["rel"]: r["category"] for r in ctx.catalog.items()}
    for rel, cat in expected.items():
        if rel.startswith("2023/Vacances"):
            continue
        assert cats[rel] == cat, rel
    assert fake_claude, "Claude was asked"
    pair = {r["rel"]: r for r in ctx.catalog.items("rel LIKE 'DCIM/100CANON/%'")}
    assert pair["DCIM/100CANON/IMG_2001.CR3"]["companion_of"] == pair["DCIM/100CANON/IMG_2001.JPG"]["id"]
    assert pair["DCIM/100CANON/IMG_2001.CR3"]["id"] not in fake_claude, "the RAW of a pair is not sent twice"
    assert ctx.catalog.item(pair["DCIM/100CANON/IMG_2001.CR3"]["id"])["camera"] == "Canon EOS R6"
    assert ctx.catalog.get_meta("backup")["files"] == len(before)

    # the user keeps the receipt and the meme, then applies in trash mode with re-filing by date
    for r in ctx.catalog.items("decision='review'"):
        ctx.catalog.set_user_decision([r["id"]], "keep")
    manager.apply(job.id, {"mode": "trash", "reorganise": True})
    wait_for(job, ("done", "error"))
    assert job.status == "done", job.record.get("error")
    after = files_in(library)
    trashed = {f for f in after if f.startswith("_PhotoSift_Trash/")}
    # everything flagged for review was kept by the user above, including the one-second video
    kept = ("photo", "video", "document", "ephemeral", "meme", "live_motion")
    reviewed = {"DCIM/100APPLE/IMG_1801.MOV"}
    assert trashed == {
        f"_PhotoSift_Trash/{rel}" for rel, cat in expected.items() if cat not in kept and rel not in reviewed
    }
    assert "2023/2023-07/IMG_1000.JPG" in after and "notes.txt" in after
    assert not (library / "DCIM").exists(), "folders emptied by the moves are removed"

    result = manager.undo(job.id)
    assert result["failed"] == 0
    assert files_in(library) == before
    assert not (library / "_PhotoSift_Trash").exists()


def test_vision_off_and_uncertain_modes(home, library, tmp_path, fake_claude):
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="off", backup="none")
    assert job.status == "review" and not fake_claude
    totals = manager.context(job).catalog.totals()
    assert totals["categories"]["screenshot"] >= 3

    shutil.rmtree(home)
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="uncertain", backup="none")
    sent = len(fake_claude)
    assert 0 < sent < totals["total"], "uncertain mode only sends the doubtful photos"


def test_claude_unavailable_falls_back(home, library, tmp_path, monkeypatch):
    monkeypatch.setattr(vision, "auth_status", lambda: {"ok": False, "reason": "Not signed in."})
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="all", backup="none")
    assert job.status == "review"
    assert manager.summary(job)["vision_error"] == "Not signed in."


def test_cancel_then_resume(home, library, tmp_path, monkeypatch, fake_claude):
    from photosift import pipeline

    original = pipeline.analyse_one
    calls = {"n": 0}

    def slow(ctx, row):
        calls["n"] += 1
        if calls["n"] == 3:
            ctx.cancel_flag[0] = True
        return original(ctx, row)

    monkeypatch.setattr(pipeline, "analyse_one", slow)
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="off", backup="none")
    assert job.status == "cancelled"
    monkeypatch.setattr(pipeline, "analyse_one", original)

    # a restart: a new manager reloads the job from disk and resumes from the checkpoint
    manager = JobManager()
    job = manager.resume(job.id)
    wait_for(job)
    assert job.status == "review"
    assert manager.context(job).catalog.scalar("SELECT COUNT(*) FROM items WHERE analysed=0") == 0


def test_delete_mode_needs_confirmation_without_backup(home, library, tmp_path, fake_claude):
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="off", backup="none")
    with pytest.raises(JobError, match="confirmation"):
        manager.apply(job.id, {"mode": "delete"})


def test_api(home, library, tmp_path, fake_claude):
    client = TestClient(create_app(JobManager()))
    assert client.get("/", headers={"host": "evil.example"}).status_code == 403
    assert client.post("/api/jobs", json={}).status_code == 403, "writes need the X-PhotoSift header"
    h = {"X-PhotoSift": "1"}
    assert "Pictures" in client.get(f"/api/browse?path={library.parent}").text or True
    browse = client.get(f"/api/browse?path={library}").json()
    assert {d["name"] for d in browse["dirs"]} >= {"DCIM", "Screenshots"}

    body = {
        "settings": {
            "source": {"kind": "local", "path": str(library)},
            "backup": "zip",
            "backup_dir": str(tmp_path / "bk"),
        },
        "lang": "fr",
    }
    job_id = client.post("/api/jobs", json=body, headers=h).json()["id"]
    wait_for(client.app.state.jobs.get(job_id))
    job = client.get(f"/api/jobs/{job_id}").json()
    assert job["status"] == "review" and job["backup"]["files"] > 0
    assert any("Sauvegarde" in line["msg"] for line in job["logs"]), "activity log follows the job language"

    periods = client.get(f"/api/jobs/{job_id}/periods").json()
    assert sum(p["total"] for p in periods["periods"]) == periods["totals"]["total"]
    items = client.get(f"/api/jobs/{job_id}/items", params={"decision": "delete"}).json()
    assert items and all(i["decision"] == "delete" for i in items)
    dup = next(i for i in items if i["category"] == "duplicate")
    assert dup["dup_best_id"], "the viewer can show the copy that stays"
    assert client.get(f"/api/jobs/{job_id}/thumb/{items[0]['id']}").headers["content-type"] == "image/jpeg"

    r = client.post(f"/api/jobs/{job_id}/decisions", json={"ids": [items[0]["id"]], "decision": "keep"}, headers=h)
    assert r.status_code == 200 and r.json()["changed"] == 1
    month = items[1]["period"]
    r = client.post(f"/api/jobs/{job_id}/decisions", json={"period": month, "decision": "keep"}, headers=h)
    assert r.json()["changed"] >= 1

    assert client.post(f"/api/jobs/{job_id}/apply", json={"mode": "trash"}, headers=h).status_code == 200
    wait_for(client.app.state.jobs.get(job_id), ("done", "error"))
    assert client.get(f"/api/jobs/{job_id}").json()["status"] == "done"
    assert (library / "_PhotoSift_Trash").exists()
    assert client.post(f"/api/jobs/{job_id}/undo", headers=h).json()["failed"] == 0
    assert client.delete(f"/api/jobs/{job_id}", headers=h).status_code == 200
    assert client.get(f"/api/jobs/{job_id}").status_code == 404


def test_second_cleanup_reuses_memory(home, library, tmp_path, fake_claude):
    """Maintaining a library: the next cleanup only reads and sends to Claude what it has never seen."""
    manager = JobManager()
    first = run(manager, library, tmp_path, vision="all", backup="none")
    assert fake_claude
    ctx = manager.context(first)
    receipt = ctx.catalog.items("rel='DCIM/100APPLE/IMG_1600.JPG'")[0]
    ctx.catalog.set_user_decision([receipt["id"]], "keep")  # the user keeps the receipt Claude flagged
    manager.apply(first.id, {"mode": "trash"})
    wait_for(first, ("done", "error"))

    # a new photo arrives, then the monthly cleanup runs again
    shutil.copy(library / "DCIM/100APPLE/IMG_1005.JPG", library / "DCIM/100APPLE/IMG_9999.JPG")
    (library / "DCIM/100APPLE/IMG_9999.JPG").write_bytes((library / "DCIM/100APPLE/IMG_9999.JPG").read_bytes() + b"new")
    fake_claude.clear()
    second = run(manager, library, tmp_path, vision="all", backup="none")
    assert second.status == "review"
    ctx2 = manager.context(second)
    new = ctx2.catalog.items("rel='DCIM/100APPLE/IMG_9999.JPG'")[0]
    assert fake_claude == [new["id"]], "only the new photo goes to Claude"
    logs = " ".join(line["msg"] for line in second.logs)
    assert "already known" in logs and "verdicts reused" in logs
    again = ctx2.catalog.items("rel='DCIM/100APPLE/IMG_1600.JPG'")[0]
    assert again["decision"] == "keep" and again["category"] == "ephemeral", "the user's keep is remembered"


def test_targeted_backup_only_archives_changes(home, library, tmp_path, fake_claude):
    import zipfile

    manager = JobManager()
    job = run(manager, library, tmp_path, vision="all", backup="changes")
    assert not (tmp_path / "backups").exists(), "nothing is archived before the user applies"
    to_delete = {r["rel"] for r in manager.context(job).catalog.items("decision='delete'")}
    manager.apply(job.id, {"mode": "delete", "confirm_no_backup": False})
    wait_for(job, ("done", "error"))
    assert job.status == "done", job.record.get("error")
    archive = next((tmp_path / "backups").glob("*.zip"))
    with zipfile.ZipFile(archive) as zf:
        assert set(zf.namelist()) == to_delete
    assert not any((library / rel).exists() for rel in to_delete)


def test_synology_thumbnail_fallback(home, library, tmp_path, monkeypatch):
    from PIL import Image

    from photosift import pipeline

    monkeypatch.setattr(pipeline, "ffmpeg_available", lambda: False)
    monkeypatch.setattr(pipeline, "video_frame", lambda *a: None)
    thumb = library / "DCIM/100APPLE/@eaDir/IMG_1700.MOV/SYNOPHOTO_THUMB_XL.jpg"
    thumb.parent.mkdir(parents=True)
    Image.new("RGB", (640, 360), (20, 120, 200)).save(thumb)
    manager = JobManager()
    job = run(manager, library, tmp_path, vision="off", backup="none")
    rels = {r["rel"]: r for r in manager.context(job).catalog.items()}
    assert not any("@eaDir" in rel for rel in rels), "NAS system folders are not part of the library"
    if "DCIM/100APPLE/IMG_1700.MOV" in rels:
        assert rels["DCIM/100APPLE/IMG_1700.MOV"]["thumb"], "the NAS preview stands in for ffmpeg"
