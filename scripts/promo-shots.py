"""Pictures for a short introduction video of WinRust REfork, ready to drop into a video editor.

Same source as the README's pictures (scripts/readme-shots.py): every WinRust window draws one frame of itself, headless, from demo
data, never from this machine's files. Here every frame is laid out on a 1920 x 1080 (16:9) backdrop and written as a numbered PNG,
in the order of the storyboard, dark and light, then everything is put into one zip with a shot list.

    python scripts\\promo-shots.py                    # after scripts\\build-all.ps1 and
                                                      # cargo build --release -p plugin-launcher --example installer-ui
    python scripts\\promo-shots.py --out <dir>        # the zip goes elsewhere than the repo root
    python scripts\\promo-shots.py --no-light         # dark pictures only

Result: winrust-promo-shots.zip with dark\\01-....png ... and light\\01-....png ..., plus shotlist.txt. Needs Pillow
(pip install pillow); run it with the normal python (not `-I`). Never renders `search` or `real` Start: those show this machine's
own apps, files and account.
"""
import argparse
import importlib.util
import tempfile
import zipfile
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SIZE = (1920, 1080)
SCALE = 2.0  # rendered larger than the README's 1.5 so that a window is not enlarged on a 1080p frame

_spec = importlib.util.spec_from_file_location("readme_shots", ROOT / "scripts" / "readme-shots.py")
rs = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(rs)
rs.SCALE = SCALE
rs.RADIUS = round(16 * SCALE)
rs.FEATURE = SIZE
rs.FEATURE_W = SIZE[0]

# (file name, caption for the shot list, how it is made, source render)
STORYBOARD = [
    ("hero", "The Start launcher over the whole screen, the bar underneath. Opening shot.", "screen", "start-default"),
    ("start", "Choosing the apps of your own tab in the launcher.", "start", "start-picker"),
    ("bar", "The bar's settings: shapes, accent colour, light or dark, position, tiling.", "corner-left", "bar-settings"),
    ("quick-settings", "Quick settings: tiles you can drag into place.", "corner-right", "quick-drag"),
    ("screenshot", "The built-in screenshot picker.", "screen", "shot"),
    ("terminal", "Terminal with command blocks and a split pane running htop.", "window", "term-split"),
    ("explorer", "File manager with drives and a photo preview.", "window", "explorer-images"),
    ("settings", "Settings, the Bluetooth pairing check.", "window", "settings-bt-pair"),
    ("task-manager", "Task Manager, processes page.", "window", "tm-processes"),
    ("task-manager-speed", "Task Manager, speed page.", "window", "tm-speed"),
    ("disk", "Disk tool with the drive map.", "window", "disk-drive-map"),
    ("photos", "Photo viewer.", "window", "photo-landscape"),
    ("video", "Video player with the folder queue.", "window", "video-queue"),
    ("installer", "The installer. Closing shot.", "window", "installer-choose"),
]


def png(im: Image.Image, path: Path):
    path.parent.mkdir(parents=True, exist_ok=True)
    im = im.convert("RGBA")
    if im.size != SIZE:  # keep every frame exactly 1920 x 1080 over the same backdrop
        bg = Image.new("RGBA", SIZE, (0, 0, 0, 0))
        k = min(SIZE[0] / im.width, SIZE[1] / im.height, 1.0)
        if k < 1:
            im = im.resize((round(im.width * k), round(im.height * k)), Image.LANCZOS)
        bg.alpha_composite(im, ((SIZE[0] - im.width) // 2, (SIZE[1] - im.height) // 2))
        im = bg
    im.save(path, "PNG", optimize=True)
    print(f"{path.name}  {im.width}x{im.height}")


def make(kind: str, src: str, shots: Path, light: bool) -> Image.Image:
    sfx = "-light" if light else ""
    if kind == "window":
        return rs.feature(rs.cut_window(shots / f"{src}{sfx}.png"), light)
    if kind == "screen":
        return rs.feature(rs.rounded(Image.open(shots / f"{src}{sfx}.png"), rs.RADIUS), light, margin=48)
    if kind == "start":
        im = Image.open(shots / f"{src}{sfx}.png").convert("RGBA")
        s = SCALE
        crop = im.crop((round(240 * s), round(160 * s), round(1200 * s), round(760 * s)))
        return rs.feature(rs.rounded(crop, rs.RADIUS), light)
    # corner of a screen with a panel above the bar: reuse the README's cut, written to a temp WebP-free path
    captured = {}
    orig = rs.save
    rs.save = lambda im, out, name, width: captured.setdefault("im", im)
    try:
        rs.corner(shots, Path("."), light, src, "x", right=(kind == "corner-right"), panel_radius=round(22 * SCALE) + 2)
    finally:
        rs.save = orig
    return captured["im"]


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--bin", type=Path, default=ROOT / "target" / "release", help="where the built exes are")
    ap.add_argument("--out", type=Path, default=ROOT, help="where winrust-promo-shots.zip goes")
    ap.add_argument("--keep", type=Path, help="also keep the PNG frames in this folder")
    ap.add_argument("--no-light", action="store_true", help="dark pictures only")
    a = ap.parse_args()
    themes = [False] if a.no_light else [False, True]
    a.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="winrust-promo-") as tmp:
        work = Path(tmp)
        raw = work / "raw"
        raw.mkdir()
        rs.render_all(a.bin, raw)
        final = a.keep or work / "final"
        for light in themes:
            for i, (name, _cap, kind, src) in enumerate(STORYBOARD, 1):
                png(make(kind, src, raw, light), final / ("light" if light else "dark") / f"{i:02d}-{name}.png")
        lines = ["WinRust REfork - promo shots (1920x1080 PNG, in the order of the storyboard)", ""]
        lines += [f"{i:02d}-{n}.png  {c}" for i, (n, c, _k, _s) in enumerate(STORYBOARD, 1)]
        lines += ["", "dark\\ and light\\ hold the same shots. All frames are drawn from demo data, no personal files or accounts."]
        (final / "shotlist.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
        zpath = a.out / "winrust-promo-shots.zip"
        with zipfile.ZipFile(zpath, "w", zipfile.ZIP_DEFLATED) as z:
            for f in sorted(final.rglob("*")):
                if f.is_file():
                    z.write(f, f.relative_to(final).as_posix())
        print(f"\n{zpath}  {zpath.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
