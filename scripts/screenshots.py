#!/usr/bin/env python3
"""Regenerate the README screenshots (dev tool).

    make screenshots        # = uv run --no-project --with playwright --with pillow python scripts/screenshots.py

Copies the test library (`make samples`) to a temporary folder, runs a real cleanup with the release `photosift`
binary (Claude when signed in, local pre-sorting when the model is there), and captures the interface with
Playwright through the installed Google Chrome, in light and dark mode.
"""

from __future__ import annotations

import io
import json
import os
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs" / "screenshots"
BIN = ROOT / "target" / "release" / "photosift"
KEY = "screenshots"


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Api:
    def __init__(self, base: str):
        self.base = base
        opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor())
        opener.open(f"{base}/?k={KEY}").read()
        self.opener = opener

    def __call__(self, path: str, body: dict | None = None) -> dict:
        req = urllib.request.Request(
            self.base + path,
            data=None if body is None else json.dumps(body).encode(),
            headers={"X-PhotoSift": "1", "Content-Type": "application/json"},
            method="GET" if body is None else "POST",
        )
        return json.loads(self.opener.open(req).read() or b"null")

    def wait(self, job: str, statuses: set[str], timeout: float = 3600) -> dict:
        deadline = time.time() + timeout
        while time.time() < deadline:
            data = self(f"/api/jobs/{job}")
            if data["status"] in statuses:
                return data
            time.sleep(1)
        raise TimeoutError(job)


def main() -> None:
    samples = ROOT / "samples"
    if not samples.is_dir():
        raise SystemExit("run `make samples` first")
    tmp = Path(tempfile.mkdtemp(prefix="photosift-shots-"))
    library = tmp / "Photos de famille"
    shutil.copytree(samples, library, ignore=shutil.ignore_patterns("manifest.json"))
    env = {**os.environ, "PHOTOSIFT_HOME": str(tmp / "home"), "PHOTOSIFT_WEB_DIR": str(ROOT / "web")}
    model = Path.home() / "Library/Application Support/PhotoSift/models"
    if model.is_dir():  # reuse the downloaded local model instead of fetching it again
        (tmp / "home").mkdir()
        os.symlink(model, tmp / "home" / "models")
    port = free_port()
    server = subprocess.Popen([BIN, "serve", "--no-browser", "--port", str(port), "--key", KEY], env=env)
    base = f"http://127.0.0.1:{port}"
    for _ in range(100):
        try:
            api = Api(base)
            break
        except OSError:
            time.sleep(0.1)
    system = api("/api/system")
    vision = "all" if system["claude"]["ok"] else "off"
    prefilter = "embeddings" if system["prefilter"]["available"] else "off"
    print(f"Claude: {vision}, local pre-sorting: {prefilter}")
    settings = {"path": str(library), "backup": "zip", "backup_dir": str(tmp / "backups"), "vision": vision,
                "prefilter": prefilter}
    review = api("/api/jobs", {"settings": settings, "lang": "fr"})["id"]
    api.wait(review, {"review", "error"})
    OUT.mkdir(parents=True, exist_ok=True)

    def save(page, name):
        png = page.screenshot(full_page=False, animations="disabled")
        Image.open(io.BytesIO(png)).convert("RGB").save(OUT / f"{name}.jpg", "JPEG", quality=86, optimize=True)
        print("  ", name)

    with sync_playwright() as p:
        browser = p.chromium.launch(channel="chrome")
        for scheme in ("dark", "light"):
            ctx = browser.new_context(
                viewport={"width": 1360, "height": 860}, device_scale_factor=2, color_scheme=scheme, locale="fr-FR"
            )
            ctx.add_init_script("localStorage.setItem('ps-lang','fr'); localStorage.setItem('ps-theme','system');")
            page = ctx.new_page()
            page.goto(f"{base}/?k={KEY}")
            page.wait_for_selector(".job-row")
            page.wait_for_timeout(800)
            save(page, f"home-{scheme}")

            page.goto(f"{base}/?k={KEY}#/job/{review}")
            page.wait_for_selector(".tile img")
            page.wait_for_timeout(1500)
            save(page, f"review-{scheme}")

            if scheme == "dark":
                page.locator(".tile .img").first.click()
                page.wait_for_selector(".lightbox img")
                page.wait_for_timeout(900)
                save(page, "viewer-dark")
                page.keyboard.press("Escape")
                running = api("/api/jobs", {"settings": {**settings, "backup": "none", "reuse": False}, "lang": "fr"})
                page.goto(f"{base}/?k={KEY}#/job/{running['id']}")
                page.wait_for_selector(".timeline")
                page.wait_for_function("document.querySelector('.tl.on') && document.querySelector('.log div')")
                page.wait_for_timeout(2500)
                save(page, "progress-dark")
                api(f"/api/jobs/{running['id']}/cancel", {})
            else:
                page.goto(f"{base}/?k={KEY}#/new")
                page.wait_for_selector(".picker .dirs button")
                page.fill(".picker-head input", str(library))
                page.press(".picker-head input", "Enter")
                page.wait_for_timeout(500)
                page.click("text=Choisir ce dossier")
                page.click("text=Suivant")
                page.click("text=Suivant")
                page.wait_for_timeout(600)
                save(page, "wizard-light")
            ctx.close()
        browser.close()
    server.terminate()
    shutil.rmtree(tmp, ignore_errors=True)
    print(f"Screenshots in {OUT}")


if __name__ == "__main__":
    main()
