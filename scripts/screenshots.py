"""Regenerate the README screenshots: `uv run python scripts/screenshots.py`.

Builds the sample library in a temporary folder, runs a real cleanup (with Claude when signed in), serves the app on
a free port and captures it with Playwright through the installed Google Chrome, in light and dark mode.
"""

from __future__ import annotations

import io
import os
import shutil
import socket
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs" / "screenshots"
sys.path.insert(0, str(ROOT / "tests"))


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait(job, statuses, timeout=600):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if job.status in statuses and not (job.thread and job.thread.is_alive()):
            return
        time.sleep(0.2)
    raise TimeoutError(job.status)


def main() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="photosift-shots-"))
    os.environ["PHOTOSIFT_HOME"] = str(tmp / "home")

    import uvicorn
    from PIL import Image
    from playwright.sync_api import sync_playwright
    from sample_library import build

    from photosift.config import JobSettings, SourceSpec
    from photosift.jobs import JobManager
    from photosift.server import create_app
    from photosift.vision import auth_status

    library = tmp / "Photos de famille"
    build(library)
    second = tmp / "NAS-Photos"
    shutil.copytree(library, second)
    vision = "all" if auth_status()["ok"] else "off"
    print(f"Claude: {vision}")

    manager = JobManager()
    settings = JobSettings(
        source=SourceSpec(path=str(library)), backup="zip", backup_dir=str(tmp / "backups"), vision=vision
    )
    review_job = manager.create(settings, lang="fr")
    wait(review_job, {"review", "error"})
    done_job = manager.create(
        JobSettings(
            source=SourceSpec(path=str(second)), backup="changes", backup_dir=str(tmp / "backups"), vision=vision
        ),
        lang="fr",
    )
    wait(done_job, {"review", "error"})
    manager.apply(done_job.id, {"mode": "trash", "reorganise": True})
    wait(done_job, {"done", "error"})

    port = free_port()
    server = uvicorn.Server(uvicorn.Config(create_app(manager), host="127.0.0.1", port=port, log_level="warning"))
    threading.Thread(target=server.run, daemon=True).start()
    while not server.started:
        time.sleep(0.05)
    base = f"http://127.0.0.1:{port}/"
    OUT.mkdir(parents=True, exist_ok=True)

    def save(page, name):
        png = page.screenshot(full_page=False, animations="disabled")
        Image.open(io.BytesIO(png)).convert("RGB").save(OUT / f"{name}.jpg", "JPEG", quality=86, optimize=True)
        print("  ", name)

    with sync_playwright() as p:
        browser = p.chromium.launch(channel="chrome")
        for scheme in ("light", "dark"):
            ctx = browser.new_context(
                viewport={"width": 1360, "height": 860}, device_scale_factor=2, color_scheme=scheme, locale="fr-FR"
            )
            ctx.add_init_script("localStorage.setItem('ps-lang','fr'); localStorage.setItem('ps-theme','system');")
            page = ctx.new_page()

            page.goto(base)
            page.wait_for_selector(".job-row")
            page.wait_for_timeout(600)
            save(page, f"home-{scheme}")

            page.goto(f"{base}#/job/{review_job.id}")
            page.wait_for_selector(".tile img")
            page.wait_for_timeout(1200)
            save(page, f"review-{scheme}")

            if scheme == "light":
                page.click(".tab.review")
                page.wait_for_selector(".tile img")
                page.wait_for_timeout(900)
                save(page, "review-check-light")
                page.click(".tab.delete")
                page.wait_for_timeout(700)
                screen = page.locator(".tile", has_text="Photo d'écran").first
                screen.locator(".img").click()
                page.wait_for_selector(".lightbox img")
                page.wait_for_timeout(900)
                save(page, "viewer-light")
                page.keyboard.press("Escape")

                page.goto(f"{base}#/new")
                page.wait_for_selector(".picker .dirs button")
                page.fill(".picker-head input", str(library))
                page.press(".picker-head input", "Enter")
                page.wait_for_timeout(500)
                page.click("text=Choisir ce dossier")
                page.click("text=Suivant")
                page.click("text=Suivant")
                page.click("summary")
                page.wait_for_timeout(500)
                save(page, "wizard-light")

            page.goto(f"{base}#/job/{done_job.id}")
            page.wait_for_selector("h1")
            page.wait_for_timeout(700)
            save(page, f"done-{scheme}")

            if scheme == "dark":
                running = manager.create(
                    JobSettings(source=SourceSpec(path=str(library)), backup="none", vision=vision, reuse=False),
                    lang="fr",
                )
                page.goto(f"{base}#/job/{running.id}")
                page.wait_for_selector(".timeline")
                page.wait_for_function("document.querySelector('.tl.on') && document.querySelector('.log div')")
                page.wait_for_timeout(2500)
                save(page, "progress-dark")
                wait(running, {"review", "error"})

            mobile = browser.new_context(
                viewport={"width": 390, "height": 844},
                device_scale_factor=3,
                color_scheme=scheme,
                is_mobile=True,
                has_touch=True,
            )
            mobile.add_init_script("localStorage.setItem('ps-lang','fr');")
            m = mobile.new_page()
            m.goto(f"{base}#/job/{review_job.id}")
            m.wait_for_selector(".tile img")
            m.evaluate("document.querySelector('.review-layout main, .gallery').scrollIntoView()")
            m.wait_for_timeout(900)
            save(m, f"mobile-{scheme}")
            mobile.close()
            ctx.close()
        browser.close()
    server.should_exit = True
    shutil.rmtree(tmp, ignore_errors=True)
    print(f"Screenshots in {OUT}")


if __name__ == "__main__":
    main()
