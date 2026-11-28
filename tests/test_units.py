from __future__ import annotations

import zipfile
from datetime import datetime
from pathlib import Path

import pytest
from PIL import Image, ImageFilter
from sample_library import chat_screenshot, scene

from photosift import backup
from photosift.catalog import Catalog
from photosift.config import JobSettings, SourceSpec
from photosift.heuristics import analyse, dhash, hamming
from photosift.i18n import tr
from photosift.media import MediaInfo, date_from_name, kind_of, read_image
from photosift.pipeline import combine, period_of
from photosift.sources import LocalSource


@pytest.mark.parametrize(
    ("name", "expected"),
    [
        ("IMG_20230514_181530.jpg", datetime(2023, 5, 14, 18, 15, 30)),
        ("PXL_20240101_000102345.jpg", datetime(2024, 1, 1, 0, 1, 2)),
        ("IMG-20240105-WA0003.jpg", datetime(2024, 1, 5)),
        ("Screenshot 2024-03-02 at 10.11.12.png", datetime(2024, 3, 2)),
        ("Screenshot_2023-12-31-23-59-58.png", datetime(2023, 12, 31, 23, 59, 58)),
        ("IMG_1234.JPG", None),
        ("20231399_bad.jpg", None),
    ],
)
def test_date_from_name(name, expected):
    assert date_from_name(name) == expected


def test_kind_of():
    assert kind_of("a/B.HEIC") == "image"
    assert kind_of("clip.MOV") == "video"
    assert kind_of("raw.CR3") == "raw"
    assert kind_of("notes.txt") is None


def test_sharpness_separates_sharp_from_blurry():
    img = scene(3)
    info = MediaInfo(camera="Apple iPhone", date_source="exif", fmt="jpeg")
    sharp = analyse(img, "IMG_1.JPG", info)
    blurry = analyse(img.filter(ImageFilter.GaussianBlur(8)), "IMG_2.JPG", info)
    assert sharp.category == "photo"
    assert blurry.category == "blurry" and blurry.confidence >= 0.85
    assert sharp.sharpness > 10 * blurry.sharpness


def test_screenshot_signals():
    img = chat_screenshot()
    named = analyse(img, "Screenshot 2024-01-01.png", MediaInfo(width=1170, height=2532, fmt="png"))
    assert named.category == "screenshot" and named.confidence >= 0.95
    by_size = analyse(img, "IMG_4021.PNG", MediaInfo(width=1170, height=2532, fmt="png"))
    assert by_size.category == "screenshot" and by_size.confidence >= 0.8
    french = analyse(img, "Capture d'écran 2024.png", MediaInfo(fmt="png"), lang="fr")
    assert french.reason == "le nom du fichier indique une capture d'écran"


def test_uniform_frame_is_accidental():
    black = Image.new("RGB", (800, 600), (5, 5, 5))
    sig = analyse(black, "IMG_9.JPG", MediaInfo(camera="x", date_source="exif"))
    assert sig.category == "accidental"


def test_dhash_near_duplicates():
    a = scene(1)
    b = a.crop((4, 3, a.width, a.height)).point(lambda v: min(255, int(v * 1.03)))
    c = scene(2)
    assert hamming(dhash(a), dhash(b)) <= 6
    assert hamming(dhash(a), dhash(c)) > 10


def test_read_image_exif(library):
    _, info = read_image((library / "DCIM/100APPLE/IMG_1000.JPG").read_bytes())
    assert info.date_source == "exif" and info.taken_at == datetime(2023, 7, 14, 10, 0)
    assert "iPhone" in info.camera


def test_combine_rules():
    base = {"kind": "image", "sharpness": 200, "heur_reason": "h", "ai_reason": "a"}
    # strong local signal wins
    assert combine({**base, "heur_category": "screenshot", "heur_conf": 0.97, "ai_category": "photo", "ai_conf": 0.9})[
        0
    ] == ("screenshot")
    # Claude decides when the local signal is weak
    assert combine(
        {**base, "heur_category": "photo", "heur_conf": 0.75, "ai_category": "screen_photo", "ai_conf": 0.9}
    )[0] == ("screen_photo")
    # Claude calling a very sharp photo blurry is not trusted blindly
    assert (
        combine(
            {
                **base,
                "sharpness": 900,
                "heur_category": "photo",
                "heur_conf": 0.75,
                "ai_category": "blurry",
                "ai_conf": 0.8,
            }
        )[0]
        == "photo"
    )
    # duplicates come from the group analysis, which Claude cannot see
    assert combine({**base, "heur_category": "duplicate", "heur_conf": 0.8, "ai_category": "photo", "ai_conf": 0.9})[
        0
    ] == ("duplicate")


def test_period_of():
    assert period_of("2024-05-14T18:00:00", "month") == "2024-05"
    assert period_of("2024-05-14T18:00:00", "year") == "2024"
    assert period_of(None, "day") == "unknown"


def test_settings_roundtrip_hides_password():
    s = JobSettings(source=SourceSpec(kind="smb", host="nas", share="photos", username="u", password="secret"))
    pub = s.public()
    assert "password" not in pub["source"]
    again = JobSettings.from_dict(pub)
    assert again.source.host == "nas" and again.policy["screenshot"] == "delete"


def test_local_source_refuses_escapes(library):
    src = LocalSource(library)
    with pytest.raises(ValueError):
        src.open("../outside.txt")
    assert "notes.txt" in {e.rel for e in src.walk()}


def test_prune_empty(tmp_path):
    (tmp_path / "a/b/c").mkdir(parents=True)
    (tmp_path / "a/b/c/.DS_Store").write_text("x")
    (tmp_path / "a/keep.txt").write_text("x")
    src = LocalSource(tmp_path)
    src.prune_empty({"a/b/c"})
    assert not (tmp_path / "a/b").exists() and (tmp_path / "a/keep.txt").exists()


@pytest.mark.parametrize("fmt", ["zip", "7z"])
def test_backup_roundtrip(library, tmp_path, fmt):
    src = LocalSource(library)
    entries = list(src.walk())
    calls = []
    out = backup.make_backup(src, entries, tmp_path / "bk", fmt, lambda d, t, f: calls.append((d, t)))
    assert out["files"] == len(entries) and Path(out["path"]).exists()
    assert calls[-1][0] == calls[-1][1]
    if fmt == "zip":
        with zipfile.ZipFile(out["path"]) as zf:
            assert zf.read("notes.txt") == b"not a photo"
    assert not list((tmp_path / "bk").glob("*.part"))


def test_backup_cancel_leaves_nothing(library, tmp_path):
    src = LocalSource(library)
    with pytest.raises(backup.BackupError):
        backup.make_backup(src, list(src.walk()), tmp_path / "bk", "zip", lambda *a: None, lambda: True)
    assert not list((tmp_path / "bk").iterdir())


def test_backup_checks_space(library, tmp_path, monkeypatch):
    monkeypatch.setattr(backup.shutil, "disk_usage", lambda p: type("U", (), {"free": 10})())
    src = LocalSource(library)
    with pytest.raises(backup.BackupError, match="Not enough free space"):
        backup.make_backup(src, list(src.walk()), tmp_path / "bk", "zip", lambda *a: None)


def test_catalog_decisions(tmp_path):
    cat = Catalog(tmp_path / "c.sqlite")
    cat.add_entries([("a.jpg", "image", 10, 0.0), ("b.jpg", "image", 20, 0.0)])
    ids = [r["id"] for r in cat.items()]
    cat.update_many([(ids[0], {"auto_decision": "delete", "period": "2024-01"}), (ids[1], {"auto_decision": "keep"})])
    assert cat.totals()["del"] == 1
    cat.set_user_decision([ids[0]], "keep")
    assert cat.totals()["keep"] == 2 and cat.totals()["delete_bytes"] == 0
    cat.set_user_decision([ids[0]], None)
    assert cat.item(ids[0])["decision"] == "delete"


def test_i18n_falls_back_to_english():
    assert tr("de", "low sharpness ({s})", s=3) == "low sharpness (3)"
    assert tr("fr", "low sharpness ({s})", s=3) == "netteté faible (3)"


@pytest.mark.parametrize("ext", [".CR2", ".CR3", ".NEF", ".NRW", ".ARW", ".SR2"])
def test_raw_formats(ext):
    from sample_library import RAW_CAMERAS, raw_bytes

    from photosift.media import read_raw_file

    when = datetime(2015, 6, 7, 8, 9, 10)
    img, info = read_raw_file(raw_bytes(scene(5), ext, when))
    assert img is not None and img.size == (1600, 1200)
    assert info.taken_at == when and info.date_source == "exif"
    model = RAW_CAMERAS[ext][1]
    assert info.camera.endswith(model.split()[-1])


def test_raw_portrait_orientation():
    from sample_library import raw_bytes

    from photosift.media import read_raw_file

    img, _ = read_raw_file(raw_bytes(scene(5), ".NEF", datetime(2016, 1, 1), orientation=6))
    assert img.size == (1600, 1200), "the stored sideways preview is turned upright"


def test_camera_names():
    from photosift.raw import camera_name

    assert camera_name("NIKON CORPORATION", "NIKON D850") == "NIKON D850"
    assert camera_name("Canon", "Canon EOS R5") == "Canon EOS R5"
    assert camera_name("SONY", "ILCE-7M4") == "Sony ILCE-7M4"
    assert camera_name("", "X") == "X"


def test_raw_and_jpeg_pairs_share_decisions(tmp_path):
    from photosift.pipeline import link_companions

    cat = Catalog(tmp_path / "c.sqlite")
    cat.add_entries([("a/IMG_1.JPG", "image", 1, 0.0), ("a/IMG_1.CR3", "raw", 1, 0.0), ("a/IMG_2.NEF", "raw", 1, 0.0)])
    assert link_companions(cat) == {"raw": 1, "live": 0}
    by = {r["rel"]: r for r in cat.items()}
    assert by["a/IMG_1.CR3"]["companion_of"] == by["a/IMG_1.JPG"]["id"]
    assert cat.set_user_decision([by["a/IMG_1.CR3"]["id"]], "delete") == 2
    assert {r["rel"]: r["decision"] for r in cat.items()}["a/IMG_1.JPG"] == "delete"


def test_live_photo_follows_its_still(tmp_path):
    from photosift.pipeline import link_companions

    cat = Catalog(tmp_path / "c.sqlite")
    cat.add_entries([("d/IMG_9.HEIC", "image", 1, 0.0), ("d/IMG_9.MOV", "video", 1, 0.0)])
    assert link_companions(cat) == {"raw": 0, "live": 1}
    by = {r["rel"]: r["id"] for r in cat.items()}
    cat.set_meta("live_policy", "delete")  # "stills only"
    cat.set_user_decision([by["d/IMG_9.HEIC"]], "delete")
    assert cat.item(by["d/IMG_9.MOV"])["decision"] == "delete", "the video goes with a deleted photo"
    cat.set_user_decision([by["d/IMG_9.HEIC"]], "keep")
    assert cat.item(by["d/IMG_9.MOV"])["decision"] == "delete", "a kept photo keeps only its still"
    cat.set_meta("live_policy", "keep")
    cat.set_user_decision([by["d/IMG_9.HEIC"]], "keep")
    assert cat.item(by["d/IMG_9.MOV"])["decision"] == "keep"
    cat.set_user_decision([by["d/IMG_9.MOV"]], "delete")
    assert cat.item(by["d/IMG_9.HEIC"])["decision"] == "keep", "deciding on the video never touches the photo"


def test_jpeg_reduced_decode_keeps_original_size():
    import io as _io

    img = scene(7, (4032, 3024))
    buf = _io.BytesIO()
    img.save(buf, "JPEG", quality=90)
    decoded, info = read_image(buf.getvalue())
    assert (info.width, info.height) == (4032, 3024)
    assert 1280 <= max(decoded.size) < 4032, "decoded at reduced scale"


def test_tiny_images_are_junk():
    sig = analyse(Image.new("RGB", (128, 128), "red"), "STK-1.webp", MediaInfo(width=128, height=128))
    assert sig.category == "junk" and sig.confidence >= 0.95
