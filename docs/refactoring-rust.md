# Report: moving PhotoSift to Rust (0.2 → 0.3)

November 2026. The Python version (FastAPI, LangGraph, Claude Agent SDK, PyTorch) is frozen under the tag `v0.2.0`.
Version 0.3 is a 100 % Rust desktop application, with the same screens and the same steps, in a native egui interface.

## Summary

- **Goal**: a real desktop application, simple to install on macOS, Windows and Linux, without Python, uv or PyTorch
  to set up.
- **Done**: the whole core is ported. LangGraph is replaced by a state machine, the Agent SDK by a direct call to the
  `claude` CLI, PyTorch by ONNX Runtime. The interface is native, in egui.
- **Gained**: a native app in a single binary (20 MB macOS installer), instant startup, HEIC about 3 times faster on
  Mac, one dependency fewer on LangChain's update cycle, strong typing.
- **Worse than before**: on Mac, the local image model runs on the GPU through WebGPU at 105 images/s (fp16), against
  145 with PyTorch on MPS in 0.2 (fp32); see [gpu-mac.md](gpu-mac.md). Direct SMB is replaced by the system's mounting.
- **To check**: WebGPU on the 2080 Ti (Windows and Linux); calibration of pre-sorting on a real library.

## What was ported

| Python 0.2 | Rust 0.3 | Comment |
|---|---|---|
| `server.py` (FastAPI, uvicorn) and `web/` | `app/` (egui) and `review.rs` | No more server or web page: the native interface calls the engine directly. A first Tauri version (a web page in a window) was replaced by egui, for a 100 % Rust app |
| `graph.py` + `jobs.py` (LangGraph, SQLite checkpoint) | `jobs.rs` | Finished steps recorded in `job.json`; resumption relies on the catalogue, as before |
| `vision.py` (Agent SDK) | `vision/cli.rs` (and `vision/api.rs` for an API key) | `claude -p --input-format stream-json --output-format stream-json --json-schema …`, without tools, without settings, without MCP |
| `prefilter.py` (PyTorch, open_clip) | `prefilter/` (ort, ONNX Runtime 1.31) | `Xenova/siglip-base-patch16-224` image encoder; precomputed text embeddings (`models/siglip_classes.json`); logistic head with ndarray |
| `media.py` (Pillow, pillow-heif) | `media/` | `jpeg-decoder` with DCT downscaling, `fast_image_resize`, `kamadak-exif`; HEIC through ImageIO (macOS), `heif-convert` (Linux) or ffmpeg |
| `raw.py` (rawpy / LibRaw) | `raw.rs` | No more LibRaw: the largest embedded JPEG, ImageIO as a fallback on Mac |
| `catalog.py`, `library.py` | `catalog.rs`, `library.rs` (rusqlite) | Same SQLite schemas |
| `backup.py` (zipfile, py7zr) | `backup.rs` (zip, sevenz-rust2) | Archives read back and verified |
| `sources.py` (direct SMB through smbprotocol) | `sources.rs` | Shares mounted by the system; "Connect" button |
| `cli.py` | `crates/photosift-cli` | `status`, `model`, `scan`, `calibrate` |
| — | `packaging/` (cargo-packager) | `.dmg`, `.exe`, `.deb`, AppImage installers, GPU library included |

Volume: 4,241 lines of Python (plus 1,169 of tests) and 1,100 lines of web become 5,717 lines of Rust for the engine
(unit tests included), 3,347 for the egui interface and 277 of integration tests. The application binary is 40 MB, the
macOS installer 20 MB.

## LangGraph: what removing it changed

LangGraph was used for four things: chaining nine steps, pausing for the review, resuming after a stop, and publishing
progress. In Rust, a loop over `pipeline::STEPS` replaces it, with a `finished_steps` list in `job.json`. The `review`
status replaces `interrupt()`, and the call to `apply` replaces `Command(resume=…)`.

- **Observed advantages**: about 40 Python dependencies fewer (langchain-core, langsmith…), no more deprecation
  warnings to filter, a single place to read a cleanup's state, and a tested resumption
  (`stopped_job_resumes_where_it_was`).
- **Drawback**: no ready-made framework any more if the workflow ever became agentic (parallel branches, several
  pauses). That is not the case today.

## Measurements (Mac M5 Pro, 18 cores)

| | Python 0.2 | Rust 0.3 |
|---|---|---|
| 960 12-Mpx JPEGs (`scan` command, startup included) | 5.6 s | 5.1 s |
| 120 HEICs | 7.2 s | **2.6 s** |
| Startup | about 1 s | instant |
| SigLIP | **145 images/s** (GPU, PyTorch MPS, fp32) | 105 images/s (GPU, WebGPU/Metal, fp16); 24 to 42 on CPU |
| Claude | about 7 s per batch of 8 | identical (same CLI) |

On 100,000 photos, Claude remains the dominant item (several hours). Local pre-sorting goes from 12 to about
16 minutes on Mac, which weighs little against that total.

## Difficulties encountered

- **CoreML refuses the SigLIP model.** In MLProgram format, the first convolution has no `pads` attribute; fixed by
  hand, the model then stumbles on dynamic shapes, even with a fixed batch size. In NeuralNetwork format, it is the
  attention head that fails. The int8 version of the model is faster (55 images/s), but too far from the reference
  model (cosine 0.90 instead of more than 0.98). The Mac therefore goes through WebGPU (Metal), see below. Any
  accelerator that fails falls back to the CPU without breaking pre-sorting.
- **ONNX Runtime 1.31** requires macOS 13.4 and Clang's `clang_rt` library at link time: that is the role of
  `crates/photosift-core/build.rs` and `.cargo/config.toml`.
- **libheif**: `libheif-rs` requires libheif 1.18, missing from Ubuntu 22.04 and 24.04. On Linux, HEICs go through the
  `heif-convert` tool, which the `.deb` package installs.
- **File name case**: on a Mac's disk, `PhotoSift` (the app) and `photosift` (the CLI) are the same file in
  `target/release`. The app's binary is therefore called `photosift-app`; the `.app` keeps the name PhotoSift.
- **Wikimedia Commons** refuses robots the originals and non-standard thumbnail sizes, then blocks the address (429)
  after a few dozen files. The sample-photo script therefore goes through Openverse (freely licensed images, mostly
  hosted on Flickr); Commons remains available with `--source commons`.

## GPU: a single path for the three systems

Question asked: since ONNX Runtime does not use the Mac's GPU, should a small embedded Python environment handle this
part of the pipeline, with the same code on the three systems?

| Option | Mac (M5 Pro) | Windows / Linux | Cost | Verdict |
|---|---|---|---|---|
| Python + embedded `onnxruntime` | Same engine as Rust: CoreML refuses the model, nothing gained | Identical to Rust | An interpreter to ship and sign, one more process | **No**: no gain |
| Python + embedded PyTorch | 145 images/s (MPS) | CUDA; no AMD or Intel GPU on Windows | 0.7 to 2 GB per system, fragile packaging (PyInstaller, signing), slow startup | **No**: about 15 minutes saved on 100,000 photos, for a job of several hours (Claude) |
| **ONNX Runtime + WebGPU, in Rust** | **105 images/s** in fp16, on the GPU (Metal) | Direct3D 12 (all cards) and Vulkan | Nothing: a feature of the same library, still a single binary | **Chosen** |
| Rust + candle (Metal, CUDA) | Probably close to PyTorch | CUDA only | Rewrite the model and the weight conversion | A lead if the Mac's GPU became a bottleneck |

What is in place:
- The `webgpu` feature is enabled by default in the app and the CLI, on the three systems.
- Measurements on the M5 Pro: 105 images/s with the fp16 model (58 in fp32), and the same speed with a single CPU
  core, proof that the GPU does the computation. Without WebGPU: 24 images/s on 18 cores in fp16, 41 in fp32.
- Full analysis and leads to go further (MLX, MPSGraph, Core ML): [gpu-mac.md](gpu-mac.md).
- The reference test passes on the GPU: same result as the Python model.
- Dawn, the WebGPU engine, is a shared library: it is shipped in the installers (`Frameworks` folder of the `.app`,
  next to the `.exe`, in `/usr/lib/PhotoSift` on Linux), and the executable knows how to find it there. The Linux
  version requires glibc 2.38: the Linux packages are built on Ubuntu 24.04.
- If no GPU answers (no Vulkan driver, virtual machine), the session falls back to the CPU. `PHOTOSIFT_GPU=off` forces
  the CPU.
- CUDA and DirectML remain available at build time (`FEATURES=cuda`, `FEATURES=directml`).

## Split by responsibility

Once the interface was in egui, the biggest files were split so that each file has a single role. Public names did not
change (`pipeline::run_vision`, `prefilter::embedder`, `media::read_image`…): each folder re-exports its submodules.

| Before | After |
|---|---|
| `pipeline.rs` (1,250 lines) | `pipeline/`: `mod.rs` (a cleanup's context, shared helpers) and one file per step: `inventory`, `explore`, `analyse`, `duplicates`, `presort`, `claude`, `organise`, `apply` (100 to 240 lines) |
| `prefilter.rs` (550) | `prefilter/`: `model` (file and download), `embedder` (ONNX Runtime, GPU), `head` (zero-shot, learned head, calibration), `ollama` |
| `media.rs` (490) | `media/`: `dates`, `metadata`, `images` (including HEIC), `video` |
| `sources.rs` (360) | `sources.rs` (a library's files) and `places.rs` (what the folder picker offers) |
| `app/src/review.rs` (710) | `review/`: `mod.rs` (state, bottom bar), `periods`, `gallery`, `viewer`, `apply` |
| `app/src/wizard.rs` (430) | `wizard/`: `mod.rs` (navigation, launch) and one step per file: `source`, `backup`, `analysis` |

Duplicates removed:

- Numbers and sizes: `core::i18n::num`, `bytes` and `decimal` serve the engine and the interface. `pipeline::gb` and
  the copies in `app/src/format.rs` are gone; cleanup messages show "1.2 GB" instead of "1.23 GB".
- The timeline's steps (`app/src/job.rs`) come from `pipeline::STEPS` instead of a second list.
- The thumbnail name (`{id}.jpg`, `{id}_l.jpg`) is given by `pipeline::thumb_file`, used by the analysis, pre-sorting
  and the interface.
- `pipeline::system_tools` becomes `tools::summary`; `status_color` moves from `home.rs` to `theme.rs`, where `job.rs`
  finds it too.

## Checks done

- `make test-gpu`: SigLIP on the Mac's GPU through WebGPU, identical to the reference model.
- `make check`: formatting, clippy without warnings (with and without the local model), 20 tests at the time. Among
  them, a full cleanup on a synthetic library: backup, fake Claude, review through the API, trash, filing by date,
  undo, memory from one cleanup to the next. On top of that, resumption after a stop and an end-to-end interface test
  (`egui_kittest`).
- SigLIP in Rust gives the same result as the Python reference model (cosine > 0.98).
- A real cleanup in the interface, with the real Claude: 75 photos, 6 requests, none failed, explanations in French.
- Calibration (`make calibrate`) on the test library (335 files, 312 verdicts from Claude, 42 requests): in zero-shot,
  pre-sorting settles 11 % of the photos alone; the head trained on these verdicts settles 31 %, with 100 % agreement
  with Claude in both cases. The zero-shot "photo" threshold went from 0.90 to 0.95 after this measurement (see
  `docs/strategies.md`).
- The macOS installer builds (`make bundle`) and the application starts.

## Next

1. Run the CI (`make ci`) to check the Windows and Linux builds, then test the application on the PC.
2. Calibrate pre-sorting on your photos: `make calibrate DIR=… N=1500` (about 190 Claude requests).
3. Measure WebGPU on the 2080 Ti; if CUDA does clearly better there, offer it in the Linux installer.
4. Sign the installers (Developer ID, Authenticode), then tag `v0.3.0` (the `rust` branch is already merged into
   `master`).
