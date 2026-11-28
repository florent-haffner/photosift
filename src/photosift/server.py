"""Local web API and static web app. Listens on 127.0.0.1 only."""

from __future__ import annotations

import platform
from pathlib import Path

from fastapi import FastAPI, HTTPException, Request
from fastapi.responses import FileResponse, JSONResponse, Response
from fastapi.staticfiles import StaticFiles

from . import __version__
from .config import CATEGORIES, DEFAULT_POLICY, JobSettings, default_backup_dir
from .jobs import JobError, JobManager
from .media import HEIF, ffmpeg_available
from .sources import list_dir, places

WEB = Path(__file__).parent / "web"
ALLOWED_HOSTS = {"127.0.0.1", "localhost", "[::1]"}


def prefilter_status() -> dict:
    from . import prefilter as pf

    ok, why = pf.available()
    return {
        "available": ok,
        "reason": why,
        "device": pf.device() if ok else None,
        "model": pf.MODEL_ID,
        "ollama": pf.ollama_models(),
    }


def create_app(manager: JobManager | None = None) -> FastAPI:
    app = FastAPI(title="PhotoSift", version=__version__, docs_url="/api/docs", redoc_url=None)
    app.state.jobs = manager or JobManager()

    @app.middleware("http")
    async def guard(request: Request, call_next):
        # The API can read folders and move files, so it only answers this machine's browser:
        # a strict Host check (DNS rebinding) and a custom header on writes (cross-site requests cannot set it).
        host = (request.headers.get("host") or "").rsplit(":", 1)[0]
        if host not in ALLOWED_HOSTS and host != "testserver":
            return JSONResponse({"detail": "forbidden host"}, status_code=403)
        if request.method not in ("GET", "HEAD") and request.headers.get("x-photosift") != "1":
            return JSONResponse({"detail": "missing X-PhotoSift header"}, status_code=403)
        return await call_next(request)

    def jobs() -> JobManager:
        return app.state.jobs

    def fail(exc: Exception, code: int = 400):
        raise HTTPException(code, str(exc)) from exc

    # --- system ------------------------------------------------------------------------------------------

    @app.get("/api/system")
    def system():
        from .vision import auth_status

        return {
            "version": __version__,
            "os": platform.system(),
            "ffmpeg": ffmpeg_available(),
            "heif": HEIF,
            "claude": auth_status(),
            "backup_dir": str(default_backup_dir()),
            "home": str(Path.home()),
            "prefilter": prefilter_status(),
            "categories": CATEGORIES,
            "policy": DEFAULT_POLICY,
        }

    @app.get("/api/places")
    def get_places():
        return places()

    @app.get("/api/browse")
    def browse(path: str = ""):
        try:
            return list_dir(path or str(Path.home()))
        except (FileNotFoundError, PermissionError, OSError) as exc:
            fail(exc, 404)

    # --- jobs --------------------------------------------------------------------------------------------

    @app.get("/api/jobs")
    def list_jobs():
        out = []
        for job in sorted(jobs().jobs.values(), key=lambda j: j.record["created"], reverse=True):
            out.append(
                {k: job.record.get(k) for k in ("id", "label", "created", "status", "error")}
                | {"progress": job.progress}
            )
        return out

    @app.post("/api/jobs")
    async def create_job(request: Request):
        body = await request.json()
        try:
            settings = JobSettings.from_dict(body.get("settings", {}))
            if not settings.source.path and settings.source.kind == "local":
                raise ValueError("Choose a folder first")
            job = jobs().create(settings, body.get("lang", "en"))
        except (ValueError, TypeError, FileNotFoundError, PermissionError, OSError, JobError) as exc:
            fail(exc)
        return {"id": job.id}

    @app.get("/api/jobs/{job_id}")
    def get_job(job_id: str):
        try:
            return jobs().summary(jobs().get(job_id))
        except JobError as exc:
            fail(exc, 404)

    async def _body(request: Request) -> dict:
        return await request.json() if (await request.body()) else {}

    def _do(fn):
        try:
            return fn()
        except JobError as exc:
            fail(exc, 409 if str(exc) == "password_required" else 400)
        except (OSError, ValueError) as exc:
            fail(exc)

    @app.post("/api/jobs/{job_id}/cancel")
    def cancel_job(job_id: str):
        _do(lambda: jobs().cancel(job_id))
        return {"ok": True}

    @app.post("/api/jobs/{job_id}/resume")
    async def resume_job(job_id: str, request: Request):
        body = await _body(request)
        _do(lambda: jobs().resume(job_id, body.get("password")))
        return {"ok": True}

    @app.post("/api/jobs/{job_id}/apply")
    async def apply_job(job_id: str, request: Request):
        body = await _body(request)
        _do(lambda: jobs().apply(job_id, body))
        return {"ok": True}

    @app.post("/api/jobs/{job_id}/undo")
    def undo_job(job_id: str):
        return _do(lambda: jobs().undo(job_id))

    @app.post("/api/jobs/{job_id}/unlock")
    async def unlock_job(job_id: str, request: Request):
        body = await _body(request)
        _do(lambda: jobs().context(jobs().get(job_id), body.get("password")))
        return {"ok": True}

    @app.delete("/api/jobs/{job_id}")
    def delete_job(job_id: str):
        try:
            jobs().delete(job_id)
        except JobError as exc:
            fail(exc)
        return {"ok": True}

    # --- review ------------------------------------------------------------------------------------------

    def ctx_for(job_id: str):
        try:
            return jobs().context(jobs().get(job_id))
        except JobError as exc:
            fail(exc, 409 if str(exc) == "password_required" else 404)

    @app.get("/api/jobs/{job_id}/periods")
    def periods(job_id: str):
        ctx = ctx_for(job_id)
        return {"periods": ctx.catalog.periods(), "totals": ctx.catalog.totals()}

    ITEM_FIELDS = (
        "id",
        "rel",
        "kind",
        "size",
        "width",
        "height",
        "duration",
        "taken_at",
        "date_source",
        "period",
        "camera",
        "sharpness",
        "category",
        "decision",
        "auto_decision",
        "user_decision",
        "heur_reason",
        "ai_category",
        "ai_conf",
        "ai_reason",
        "ai_caption",
        "dup_group",
        "best_in_group",
        "thumb",
        "error",
        "applied",
        "companion_of",
        "verdict_source",
        "local_category",
        "local_conf",
    )

    @app.get("/api/jobs/{job_id}/items")
    def items(
        job_id: str,
        period: str | None = None,
        decision: str | None = None,
        category: str | None = None,
        limit: int = 2000,
        offset: int = 0,
    ):
        ctx = ctx_for(job_id)
        where, params = ["1=1"], []
        if period:
            where.append("COALESCE(period,'unknown')=?")
            params.append(period)
        if decision:
            where.append("COALESCE(user_decision, auto_decision, 'review')=?")
            params.append(decision)
        if category:
            where.append("category=?")
            params.append(category)
        rows = ctx.catalog.items(" AND ".join(where), params, limit=max(1, min(limit, 5000)), offset=max(0, offset))
        groups = {r["dup_group"] for r in rows if r["dup_group"] is not None}
        best = {}
        if groups:
            marks = ",".join("?" * len(groups))
            best = {
                g["dup_group"]: g["id"]
                for g in ctx.catalog.query(
                    f"SELECT dup_group, id FROM items WHERE best_in_group=1 AND dup_group IN ({marks})", groups
                )
            }
        ids = [r["id"] for r in rows]
        with_raw, with_live = set(), set()
        if ids:
            marks = ",".join("?" * len(ids))
            for r in ctx.catalog.query(f"SELECT companion_of, kind FROM items WHERE companion_of IN ({marks})", ids):
                (with_raw if r["kind"] == "raw" else with_live).add(r["companion_of"])
        out = []
        for r in rows:
            item = {k: r.get(k) for k in ITEM_FIELDS}
            kept = best.get(r["dup_group"])
            item["dup_best_id"] = kept if kept != r["id"] else None
            item["has_raw"] = r["id"] in with_raw
            item["has_live"] = r["id"] in with_live
            out.append(item)
        return out

    @app.post("/api/jobs/{job_id}/decisions")
    async def decisions(job_id: str, request: Request):
        body = await request.json()
        ctx = ctx_for(job_id)
        if jobs().get(job_id).status != "review":
            raise HTTPException(409, "Decisions can only change during the review")
        ids = [int(i) for i in body.get("ids", [])]
        if body.get("period") is not None:  # bulk action on a whole period ("*" = every period)
            q, params = ("1=1", []) if body["period"] == "*" else ("COALESCE(period,'unknown')=?", [body["period"]])
            if body.get("from_decision"):
                q += " AND COALESCE(user_decision, auto_decision, 'review')=?"
                params.append(body["from_decision"])
            ids += [r["id"] for r in ctx.catalog.query(f"SELECT id FROM items WHERE {q}", params)]
        decision = body.get("decision")
        try:
            changed = ctx.catalog.set_user_decision(ids, None if decision == "auto" else decision)
        except ValueError as exc:
            fail(exc)
        return {"changed": changed, "totals": ctx.catalog.totals()}

    @app.get("/api/jobs/{job_id}/thumb/{item_id}")
    def thumb(job_id: str, item_id: int, size: str = "s"):
        job = jobs().get(job_id)
        path = job.root / "thumbs" / (f"{item_id}_l.jpg" if size == "l" else f"{item_id}.jpg")
        if not path.exists():
            raise HTTPException(404)
        return FileResponse(path, media_type="image/jpeg", headers={"Cache-Control": "private, max-age=86400"})

    @app.get("/api/jobs/{job_id}/original/{item_id}")
    def original(job_id: str, item_id: int):
        ctx = ctx_for(job_id)
        item = ctx.catalog.item(item_id)
        if not item:
            raise HTTPException(404)
        rel = item["applied_rel"] if item["applied"] in ("trashed", "moved") else item["rel"]
        local = ctx.source.local_path(rel)
        if local and local.exists():
            return FileResponse(local)
        with ctx.source.open(rel) as fh:
            return Response(fh.read(), media_type="application/octet-stream")

    # --- web app -----------------------------------------------------------------------------------------

    app.mount("/assets", StaticFiles(directory=WEB), name="assets")

    @app.get("/")
    def index():
        return FileResponse(WEB / "index.html", headers={"Cache-Control": "no-cache"})

    return app
