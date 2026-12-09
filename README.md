# PhotoSift

Tidy up years of photos in a few minutes. PhotoSift **backs up** a photo library, **sorts it by date** and sets aside
screenshots, photos of screens, blurry or failed photos and duplicates. A **local image model** (on the GPU) settles
the obvious cases, and **Claude** (with your Claude subscription or your API key, your choice) looks at the rest. You
approve everything, month by month, before anything moves, and you can undo it all.

The goal: a **maintenance console for a large photo library** (a NAS with years of family photos, for example), that
sorts automatically and remembers from one cleanup to the next.

![Month-by-month review](docs/screenshots/review-dark.jpg)

- **A native desktop application** for macOS, Windows and Linux, entirely in Rust (egui): no browser or
  web technology. Light or dark, in French or English, usable from the keyboard.
- **The GPU on all three systems**, through a single path (WebGPU): Metal on Mac, Direct3D 12 on Windows, Vulkan on
  Linux; the CPU if no GPU answers. CUDA and DirectML remain available as options.
- **Local models as reinforcement**: an Ollama VLM (Qwen, Gemma…) can decide before Claude.

## Install

Download your system's installer from the [releases](../../releases) (or from the CI artefacts for a development
version):

| System | File |
|---|---|
| macOS (Apple Silicon) | `PhotoSift_x.y.z_aarch64.dmg` |
| Windows | `PhotoSift_x.y.z_x64-setup.exe` |
| Linux (glibc 2.38 or later: Ubuntu 24.04, Debian 13, Fedora 39…) | `photosift_x.y.z_amd64.deb` or `.AppImage` |

The installers are not signed yet. The first time, macOS asks you to go through System Settings › Privacy & Security ›
"Open Anyway", and Windows SmartScreen through "More info › Run anyway".

Then:

1. **Claude**: in **Settings** (gear at the top right), choose how PhotoSift reaches it:
   - **Claude subscription**: install [Claude Code](https://code.claude.com), run `claude` in a terminal and sign in
     with your Claude account (only once). Sorting is included in your plan's usage.
   - **Anthropic API key**: paste a key created in the [Console](https://console.anthropic.com/settings/keys). Billed
     per use, outside the subscription, without Claude Code. Default model: `claude-opus-5-5`.

   As long as nothing is chosen, PhotoSift sorts with local analysis alone.
2. **Local model** (optional, recommended): on the first analysis, PhotoSift offers to download SigLIP (186 MB, once).
3. **ffmpeg** (optional) for videos; on Linux, `libheif-examples` for iPhone HEIC photos.

## Screenshots

| | |
|---|---|
| ![Home](docs/screenshots/home-dark.jpg) | ![Analysis in progress](docs/screenshots/progress-dark.jpg) |
| ![Viewer: Claude's opinion and local analysis](docs/screenshots/viewer-dark.jpg) | ![Review, light theme](docs/screenshots/review-light.jpg) |
| ![Wizard: local pre-sorting and Claude](docs/screenshots/wizard-light.jpg) | ![Home, light theme](docs/screenshots/home-light.jpg) |
| ![Settings: access to Claude, updates](docs/screenshots/settings-light.jpg) | |

They are taken on the test library (`make samples`: freely licensed images from Openverse, RAW files from
raw.pixls.us), after a real cleanup with Claude, by `make screenshots`.

## How it works

1. **Photo library**: a folder, an external drive or a network share.
   - An already **mounted** share (SMB, NFS, AFP) appears under "Network & drives". On Windows, a UNC path
     (`\\nas\photos`) works directly.
   - **Connect** to an SMB share: PhotoSift asks the system to mount it (Finder on Mac, gio on Linux); the password
     stays in the system keychain.
2. **Backup**: a `.zip` (fast, opens everywhere) or a `.7z` of the whole folder, read back and verified, with a free
   space check. Nothing is changed until it exists. For a NAS of several TB, the **targeted .zip** only archives the
   files that are about to move, just before applying.
3. **Analysis**:
   - **Dates**: EXIF or video metadata, otherwise the file name (`IMG_20230514_…`, `PXL_…`, WhatsApp…), otherwise the
     file date.
   - **Local signals**: name and screen size for screenshots, sharpness (Laplacian on the sharpest areas, so as not to
     penalise a deliberately blurred background), uniform images, empty files and icons.
   - **Duplicates**: exact copies (SHA-1) and near-identical bursts (dHash a few minutes apart). The best one is kept,
     and the original rather than a copy from "Backup".
4. **Local pre-sorting**: SigLIP runs on the GPU and only settles ordinary photos and obvious screenshots on its own,
   above a confidence threshold. It then learns from Claude's verdicts on your library. An Ollama VLM can confirm
   doubtful cases: its answer only counts if it agrees.
5. **Claude** looks at the rest in batches and explains each choice in one sentence. Three modes: every photo, only
   the doubtful ones, or local only.
6. **Review**: by year, month or day, with three tabs ("Delete", "To check", "Keep"). Reasons are shown; for a
   duplicate, the copy that is kept appears next to it.
   Shortcuts: `←` `→` to navigate, `K` to keep, `D` to delete, `Space` to open.
7. **Apply**: discarded files go into `_PhotoSift_Trash/`, inside the library, with their folder structure. **Undo**
   puts them back. Permanent deletion exists, but asks for explicit confirmation. Optionally, kept photos are filed
   into `Year/Year-Month/`.

| Type | By default |
|---|---|
| Photo, video, Live Photo video | keep |
| Screenshot, photo of a screen, blurry, failed, duplicate, useless file (empty, icon) | delete |
| Document to archive, short-lived note (receipt, parking…), meme or received image, very short video | to check |

The policy is set per type in "Advanced settings". An uncertain "delete" (confidence < 0.6) becomes "to check". The
details of the strategies and measurements are in [docs/strategies.md](docs/strategies.md), the architecture in
[docs/architecture.md](docs/architecture.md), the move from Python to Rust in
[docs/refactoring-rust.md](docs/refactoring-rust.md), and the analysis of the GPU on Mac in [docs/gpu-mac.md](docs/gpu-mac.md).

## RAW photos

| Brand | Formats |
|---|---|
| Canon | CR2, CR3 (EOS R, M50 and later), CRW |
| Nikon | NEF (DSLR and Z), NRW (Coolpix) |
| Sony | ARW (α, NEX, RX), SR2, SRF |
| Others | DNG, ORF, RW2, RAF, PEF |

- **Preview**: the largest JPEG the camera embeds in the RAW (full size or nearly so on recent bodies). Nothing is
  developed. On Mac, ImageIO takes over for files without a usable preview.
- **Metadata**: body, date and orientation come from an in-house reader (TIFF structure, ISO-BMFF boxes of the CR3).
- **RAW + JPEG pairs** (`IMG_0001.CR3` next to `IMG_0001.JPG`): a single photo. Never treated as duplicates, sent only
  once to Claude, kept or discarded together.

## Lightroom and other photo software

What you have already decided in your photo software comes before everything else. PhotoSift reads each photo's XMP:
the `.xmp` file next to a RAW (Lightroom with "Automatically write changes into XMP", Camera Raw, Bridge, Capture One,
darktable), or the XMP embedded in a JPEG, a DNG or a HEIC.

- **Rated** (one star or more) or **edited** (exposure, tones, colour, crop, local adjustments): kept.
- **Rejected** (rating −1, written by Bridge and Lightroom cloud): proposed for deletion.
- These photos are not sent to Claude; the review says why ("rated 4 ★ in Lightroom"), and the viewer shows the
  rating, the edits and the colour label.
- In a RAW + JPEG pair, the RAW's XMP decides for both.
- The `.xmp` follows its photo: trash, filing by date, deletion, undo and targeted backup.

Limits:
- Lightroom Classic's "picked / rejected" flags stay in its catalogue and are not written to the XMP: only ratings,
  labels and settings are.
- The preview remains the camera's rendering: development settings are not applied.

## Maintaining a large photo library

- **Memory per library**: analyses, Claude's verdicts and embeddings are kept. A new cleanup only reads and sends to
  Claude the new photos, even after filing into Year/Month. Photos you kept against the suggestion stay kept.
- **NAS**: Synology and QNAP system folders (`@eaDir`, `#recycle`, `#snapshot`, `@Recycle`, `.@__thumb`) are ignored;
  the `@eaDir/…/SYNOPHOTO_THUMB_XL.jpg` thumbnails serve as a fallback preview.
- **Volume**: 960 12-Mpx JPEGs analysed in 5 s on a Mac M5 Pro. With Claude, count about 7 s per batch of 8 photos,
  3 batches in parallel; local pre-sorting and the "only doubtful ones" mode reduce that volume.

## Security and privacy

- Everything runs on your machine, in a single process: the interface calls the engine directly, no network port is
  opened.
- Claude only receives 640 px thumbnails and the file names, never the originals. With the subscription, the CLI is
  started without your settings, without `CLAUDE.md`, without tools or MCP servers, and without `ANTHROPIC_API_KEY`:
  it is always the subscription that pays. With an API key, PhotoSift calls `api.anthropic.com` directly.
- The API key is stored in the `api-key` file of the data folder, readable by you alone (permissions 600 on macOS and
  Linux), never in a library or a log; the settings only show its end (`sk-ant-…a1b2`).
- Updates: at launch (can be turned off in Settings, or with `PHOTOSIFT_NO_UPDATE_CHECK=1`), an anonymous request asks
  GitHub for the latest version. Nothing is installed without a click: the installer is downloaded from the GitHub
  release, refused if its SHA-256 does not match, then replaces the app in place (`.app` on macOS, AppImage on Linux,
  installer on Windows). A `.deb` installation is updated by hand.
- Working data (catalogues, thumbnails, memory, model) lives outside the library:
  - macOS: `~/Library/Application Support/PhotoSift`
  - Linux: `~/.local/share/photosift`
  - Windows: `%LOCALAPPDATA%\PhotoSift`
  - or `PHOTOSIFT_HOME` if the variable is set.

## Roadmap

- Dashboard per library: evolution, volume per year, duplicates, recoverable space.
- Scheduled cleanups: weekly scan of new photos, with a notification when a review is waiting.
- Synology Photos integration (DSM API): albums, people, without going through the file system.
- Tags and search ("beach", "birthday") from the captions Claude already produces.
- Signed installers (Developer ID, Authenticode).

## Development

You need Rust (stable), and cargo-packager for the installers (`cargo install cargo-packager --locked`). On Linux:
`libgtk-3-dev libxkbcommon-dev libwayland-dev` (folder picker, window).

```bash
make check
```

```bash
make run
```

| Command | Role |
|---|---|
| `make check` | Formatting, clippy without warnings, engine and interface tests (egui_kittest), without Claude, network or GPU |
| `make run` | The desktop application |
| `make bundle`, `make install` | This system's installers in `dist/packages/`; on Mac, `install` copies the app to `/Applications` |
| `make release-macos` | On the Mac: the `.dmg` of a tag, uploaded and published with `UPLOAD=1` |
| `make ci` | The GitHub CI on the current branch: checks and installers for Linux and Windows |
| `make status` | Connection to Claude, local model, GPU, ffmpeg |
| `make model`, `make test-gpu` | Download SigLIP; check it on the GPU against the reference model |
| `make samples` | A freely licensed test library in `samples/` (Openverse, raw.pixls.us) |
| `make calibrate DIR=…` | Measure pre-sorting against Claude on a sample (changes nothing) |
| `make screenshots` | The README screenshots, taken by the app itself (`--screenshot`) after a real cleanup |
| `FEATURES=cuda make run` | SigLIP on CUDA instead of WebGPU (Linux, CUDA and cuDNN installed); `directml` on Windows |

```
crates/photosift-core/src/
  jobs.rs        background cleanups, steps, resumption after a stop
  pipeline/      one file per step: inventory, explore, analyse, duplicates, presort, claude, organise, apply
  review.rs      what the review reads and changes: items, periods, decisions
  catalog.rs     SQLite catalogue per cleanup; library.rs: memory per library
  vision/        Claude in batches, enforced JSON output: cli.rs (subscription), api.rs (API key), access.rs (the choice, the key)
  update/        new version on GitHub; install.rs: verified download (SHA-256) and replacement
  prefilter/     SigLIP: model and download, embeddings (ONNX Runtime, WebGPU), learned head; Ollama
  media/         dates, metadata, images (HEIC, downscaling, JPEG), video (ffmpeg)
  raw.rs         RAW: metadata and embedded preview; imageio.rs: ImageIO on Mac (HEIC, AVIF, RAW)
  sources.rs     access to a library's files; places.rs: what the folder picker offers
  xmp.rs         ratings, rejections, labels and edits read from the XMP (Lightroom, Capture One, darktable)
  heuristics.rs  screenshots, sharpness, uniform images, dHash; backup.rs: verified zip / 7z
app/src/         the egui application: home, wizard/ (one step per file), job, review/ (periods, grid,
                 viewer, apply), settings (Claude, updates, about), themes
crates/photosift-cli   photosift status|model|scan|calibrate
```

Terminal mode:

```bash
photosift scan ~/Pictures/Export --vision uncertain
```

It shows the proposal without changing anything. The Python version (LangGraph, Agent SDK) is kept under the tag
`v0.2.0`.

## License

MIT: see [LICENSE](LICENSE).
