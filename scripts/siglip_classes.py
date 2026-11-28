#!/usr/bin/env python3
"""Compute the SigLIP text embeddings of PhotoSift's category descriptions (dev tool, run once per prompt change).

The app only runs SigLIP's *image* encoder (ONNX Runtime). Zero-shot needs one text embedding per category; they
are computed here with the reference model and shipped in `models/siglip_classes.json`, so the app needs no
tokenizer and no text encoder.

    uv run --with torch --with transformers --with sentencepiece --with pillow python scripts/siglip_classes.py \
        [--check some_photo.jpg]

`--check` also writes the image embedding of that photo, which the Rust test compares with its own.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

import torch
from transformers import AutoModel, AutoProcessor

MODEL = "google/siglip-base-patch16-224"  # the checkpoint Xenova/siglip-base-patch16-224 (ONNX) is exported from
OUT = Path(__file__).resolve().parent.parent / "models" / "siglip_classes.json"

CLASSES = ["photo", "screenshot", "screen_photo", "document", "ephemeral", "meme"]
PROMPTS = {
    "photo": [
        "a photo of people",
        "a family photo",
        "a selfie",
        "a photo of a landscape",
        "a photo of an animal",
        "a photo of food on a plate",
        "a photo of a city street",
        "a photo of a flower",
        "a close-up photo of an object",
        "a photo taken at a party",
        "a photo of a building",
        "a photo of children playing",
    ],
    "screenshot": [
        "a screenshot of a phone app",
        "a screenshot of a chat conversation",
        "a screenshot of a web page",
        "a screenshot of a computer desktop",
        "a screenshot of a map application",
        "a screenshot of a video game",
        "a screenshot of a social media post",
    ],
    "screen_photo": [
        "a photo of a computer monitor",
        "a photo taken of a TV screen",
        "a photo of a laptop screen with glare",
        "a camera picture of a phone screen",
    ],
    "document": [
        "a photo of an identity card",
        "a photo of a passport",
        "a photo of a contract",
        "a photo of a printed letter",
        "a photo of a medical prescription",
    ],
    "ephemeral": [
        "a photo of a shop receipt",
        "a photo of a parking spot number",
        "a photo of a price tag",
        "a photo of a product label",
        "a photo of a whiteboard",
        "a photo of a train timetable",
        "a photo of a restaurant menu",
    ],
    "meme": [
        "a meme with text",
        "a cartoon illustration",
        "a greeting card with text",
        "a sticker",
        "a computer-generated graphic",
        "a logo",
    ],
}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", type=Path, help="also store the embedding of this image for the Rust test")
    args = ap.parse_args()
    model = AutoModel.from_pretrained(MODEL).eval()
    proc = AutoProcessor.from_pretrained(MODEL)
    rows = []
    with torch.no_grad():
        for c in CLASSES:
            tok = proc(text=PROMPTS[c], padding="max_length", max_length=64, return_tensors="pt")
            feats = model.get_text_features(**tok)
            feats = getattr(feats, "pooler_output", feats)
            feats = torch.nn.functional.normalize(feats, dim=-1).mean(dim=0)
            rows.append(torch.nn.functional.normalize(feats, dim=-1).tolist())
        out = {
            "model": MODEL,
            "onnx": "Xenova/siglip-base-patch16-224",
            "classes": CLASSES,
            "logit_scale": float(model.logit_scale.exp()),
            "logit_bias": float(model.logit_bias),
            "embeddings": [[round(x, 6) for x in r] for r in rows],
        }
        if args.check:
            from PIL import Image

            pixels = proc(images=Image.open(args.check).convert("RGB"), return_tensors="pt")
            img = model.get_image_features(**pixels)
            img = getattr(img, "pooler_output", img)
            img = torch.nn.functional.normalize(img, dim=-1)[0]
            out["check"] = {"image": args.check.name, "embedding": [round(x, 6) for x in img.tolist()]}
            sims = (torch.tensor(rows) @ img).tolist()
            print("zero-shot:", {c: round(s, 4) for c, s in zip(CLASSES, sims, strict=True)})
    OUT.write_text(json.dumps(out))
    print(f"wrote {OUT} ({len(rows)} classes, scale {out['logit_scale']:.2f})")


if __name__ == "__main__":
    main()
