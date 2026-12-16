# PhotoSift architecture

PhotoSift is a local desktop application written in Rust (macOS, Windows, Linux). A Rust core backs up, analyses, has
the photos judged by a local image model on the GPU and then by Claude, and stops for review before any change. The
interface is native, in Rust too (egui), in the same process as the engine.

Version 0.2 (Python, LangGraph, Agent SDK) remains available under the tag `v0.2.0`.

## Overview

```mermaid
flowchart LR
  subgraph "Application (a single Rust process)"
    UI[app/: egui<br/>home, wizard, progress, review]
    JOBS[jobs.rs<br/>threads, steps, resumption]
    PIPE[pipeline/<br/>one step per file]
    REV[review.rs<br/>items, periods, decisions]
    CAT[(catalog.sqlite<br/>per cleanup)]
    LIB[(library.sqlite<br/>per library)]
  end
  SRC[(Photo library<br/>local or mounted)]
  BK[(Archives<br/>.zip / .7z)]
  GPU[[SigLIP ONNX<br/>WebGPU: Metal / D3D12 / Vulkan]]
  OLL[[Ollama<br/>Qwen, local VLM]]
  CLA[[claude CLI<br/>Claude subscription]]
  API[[Anthropic API<br/>user's key]]
  GH[[GitHub Releases]]

  UI --> JOBS --> PIPE
  UI --> REV --> CAT
  PIPE <--> CAT
  PIPE <--> LIB
  PIPE <-->|sources.rs| SRC
  PIPE -->|backup.rs| BK
  PIPE -->|prefilter/, ort| GPU
  PIPE -->|prefilter/ollama.rs, HTTP| OLL
  PIPE -->|vision/cli.rs, stream-json| CLA
  PIPE -->|vision/api.rs, HTTPS| API
  UI -->|update/, HTTPS| GH
```

| Crate / folder | Role |
|---|---|
| `crates/photosift-core` | All the business logic: sources, media, RAW, heuristics, catalogue, memory, backup, pre-sorting, Claude, steps, cleanups, review |
| `app/` | The egui application: theme, system fonts and Phosphor icons, screens, thumbnails, `egui_kittest` tests |
| `crates/photosift-cli` | `photosift` on the command line: `status`, `model`, `scan`, `calibrate` |
| `packaging/` | The installers per system (cargo-packager), GPU library included |
| `models/siglip_classes.json` | The text embeddings of the categories (zero-shot), computed once by `scripts/siglip_classes.py` |

## The workflow

```mermaid
flowchart LR
  B[backup] --> E[explore] --> A[analyse] --> D[duplicates] --> P[prefilter] --> V[vision] --> O[organise] --> R{{review ⏸}}
  R -->|apply| AP[apply]
  AP -->|undo| U[undo]
```

| Step | Function | What it does | Writes to |
|---|---|---|---|
| `backup` | `pipeline/inventory.rs`, `backup.rs` | Inventory. Full archive (stored `zip`, fast LZMA2 `7z`) read back and verified before going on, or deferred (`changes`) until applying | `files`, meta `inventory`, `backup` |
| `explore` | `pipeline/explore.rs` | Organisation (folders per year, camera roll, WhatsApp…), media, RAW + JPEG pairs and Live Photos | `items`, meta `structure` |
| `analyse` | `pipeline/analyse.rs`, `media/`, `raw.rs`, `heuristics.rs` | Date (EXIF, video, name, file), 360 and 1,280 px previews, sharpness, screenshots, uniform images, useless files, dHash. Rayon: one thread per core. Photos already known are taken from memory | `items`, `thumbs/` |
| `duplicates` | `pipeline/duplicates.rs` | Exact copies (SHA-1) and bursts (dHash within 15 min); keeps the best version, the original rather than a copy | `items.dup_group` |
| `prefilter` | `pipeline/presort.rs`, `prefilter/` | SigLIP on the GPU, then an optional Ollama VLM; only settles "ordinary photo" and "obvious screenshot" | `items.ai_*` (local source), embeddings in memory |
| `vision` | `pipeline/claude.rs`, `vision/` | Claude in batches of 8 images, JSON answer enforced by a schema, 3 batches in parallel | `items.ai_*` (source `claude`) |
| `organise` | `pipeline/organise.rs`, `xmp.rs` | Photo software's decision first (rating, rejection, edits), then final category, decision according to the policy, period, fate of pairs; saved to memory | `items.category`, `auto_decision` |
| `review` | `jobs.rs` | The cleanup stops at status `review`; the user changes `user_decision` from the review (`review.rs`) | `items.user_decision` |
| `apply` / `undo` | `pipeline/apply.rs` | Targeted backup if requested, `_PhotoSift_Trash/` trash or deletion, optional Year/Month filing, cleanup of empty folders; can be undone | `items.applied` |

**Resumption.** `jobs.rs` runs the steps in order and records each one in `job.json` (`finished_steps`) as soon as it
finishes. Each step is idempotent on the catalogue (`analysed=0`, verdicts already present…). A cleanup that was
stopped, interrupted by closing the app or failed therefore resumes at the current step. That is what LangGraph did in
version 0.2, here without a dependency.

## Data

```
~/Library/Application Support/PhotoSift/     (Linux: ~/.local/share/photosift, Windows: %LOCALAPPDATA%\PhotoSift,
├── jobs/<id>/                     a cleanup    or $PHOTOSIFT_HOME)
│   ├── job.json                   status, settings, finished steps, log
│   ├── catalog.sqlite             items, files, meta
│   ├── thumbs/<item>.jpg, <item>_l.jpg
│   └── error.log
├── libraries/<hash of the path>/  a library, kept from one cleanup to the next
│   ├── library.sqlite             analyses, verdicts, "keep" choices, embeddings (f16), pre-sorting head
│   └── thumbs/<sha1>.jpg
├── models/siglip-base-patch16-224/vision_model_fp16.onnx   (downloaded on demand, 186 MB)
├── prefs.json                     app preferences (theme, language, updates, last settings)
├── claude.json                    how to reach Claude: {"mode": "subscription" | "api"}
└── api-key                        the API key alone, permissions 600 (absent in subscription mode)
```

- **A cleanup's catalogue** (`catalog.rs`). One row per media item: local signals (`heur_*`), verdict (`ai_*`,
  `verdict_source` = `claude`, `local` or `local_vlm`), pre-sorting opinion (`local_*`), category, automatic decision
  and the user's decision. The effective decision is `COALESCE(user_decision, auto_decision)`. Same schema as the
  Python version.
- **A library's memory** (`library.rs`). Analyses are found again by name + size + modification date (which survives
  Year/Month filing); verdicts, "keep" choices and embeddings by SHA-1 (which survives moves and renames).
- **Pairs**: `items.companion_of`. A RAW follows its photo both ways. A Live Photo's video follows its photo, but a
  decision taken on the video never touches the photo.

## External integrations

| Integration | How | Why this way |
|---|---|---|
| **Claude** | `vision::Claude` reads, for each batch, the choice made in Settings (`vision/access.rs`, `claude.json`) and hands over to one of the two. **Subscription** (`vision/cli.rs`): `claude -p --input-format stream-json --output-format stream-json --json-schema …`, without tools, without settings or `CLAUDE.md`, without MCP, without a saved session, `ANTHROPIC_API_KEY` removed. **API key** (`vision/api.rs`): `POST /v1/messages` on `api.anthropic.com` with `x-api-key`, same instruction, same message (base64 images, 640 px) and same schema through `output_config.format`; cost computed from `usage`. Status: `claude auth status`, or `GET /v1/models`, which costs nothing. Nothing is chosen by default: Claude is then unavailable and the cleanup continues locally | The subscription costs nothing extra; the API key works without Claude Code. No official Rust SDK, hence the direct HTTP call (`ureq`, already used for Ollama). Both answer formats are covered by tests, the API with a fake local server |
| **Updates** | `update/mod.rs`: `GET /repos/florent-haffner/photosift/releases/latest` (anonymous, 10 s), version compared field by field, announced only if this system's installer is published. `update/install.rs`: the file name comes from the parsed version and cargo-packager's convention (`PhotoSift_<v>_aarch64.dmg`, `photosift-app_<v>_x86_64.AppImage`, `photosift-app_<v>_x64-setup.exe`), the `.sha256` published by `release.yml` is checked, then: `hdiutil` + `rsync` into the `.app` in place (macOS), renaming of the AppImage (Linux), NSIS installer in passive mode that relaunches the app (Windows). Only versions built by `release.yml` (`PHOTOSIFT_CHANNEL=release`) look for an update | A single copy of the app, in the same place; nothing installed without a click and a verified checksum |
| **SigLIP** | `ort` (ONNX Runtime 1.31) on the `Xenova/siglip-base-patch16-224` image encoder in fp16 (twice as fast on GPU as fp32, same result). A single GPU path for all three systems: ONNX Runtime's WebGPU engine (Dawn), which goes through Metal on macOS, Direct3D 12 on Windows and Vulkan on Linux. CUDA and DirectML remain build options. Dawn (the WebGPU engine) is a shared library shipped in each installer (`packaging/<system>.json`); on Linux it requires glibc 2.38. An accelerator that fails falls back to all CPU cores. Text embeddings are precomputed | No PyTorch or tokenizer to ship; same result as the reference model, GPU included (test `siglip_matches_the_reference_model`). CoreML refuses this export, and the int8 version drifts too far from the model (cosine 0.90) |
| **Local VLM** | Ollama's HTTP API (`/api/generate`, base64 image, temperature 0), for example `qwen3.6:27b` | Uses the models already installed |
| **JPEG** | `jpeg-decoder` with DCT downscaling (1/2, 1/4, 1/8) down to 1,280 px, `fast_image_resize` (SIMD), `jpeg-encoder` | Downscaled decoding avoids decompressing 12 Mpx to keep 1.6 |
| **HEIC / AVIF** | macOS: ImageIO (hardware decoder). Linux: `heif-dec` / `heif-convert` (libheif-examples package), or libheif linked with the `heif` feature. Windows and fallback: ffmpeg | libheif ≥ 1.18, required by `libheif-rs`, is not yet in common distributions |
| **RAW** | In-house reader: TIFF metadata and CR3 ISO-BMFF boxes, largest embedded JPEG (SOF0 to SOF2); ImageIO as a fallback on macOS | No C library to ship; see `raw.rs`; `camera.rs` lists the RAW extensions by brand and names the camera |
| **XMP** (Lightroom, Camera Raw, Capture One, darktable) | `xmp.rs`: `.xmp` sidecar of a RAW (`IMG.xmp`) or of a file (`IMG.JPG.xmp`), otherwise a packet embedded in the first 512 KB. Rating (−1 to 5), label, edits (non-zero `crs:` settings, crop, white balance, local corrections), software. Read at each cleanup, never taken from memory. A rated, rejected or edited photo gets the matching decision in `organise` and is sent neither to pre-sorting nor to Claude; the sidecar follows its photo in `apply` and `undo` | The user's choice in their software is safer than an estimate. No XML library: the useful fields are simple attributes or elements |
| **EXIF** | `kamadak-exif` (JPEG, HEIF, PNG, WebP, TIFF) | Pure Rust |
| **Video** | `ffprobe` / `ffmpeg` as subprocesses; Synology `@eaDir` thumbnails as a fallback | |
| **Network shares** | Mounted by the system: "Connect" runs `open smb://…` (macOS) or `gio mount` (Linux); direct UNC path on Windows | The system keeps the password in its keychain; PhotoSift never sees it |
| **External programs** | `tools.rs` looks for them in the PATH, in the usual installation folders, then through the login shell | An app launched from the Finder does not inherit the terminal's PATH |

## Interface

The interface is in egui (immediate-mode rendering on the GPU, identical on the three systems), in `app/src`:

| Module | Role |
|---|---|
| `app.rs` | The window: colour halos in the background, top bar (Claude, update available, settings, theme, language), navigation, notifications, `--screenshot` |
| `state.rs` | What the screens share (`Shared`: preferences, jobs, thumbnails, what the machine offers, notifications) and `Go`, the screen a screen asks for: `app.rs` builds it at the end of the frame, so no screen depends on the window or on another screen |
| `settings.rs` | Settings: access to Claude (subscription or API key, test, removal), updates, about |
| `updates.rs` | Updates in the background: check at launch, download, install, restart |
| `home.rs` | Home and recent cleanups |
| `wizard/` | Three-step wizard, one file each: `source.rs` (native `rfd` picker, places from `core::places`, SMB mounting), `backup.rs`, `analysis.rs` (Claude, local model and its download, categories) |
| `job.rs` | Progress (steps, log, contents of the library), result and cancellation |
| `review/` | `mod.rs`: state and bottom bar; `periods.rs`: list of periods; `gallery.rs`: tabs and virtualised grid; `viewer.rs`: keyboard viewer; `apply.rs`: apply dialog |
| `thumbs.rs` | Thumbnails decoded in the background, sent to the GPU, forgotten beyond a budget (900) |
| `theme.rs`, `widgets.rs`, `fonts.rs` | Anthracite palette and warm colours, translucent cards, gradient buttons; system fonts |
| `i18n.rs`, `format.rs`, `prefs.rs` | FR/EN texts, dates and durations (numbers and sizes come from `core::i18n`), preferences (theme, language, updates, last settings) |

The interface calls the engine directly (`JobManager`, `review`): no server or network port. It re-reads a cleanup's
state every 500 ms while it works.

## Concurrency

- **One thread per cleanup** runs the steps; the interface re-reads its state every 500 ms while it works.
- **Analysis**: Rayon, one thread per core; results come back through a channel and are written in batches.
- **Claude**: N threads (3 by default) share the queue of batches; each batch is a `claude` process. Retry with
  exponential backoff; hard stop if the account connection is missing.
- **GPU**: one ONNX session per process, shared between cleanups; batches of 32 images.
- **SQLite** (`rusqlite`, embedded SQLite) in WAL mode, one connection protected by a mutex.

## Extending

- **New category**: `config::CATEGORIES` and `default_policy`; the instruction in `vision/mod.rs`; `prefilter::CLASSES`
  and the descriptions in `scripts/siglip_classes.py` (then rerun the script); the labels in `app/src/i18n.rs`; the
  reasons in `i18n.rs`.
- **New local signal**: `heuristics::analyse` or `analyse_one` (`pipeline/analyse.rs`), then its priority in `combine`
  (`pipeline/organise.rs`).
- **New step**: a file in `pipeline/`, an entry in `pipeline::STEPS` and in the `match` of `jobs.rs`; the timeline in
  `app/src/job.rs` picks it up by itself.
- **New source** (WebDAV, Synology Photos…): today `sources::Source` is a folder; make it a trait with `walk`, `read`,
  `move_to`, `remove`.

## Tests and tools

| Command | Covers |
|---|---|
| `make check` | `cargo fmt`, clippy without warnings (with and without the local model), tests: unit tests, a full cleanup on a synthetic library with a fake Claude (backup, review, trash, filing, undo, memory), resumption after a stop, and the interface end to end (`egui_kittest`: home, wizard, cleanup with a fake Claude, decisions in the review, API key saved then removed in Settings). No network, GPU or Claude |
| `make test-gpu` | The real SigLIP on the machine's GPU, compared with the reference model |
| `make calibrate DIR=…` | Pre-sorting against Claude on a sample of a real library (changes nothing) |
| `make samples` | A royalty-free test library (Openverse, raw.pixls.us) in `samples/` |
| CI (`.github/workflows/ci.yml`) | The same checks and the installers on Linux and Windows, kept as artefacts (macOS: `make check bundle` on a Mac); on pushes to `master` and on demand (`make ci` for another branch) |
| Release (`release.yml`) | On tag `vX.Y.Z`: `.exe`, `.deb` and AppImage in a draft GitHub release, each with its `.sha256`; on a Mac, `make release-macos UPLOAD=1` builds the `.dmg` from the tag's sources, uploads it and publishes; these versions look for updates. `scripts/package.sh` rewrites the home folder as `~` in the binaries (`--remap-path-prefix`), so no local path ships with an installer |
