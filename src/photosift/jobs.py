"""Jobs: one cleanup of one library. Runs the LangGraph workflow in a background thread and tracks progress."""

from __future__ import annotations

import json
import shutil
import threading
import time
import traceback
import uuid
from collections import deque
from datetime import datetime
from pathlib import Path

from langgraph.types import Command

from . import graph as graph_mod
from . import pipeline
from .catalog import Catalog
from .config import JobSettings, data_dir
from .i18n import tr
from .library import Library
from .sources import open_source

ACTIVE = {"running", "applying", "undoing"}


class JobError(RuntimeError):
    pass


class Job:
    def __init__(self, job_id: str, root: Path, record: dict):
        self.id = job_id
        self.root = root
        self.record = record
        self.progress = {"step": record.get("step", "backup"), "done": 0, "total": 0, "message": ""}
        self.logs: deque[dict] = deque(record.get("logs", [])[-300:], maxlen=300)
        self.thread: threading.Thread | None = None
        self.ctx: pipeline.Ctx | None = None
        self.cancel_flag = [False]
        self.started_at = 0.0

    @property
    def lang(self) -> str:
        return self.record.get("lang", "en")

    @property
    def status(self) -> str:
        return self.record["status"]

    def save(self) -> None:
        self.record["logs"] = list(self.logs)[-100:]
        self.record["step"] = self.progress["step"]
        tmp = self.root / "job.json.tmp"
        tmp.write_text(json.dumps(self.record, indent=1, default=str))
        tmp.replace(self.root / "job.json")

    def log(self, message: str) -> None:
        self.logs.append({"t": datetime.now().isoformat(timespec="seconds"), "msg": message})

    def report(self, step: str, done: int, total: int, message: str) -> None:
        if step != self.progress["step"]:
            self.started_at = time.time()
        self.progress = {"step": step, "done": done, "total": total, "message": message}


class JobManager:
    def __init__(self, root: Path | None = None):
        self.root = (root or data_dir()) / "jobs"
        self.root.mkdir(parents=True, exist_ok=True)
        self.checkpointer = graph_mod.sqlite_checkpointer(self.root.parent / "checkpoints.sqlite")
        self.graph = graph_mod.build(self.checkpointer)
        self.jobs: dict[str, Job] = {}
        self._lock = threading.Lock()
        for path in sorted(self.root.glob("*/job.json")):
            try:
                record = json.loads(path.read_text())
            except OSError, json.JSONDecodeError:
                continue
            job = Job(record["id"], path.parent, record)
            if job.status in ACTIVE:  # the app stopped while it was working
                job.record["status"] = "interrupted"
                job.save()
            self.jobs[job.id] = job

    # --- lifecycle ---------------------------------------------------------------------------------------

    def create(self, settings: JobSettings, lang: str = "en") -> Job:
        open_source(settings.source)  # fail fast on a wrong path or bad SMB credentials
        job_id = datetime.now().strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:4]
        root = self.root / job_id
        root.mkdir(parents=True)
        record = {
            "id": job_id,
            "label": settings.source.label(),
            "created": datetime.now().isoformat(),
            "status": "running",
            "settings": settings.public(),
            "lang": lang,
            "error": None,
        }
        job = Job(job_id, root, record)
        job._settings = settings  # keeps the SMB password in memory only
        self.jobs[job_id] = job
        job.save()
        self._run(job, {"job_id": job_id})
        return job

    def get(self, job_id: str) -> Job:
        job = self.jobs.get(job_id)
        if not job:
            raise JobError(f"No such job: {job_id}")
        return job

    def context(self, job: Job, password: str | None = None) -> pipeline.Ctx:
        if job.ctx is None:
            settings = getattr(job, "_settings", None) or JobSettings.from_dict(job.record["settings"])
            if password is not None:
                settings.source.password = password
            if settings.source.kind == "smb" and not settings.source.password and settings.source.username:
                raise JobError("password_required")
            job._settings = settings
            job.ctx = pipeline.Ctx(
                job_id=job.id,
                dir=job.root,
                settings=settings,
                catalog=Catalog(job.root / "catalog.sqlite"),
                source=open_source(settings.source),
                lang=job.record.get("lang", "en"),
                library=Library(settings.source.label()),
                report=job.report,
                log=job.log,
                cancel_flag=job.cancel_flag,
            )
        graph_mod.RUNTIME[job.id] = job.ctx
        return job.ctx

    def _run(self, job: Job, graph_input, status: str = "running") -> None:
        with self._lock:
            if job.thread and job.thread.is_alive():
                raise JobError("This job is already working")
            job.cancel_flag[0] = False
            job.record["status"] = status
            job.record["error"] = None
            job.save()
            job.thread = threading.Thread(
                target=self._worker, args=(job, graph_input), daemon=True, name=f"job-{job.id}"
            )
            job.thread.start()

    def _worker(self, job: Job, graph_input) -> None:
        config = {"configurable": {"thread_id": job.id}}
        try:
            self.context(job)
            job.started_at = time.time()
            for update in self.graph.stream(graph_input, config, stream_mode="updates"):
                for node in update:
                    if node in graph_mod.STEPS:
                        job.record.setdefault("finished_steps", [])
                        if node not in job.record["finished_steps"]:
                            job.record["finished_steps"].append(node)
                job.save()
            snapshot = self.graph.get_state(config)
            if snapshot.next and snapshot.next[0] == "review":
                job.record["status"] = "review"
                job.progress = {
                    "step": "review",
                    "done": 0,
                    "total": 0,
                    "message": tr(job.lang, "Waiting for your review"),
                }
            elif snapshot.values.get("result"):
                job.record["status"] = "done"
                job.record["result"] = snapshot.values["result"]
                job.progress = {"step": "done", "done": 1, "total": 1, "message": tr(job.lang, "Finished")}
            else:
                job.record["status"] = "closed"
        except pipeline.Cancelled:
            job.record["status"] = "cancelled"
            job.log(tr(job.lang, "Stopped. You can resume this job later; nothing was changed in your library."))
        except Exception as exc:
            job.record["status"] = "error"
            job.record["error"] = f"{exc}"
            job.log(tr(job.lang, "Error: {err}", err=exc))
            (job.root / "error.log").write_text(traceback.format_exc())
        finally:
            job.save()

    def resume(self, job_id: str, password: str | None = None) -> Job:
        job = self.get(job_id)
        if job.status not in ("interrupted", "cancelled", "error"):
            raise JobError(f"Job is {job.status}, nothing to resume")
        job.ctx = None
        self.context(job, password)
        self._run(job, None)
        return job

    def cancel(self, job_id: str) -> Job:
        job = self.get(job_id)
        job.cancel_flag[0] = True
        return job

    def apply(self, job_id: str, choice: dict) -> Job:
        job = self.get(job_id)
        if job.status != "review":
            raise JobError("The proposal is not ready to be applied yet")
        self.context(job)
        mode = choice.get("mode", "trash")
        if mode not in ("trash", "delete"):
            raise JobError("mode must be trash or delete")
        backup = job.ctx.catalog.get_meta("backup") or {}
        if mode == "delete" and backup.get("skipped") and not choice.get("confirm_no_backup"):
            raise JobError("Permanent deletion without a backup needs explicit confirmation")
        resume = {
            "action": "apply",
            "mode": mode,
            "reorganise": bool(choice.get("reorganise")),
            "review_as": "delete" if choice.get("review_as") == "delete" else "keep",
        }
        self._run(job, Command(resume=resume), status="applying")
        return job

    def undo(self, job_id: str) -> dict:
        job = self.get(job_id)
        if job.status != "done":
            raise JobError("Only an applied job can be undone")
        ctx = self.context(job)
        result = pipeline.undo(ctx)
        job.record["status"] = "undone"
        job.record["undo"] = result
        job.save()
        return result

    def delete(self, job_id: str) -> None:
        """Forget a job: its catalog and thumbnails. Backups and the library itself are not touched."""
        job = self.get(job_id)
        if job.thread and job.thread.is_alive():
            raise JobError("Stop the job before removing it")
        if job.ctx:
            job.ctx.catalog.close()
        graph_mod.RUNTIME.pop(job_id, None)
        self.checkpointer.delete_thread(job_id)
        shutil.rmtree(job.root, ignore_errors=True)
        self.jobs.pop(job_id, None)

    # --- views -------------------------------------------------------------------------------------------

    def summary(self, job: Job) -> dict:
        data = {
            k: job.record.get(k)
            for k in ("id", "label", "created", "status", "error", "lang", "result", "finished_steps", "undo")
        }
        data["settings"] = job.record["settings"]
        data["progress"] = dict(job.progress)
        if job.status in ACTIVE and job.progress["total"] and job.progress["done"] and job.started_at:
            elapsed = time.time() - job.started_at
            rate = job.progress["done"] / max(elapsed, 0.1)
            data["progress"]["eta_s"] = round((job.progress["total"] - job.progress["done"]) / max(rate, 1e-6))
        data["logs"] = list(job.logs)[-60:]
        db = job.root / "catalog.sqlite"
        if db.exists():
            try:
                ctx = self.context(job)
                data["totals"] = ctx.catalog.totals()
                for key in ("inventory", "backup", "structure", "prefilter", "vision_usage", "vision_error", "applied"):
                    data[key] = ctx.catalog.get_meta(key)
            except JobError as exc:
                data["needs"] = str(exc)
            except Exception as exc:  # a missing network share must not break the job list
                data["needs"] = f"source_unavailable: {exc}"
        return data
