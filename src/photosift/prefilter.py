"""Local pre-sorting on the GPU, so that only doubtful photos go to Claude.

A cascade with explicit rules:

1. **Image embeddings** (SigLIP through open_clip, on CUDA, Apple MPS or CPU) for every photo. On its own, this level
   only decides "ordinary photo -> keep" and "obvious screenshot", above a confidence threshold, and only for photos
   the local analysis did not flag already (blurry, accidental, duplicate…). Without training it compares the image
   with text descriptions of each category (zero-shot); once the library holds enough of Claude's verdicts, a small
   logistic-regression head learnt on those verdicts takes over. Only Claude's verdicts are ever used for training.
2. **Local vision-language model** (optional, through Ollama): asked about what level 1 did not settle. Its answer
   is accepted only when it agrees with level 1's best guess; any disagreement goes to Claude.
3. **Claude**: everything still undecided.

Requires the optional `gpu` extra (`uv sync --extra gpu`). Without it the step is skipped and Claude sees everything.
"""

from __future__ import annotations

import base64
import io
import json
import urllib.error
import urllib.request
from collections.abc import Callable
from dataclasses import dataclass

import numpy as np
from PIL import Image

MODEL_NAME = "ViT-B-16-SigLIP"
PRETRAINED = "webli"
MODEL_ID = f"{MODEL_NAME}/{PRETRAINED}"

# Categories level 1 and 2 know about. "other" = anything that is not theirs to judge (blurry, accidental…).
CLASSES = ("photo", "screenshot", "screen_photo", "document", "ephemeral", "meme")
DECIDE_ALONE = ("photo", "screenshot")  # level 1 alone never decides anything else
DEFAULT_THRESHOLDS = {"photo": 0.90, "screenshot": 0.95}
MIN_TRAINING = 150  # Claude verdicts needed in a library before the learnt head replaces zero-shot
TARGET_PRECISION = 0.99  # agreement with Claude required when thresholds are calibrated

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


def available() -> tuple[bool, str]:
    try:
        import open_clip  # noqa: F401
        import torch  # noqa: F401
    except ImportError:
        return False, "install the gpu extra: uv sync --extra gpu"
    return True, ""


_EMBEDDER: Embedder | None = None
_EMBEDDER_LOCK = __import__("threading").Lock()


def get_embedder() -> Embedder:
    """One model per process: loading it takes seconds, so jobs share it."""
    global _EMBEDDER
    with _EMBEDDER_LOCK:
        if _EMBEDDER is None:
            _EMBEDDER = Embedder()
        return _EMBEDDER


def device() -> str:
    import torch

    if torch.cuda.is_available():
        return "cuda"
    if torch.backends.mps.is_available():
        return "mps"
    return "cpu"


class Embedder:
    """SigLIP image and text embeddings, L2-normalised, as float32 numpy arrays."""

    def __init__(self, dev: str | None = None):
        import open_clip
        import torch

        self.torch = torch
        self.device = dev or device()
        model, _, self.preprocess = open_clip.create_model_and_transforms(MODEL_NAME, pretrained=PRETRAINED)
        self.model = model.to(self.device).eval()
        if self.device == "cuda":
            self.model = self.model.half()
        self.tokenizer = open_clip.get_tokenizer(MODEL_NAME)
        self.logit_scale = float(model.logit_scale.exp().item())

    def images(self, imgs: list[Image.Image], batch: int = 64) -> np.ndarray:
        out = []
        dtype = self.torch.float16 if self.device == "cuda" else self.torch.float32
        with self.torch.no_grad():
            for start in range(0, len(imgs), batch):
                x = self.torch.stack([self.preprocess(im.convert("RGB")) for im in imgs[start : start + batch]])
                feats = self.model.encode_image(x.to(self.device, dtype=dtype)).float()
                out.append(self.torch.nn.functional.normalize(feats, dim=-1).cpu().numpy())
        return np.concatenate(out) if out else np.zeros((0, 768), np.float32)

    def texts(self, texts: list[str]) -> np.ndarray:
        with self.torch.no_grad():
            feats = self.model.encode_text(self.tokenizer(texts).to(self.device)).float()
            return self.torch.nn.functional.normalize(feats, dim=-1).cpu().numpy()

    def class_matrix(self) -> np.ndarray:
        """One embedding per class: the mean of its prompts, renormalised."""
        rows = []
        for c in CLASSES:
            m = self.texts(PROMPTS[c]).mean(axis=0)
            rows.append(m / np.linalg.norm(m))
        return np.stack(rows)


def softmax(z: np.ndarray) -> np.ndarray:
    z = z - z.max(axis=1, keepdims=True)
    e = np.exp(z)
    return e / e.sum(axis=1, keepdims=True)


def zero_shot(emb: np.ndarray, classes: np.ndarray, scale: float) -> np.ndarray:
    return softmax(scale * emb @ classes.T)


# --- learnt head -----------------------------------------------------------------------------------------------

HEAD_CLASSES = (*CLASSES, "other")


@dataclass
class Head:
    w: np.ndarray  # (dim, k)
    b: np.ndarray  # (k,)

    def proba(self, emb: np.ndarray) -> np.ndarray:
        return softmax(emb @ self.w + self.b)

    def to_json(self) -> dict:
        return {"w": self.w.astype(np.float32).tolist(), "b": self.b.astype(np.float32).tolist()}

    @classmethod
    def from_json(cls, data: dict) -> Head:
        return cls(np.asarray(data["w"], np.float32), np.asarray(data["b"], np.float32))


def label_of(category: str) -> int:
    return HEAD_CLASSES.index(category) if category in CLASSES else HEAD_CLASSES.index("other")


def train_head(emb: np.ndarray, labels: np.ndarray, epochs: int = 400, lr: float = 0.5, l2: float = 1e-3) -> Head:
    """Multinomial logistic regression, full-batch gradient descent, class-balanced. Seconds for 100k rows."""
    n, d = emb.shape
    k = len(HEAD_CLASSES)
    y = np.eye(k, dtype=np.float32)[labels]
    counts = y.sum(axis=0)
    weights = (n / (k * np.maximum(counts, 1)))[labels][:, None]
    w = np.zeros((d, k), np.float32)
    b = np.zeros(k, np.float32)
    for _ in range(epochs):
        p = softmax(emb @ w + b)
        g = (p - y) * weights / n
        w -= lr * (emb.T @ g + l2 * w)
        b -= lr * g.sum(axis=0)
    return Head(w, b)


def calibrate_thresholds(proba: np.ndarray, labels: np.ndarray, target: float = TARGET_PRECISION) -> dict[str, float]:
    """Lowest threshold per decide-alone class at which level 1 agrees with Claude at least `target` of the time."""
    out = {}
    for c in DECIDE_ALONE:
        i = HEAD_CLASSES.index(c)
        pred = proba.argmax(axis=1) == i
        best = None
        for t in np.linspace(0.5, 0.995, 100):
            chosen = pred & (proba[:, i] >= t)
            if chosen.sum() < 20:
                break
            if (labels[chosen] == i).mean() >= target:
                best = float(t)
                break
        out[c] = best if best is not None else 1.01  # never decide alone if the target is not reachable
    return out


def cross_validate(emb: np.ndarray, labels: np.ndarray, folds: int = 5, seed: int = 0) -> np.ndarray:
    """Out-of-fold probabilities, to measure and calibrate the head on verdicts it was not trained on."""
    rng = np.random.default_rng(seed)
    order = rng.permutation(len(labels))
    proba = np.zeros((len(labels), len(HEAD_CLASSES)), np.float32)
    for f in range(folds):
        test = order[f::folds]
        train = np.setdiff1d(order, test)
        proba[test] = train_head(emb[train], labels[train]).proba(emb[test])
    return proba


# --- level 2: local vision-language model ----------------------------------------------------------------------

VLM_PROMPT = (
    "Classify this image from a personal photo library. Answer with exactly one word among: "
    "photo, screenshot, screen_photo, document, ephemeral, meme, other. "
    "photo = a real photo of the world; screenshot = a capture made by a phone or computer; "
    "screen_photo = a camera photo of a monitor, TV or phone screen; document = ID, contract, letter worth keeping; "
    "ephemeral = receipt, label, parking spot, timetable; meme = meme, sticker, illustration; "
    "other = blurry, black, accidental or anything else."
)


def ollama_models(host: str = "http://localhost:11434") -> list[str]:
    try:
        with urllib.request.urlopen(f"{host}/api/tags", timeout=3) as r:
            return [m["name"] for m in json.loads(r.read()).get("models", [])]
    except OSError, ValueError:
        return []


def ask_vlm(img: Image.Image, model: str, host: str = "http://localhost:11434") -> str | None:
    img = img.copy()
    img.thumbnail((640, 640))
    buf = io.BytesIO()
    img.convert("RGB").save(buf, "JPEG", quality=80)
    body = {
        "model": model,
        "prompt": VLM_PROMPT,
        "images": [base64.b64encode(buf.getvalue()).decode()],
        "stream": False,
        "think": False,
        "options": {"temperature": 0},
    }
    req = urllib.request.Request(
        f"{host}/api/generate", json.dumps(body).encode(), {"Content-Type": "application/json"}
    )
    try:
        with urllib.request.urlopen(req, timeout=300) as r:
            text = json.loads(r.read()).get("response", "")
    except OSError, ValueError, urllib.error.URLError:
        return None
    word = text.strip().lower().split()[0].strip(".,:;\"'`") if text.strip() else ""
    return word if word in (*CLASSES, "other") else None


VlmFn = Callable[[Image.Image], str | None]
