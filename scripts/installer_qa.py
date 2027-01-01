"""End-to-end local installer QA (Windows, WiX 3, pywin32). Production data is never the target.
Generate two unique test ProductCodes, a fresh UpgradeCode, components, registry keys,
shortcuts and program folders. A harmless embedded helper records a fixture marker.
Installer windows live on a newly created, never activated test desktop.
"""
from pathlib import Path
import ctypes, os, re, subprocess, sys, time, uuid, winreg
import xml.etree.ElementTree as X
import pywintypes,win32api,win32con as C,win32gui as W,win32process as P,win32service as S,win32event as E
from win32com.shell import shell,shellcon
from win32com.client import Dispatch
root=Path(__file__).resolve().parents[1]
from current_build import build_dir
work=root/'test-out'/('installer-stage-'+build_dir(root).name)
runid=uuid.uuid4().hex[:10]; label='DoRelay-QA-'+runid
out=root/'test-out'/label;out.mkdir()
loc=out/'Chosen folder';mark=out/'destructive-option-selected.txt';loc.mkdir()
wix=root/'.toolchain/wix3141/bin';name='DoRelayInstallerQA'+runid
ns='{http://schemas.microsoft.com/wix/2006/wi}'
csc=Path(os.environ['WINDIR'])/'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
src=out/'Stub.cs';src.write_text('using System.IO; class Stub {static void Main(string[] a){if(a.Length==1 && a[0]=="--uninstall-data")File.WriteAllText(@"'+str(mark).replace('"','""')+'","stub pending confirmation");}}')
stub=out/'probe.exe';subprocess.run([str(csc),'/nologo','/target:winexe','/out:'+str(stub),str(src)],check=True)
up=str(uuid.uuid4()).upper()
def build(v):
    t=X.parse(work/'DoRelay.wxs');p=t.getroot().find(ns+'Product');p.set('Name',label);p.set('Version',v);p.set('UpgradeCode',up)
    for c in p.iter(ns+'Component'):c.set('Guid',str(uuid.uuid5(uuid.UUID(up),c.get('Id'))).upper())
    for n in p.iter():
        if n.get('Key'):n.set('Key',n.get('Key').replace(r'Software\DoRelay',r'Software\\'+label).replace('Software\\\\','Software\\').replace(r'\Uninstall\DoRelay',r'\Uninstall\\'+label).replace('Uninstall\\\\','Uninstall\\'))
        if n.tag==ns+'Directory' and n.get('Id') in ('INSTALLFOLDER','AppMenu'):n.set('Name',label)
        if n.tag==ns+'Shortcut' and n.get('Name')=='DoRelay':n.set('Name',label)
        if n.tag==ns+'Binary' and n.get('Id')=='DoRelayRemovalHelper':n.set('SourceFile',str(stub))
        if n.tag==ns+'File' and n.get('Name','').endswith('.exe'):n.set('Source',str(stub))
    wx=out/(v+'.wxs');obj=out/(v+'.wixobj');msi=out/(v+'.msi');t.write(wx,encoding='utf-8',xml_declaration=True)
    for args in [[wix/'candle.exe','-nologo','-arch','x64','-out',obj,wx],[wix/'light.exe','-nologo','-cultures:zh-CN','-sice:ICE91','-ext',wix/'WixUIExtension.dll','-out',msi,obj]]:
        subprocess.run([str(a) for a in args],check=True,cwd=out,stdout=subprocess.DEVNULL)
    return msi
m1=build('1.0.1');m2=build('1.0.2');count=0
desk=S.CreateDesktop(name,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
def proc(args):
    global count
    count+=1
    exe=str(Path(os.environ['WINDIR'])/'System32/msiexec.exe')
    si=P.STARTUPINFO();si.lpDesktop=name
    def msiarg(x):
        s=str(x)
        if re.match(r'^[A-Z_]+=',s):
            k,v=s.split('=',1)
            return k+'="'+v+'"' if ' ' in v else s
        return subprocess.list2cmdline([s])
    line=' '.join(msiarg(x) for x in [exe,*args,'/norestart','MSIFASTINSTALL=1','/l*v',str(out/(str(count)+'.log'))])
    hp,ht,pid,tid=P.CreateProcess(exe,line,None,None,False,0,None,str(out),si);ht.Close()
    return hp
def waitp(h):
    assert E.WaitForSingleObject(h,45000)==0
    rc=P.GetExitCodeProcess(h);assert rc==0,(rc,out,count)
    h.Close()
def reg(name):
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER,'Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\'+label,0,winreg.KEY_READ|winreg.KEY_WOW64_64KEY) as k:return winreg.QueryValueEx(k,name)[0]
def view():
    arr=[]
    # On an as-yet empty private desktop Windows can return FALSE but ERROR_SUCCESS.
    try:windows=desk.EnumDesktopWindows()
    except pywintypes.error as e:
        if e.winerror==0:return []
        raise
    for h in windows:
        if not W.IsWindowVisible(h):continue
        def child(w,_):
            if W.IsWindowVisible(w):
                try:arr.append((w,W.GetClassName(w),W.GetWindowText(w),bool(W.IsWindowEnabled(w))))
                except Exception:pass
            return True
        W.EnumChildWindows(h,child,None)
    return arr
def behavior(args,remove=False,delete=False):
    h=proc(args);seen=set(); prev=''; timer=time.monotonic();start=timer
    try:
        while True:
            if E.WaitForSingleObject(h,20)==0:break
            try:arr=view()
            except Exception as ex:
                if getattr(ex,'winerror',ex.args[0] if ex.args else None) in (6,1400):arr=[]
                else:raise
            btn=[x for x in arr if x[1]=='Button' and x[3]]
            text=' '.join(x[2] for x in arr)
            def find(prefix):return next((x[0] for x in btn if x[2].startswith(prefix)),None)
            key=None;act=None
            if find('确定') and 'Config.Msi' in text and '文件安全' in text:
                # Windows may report a per-volume Config.Msi rollback-file ACL warning.
                # Acknowledge *only* this informational log condition on the test desktop;
                # do not modify the drive or any security descriptor.
                W.PostMessage(find('确定'),C.BM_CLICK);time.sleep(.18);continue
            if find('完成'):
                key='finish';act=find('完成')
            elif '卸载后要保留任务和设置吗' in text or find('继续卸载'):
                cb=find('同时删除');assert cb and W.SendMessage(cb,C.BM_GETCHECK)==(1 if delete and 'purge' in seen else 0),str(btn)
                if delete and 'purge' not in seen:key='purge';act=cb
                else:key='keep-or-purge';act=find('继续卸载')
            elif find('在桌面创建'):
                cb=find('在桌面创建')
                if 'select-desktop' not in seen:
                    assert W.SendMessage(cb,C.BM_GETCHECK)==0
                    key='select-desktop';act=cb
                else:
                    assert W.SendMessage(cb,C.BM_GETCHECK)==1
                    assert str(loc) in text,(str(loc),text); key='next-choices';act=find('下一步')
            elif find('确定') and '浏览到目标文件夹' in text:
                e=next(x[0] for x in arr if x[1]=='RichEdit20W' and W.GetParent(x[0])==W.GetParent(find('确定')))
                if 'set-path' not in seen:
                    W.SendMessage(e,C.WM_SETTEXT,0,str(loc)+'\\\\')
                    W.SendMessage(W.GetParent(e),C.WM_COMMAND,(0x200<<16)|(W.GetDlgCtrlID(e)&65535),e)
                    key='set-path'
                else:key='confirm-path';act=find('确定')
            elif find('更改') and find('下一步') and 'confirm-path' in seen:
                key='next-dir';act=find('下一步')
            elif find('更改') and find('下一步'):
                edits=[x[0] for x in arr if x[1]=='Edit']
                if edits and 'set-path' not in seen:
                    W.SendMessage(edits[0],C.WM_SETTEXT,0,str(loc))
                    # MSI PathEdit commits on focus loss.
                    W.SendMessage(W.GetParent(edits[0]),C.WM_COMMAND,(0x200<<16)|(W.GetDlgCtrlID(edits[0])&65535),edits[0])
                    key='set-path'
                elif edits:
                    key='next-dir';act=find('下一步')
                else:
                    key='browse';act=find('更改')
            elif any(('接受' in x[2] or '同意' in x[2]) for x in btn):
                cb=next(x[0] for x in btn if ('接受' in x[2] or '同意' in x[2]))
                if W.SendMessage(cb,C.BM_GETCHECK)!=1:key='license';act=cb
                else:key='next-license';act=find('下一步')
            elif find('移除') or find('删除') or find('卸载'):
                key='remove-confirm';act=find('移除') or find('删除') or find('卸载')
            elif find('安装') and not remove:key='commit';act=find('安装')
            elif find('下一步'):key='welcome';act=find('下一步')
            if key and key not in seen:
                seen.add(key);print('Wizard:',key,flush=True)
                if act:W.PostMessage(act,C.BM_CLICK)
                timer=time.monotonic();time.sleep(.22)
            if time.monotonic()-timer>65 or time.monotonic()-start>130:
                print('DIALOG',[(x[1],x[2],x[3]) for x in arr],flush=True);raise RuntimeError('Wizard stalled: '+str(seen))
        waitp(h);h=None
        if remove:assert {'keep-or-purge','finish'}<=seen,seen
        else:assert {'set-path','next-choices','commit','finish'}<=seen,seen
    finally:
        if h is not None:
            if E.WaitForSingleObject(h,0)!=0:P.TerminateProcess(h,1)
            h.Close()
link=Path(shell.SHGetFolderPath(0,shellcon.CSIDL_DESKTOPDIRECTORY,0,0))/(label+'.lnk')
assert not link.exists()
def verify_shortcut():
    assert link.is_file() and Path(Dispatch('WScript.Shell').CreateShortcut(str(link)).TargetPath)==loc/'dorelay.exe'
try:
    print('Fixture',out,flush=True)
    behavior(['/i',m1]);verify_shortcut()
    assert Path(reg('InstallLocation'))==loc and (loc/'dorelay.exe').exists()
    waitp(proc(['/i',m2,'/qn']));verify_shortcut();assert Path(reg('InstallLocation'))==loc
    u=reg('UninstallString');assert re.search(r'/x\s+\{[A-F0-9-]+\}\s+/qf',u,re.I)
    # Exact Windows Settings route from the fixture's private uninstall registry.
    pc=re.search(r'\{[A-F0-9-]+\}',u,re.I)[0]
    behavior(['/x',pc,'/qf'],True);assert not mark.exists() and not link.exists() and not (loc/'dorelay.exe').exists()
    waitp(proc(['/i',m1,'/qn','INSTALLFOLDER='+str(loc),'DESKTOP_SHORTCUT=0']));assert not link.exists() and (loc/'dorelay.exe').exists()
    behavior(['/x',m1,'/qf'],True,True);assert mark.exists(),'explicit delete did not reach the harmless confirmation stub'
    mark.unlink()
    waitp(proc(['/i',m1,'/qn','INSTALLFOLDER='+str(loc)]))
    waitp(proc(['/x',m1,'/qn','DORELAY_DELETE_ON_UNINSTALL=1']));assert not mark.exists()
    print('PASS: native folder selection, opt-in/out, real shortcut target, silent upgrade inheritance, uninstall ARP retain/delete, quiet uninstall preserves.',flush=True)
finally:
    # Only these newly generated products can be removed. Never call an uninstaller by display name.
    for fixture in [m1,m2]:
        subprocess.run(['msiexec.exe','/x',str(fixture),'/qn','/norestart'],timeout=40,check=False)
    del desk
