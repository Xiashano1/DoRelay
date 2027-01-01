"""Exercise the native list workspace on an unactivated Windows desktop, using --preview's in-memory DB."""
from pathlib import Path
import os, sys, subprocess, uuid, tempfile, re
from PIL import Image
import win32api, win32con as C, win32process, win32service, win32event
root=Path(__file__).resolve().parents[1]
exe=(Path(sys.argv[1]) if len(sys.argv)>1 else root/"target/release/dorelay.exe").resolve(strict=True)
out=Path(sys.argv[2]) if len(sys.argv)>2 else Path(tempfile.mkdtemp(prefix="DoRelay-synthetic-lists-"))
out.mkdir(parents=True,exist_ok=True)
name="DoRelay_ListQA_"+uuid.uuid4().hex
desktop=win32service.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
cases=[
    ("wide-light-cn","software","1",["--preview-wide","--preview-list-detail"]),
    ("wide-dark-en","gpu","1.25",["--preview-wide","--preview-list-detail","--preview-dark","--preview-en","--preview-rose"]),
    ("narrow-cn","software","1.25",["--preview-small","--preview-list-detail"]),
    ("rail-timing","gpu","1",["--preview-sidebar-probe"]),
    ("rail-en","gpu","1",["--preview-collapsed","--preview-en"]),
    ("rail-dark-cn","software","1",["--preview-collapsed","--preview-dark","--preview-small","--preview-list-detail"]),
]
try:
    for key,mode,dpi,options in cases:
        file=out/(key+".ppm")
        args=[str(exe),"--preview",str(file),"--preview-lists","--preview-live","--"+mode,*options]
        si=win32process.STARTUPINFO();si.lpDesktop=name
        h,ht,pid,tid=win32process.CreateProcess(str(exe),subprocess.list2cmdline(args),None,None,False,0,{**os.environ,"SLINT_SCALE_FACTOR":dpi},str(root),si);ht.Close()
        try:
            if win32event.WaitForSingleObject(h,25000)!=C.WAIT_OBJECT_0:
                win32api.TerminateProcess(h,1);raise TimeoutError(key)
            assert win32process.GetExitCodeProcess(h)==0,key
            with Image.open(file) as image:
                assert image.width>=775
                assert image.convert("L").getextrema()[1]-image.convert("L").getextrema()[0]>85
                image.save(file.with_suffix(".png"))
                print("PASS",key,mode,dpi,image.size,file.with_suffix(".png"),flush=True)
            if key=="rail-timing":
                lines=Path(str(file)+".timings").read_text().splitlines()[-4:]
                rows=[re.fullmatch(r"(\d) start=([.\d]+) at_(\d+)ms=([.\d]+) end=([.\d]+)",line) for line in lines]
                assert len(rows)==4 and all(rows),lines
                assert float(rows[0][2])==float(rows[0][4])==float(rows[0][5]),lines
                slopes=[]
                for index,row in enumerate(rows[1:],1):
                    speed,start,ms,mid,end=map(float,row.groups())
                    assert speed==index and 20<=ms<105,(key,"insufficient frame timing resolution",lines)
                    slopes.append(abs(mid-start)/ms)
                assert slopes[0]>slopes[1]*1.10 and slopes[1]>slopes[2]*1.12,("speed ignored by native renderer",lines)
            file.unlink()
        finally:h.Close()
finally:desktop.CloseDesktop()
