# Analysis: the local image model on the Mac's GPU, in Rust

November 2026, Mac M5 Pro. The problem: in Rust, SigLIP pre-sorting did not reach the speed of the Python version
(PyTorch on MPS). This note measures the possible options in Rust and says which ones are worth the effort.

## Summary

- **Done**: the ONNX model in **fp16** on **WebGPU** reaches **105 images/s**, against 58 in fp32, for a result
  identical to the reference model (cosine 0.9999). It is the same code on macOS, Windows and Linux, and the download
  goes from 372 to 186 MB.
- **Still possible**: PyTorch on MPS remains faster (147 images/s in fp32, 439 in fp16). To get close to it in Rust,
  we would have to talk directly to Apple's GPU: MLX (`mlx-rs`), MPSGraph or Core ML. Each option takes one to four
  days of work and only benefits the Mac.
- **Recommendation**: go no further for now. At 105 images/s, pre-sorting 100,000 photos takes about 16 minutes,
  whereas Claude takes several hours. If the need arises, MLX is the most cost-effective lead.

## Measurements

SigLIP base (patch 16, 224 px), batches of 32 images, Mac M5 Pro (18 cores). "Model only" excludes image preparation
(resizing to 224 px), which now runs on all cores.

| Engine | Language | fp32 | fp16 | Fidelity (cosine with the reference) |
|---|---|---|---|---|
| PyTorch, MPS (0.2 reference) | Python | 147 | **439** | reference |
| **ONNX Runtime, WebGPU (Metal)** | Rust, **in place** | 58 | **105** | 0.9999 |
| candle, Metal (prototype) | Rust | 70 to 73 | 74 to 76 | 1.0000 |
| candle, Metal + fused attention (`sdpa`) | Rust | 73 | 76 | 1.0000 |
| ONNX Runtime, 18-core CPU | Rust | 41 | 24 | 0.98+ |
| ONNX Runtime, CPU, int8 | Rust | 55 | — | 0.90 (rejected) |
| ONNX Runtime, CoreML | Rust | failure | — | — |

What these figures say:
- **The bottleneck is matrix computation on the GPU.** With a single CPU core, WebGPU keeps the same speed: the GPU does
  the work. Preparing images in parallel changed nothing for WebGPU. candle, another complete implementation, plateaus
  at the same level.
- **PyTorch goes through MPSGraph**, Apple's library. Its matrix multiplications are hand-tuned for each chip
  generation, and half precision is very fast there. Neither WebGPU (Dawn) nor candle uses these routines: they write
  their own shaders.
- **Half precision** doubles the speed under WebGPU and triples it under MPS, with no measurable loss for this sorting.
- **CoreML refuses the current ONNX export.** The MLProgram format first stumbles on a convolution without explicit
  `pads`; once fixed, it stumbles on dynamic shapes, even with a fixed batch size. The NeuralNetwork format fails on
  the attention head.

## Options in Rust to go further

| Option | How | Expected gain on Mac | Effort | Risks |
|---|---|---|---|---|
| **A. MLX through `mlx-rs`** | Rewrite the ViT encoder (some thirty layers: linear, LayerNorm, GELU, attention, attention head) with the `mlx-rs` modules, and load the Hugging Face `safetensors` weights. MLX is Apple's library for its GPUs | Probably comparable to MPS in fp16, i.e. 300 to 450 images/s | 1 to 2 days | Building MLX (C++ and Metal shaders) in the macOS CI; Mac only; check fidelity |
| **B. MPSGraph through `objc2`** | Build the same graph with the `objc2-metal-performance-shaders-graph` bindings: that is what PyTorch does | Like PyTorch (147 fp32, about 440 fp16) | 3 to 4 days | Verbose Objective-C API, a lot of binding code; Mac only |
| **C. Core ML through `objc2-core-ml`** | Convert the model once with coremltools (Python, on the development side, like `scripts/siglip_classes.py`) into a `.mlpackage`, then run it in Rust. Core ML chooses GPU or Neural Engine | Potentially the fastest, and the most energy-efficient (Neural Engine) | 1 to 2 days | The converted model must be hosted publicly (private repository) or embedded in the app (+180 MB); the model only exists in Apple's format |
| D. Fix the export for ONNX Runtime's CoreML | Re-export the model with static shapes, work around the refused operators | Uncertain | 1 day, with an uncertain result | Already two failed attempts; ONNX Runtime's CoreML coverage remains partial for transformers |
| E. Improve candle | Optimise its Metal matrix multiplications | Uncertain | Long | Work on a third-party library |

All these options only concern the Mac. On Windows and Linux, WebGPU (Direct3D 12, Vulkan) remains the common path;
CUDA and DirectML are available as options if the 2080 Ti turns out to be clearly faster with them.

## Recommendation

1. **Keep WebGPU fp16 as the single path**: done. 105 images/s on Mac, and probably more on the 2080 Ti, very
   comfortable in half precision. To be measured.
2. **Do not start A, B or C now.** Going from 16 to about 4 minutes of pre-sorting on 100,000 photos changes nothing to
   the experience while Claude takes hours. The strongest lever remains **reducing the calls to Claude**: the learned
   head already settles 31 % of the photos in the test library.
3. **If the Mac becomes the bottleneck** (for example in "local only" mode on a very large library): choose **A (MLX)**.
   It offers the best gain-to-effort ratio, and the code stays in Rust. Plug it in as the macOS engine behind the same
   `Embedder` interface, and keep WebGPU as a fallback.

## Reproduce

- Engine in place: `cargo run --release --features webgpu --example bench -p photosift-core -- <folder of JPEGs>`
  (`PHOTOSIFT_GPU=off` for the CPU).
- Fidelity: `make test-gpu`.
- The candle prototype is not versioned: some forty lines around
  `candle_transformers::models::siglip::VisionModel`, with the `google/siglip-base-patch16-224` weights.
