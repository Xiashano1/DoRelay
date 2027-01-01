# SPDX-License-Identifier: GPL-3.0-only
from pathlib import Path
import ctypes, json, os, sqlite3, subprocess, sys, tempfile, time, uuid
from contextlib import closing
import win32api, win32con as C, win32event, win32gui as G, win32process as P, win32service as S, pywintypes
from PIL import Image, ImageChops, ImageStat
import win32ui
ROOT=Path(__file__).resolve().parents[1]
EXE=Path(sys.argv[1]).resolve(strict=True)
OUT=Path(sys.argv[2]);OUT.mkdir(parents=True,exist_ok=True)
ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
deskname='DoRelayAudit'+uuid.uuid4().hex
desk=S.CreateDesktop(deskname,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
def until(f,seconds=6):
 e=time.monotonic()+seconds
 while time.monotonic()<e:
  try:
   v=f()
   if v:return v
  except (ValueError,FileNotFoundError,pywintypes.error,sqlite3.OperationalError):pass
  time.sleep(.05)
 raise AssertionError('timeout')
def start(args):
 si=P.STARTUPINFO();si.lpDesktop=deskname
 h,ht,pid,_=P.CreateProcess(str(EXE),subprocess.list2cmdline([str(EXE),*args]),None,None,False,0,env,str(ROOT),si);ht.Close();return h,pid
def windows():
 return [w for w in desk.EnumDesktopWindows() if G.IsWindowVisible(w) and G.GetClassName(w)=='Window Class']
def click(x,y,target=None):
 win=target or w; assert win in windows()
 q=win32api.MAKELONG(x,y)
 for m,v in [(C.WM_MOUSEMOVE,0),(C.WM_LBUTTONDOWN,C.MK_LBUTTON),(C.WM_LBUTTONUP,0)]:
  G.SendMessageTimeout(win,m,v,q,C.SMTO_ABORTIFHUNG,1000);time.sleep(.15)
 time.sleep(.25)
def chars(s):
 for ch in s:G.PostMessage(w,C.WM_CHAR,ord(ch),1);time.sleep(.015)
 time.sleep(.25)
def shot(n,win=None):
 win=win or w; assert win in windows()
 dc=G.GetWindowDC(win);src=win32ui.CreateDCFromHandle(dc);mem=src.CreateCompatibleDC()
 x,y,r,b=G.GetWindowRect(win);wide,hei=r-x,b-y
 bm=win32ui.CreateBitmap();bm.CreateCompatibleBitmap(src,wide,hei);old=mem.SelectObject(bm)
 try:
  ctypes.windll.user32.PrintWindow(ctypes.c_void_p(int(win)),ctypes.c_void_p(mem.GetSafeHdc()),2)
  im=Image.frombuffer('RGB',(wide,hei),bm.GetBitmapBits(True),'raw','BGRX',0,1)
  a,b=G.ClientToScreen(win,(0,0));_,_,wc,hc=G.GetClientRect(win)
  im=im.crop((a-x,b-y,a-x+wc,b-y+hc));im.save(OUT/(n+'.png'));return im
 finally:mem.SelectObject(old);G.DeleteObject(bm.GetHandle());mem.DeleteDC();src.DeleteDC();G.ReleaseDC(win,dc)
with tempfile.TemporaryDirectory(prefix='dorelay-calendar-qa-audit-',ignore_cleanup_errors=True) as temp:
 db=Path(temp)/'test.sqlite3'; st=Path(temp)/'calendar-qa-state.json'
 env=dict(os.environ,DORELAY_DB=str(db),LOCALAPPDATA=temp,SLINT_SCALE_FACTOR='1',DORELAY_CALENDAR_QA='1',SLINT_BACKEND='winit-software')
 def state():return json.loads(st.read_text(encoding='utf-8'))
 h,pid=start(['--panel','--software'])
 try:
  w=until(lambda:next((win for win in windows() if P.GetWindowThreadProcessId(win)[1]==pid),None));until(state);time.sleep(.6)
  W,H=G.GetClientRect(w)[2:];print('size',W,H,flush=True)
  click(65,H-67);until(lambda:state()['settings_open']);time.sleep(.4);shot('settings')
  # Search for interface font to bring this row to a stable position. No OS input.
  def key(vk,hold=.09):
   sc=win32api.MapVirtualKey(vk,0);m=1|(sc<<16)
   G.PostMessage(w,C.WM_KEYDOWN,vk,m);time.sleep(hold);G.PostMessage(w,C.WM_KEYUP,vk,m|0xC0000000);time.sleep(.12)
  def readpref(table,keyname):
   with closing(sqlite3.connect(db.as_uri()+'?mode=ro',uri=True)) as con:
    r=con.execute('select value from '+table+' where key=?',(keyname,)).fetchone()
    return r[0] if r is not None else None
  def textpref(k):return readpref('app_text_preferences',k)
  def pref(k):return readpref('app_preferences',k)
  def check(k,v):
   until(lambda:pref(k)==v);print('PASS button -> stored',k,v,flush=True)
  def textfield(x,y,prop,wanted):
   click(x,y);time.sleep(.32)
   key(C.VK_END)
   old=state()[prop]
   for i in range(len(old)):key(C.VK_BACK)
   until(lambda:state()[prop]=='')
   for i,c in enumerate(wanted):
    key(ord(c.upper()));until(lambda:state()[prop]==wanted[:i+1])
  def find(word):
   textfield(306,81,'settings_query',word);time.sleep(.3)
  def open_font(mono):
   find('monospace' if mono else 'family')
   click(815,143);until(lambda:state()['picker_owner']==(5 if mono else 4))
  def choosefont(mono,name):
   open_font(mono)
   # large catalog opens centered with an optional search bar; both installed catalogs have >9 on QA Windows.
   textfield(390,200,'picker_query',name);until(lambda:state()['pick_matches']>=1)
   shot(('mono' if mono else 'ui')+'-filtered')
   click(397,241);shot('after-choice');until(lambda:state()['picker_owner']==0)
   time.sleep(.25);val=textpref('mono_font' if mono else 'ui_font')
   assert val and name in val.lower(),(mono,name,val);return val
  def pixels(a,b,region):
   d=ImageChops.difference(a.crop(region),b.crop(region)).convert('L')
   return sum(v for i,v in enumerate(d.histogram()) if i>=16)
  assert state()['lang_mode']==0 and state()['theme_mode']==0
  find('family');before=shot('01-before')
  val=choosefont(False,'georgia');assert state()['latin_face'].lower()==val.lower() and state()['cjk_face']!=val
  after=shot('02-georgia')
  # Compare the sample location, not the button containing the chosen family name.
  diff=pixels(before,after,(435,143,546,187));assert diff>=12,('Latin sample unchanged',diff)
  print('PASS native UI font selection + search + Chinese glyph fallback + rendered pixels',diff,flush=True)
  find('monospace');before=shot('03-before-mono');m=choosefont(True,'courier')
  assert state()['mono_face'].lower()==m.lower()
  after=shot('04-courier');diff=pixels(before,after,(435,143,549,189));assert diff>=12,('monospace sample unchanged',diff)
  print('PASS native monospace selection + rendered pixels',diff,flush=True)
  G.PostMessage(w,C.WM_CLOSE,0,0);assert win32event.WaitForSingleObject(h,8000)==0;h.Close()
  h,pid=start(['--panel','--software']);w=until(lambda:next((v for v in windows() if P.GetWindowThreadProcessId(v)[1]==pid),None))
  until(lambda:state()['ui_font']==val and state()['mono_font']==m and not state()['settings_open']);time.sleep(.28)
  assert textpref('ui_font')==val and textpref('mono_font')==m
  click(65,H-67);until(lambda:state()['settings_open'])
  print('PASS font choices loaded by second independently launched native process',flush=True)
  for term,k in [('family','ui_font'),('monospace','mono_font')]:
   find(term);click(924,143);until(lambda:textpref(k)=='')
  print('PASS reset both font preferences',flush=True)
  find('fps'); click(890,210);until(lambda:state()['picker_owner']==6);shot('05-fps')
  # integer picker card has no search; first row starts beneath its title
  click(395,311);until(lambda:state()['picker_owner']==0);check('animation_fps',30)
  find('animation speed');click(890,210);until(lambda:state()['picker_owner']==7)
  click(395,383);until(lambda:state()['picker_owner']==0);check('motion_speed_choice',3)
  print('PASS native small option lists',flush=True)

 finally:
  if P.GetExitCodeProcess(h)==259:
   if 'w' in globals():G.PostMessage(w,C.WM_CLOSE,0,0)
   if win32event.WaitForSingleObject(h,1800)!=0:win32api.TerminateProcess(h,1);win32event.WaitForSingleObject(h,700)
  h.Close();desk.CloseDesktop()
