# To do

One list for what comes next: the end of the move to Rust first, then the features.

## Requested

What the author of the project asked for, with the date. Nothing recorded yet.

## Suggested

Ideas noted while working, plus everything written before 2026-12-15, when the origin was not recorded.

### Finish the Rust version (0.3.0)

- [ ] Run the CI (`make ci`) to check the Windows and Linux builds, then test the application on the PC.
- [ ] Calibrate pre-sorting on real photos: `make calibrate DIR=… N=1500` (about 190 Claude requests).
- [ ] Measure WebGPU on the 2080 Ti; if CUDA does clearly better there, offer it in the Linux installer.
- [ ] Sign the installers (Developer ID, Authenticode), then tag `v0.3.0`.

### Features

- [ ] Dashboard per library: evolution, volume per year, duplicates, recoverable space.
- [ ] Scheduled cleanups: weekly scan of new photos, with a notification when a review is waiting.
- [ ] Synology Photos integration (DSM API): albums, people, without going through the file system.
- [ ] Tags and search ("beach", "birthday") from the captions Claude already produces.
