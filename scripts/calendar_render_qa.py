"""Render synthetic calendar and settings on an isolated Windows desktop."""
from pathlib import Path
import os, sys, subprocess, uuid, datetime as dt, calendar
import win32api, win32con as C, win32process, win32service, win32event
from PIL import Image
root = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]) if len(sys.argv)>1 else root/"target"/"release"/"dorelay.exe"
out = Path(sys.argv[2]) if len(sys.argv)>2 else root/"test-out"/"calendar-render"
out.mkdir(parents=True, exist_ok=True)
name="DoRelay_Render_"+uuid.uuid4().hex
desk=win32service.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
try:
    for mode in ("software","gpu"):
        for view in ("month","settings","year"):
            for lang in ("cn","en"):
                path=out/f"{view}-{mode}-{lang}.ppm"
                args=["--preview",str(path),"--preview-live",f"--{mode}",f"--preview-{view}","--preview-dark"]
                if lang=="en":args+=["--preview-en"]
                si=win32process.STARTUPINFO();si.lpDesktop=name
                h,ht,pid,tid=win32process.CreateProcess(str(exe),subprocess.list2cmdline([str(exe),*args]),None,None,False,0,{**os.environ,"SLINT_SCALE_FACTOR":"1.25"},str(root),si)
                ht.Close()
                try:
                    if win32event.WaitForSingleObject(h,20000)!=C.WAIT_OBJECT_0:
                        win32api.TerminateProcess(h,1)
                        raise RuntimeError(f"Timed out: {mode} {view} {lang}")
                    assert win32process.GetExitCodeProcess(h)==0,(mode,view,lang)
                    image=Image.open(path).convert("RGB")
                    image.save(path.with_suffix(".png"))
                    # verify month labels, not merely row count. All six rows should
                    # contain readable date pixels inside their top-left text area.
                    if view=="month":
                        w,height=image.size
                        for row in range(6):
                            for col in range(7):
                                x=round((212+106.5*col+7)*w/1000);y=round((167+81.5*row+6)*height/700)
                                tile=image.crop((x,y,x+round(26*w/1000),y+round(20*height/700)))
                                ink=sum(max(p)-min(p)<100 and max(p)>100 for p in tile.getdata())
                                first=dt.date.today().replace(day=1)
                                idx=row*7+col
                                active=first.weekday()<=idx<first.weekday()+calendar.monthrange(first.year,first.month)[1]
                                assert (ink>=3 if active else ink<=2),(mode,lang,row,col,ink,active)
                    print(f"PASS {view} {mode} {lang}: {image.size}",flush=True)
                finally:h.Close()
finally:desk.CloseDesktop()