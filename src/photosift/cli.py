"""Command line: `photosift` opens the web app; `photosift login` signs Claude in; `photosift scan` runs headless."""

from __future__ import annotations

import argparse
import json
import socket
import subprocess
import sys
import threading
import time
import webbrowser

from . import __version__


def _free_port(preferred: int) -> int:
    for port in [preferred, *range(preferred + 1, preferred + 20)]:
        with socket.socket() as s:
            try:
                s.bind(("127.0.0.1", port))
                return port
            except OSError:
                continue
    raise SystemExit("No free port found")


def cmd_serve(args) -> None:
    import uvicorn

    from .server import create_app

    port = _free_port(args.port)
    url = f"http://127.0.0.1:{port}/"
    print(f"PhotoSift {__version__} — {url}  (Ctrl+C to stop)")
    if not args.no_browser:
        threading.Thread(target=lambda: (time.sleep(1.0), webbrowser.open(url)), daemon=True).start()
    uvicorn.run(create_app(), host="127.0.0.1", port=port, log_level="warning")


def cmd_login(args) -> None:
    from .vision import auth_status, cli_path

    cli = cli_path()
    if not cli:
        raise SystemExit("Claude Code CLI not found. Reinstall PhotoSift (it ships with the Agent SDK).")
    status = auth_status()
    if status["ok"] and not args.force:
        print(f"Already signed in ({status['method']}, {status.get('account') or 'account'}).")
        return
    subprocess.run([cli, "auth", "login"], check=False)
    print(json.dumps(auth_status(), indent=2))


def cmd_status(args) -> None:
    from .media import HEIF, ffmpeg_available
    from .vision import auth_status

    print(
        json.dumps(
            {"version": __version__, "claude": auth_status(), "ffmpeg": ffmpeg_available(), "heif": HEIF}, indent=2
        )
    )


def cmd_scan(args) -> None:
    """Run the whole analysis without the UI and print the proposal (nothing is applied unless --apply)."""
    from .config import JobSettings, SourceSpec
    from .jobs import JobManager

    settings = JobSettings(
        source=SourceSpec(kind="local", path=args.path), backup=args.backup, vision=args.vision, group_by=args.group_by
    )
    if args.backup_dir:
        settings.backup_dir = args.backup_dir
    manager = JobManager()
    job = manager.create(settings, lang=args.lang)
    last = ""
    while job.thread and job.thread.is_alive():
        p = job.progress
        line = f"[{p['step']}] {p['message']}"
        if line != last:
            print(line, file=sys.stderr)
            last = line
        time.sleep(0.5)
    summary = manager.summary(job)
    if job.status != "review":
        raise SystemExit(f"Job ended with status {job.status}: {job.record.get('error')}")
    ctx = manager.context(job)
    print(json.dumps({"job": job.id, "totals": summary["totals"], "periods": ctx.catalog.periods()}, indent=1))
    if args.apply:
        manager.apply(job.id, {"mode": "trash"})
        job.thread.join()
        print(json.dumps(manager.summary(job).get("result"), indent=1))
    else:
        print(f"Review it in the web app (`photosift`), job {job.id}.", file=sys.stderr)


def cmd_calibrate(args) -> None:
    """Run Claude on a sample of a library as the reference and measure the local pre-sorting against it."""
    from . import pipeline
    from .config import JobSettings, SourceSpec
    from .jobs import JobManager

    settings = JobSettings(
        source=SourceSpec(kind="local", path=args.path),
        backup="none",
        vision="all",
        prefilter="measure",
        sample=args.sample,
    )
    manager = JobManager()
    job = manager.create(settings, lang=args.lang)
    last = ""
    while job.thread and job.thread.is_alive():
        p = job.progress
        line = f"[{p['step']}] {p['message']}"
        if line != last:
            print(line, file=sys.stderr)
            last = line
        time.sleep(0.5)
    if job.status != "review":
        raise SystemExit(f"Job ended with status {job.status}: {job.record.get('error')}")
    report = pipeline.calibration_report(manager.context(job))
    print(json.dumps(report, indent=1, ensure_ascii=False))
    for key in ("zero_shot", "learnt"):
        m = report.get(key) or {}
        if "decided_share" in m:
            agree = m["decided_agreement"]
            print(
                f"{key}: decides alone {m['decided_share']:.0%} of the photos it sees, agreeing with Claude {agree:.1%}"
                if agree is not None
                else f"{key}: decides nothing alone",
                file=sys.stderr,
            )
    print(f"Nothing was changed in {args.path}. Job {job.id} stays available for review.", file=sys.stderr)


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(prog="photosift", description="Tidy up a photo library with Claude.")
    parser.add_argument("--version", action="version", version=__version__)
    sub = parser.add_subparsers(dest="cmd")
    serve = sub.add_parser("serve", help="open the web app (default)")
    serve.add_argument("--port", type=int, default=8765)
    serve.add_argument("--no-browser", action="store_true")
    login = sub.add_parser("login", help="sign Claude in with your claude.ai subscription")
    login.add_argument("--force", action="store_true")
    sub.add_parser("status", help="show Claude sign-in and optional tools")
    scan = sub.add_parser("scan", help="analyse a folder from the terminal")
    scan.add_argument("path")
    scan.add_argument("--backup", choices=["zip", "7z", "none"], default="zip")
    scan.add_argument("--backup-dir")
    scan.add_argument("--vision", choices=["all", "uncertain", "off"], default="all")
    scan.add_argument("--group-by", choices=["year", "month", "day"], default="month")
    scan.add_argument("--lang", default="en")
    scan.add_argument("--apply", action="store_true", help="move rejects to _PhotoSift_Trash right away")
    cal = sub.add_parser("calibrate", help="measure the local pre-sorting against Claude on a sample (changes nothing)")
    cal.add_argument("path")
    cal.add_argument("--sample", type=int, default=1500)
    cal.add_argument("--lang", default="fr")
    args = parser.parse_args(argv)
    if args.cmd is None:
        args = parser.parse_args(["serve", *(argv or sys.argv[1:])])
    {"serve": cmd_serve, "login": cmd_login, "status": cmd_status, "scan": cmd_scan, "calibrate": cmd_calibrate}[
        args.cmd
    ](args)


if __name__ == "__main__":
    main()
