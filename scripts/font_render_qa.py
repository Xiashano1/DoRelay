"""Synthetic typography captures from an isolated Windows desktop (no user DB).
Usage: python scripts/font_render_qa.py EXE OUT [--quick]
Compare the lossless PNGs at 100%, 125%, and 150% DPI. The heading edge
diagnostic is not a pass/fail readability metric, since layouts may change.
"""
from pathlib import Path
import argparse
import csv
import os
import subprocess
import uuid
import win32api
import win32con as C
import win32process
import win32service
import win32event
from PIL import Image, ImageOps

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("exe", type=Path)
parser.add_argument("out", type=Path)
parser.add_argument("--quick", action="store_true", help="125% DPI only")
opts = parser.parse_args()
root = Path(__file__).resolve().parents[1]
exe = opts.exe.resolve(strict=True)
out = opts.out.resolve()
out.mkdir(parents=True, exist_ok=True)
scales = (1.25,) if opts.quick else (1.0, 1.25, 1.5)

def capture(desktop, view, mode, lang, scale):
    name = f"{view}-{mode}-{lang}-{int(scale*100)}"
    ppm = out / f"{name}.ppm"
    flags = ["--preview", str(ppm), "--preview-live", f"--{mode}",
             "--preview-dark", "--preview-font-probe"]
    if view == "lists":
        flags += ["--preview-lists", "--preview-list-detail"]
    elif view == "settings":
        flags += ["--preview-settings"]
    if lang == "en":
        flags += ["--preview-en"]
    env = dict(os.environ, SLINT_SCALE_FACTOR=str(scale))
    si = win32process.STARTUPINFO()
    si.lpDesktop = desktop
    handle, ht, pid, tid = win32process.CreateProcess(
        str(exe), subprocess.list2cmdline([str(exe), *flags]), None, None,
        False, 0, env, str(root), si)
    ht.Close()
    try:
        if win32event.WaitForSingleObject(handle, 20000) != C.WAIT_OBJECT_0:
            # Only the exact synthetic preview child owned by this test.
            win32api.TerminateProcess(handle, 1)
            raise RuntimeError(f"Preview timed out: {name}")
        assert win32process.GetExitCodeProcess(handle) == 0, name
        im = Image.open(ppm).convert("RGB")
        assert im.size == (round(1000*scale), round(700*scale)), (name, im.size)
        im.save(out/f"{name}.png")
        ppm.unlink()
        return im
    finally:
        handle.Close()

def crop(im, logical, scale):
    return im.crop(tuple(round(p*scale) for p in logical))

def contrast_stats(im):
    gray = ImageOps.grayscale(im)
    pixels = list(gray.getdata())
    # Diagnostic only: broad count of near-white pixels and gray antialiasing
    # intermediates. Do not claim a threshold universally proves legibility.
    return (sum(p >= 205 for p in pixels), sum(80 <= p < 205 for p in pixels))

desktop = "DoRelay_Font_Probe_" + uuid.uuid4().hex
desk = win32service.CreateDesktop(desktop, 0,
    C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|
    C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE, None)
try:
    with (out/"typography.csv").open("w", newline="", encoding="utf-8") as f:
        writer = csv.writer(f)
        writer.writerow(["capture","width","height","heading_high","heading_mid",
                         "nav_high","nav_mid"])
        for scale in scales:
            for mode in ("software","gpu"):
                for lang in ("cn","en"):
                    for view in ("settings","lists","today"):
                        name = f"{view}-{mode}-{lang}-{int(scale*100)}"
                        im = capture(desktop,view,mode,lang,scale)
                        # The fixed crop stays useful as an inspection artifact
                        # even if UI redesign means pixel counts differ.
                        heading = crop(im,(210,23,400,72),scale)
                        nav = crop(im,(48,14,143,41),scale)
                        heading.resize((heading.width*3,heading.height*3),Image.Resampling.NEAREST).save(out/f"{name}-heading-3x.png")
                        writer.writerow([name,*im.size,*contrast_stats(heading),*contrast_stats(nav)])
                        print(f"PASS {name}: {im.size}",flush=True)
finally:
    desk.CloseDesktop()
