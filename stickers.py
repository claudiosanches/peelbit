#!/usr/bin/env python3
"""Render icons as transparent PNGs laid out on a Niimbot label.

Usage: ./stickers.py [config.toml]
Without a config, reads stickers.toml, or sample.toml if that is missing.
Needs rsvg-convert (librsvg) and ImageMagick.
"""
import argparse
import copy
import math
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

MATERIAL_VERSION = "0.50.0"
PHOSPHOR_VERSION = "2.1.1"
MATERIAL_STYLES = {
    "material-rounded": "rounded",
    "material-sharp": "sharp",
    "material-outlined": "outlined",
}
PHOSPHOR_WEIGHTS = {"thin", "light", "regular", "bold", "fill", "duotone"}

SVG = "http://www.w3.org/2000/svg"
NS = "{" + SVG + "}"
ET.register_namespace("", SVG)

# Downloaded SVGs are rebuilt from these only.
SHAPES = {"g", "path", "rect", "circle", "ellipse", "polygon", "polyline", "line"}
ATTRS = {
    "d", "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "points",
    "x1", "y1", "x2", "y2", "transform", "fill", "fill-rule", "clip-rule",
    "stroke", "stroke-width", "stroke-linecap", "stroke-linejoin", "opacity",
}

IM = shutil.which("magick") or shutil.which("convert")


def fail(msg):
    """Exit with an error message.

    Args:
        msg (str): What went wrong.
    """
    sys.exit(f"error: {msg}")


def run(*cmd):
    """Run a command and return its output.

    Args:
        *cmd (str): Program and arguments.

    Returns:
        str: Standard output.

    Raises:
        subprocess.CalledProcessError: The command exited with an error.
    """
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def source_of(cfg):
    """Resolve the configured icon source.

    Args:
        cfg (dict): Parsed config.

    Returns:
        tuple[str, Callable[[str], str] | None]: Cache folder name for the set,
        and a function from icon name to download URL. None for pixel icons.
    """
    source = cfg.get("source", "material-rounded")
    if source == "pixel":
        return "pixel", None
    if source in MATERIAL_STYLES:
        weight = cfg.get("weight", 700)
        if weight not in range(100, 701, 100):
            fail("material weight must be 100 to 700 in steps of 100")
        suffix = "-fill" if cfg.get("filled", True) else ""
        base = f"https://cdn.jsdelivr.net/npm/@material-symbols/svg-{weight}@{MATERIAL_VERSION}/{MATERIAL_STYLES[source]}"
        return f"{source}-{weight}{suffix}", lambda n: f"{base}/{n}{suffix}.svg"
    if source == "phosphor":
        weight = cfg.get("weight", "fill")
        if weight not in PHOSPHOR_WEIGHTS:
            fail(f"phosphor weight must be one of {sorted(PHOSPHOR_WEIGHTS)}")
        suffix = "" if weight == "regular" else f"-{weight}"
        base = f"https://cdn.jsdelivr.net/npm/@phosphor-icons/core@{PHOSPHOR_VERSION}/assets/{weight}"
        return f"phosphor-{weight}", lambda n: f"{base}/{n}{suffix}.svg"
    fail(f"unknown source {source!r}")


def fetch(entry, set_key, url_for, base):
    """Read an icon's SVG from a local file, the cache or the CDN.

    Downloads are kept in base/cache/<set_key>/.

    Args:
        entry (str): Icon name, or a path ending in .svg relative to base.
        set_key (str): Cache folder for the icon set.
        url_for (Callable[[str], str]): Icon name to download URL.
        base (Path): Folder holding the config.

    Returns:
        bytes: Raw SVG.
    """
    if entry.endswith(".svg"):
        path = base / entry
        if not path.is_file():
            fail(f"{entry}: file not found")
        return path.read_bytes()
    if not re.fullmatch(r"[a-z0-9_-]+", entry):
        fail(f"{entry!r}: not a valid icon name")
    cached = base / "cache" / set_key / f"{entry}.svg"
    if not cached.is_file():
        try:
            with urllib.request.urlopen(url_for(entry), timeout=20) as r:
                data = r.read()
        except urllib.error.HTTPError as e:
            fail(f"{entry}: not found in {set_key} (HTTP {e.code})")
        cached.parent.mkdir(parents=True, exist_ok=True)
        cached.write_bytes(data)
    return cached.read_bytes()


def clean(el, tag=None):
    """Copy an SVG element, keeping only plain shapes and geometry, in black.

    Args:
        el (Element): Element to copy.
        tag (str | None): Tag for the copy. Defaults to the tag of el.

    Returns:
        Element | None: The copy, or None if el is not an allowed shape.
    """
    tag = tag or el.tag.removeprefix(NS)
    if tag not in SHAPES:
        return None
    out = ET.Element(NS + tag, {k: v for k, v in el.attrib.items() if k in ATTRS})
    # The printer only does black.
    for k in ("fill", "stroke"):
        if out.get(k, "none") != "none":
            out.set(k, "#000")
    for child in el:
        c = clean(child)
        if c is not None:
            out.append(c)
    return out


def parse(data, entry):
    """Parse an icon SVG into its viewBox and a sanitized group.

    Args:
        data (bytes): Raw SVG.
        entry (str): Icon name, for error messages.

    Returns:
        tuple[tuple[float, float, float, float], Element]: viewBox as
        (x, y, width, height), and a <g> holding the icon's shapes.
    """
    if b"<!DOCTYPE" in data or b"<!ENTITY" in data:
        fail(f"{entry}: DOCTYPE/ENTITY not allowed")
    root = ET.fromstring(data)
    if root.tag != NS + "svg":
        fail(f"{entry}: not an SVG")
    if vb := root.get("viewBox"):
        vb = tuple(float(v) for v in re.split(r"[\s,]+", vb.strip()))
    else:
        vb = (0.0, 0.0, float(root.get("width", "24").removesuffix("px")),
              float(root.get("height", "24").removesuffix("px")))
    g = clean(root, "g")
    g.attrib.pop("width", None)
    g.attrib.pop("height", None)
    g.attrib.pop("x", None)
    g.attrib.pop("y", None)
    g.set("fill", g.get("fill", "#000"))
    return vb, g


def pixel_icon(art, entry):
    """Turn a text grid into an icon, one unit square per "#".

    Args:
        art (str): Rows of the grid. Blank lines are skipped.
        entry (str): Icon name, for error messages.

    Returns:
        tuple[tuple[float, float, float, float], Element]: viewBox sized to
        the grid, and a <g> of rects.
    """
    rows = [r for r in art.splitlines() if r.strip()]
    if not rows:
        fail(f"{entry}: empty pixel icon")
    g = ET.Element(NS + "g", {"fill": "#000"})
    for y, row in enumerate(rows):
        for m in re.finditer(r"#+", row):
            ET.SubElement(g, NS + "rect", {"x": str(m.start()), "y": str(y), "width": str(len(m[0])), "height": "1"})
    return (0.0, 0.0, float(max(map(len, rows))), float(len(rows))), g


def svg_root(w, h, crisp):
    """Create an <svg> canvas in pixel units.

    Args:
        w (int): Width in px.
        h (int): Height in px.
        crisp (bool): Turn off antialiasing, so every pixel is fully black or
            transparent.

    Returns:
        Element: The root element.
    """
    attrs = {"width": str(w), "height": str(h), "viewBox": f"0 0 {w} {h}"}
    if crisp:
        attrs["shape-rendering"] = "crispEdges"
    return ET.Element(NS + "svg", attrs)


def place(parent, g, crop, x, y, w, h):
    """Add an icon to parent, cropped and scaled into a box.

    Args:
        parent (Element): Element to draw into.
        g (Element): The icon's shapes.
        crop (tuple[float, float, float, float]): Part of the icon to show, in
            its viewBox units.
        x (int): Left edge in px.
        y (int): Top edge in px.
        w (int): Width in px.
        h (int): Height in px.
    """
    el = ET.SubElement(parent, NS + "svg", {
        "x": str(x), "y": str(y), "width": str(w), "height": str(h),
        "viewBox": " ".join(f"{v:g}" for v in crop), "overflow": "visible",
    })
    el.append(copy.deepcopy(g))


def rect(parent, x, y, w, h, **attrs):
    """Add a <rect> to parent.

    Args:
        parent (Element): Element to draw into.
        x (int): Left edge in px.
        y (int): Top edge in px.
        w (int): Width in px.
        h (int): Height in px.
        **attrs (str): Extra attributes, such as fill.

    Returns:
        Element: The new rect.
    """
    return ET.SubElement(parent, NS + "rect", {"x": str(x), "y": str(y), "width": str(w), "height": str(h), **attrs})


def draw(root, icon, box, invert, n):
    """Center an icon in a cell, or knock it out of a black block filling it.

    Args:
        root (Element): Label canvas.
        icon (dict): Icon with g, crop, w and h set.
        box (tuple[int, int, int, int]): Cell as (x0, y0, x1, y1) in px.
        invert (bool): Draw in reverse video.
        n (int): Index for a unique mask id.
    """
    x0, y0, x1, y1 = box
    ix, iy = round((x0 + x1 - icon["w"]) / 2), round((y0 + y1 - icon["h"]) / 2)
    if not invert:
        place(root, icon["g"], icon["crop"], ix, iy, icon["w"], icon["h"])
        return
    size = (x0, y0, x1 - x0, y1 - y0)
    mask = ET.SubElement(root, NS + "mask", {
        "id": f"m{n}", "maskUnits": "userSpaceOnUse",
        **dict(zip(("x", "y", "width", "height"), map(str, size))),
    })
    rect(mask, *size, fill="#fff")
    place(mask, icon["g"], icon["crop"], ix, iy, icon["w"], icon["h"])
    rect(root, *size, fill="#000", mask=f"url(#m{n})")


def rasterize(root, w, h, png):
    """Render an SVG tree to PNG with rsvg-convert.

    The SVG source is written next to png.

    Args:
        root (Element): SVG root.
        w (int): Width in px.
        h (int): Height in px.
        png (Path): Output file.
    """
    src = png.with_suffix(".svg")
    ET.ElementTree(root).write(src)
    run("rsvg-convert", "-w", str(w), "-h", str(h), "-o", str(png), str(src))


def ink_box(vb, g, tmp):
    """Find the inked area of an icon.

    Args:
        vb (tuple[float, float, float, float]): The icon's viewBox.
        g (Element): The icon's shapes.
        tmp (str): Scratch folder.

    Returns:
        tuple[float, float, float, float] | None: (x, y, width, height) as
        fractions of the viewBox, or None if nothing is drawn.
    """
    k = 512 / max(vb[2], vb[3])
    pw, ph = max(1, round(vb[2] * k)), max(1, round(vb[3] * k))
    root = svg_root(pw, ph, False)
    place(root, g, vb, 0, 0, pw, ph)
    png = Path(tmp, "ink.png")
    rasterize(root, pw, ph, png)
    geo = run(IM, str(png), "-alpha", "extract", "-format", "%@", "info:").strip()
    m = re.fullmatch(r"(\d+)x(\d+)\+(\d+)\+(\d+)", geo)
    if not m or int(m[1]) == 0:
        return None
    w, h, x, y = map(int, m.groups())
    return x / pw, y / ph, w / pw, h / ph


def fit(icon, size):
    """Scale an icon's crop so its longest side is size px.

    Args:
        icon (dict): Icon with vb and box set.
        size (int): Longest side in px.

    Returns:
        tuple[tuple[float, float, float, float], int, int]: Crop in viewBox
        units, then width and height in px.
    """
    vx, vy, vw, vh = icon["vb"]
    fx, fy, fw, fh = icon["box"]
    cw, ch = fw * vw, fh * vh
    k = size / max(cw, ch)
    return (vx + fx * vw, vy + fy * vh, cw, ch), max(1, round(cw * k)), max(1, round(ch * k))


def write_png(root, w, h, out, dpi, tmp):
    """Render an SVG tree to a transparent RGBA PNG tagged with the dpi.

    Args:
        root (Element): SVG root.
        w (int): Width in px.
        h (int): Height in px.
        out (Path): Output file.
        dpi (int): Resolution recorded in the PNG.
        tmp (str): Scratch folder.
    """
    raw = Path(tmp, "raw.png")
    rasterize(root, w, h, raw)
    run(IM, str(raw), "-units", "PixelsPerInch", "-density", str(dpi), f"PNG32:{out}")


def guides(root, mode, W, H, margin, gap, cols, rows, cell_w, cell_h):
    """Draw cut marks on the gaps between cells.

    Args:
        root (Element): Label canvas.
        mode (str): none, ticks (marks in the margin) or lines (dotted,
            through the gaps).
        W (int): Label width in px.
        H (int): Label height in px.
        margin (int): Label margin in px.
        gap (int): Space between cells in px.
        cols (int): Cells per row.
        rows (int): Cells per column.
        cell_w (float): Cell width in px.
        cell_h (float): Cell height in px.
    """
    xs = [math.floor(margin + c * (cell_w + gap) - gap / 2) for c in range(1, cols)]
    ys = [math.floor(margin + r * (cell_h + gap) - gap / 2) for r in range(1, rows)]

    if mode == "ticks":
        for x in xs:
            rect(root, x, 0, 1, margin, fill="#000")
            rect(root, x, H - margin, 1, margin, fill="#000")
        for y in ys:
            rect(root, 0, y, margin, 1, fill="#000")
            rect(root, W - margin, y, margin, 1, fill="#000")
    elif mode == "lines":
        for x in xs:
            for y in range(0, H, 2):
                rect(root, x, y, 1, 1, fill="#000")
        for y in ys:
            for x in range(0, W, 2):
                rect(root, x, y, 1, 1, fill="#000")
    elif mode != "none":
        fail("guides must be none, ticks or lines")


def main():
    """Read the config, then write the labels, single icons and preview."""
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("config", nargs="?", help="defaults to stickers.toml, or sample.toml if that is missing")
    args = ap.parse_args()
    here = Path(__file__).resolve().parent
    if args.config:
        cfg_path = Path(args.config).resolve()
    else:
        cfg_path = here / "stickers.toml"
        if not cfg_path.is_file():
            cfg_path = here / "sample.toml"
    if not cfg_path.is_file():
        fail(f"{cfg_path}: not found")
    base = cfg_path.parent
    cfg = tomllib.loads(cfg_path.read_text())
    label, grid, output = (cfg.get(k, {}) for k in ("label", "grid", "output"))

    if not IM or not shutil.which("rsvg-convert"):
        fail("needs rsvg-convert and ImageMagick")

    dpi = label.get("dpi", 203)
    px = lambda mm: round(mm * dpi / 25.4)  # noqa: E731
    mm = lambda p: p * 25.4 / dpi  # noqa: E731
    W, H = px(label.get("width_mm", 30)), px(label.get("height_mm", 12))
    margin, gap = px(label.get("margin_mm", 0.5)), px(grid.get("gap_mm", 0.5))
    cols, rows = grid.get("columns", 6), grid.get("rows", 2)
    icon_px = px(grid.get("icon_mm", 3.5))
    invert = grid.get("invert", False)
    crisp = output.get("threshold", True)
    out = base / output.get("dir", "out")

    cell_w = (W - 2 * margin - (cols - 1) * gap) / cols
    cell_h = (H - 2 * margin - (rows - 1) * gap) / rows
    if cell_w <= 0 or cell_h <= 0:
        fail("grid does not fit the label")

    names = cfg.get("icons", [])
    if not names:
        fail("no icons listed")
    set_key, url_for = source_of(cfg)
    trim = cfg.get("trim", "set")
    if trim not in ("set", "each", "none"):
        fail("trim must be set, each or none")

    pixels = {}
    if set_key == "pixel":
        pixels = tomllib.loads((base / cfg.get("pixel_file", "icons/pixel.toml")).read_text())

    with tempfile.TemporaryDirectory() as tmp:
        icons = {}
        for entry in dict.fromkeys(names):
            pixel = set_key == "pixel" and not entry.endswith(".svg")
            if pixel:
                if entry not in pixels:
                    fail(f"{entry}: not in the pixel file, which has {', '.join(pixels)}")
                vb, g = pixel_icon(pixels[entry], entry)
            else:
                vb, g = parse(fetch(entry, set_key, url_for, base), entry)
            box = (0.0, 0.0, 1.0, 1.0)
            if trim != "none" and not pixel:
                box = ink_box(vb, g, tmp) or fail(f"{entry}: nothing visible")
            icons[entry] = {"vb": vb, "g": g, "box": box, "pixel": pixel}

        if trim == "set" and any(not i["pixel"] for i in icons.values()):
            boxes = [i["box"] for i in icons.values() if not i["pixel"]]
            x0 = min(b[0] for b in boxes)
            y0 = min(b[1] for b in boxes)
            x1 = max(b[0] + b[2] for b in boxes)
            y1 = max(b[1] + b[3] for b in boxes)
            for i in icons.values():
                if not i["pixel"]:
                    i["box"] = (x0, y0, x1 - x0, y1 - y0)

        # Pixel icons share one whole number of dots per pixel.
        pixel_vbs = [i["vb"] for i in icons.values() if i["pixel"]]
        dots = int(icon_px // max(max(vb[2], vb[3]) for vb in pixel_vbs)) if pixel_vbs else 0
        if pixel_vbs and dots < 1:
            fail("icon_mm is too small for the pixel icons")

        for i in icons.values():
            if i["pixel"]:
                i["crop"], i["w"], i["h"] = i["vb"], int(i["vb"][2]) * dots, int(i["vb"][3]) * dots
            else:
                i["crop"], i["w"], i["h"] = fit(i, icon_px)
            if i["w"] > cell_w or i["h"] > cell_h:
                print(f"warning: icon_mm is larger than the {mm(cell_w):.2f} x {mm(cell_h):.2f} mm cell", file=sys.stderr)
                break

        (out / "icons").mkdir(parents=True, exist_ok=True)
        for old in [*out.glob("label-*.png"), *out.glob("icons/*.png")]:
            old.unlink()

        seq = names * cfg.get("copies", 1)
        per = cols * rows
        labels = []
        for n, start in enumerate(range(0, len(seq), per), 1):
            root = svg_root(W, H, crisp)
            for k, entry in enumerate(seq[start:start + per]):
                r, c = divmod(k, cols)
                x, y = margin + c * (cell_w + gap), margin + r * (cell_h + gap)
                box = (round(x), round(y), round(x + cell_w), round(y + cell_h))
                draw(root, icons[entry], box, invert, k)
            guides(root, grid.get("guides", "ticks"), W, H, margin, gap, cols, rows, cell_w, cell_h)
            labels.append(out / f"label-{n}.png")
            write_png(root, W, H, labels[-1], dpi, tmp)

        for entry, i in icons.items():
            w, h = (round(cell_w), round(cell_h)) if invert else (i["w"], i["h"])
            root = svg_root(w, h, crisp)
            draw(root, i, (0, 0, w, h), invert, 0)
            write_png(root, w, h, out / "icons" / f"{Path(entry).stem}.png", dpi, tmp)

        scale = output.get("preview_scale", 8)
        run(IM, *map(str, labels), "-background", "white", "-alpha", "remove",
            "-scale", f"{scale * 100}%", "-bordercolor", "#bbb", "-border", "2",
            "-bordercolor", "white", "-border", "16", "-append", str(out / "preview.png"))

    rel = out.relative_to(base) if out.is_relative_to(base) else out
    print(f"label  {mm(W):.1f} x {mm(H):.1f} mm = {W} x {H} px at {dpi} dpi")
    print(f"cell   {mm(cell_w):.2f} x {mm(cell_h):.2f} mm, {cols} x {rows} per label")
    side = max(max(i["w"], i["h"]) for i in icons.values())
    print(f"icon   {mm(side):.2f} mm max side" + (f", {dots} dots per pixel" if dots else ""))
    print(f"wrote  {len(labels)} label(s) and {len(icons)} icon(s) to {rel}/, preview at {rel}/preview.png")


if __name__ == "__main__":
    main()
