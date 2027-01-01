# SPDX-License-Identifier: GPL-3.0-only
"""End-to-end native settings/gallery QA. All rendering uses in-memory tasks on
a separate, never-activated Windows desktop; no network or real user DB writes.
Usage: python scripts/settings_workspace_qa.py [path-to-dorelay.exe] [output-dir]
"""
from pathlib import Path
import os, subprocess, sys, tempfile, uuid, winreg
from PIL import Image, ImageChops, ImageStat
import win32api, win32con as C, win32process, win32service, win32event

root = Path(__file__).resolve().parents[1]
exe = (Path(sys.argv[1]) if len(sys.argv)>1 else root/'target/release/dorelay.exe').resolve(strict=True)
out = Path(sys.argv[2]) if len(sys.argv)>2 else Path(tempfile.mkdtemp(prefix='DoRelay-synthetic-settings-'))
out.mkdir(parents=True,exist_ok=True)
def startup():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER,r'Software\Microsoft\Windows\CurrentVersion\Run') as key:
            return winreg.QueryValueEx(key,'DoRelay')
    except FileNotFoundError:
        return None

old = startup()
name = 'DoRelaySettings'+uuid.uuid4().hex
desk = win32service.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|
                                  C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
# Generate no desktop, task, account, or machine data. Snapshots and output go only to local test dirs.
cases = [
 ('settings-hans','1',['--preview-hans','--preview-dark','--preview-wide','--preview-settings']),
 ('about-hans','1',['--preview-hans','--preview-dark','--preview-wide','--preview-about']),
 ('appearance-en','1',['--preview-en','--preview-light','--preview-wide','--preview-settings']),
 ('launch-en','1',['--preview-en','--preview-light','--preview-wide','--preview-settings','--preview-section','1']),
 ('animation-en','1',['--preview-en','--preview-light','--preview-wide','--preview-settings','--preview-section','2']),
 ('tasks-en','1',['--preview-en','--preview-light','--preview-wide','--preview-settings','--preview-section','3']),
 ('data-en','1',['--preview-en','--preview-light','--preview-wide','--preview-settings','--preview-section','4']),
 ('scroll-navigation','1',['--preview-en','--preview-light','--preview-wide','--preview-settings','--preview-settings-scroll-probe']),
 ('search-zoom','1',['--preview-en','--preview-light','--preview-wide','--preview-settings','--preview-query','scale']),
 ('settings-hant','1.25',['--preview-hant','--preview-dark','--preview-small','--preview-settings']),
 ('about-en-diagnostics','1',['--preview-en','--preview-light','--preview-wide','--preview-about','--preview-diagnostics']),
 ('settings-adjusted','1',['--preview-en','--preview-light','--preview-wide','--preview-settings','--preview-settings-probe']),
]
try:
    for key,dpi,options in cases:
        f=out/(key+'.ppm')
        env={k:v for k,v in os.environ.items() if k.upper() not in ('DORELAY_DB','DAYCUE_DB','DORELAY_DEMO','SLINT_BACKEND')}
        args=[str(exe),'--preview',str(f),'--software','--preview-live',*options]
        si=win32process.STARTUPINFO();si.lpDesktop=name
        h,ht,*_=win32process.CreateProcess(str(exe),subprocess.list2cmdline(args),None,None,False,0,
            dict(env,SLINT_SCALE_FACTOR=dpi),str(root),si);ht.Close()
        try:
            if win32event.WaitForSingleObject(h,30000)!=C.WAIT_OBJECT_0:
                win32api.TerminateProcess(h,1);raise TimeoutError(key)
            err=Path(str(f)+'.error')
            assert win32process.GetExitCodeProcess(h)==0 and f.is_file(), (key,err.read_text(encoding='utf-8') if err.is_file() else 'no snapshot')
            with Image.open(f) as img:
                pic=img.convert('RGB')
                assert pic.width>=775 and pic.height>=550,(key,pic.size)
                assert ImageStat.Stat(pic.convert('L')).stddev[0]>10,(key,'flat/blank render')
                pic.save(f.with_suffix('.png')); print('PASS',key,pic.size,flush=True)
            f.unlink()
        finally:h.Close()
    # Each category must actually display different content, not simply a changed side-rail highlight.
    history=[]
    for key in ['appearance-en','launch-en','animation-en','tasks-en','data-en']:
        with Image.open(out/(key+'.png')) as im:
            w,h=im.size
            area=im.crop((int(.4*w),int(.15*h),int(.94*w),int(.87*h))).resize((150,75))
            for other in history:
                assert max(ImageStat.Stat(ImageChops.difference(other,area)).mean)>1.3,('duplicate content',key)
            history.append(area)
    # On the Windows software renderer the Latin family alone may produce
    # two empty Chinese autonym buttons after selecting English. Read only the
    # interior where text lives, not the buttons' borders or selection fills.
    with Image.open(out/'appearance-en.png') as im:
        for x in (1010,1088):
            n=sum(1 for r,g,b in im.crop((x-30,119,x+30,143)).convert('RGB').getdata() if max(r,g,b)<175)
            assert n>20,('Chinese autonym missing in English UI',x,n)
    assert startup()==old,'A synthetic preview modified the real autostart setting'
    print('PASS five distinct category bodies; user startup value unchanged',flush=True)
finally:desk.CloseDesktop()
