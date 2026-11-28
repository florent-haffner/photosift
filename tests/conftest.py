from __future__ import annotations

import json
import shutil
import sys
import time
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).parent))

from sample_library import build


@pytest.fixture(scope="session")
def pristine_library(tmp_path_factory) -> Path:
    root = tmp_path_factory.mktemp("pristine") / "Photos"
    build(root)
    return root


@pytest.fixture
def library(pristine_library, tmp_path) -> Path:
    """A fresh copy of the sample library for each test that may modify it."""
    dst = tmp_path / "Photos"
    shutil.copytree(pristine_library, dst)
    return dst


@pytest.fixture
def expected(library) -> dict[str, str]:
    return json.loads((library / "expected.json").read_text())


@pytest.fixture
def home(tmp_path, monkeypatch) -> Path:
    path = tmp_path / "home"
    monkeypatch.setenv("PHOTOSIFT_HOME", str(path))
    return path


def wait_for(job, statuses=("review", "done", "error", "cancelled", "closed"), timeout=120):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if job.status in statuses and not (job.thread and job.thread.is_alive()):
            return job
        time.sleep(0.05)
    raise TimeoutError(f"job stuck in {job.status}: {job.progress}")


def files_in(root: Path) -> set[str]:
    return {p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()}
