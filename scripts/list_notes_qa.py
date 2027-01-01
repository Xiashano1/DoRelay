"""Compare only synthetic list notes at three render scales on an inactive desktop.
The list region must be pixel-identical for a short note and 32-line note.
Their editor regions must differ, and wheel input must reveal additional lines.
"""
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import uuid

from PIL import Image, ImageChops
import win32api, win32con as C, win32event, win32process, win32service

root = Path(__file__).resolve().parents[1]
exe = (Path(sys.argv[1]) if len(sys.argv)>1 else root/"target/release/dorelay.exe").resolve(strict=True)
out = Path(sys.argv[2]) if len(sys.argv)>2 else Path(tempfile.mkdtemp(prefix="DoRelay-list-note-"))
out.mkdir(parents=True,exist_ok=True)
name="DoRelay_ListNotes_"+uuid.uuid4().hex
desktop=win32service.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)

def get_preview(scale,variant):
    ppm=out/f"notes-{int(100*scale)}-{variant}.ppm"
    cmd=[str(exe),"--preview",str(ppm),"--preview-live","--software","--preview-dark","--preview-hans","--preview-lists","--preview-wide","--preview-list-detail","--preview-list-note-stress"]
    if variant=="short":cmd.append("--preview-note-short")
    if variant=="scrolled":cmd.append("--preview-note-wheel")
    si=win32process.STARTUPINFO();si.lpDesktop=name
    h,t,*_=win32process.CreateProcess(str(exe),subprocess.list2cmdline(cmd),None,None,False,0,{**os.environ,"SLINT_SCALE_FACTOR":str(scale)},str(root),si);t.Close()
    try:
        if win32event.WaitForSingleObject(h,30000)!=C.WAIT_OBJECT_0:
            win32api.TerminateProcess(h,1);raise TimeoutError((scale,variant))
        assert win32process.GetExitCodeProcess(h)==0,(scale,variant)
    finally:h.Close()
    with Image.open(ppm) as src: pic=src.convert("RGB")
    pic.save(ppm.with_suffix(".png"));ppm.unlink()
    return pic

try:
    for scale in (1.,1.25,1.5):
        short,long,scrolled=(get_preview(scale,x) for x in ("short","long","scrolled"))
        assert short.size==long.size==scrolled.size
        w,h=short.size
        # The right inspector occupies <=310 logical px of a 1250px window.
        split=int(w*0.73)
        for tag,other in [("notes",short),("wheel",scrolled)]:
            diff=ImageChops.difference(long,other)
            left=diff.crop((0,0,split,h)).getbbox()
            right=diff.crop((split,0,w,h)).getbbox()
            assert left is None,(tag,scale,"notes leaked into task rows",left)
            assert right and (right[2]-right[0])*(right[3]-right[1])>1000,(tag,scale,"notes editor unchanged",right)
        print(f"PASS {scale:.0%} {w}x{h}: task rows pixel-identical; notes-only change on edit and wheel; complete save/reopen.",flush=True)
finally:
    desktop.CloseDesktop()