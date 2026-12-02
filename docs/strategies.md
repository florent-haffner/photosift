# Strategies to slim down a photo library

This document tracks what PhotoSift can already do, the quick wins built in, and the ideas still to explore. It is to
be updated with each new strategy.

Each strategy produces a **suggestion**: keep, delete or check. Nothing moves before your review, and applying can
always be undone.

- **Shared safeguards**
  - A proposed deletion with a confidence below 0.6 becomes "to check".
  - The policy can be set per type of photo.
  - Photos kept against the suggestion stay kept in later cleanups.
- **Table legend**
  - Gain: number of files or bytes recoverable.
  - Risk: probability of proposing to delete a photo that matters.
  - Effort: development cost.

## 1. Already in place

| Strategy | Detection | By default | Known limits |
|---|---|---|---|
| Screenshots | Name (FR, EN, DE, ES, IT, CN, JP), iOS/macOS marker, exact screen size without camera data, then Claude | Delete | A renamed screenshot without metadata depends on Claude alone |
| Screen recordings | File name, image seen by Claude | Delete | |
| Photos of screens | Claude (moiré, reflections, frame) | Delete | In "only doubtful ones" mode, a sharp camera photo is not shown to Claude |
| Blurry photos | Sharpness of the sharpest areas (bokeh is not penalised), then Claude | Delete | If Claude says blurry but the pixels are very sharp, the photo becomes "to check" |
| Failed photos | Nearly uniform image, then Claude | Delete | |
| Exact copies | SHA-1 fingerprint, across the whole library | Delete the copy | The original is preferred over a copy filed in a "Backup" folder |
| Near-identical bursts | Close dHash, 15 min apart at most | Delete all but the best | Best = sharpness × resolution, without judging eyes or smiles |
| Documents to archive | Claude (ID, contract, prescription…) | To check | |
| Memes, received images | Claude | To check | |
| RAW + JPEG pairs | Same folder, same name | Judged together | Protects, reduces nothing |
| Regular maintenance | Memory per library: analyses, Claude's verdicts, the user's choices | | A new cleanup only processes what is new |

## 2. Quick wins built in (November 2026)

| Quick win | What changes | By default |
|---|---|---|
| **All cores** | Analysis uses as many threads as cores (32 at most) instead of 6 | |
| **JPEGs decoded at reduced size** | DCT scaling (1/2, 1/4, 1/8) down to 1,280 px minimum; the original size remains the one shown | |
| **Live Photos** | The neighbouring `.MOV` of a photo with the same name follows its fate: deleted with it; if it is kept, the `live_motion` policy decides | Keep. Set `live_motion` to "delete" to keep only still photos |
| **Accidental videos** | Less than 1.5 s, or a black or covered first frame. A "failed" verdict from Claude never deletes a video on its own, as it only sees one frame | To check |
| **Technical junk** | Empty files, images under 256 px (icons, stickers, thumbnails). Never sent to Claude, and never considered the "best version" of a duplicate | Delete |
| **Short-lived documents** | Claude now distinguishes `ephemeral` (receipt, parking spot, timetable, label, whiteboard) from `document` (ID, contract, prescription) | To check |
| **Received images** | A WhatsApp, Messenger, Telegram, Signal or "received" folder is flagged to Claude as a hint | |

### Measured performance (M5 Pro, 18 cores, 12 MP photos)

| | Before | After |
|---|---|---|
| JPEG, per photo, 1 core | 103 ms | **55 ms** |
| JPEG only, 18 cores | 86 photos/s | **151 photos/s** (100,000 in about 11 min) |
| Mixed JPEG + HEIC, default settings | 11.7 photos/s | **26.5 photos/s** |
| HEIC only | 16 photos/s | 16.6 photos/s (HEIC decoding remains the local bottleneck) |

Rust version 0.3, same test photos (synthetic 12 MP files, total time of the `scan` command, startup included):

| | Python 0.2 | Rust 0.3 |
|---|---|---|
| 960 JPEGs | 5.6 s | **5.1 s** (decoding alone: 263 photos/s, 46 ms per photo on 1 core) |
| 120 HEICs | 7.2 s | **2.6 s** (ImageIO, Apple's hardware decoder) |
| Startup | about 1 s (imports) | instant |

For 100,000 photos, the dominant item remains Claude: about 8 h in "every photo" mode.

## 2 bis. Local pre-sorting on the GPU (November 2026)

The goal is to send Claude only the doubtful photos. It is a cascade with explicit rules:

| Level | Tool | What it may decide on its own |
|---|---|---|
| 1 | **SigLIP** (base, patch 16, 224 px; ONNX image encoder in fp16, 186 MB) on the GPU through WebGPU (Metal, Direct3D 12, Vulkan), otherwise CPU | "Ordinary photo → keep" and "screenshot", above a threshold, and only for photos the local analysis has not already flagged (blurry, failed, duplicate, useless file…) |
| 2 | **Local VLM** through Ollama, optional (e.g. Qwen 3.6 27B on the Mac) | A category, only if it **agrees** with level 1's best hypothesis |
| 3 | **Claude** | Everything else, and it provides the training verdicts |

- **Learning**: as soon as a library has at least 150 verdicts from Claude, a logistic regression trained on their
  embeddings replaces the zero-shot. Its thresholds are recalibrated by cross-validation to reach 99 % agreement with
  Claude; if that cannot be reached, level 1 no longer decides anything on its own. Only Claude's verdicts are used for
  training, never local decisions.
- **Cache**: embeddings are kept by fingerprint in the library's memory.
- **Visibility**: the review shows "Local pre-sorting" instead of "Claude" for local verdicts.
- **Calibration**: `make calibrate DIR=… N=1500`. The command changes nothing. It has Claude judge a sample, then
  compares the zero-shot and the learned head: share decided alone, agreement with Claude, thresholds.

Measurements on the M5 Pro:

| | Result |
|---|---|
| SigLIP, Python version 0.2 (PyTorch, MPS GPU, fp32) | 145 images/s (100,000 in about 12 min) |
| SigLIP, Rust version 0.3, 18-core CPU (ONNX Runtime 1.31, fp32) | 39 to 42 images/s |
| SigLIP, Rust version 0.3, **GPU through WebGPU (Metal), fp16** | **105 images/s** (100,000 in about 16 min); 58 in fp32. Details and ideas: [gpu-mac.md](gpu-mac.md) |
| SigLIP zero-shot, 61 images (demo + macOS sample photos) | 21 right out of 61: screenshots, photo of a screen, receipt and meme right; ordinary photos often taken for photos of screens. **None reaches the threshold to decide alone**, so no risk, but no gain either without learning |
| Qwen 3.6 27B (Ollama), per image | 0.8 to 1 s (about 28 h for 100,000: too slow as a first filter, useful as level 2) |
| Full cascade on the demo, with Qwen | 7 of the 22 examinable photos settled locally, all correctly; the rest went through Claude |

**Calibration on the test library** (28/11/2026, version 0.3, `make samples` then `make calibrate`): 335 royalty-free
files (Openverse, raw.pixls.us), of which 312 were judged by Claude (229 photos, 25 screenshots, 21 documents,
15 short-lived notes, 15 memes, 6 photos of screens, 1 failed).

| | Decides alone | Agreement with Claude on those photos | Overall accuracy |
|---|---|---|---|
| Zero-shot, "photo" threshold 0.90 | 16.7 % | 96.2 % (2 errors, both "photo" instead of photo of a screen or meme: the photo would have been kept) | 56 % |
| Zero-shot, "photo" threshold **0.95** (new default) | 10.9 % | 100 % | |
| Head trained on these 312 verdicts (cross-validation) | **31.4 %** | 100 %; screenshots are never settled alone (threshold unreachable) | 85 % |

Conclusion: without learning, pre-sorting saves about 1 Claude call in 10; after a first cleanup of a library, about
1 in 3. A real library, with many more ordinary photos, should do better. This remains to be checked on personal
photos.

## 3. To explore

Ranked by estimated interest. Gains are orders of magnitude; a diagnostic page (item 1) would measure them on a real
library.

| # | Idea | Gain | Risk | Effort | Notes |
|---|---|---|---|---|---|
| 1 | **Diagnosis without changes**: GB and number of files recoverable per strategy, before enabling anything | Helps decide | None | Medium | The natural first screen of an admin console |
| 2 | **Recompressed duplicates everywhere**: perceptual fingerprints indexed across the whole library, without a time window, confirmed by a 2nd measure; WhatsApp "Sent" folders first | High | Low | Low to medium: SigLIP embeddings are already computed and cached | The biggest current gap: WhatsApp or exported copies no longer have the same fingerprint or the EXIF |
| 3 | **Bursts judged by Claude**: photos of the same moment sent together, Claude keeps the best one(s) (eyes, shake, framing) | High | Medium | Medium | Always "to check" |
| 4 | **HEVC / AV1 video re-encoding** | The biggest gain in bytes (often 40 to 50 % on videos) | Medium: quality, creation date to preserve | Medium | Optional, original kept until approval |
| 5 | ~~Local sorting on the GPU before Claude~~ | | | | **In place** (section 2 bis), calibration on a real library to do |
| 6 | **Faster HEIC**: thumbnail embedded in the file for previews | Up to ×5 on iPhone libraries | None | Low to medium | Hardware decoding (ImageIO) is in place on macOS since 0.3 |
| 15 | **Faster SigLIP on the Apple GPU**: WebGPU fp16 (in place) does 105 images/s; MLX, MPSGraph or Core ML could approach PyTorch's 439 in fp16 | ×3 to ×4 on Mac | None | 1 to 4 days | Of little interest while Claude dominates; analysis in [gpu-mac.md](gpu-mac.md) |
| 7 | **RAW policy**: keep only the JPEG of pairs that are not edited or not favourites (XMP ratings) | Very high (25 to 60 MB per RAW) | Medium (photographer's preference) | Medium | |
| 8 | **Old short-lived documents**: propose deleting `ephemeral` items older than N months | Medium | Low | Low | Extends the quick win |
| 9 | **Android Motion Photos** (video embedded in Samsung / Pixel JPEGs) | Medium | Low | Medium | Android's counterpart to Live Photos |
| 10 | **HDR bracketing and panorama sources** (EXIF: exposure compensation, same second) | Low | Low | Medium | For photographers |
| 11 | **Cold archiving** to another drive rather than deletion | Lightens the main library | None | Low | For the undecided |
| 12 | **Lossless JPEG → JPEG XL** (about 20 %, bit-exact reversible) | Medium | Compatibility (Synology Photos does not read JXL) | Low | To revisit when the format is better supported |
| 13 | **"Weak photos"** (low aesthetic score) | Medium | High, very subjective | Low | To keep for a review filter, never automatic |
| 14 | **Working-copy mode**: archive, extract or clone (APFS `cp -c`, reflink), sort the copy, then replace or publish | | None | Medium | A wanted flow; what becomes of the sorted copy needs deciding |
