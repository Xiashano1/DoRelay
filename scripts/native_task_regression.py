# SPDX-License-Identifier: GPL-3.0-only
"""Windows input regression for calendars and list workflows.
Usage: python scripts/native_task_regression.py PATH_TO_EXE OUTPUT_DIR [1 1.25 1.5]
Uses only a never-activated Win32 desktop and a newly generated SQLite DB each run.
No OS mouse input, screenshots of main desktop, or reads of the live task DB.
DQA_EXTRA_NAV=0 supports bisecting the old five-item sidebar (current default: six).
DQA_RENDERER=auto uses the normal native renderer selection; software is the repeatable baseline.
DQA_CASES=a,b selects a diagnostic subset. A failed assertion returns status 1.
The optional renderer scene hover check cross-validates private-desktop WM_MOUSEMOVE.
"""
from pathlib import Path
import sys,os,time,sqlite3,tempfile,datetime as dt,json,subprocess,uuid,ctypes,traceback,calendar
from contextlib import closing
import win32api, win32con as C, win32event, win32gui as G, win32process as P, win32service as S, pywintypes, win32ui
from PIL import Image
root=Path(__file__).resolve().parents[1]
if len(sys.argv)<3:sys.exit(__doc__)
exe=Path(sys.argv[1]).resolve(strict=True)
out=Path(sys.argv[2]);out.mkdir(parents=True,exist_ok=True)
ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
deskname='DoRelayRealCalendar'+uuid.uuid4().hex
desk=S.CreateDesktop(deskname,0,C.DESKTOP_CREATEWINDOW|C.DESKTOP_CREATEMENU|C.DESKTOP_READOBJECTS|C.DESKTOP_WRITEOBJECTS|C.DESKTOP_ENUMERATE,None)
import hashlib
(out/'examined-exe.sha256').write_text(hashlib.sha256(exe.read_bytes()).hexdigest()+'  '+exe.name+'\n',encoding='ascii')
report=[];handles=[];extra_nav=35 if os.environ.get('DQA_EXTRA_NAV','1')=='1' else 0
def case(label,func):
    try:
        val=func();report.append({'scale':scale,'case':label,'pass':True,'observed':val});print('PASS',scale,label,val,flush=True)
    except Exception as e:
        report.append({'scale':scale,'case':label,'pass':False,'error':str(e)});print('CHECK',scale,label,repr(e),flush=True)
    (out/'report.json').write_text(json.dumps(report,indent=2,ensure_ascii=False),encoding='utf8')
def need(value,desc):
    if not value:raise AssertionError(desc)
def windows():
    try: return [w for w in desk.EnumDesktopWindows() if G.IsWindowVisible(w) and G.GetClassName(w)=='Window Class' and P.GetWindowThreadProcessId(w)[1]==pid]
    except pywintypes.error as e:
        if not e.winerror:return []
        raise
def start():
    global h,pid,w
    si=P.STARTUPINFO();si.lpDesktop=deskname
    h,ht,pid,_=P.CreateProcess(str(exe), subprocess.list2cmdline([str(exe),'--panel'] + ([] if os.environ.get('DQA_RENDERER')=='auto' else ['--software'])),None,None,False,0,env,str(root),si);ht.Close();handles.append(h)
    for i in range(150):
        if windows() and sf.exists():break
        time.sleep(.07)
    w=next(iter(windows()));G.SetWindowPos(w,None,0,0,0,0,C.SWP_NOACTIVATE|C.SWP_NOZORDER|C.SWP_NOSIZE);time.sleep(.30)
def close():
    if w in windows():G.PostMessage(w,C.WM_CLOSE,0,0)
    need(win32event.WaitForSingleObject(h,5000)==0,'private panel close')
def state():
    for i in range(8):
        try: return json.loads(sf.read_text(encoding='utf-8-sig'))
        except (PermissionError,FileNotFoundError,json.JSONDecodeError):time.sleep(.05)
    raise Exception('state unavailable')
def query(sql,*args):
    with closing(sqlite3.connect(db.as_uri()+'?mode=ro',uri=True)) as con:return con.execute(sql,args).fetchall()
def readpref(key):
    return query('select value from app_preferences where key=?',key)
def point(x,y):
    need(w in windows(),'refuse non-QA hwnd')
    return round(x*scale),round(y*scale)
def ev(x,y,do=True,delta=None):
    a,b=point(x,y);pt=win32api.MAKELONG(a,b)
    G.PostMessage(w,C.WM_MOUSEMOVE,0,pt);time.sleep(.035)
    if delta is not None:
        xx,yy=G.ClientToScreen(w,(a,b));G.PostMessage(w,C.WM_MOUSEWHEEL,(delta&65535)<<16,win32api.MAKELONG(xx&65535,yy&65535))
    elif do:
        G.PostMessage(w,C.WM_LBUTTONDOWN,C.MK_LBUTTON,pt);time.sleep(.035);G.PostMessage(w,C.WM_LBUTTONUP,0,pt)
    time.sleep(.60)
def capture(name):
    assert w in windows()
    src=G.GetWindowDC(w);wdc=win32ui.CreateDCFromHandle(src);mem=wdc.CreateCompatibleDC()
    try:
        l,t,r,b=G.GetWindowRect(w);bmp=win32ui.CreateBitmap();bmp.CreateCompatibleBitmap(wdc,r-l,b-t);old=mem.SelectObject(bmp)
        try:
            need(ctypes.windll.user32.PrintWindow(ctypes.c_void_p(int(w)),ctypes.c_void_p(mem.GetSafeHdc()),2),'PrintWindow')
            im=Image.frombuffer('RGB',(r-l,b-t),bmp.GetBitmapBits(True),'raw','BGRX',0,1)
            x,y=G.ClientToScreen(w,(0,0));_,_,ww,hh=G.GetClientRect(w);im=im.crop((x-l,y-t,x-l+ww,y-t+hh)).resize((round(ww/scale),round(hh/scale)))
            im.save(out/f'{int(scale*100)}-{name}.png');return im
        finally: mem.SelectObject(old);G.DeleteObject(bmp.GetHandle())
    finally:mem.DeleteDC();wdc.DeleteDC();G.ReleaseDC(w,src)
def nav(n):
    ev(27,62+35*n)
    for _ in range(22):
        s=state()
        if s['view_kind']==n and not s['settings_open']:break
        time.sleep(.12)
    need(s['view_kind']==n and not s['settings_open'],('nav',n,s['view_kind'],s['settings_open']))
    return s
def leftcontrol(name,lo=400,hi=616):
    im=capture(name);hi=min(hi,im.height-72)
    ys=[]
    for y in range(lo,hi):
        n=sum(1 for x in range(82,130) if min(im.getpixel((x,y)))>113 and sum(im.getpixel((x,y)))-sum(im.getpixel((4,y)))>70 and max(im.getpixel((x,y)))-min(im.getpixel((x,y)))<75)
        if n>=2:ys.append(y)
    bands=[]
    for y in ys:
        if not bands or y>bands[-1][-1]+2:bands.append([y])
        else:bands[-1].append(y)
    need(bool(bands),('no button found',name))
    chosen=max(bands,key=lambda a:len(a))
    return (chosen[0]+chosen[-1])/2
def typeword(word):
    need(w in windows(),'foreign HWND')
    for c in word:
        vk=ord(c.upper());sc=win32api.MapVirtualKey(vk,0); lp=1|(sc<<16)
        G.PostMessage(w,C.WM_KEYDOWN,vk,lp);time.sleep(.085);G.PostMessage(w,C.WM_KEYUP,vk,lp|(3<<30));time.sleep(.12)
    time.sleep(.13)
def awaitcase(pred,desc):
    for _ in range(45):
        if pred():return
        time.sleep(.1)
    need(False,(desc,oldfmt(state())))
def endfield():
    vk=C.VK_END;lp=1|(win32api.MapVirtualKey(vk,0)<<16)
    G.PostMessage(w,C.WM_KEYDOWN,vk,lp);G.PostMessage(w,C.WM_KEYUP,vk,lp|(3<<30));time.sleep(.08)
def oldfmt(s):
    return {k:s[k] for k in ('view_kind','selected','month_center','month_offset','scroll_offset','year_hovered','heading','task_count','active_list_id','list_total')}
def smoke():
    return [nav(i)['view_kind'] for i in (0,1,2,3,4,0)]
def sidebar():
    nav(0);ev(28,27);need(readpref('sidebar_collapsed')==[(1,)],'collapse not persisted')
    close();start();ev(28,27);need(readpref('sidebar_collapsed')==[(0,)],'reopen lost collapse or expand failed');return '1 -> relaunch -> 0'
def today_toggle():
    nav(0);capture('today');before=query('select sum(done),sum(rev) from tasks');ev(227,199);after=query('select sum(done),sum(rev) from tasks')
    need(after[0][0]==before[0][0]+1,('toggle',before,after))
    ev(931,43);undo=query('select sum(done),sum(rev) from tasks');need(undo[0][0]==before[0][0],('undo',before,after,undo));return [before,after,undo]
def todaywheel():
    nav(0);ev(820,340,delta=1200)
    ev(227,199);before=query("select id from tasks where day=? and done=1",str(today));need(len(before)==1,('top task',before))
    ev(931,43);ev(820,400,delta=-1680);capture('today-scrolled')
    ev(227,199);after=query("select id from tasks where day=? and done=1",str(today))
    need(len(after)==1 and before!=after,('wheel then pointer must hit a different persisted task',before,after))
    ev(931,43);need(not query("select id from tasks where day=? and done=1",str(today)),'undo scrolled click')
    return [before,after]
def yearhover():
    ppm=out/f'{int(scale*100)}-year-hover.ppm'
    if not ppm.is_absolute():ppm=ppm.resolve()
    si=P.STARTUPINFO();si.lpDesktop=deskname
    ph,pt,_,_=P.CreateProcess(str(exe),subprocess.list2cmdline([str(exe),'--preview',str(ppm),'--preview-live','--software','--preview-year','--preview-year-hover','--preview-dark']),None,None,False,0,env,str(root),si);pt.Close();handles.append(ph)
    need(win32event.WaitForSingleObject(ph,30000)==0 and P.GetExitCodeProcess(ph)==0 and ppm.exists(),'real Slint hover + exact click probe failed')
    with Image.open(ppm) as pic:pic.save(ppm.with_suffix('.png'))
    ppm.unlink();return 'native Slint bounds: highlighted pixels; hover did not change selection; click commits exact date'
def week():
    s=nav(1);col=3;want=s['week_cells'][col]['iso'];ev(212+106.5*(col+.5),122);s=state();need((s['view_kind'],s['selected'])==(1,want),('week header',oldfmt(s),want))
    before=s['scroll_offset'];ev(602,401,delta=-360);after=state()['scroll_offset'];need(after!=before,('week wheel',before,after));return [want,before,after]
def weekrow():
    nav(0);s=nav(1);x=260;y=201;capture('week');ev(x,y);s=state();need(s['view_kind']==1,('week title jumps to another page',s['view_kind'],s['selected']));# Edit in place and verify a row revision + title change, then cancel a second edit.
    awaitcase(lambda:bool(state().get('editing_task')),'week editor visible');capture('week-inline-edit');ev(340,118);endfield();typeword('new');ev(940,118);awaitcase(lambda:not state().get('editing_task'),'week save closed editor')
    rows=query("select title,rev from tasks where lower(title) like '%new'")
    need(len(rows)==1 and state()['view_kind']==1,('inline save',rows,oldfmt(state())))
    ev(x,y);awaitcase(lambda:bool(state().get('editing_task')),'week reopen editor');ev(869,118);awaitcase(lambda:not state().get('editing_task'),'week canceled editor');
    need(state()['view_kind']==1 and query("select title,rev from tasks where lower(title) like '%new'")==rows,'inline cancel changed task')
    return rows
def month():
    nav(0);s=nav(2);capture('month');m=dt.date.fromisoformat(s['month_center']);rr,cc=divmod(m.weekday()+18,7)
    ev(212+106.5*(cc+.5),167+81.5*(rr+.5));s=state();need((s['view_kind'],s['selected'])==(2,m.replace(day=19).isoformat()),('month day click',oldfmt(s)))
    inactive=[x for x in s['month_days'] if not x['active']];need(all(not x['iso'] and not x['day'] and not x['summary'] and not x['count'] for x in inactive),'spill date visible')
    # Click the first leading/trailing empty cell.
    idx=0 if m.weekday() else calendar.monthrange(m.year,m.month)[1];r,c=divmod(idx,7);ev(212+106.5*(c+.5),167+81.5*(r+.5));need(state()['selected']==s['selected'],'blank day changed selection')
    return [s['selected'],len(inactive)]
def monthwheel():
    s=nav(2);initial=s['month_center'];offset=s['month_offset']
    for i in range(21):
        ev(630,380,delta=-360)
        if state()['month_center']!=initial:break
    end=state();need(end['month_center']>initial,('did not recenter next',oldfmt(end),initial))
    for i in range(45):
        ev(630,380,delta=360)
        if state()['month_center']<initial:break
    rev=state();need(rev['month_center']<initial,('did not recenter previous',oldfmt(rev),initial));return [initial,end['month_center'],rev['month_center']]
def year():
    nav(0);s=nav(3);capture('year');y0=int(s['year_months'][0]['iso'][:4]);ev(330,46);awaitcase(lambda:state()['year_months'][0]['iso'].startswith(str(y0-1)),'prev-year');ev(371,46);awaitcase(lambda:state()['year_months'][0]['iso'].startswith(str(y0)),'next-year')
    d=dt.date(y0,1,15);rr,cc=divmod(d.replace(day=1).weekday()+14,7);x=220+33.3*(cc+.5);y=165+21.6*(rr+.5);ev(x,y,False);time.sleep(.6);hov=state()['year_hovered'];ev(x,y);awaitcase(lambda:state()['view_kind']==3 and state()['selected']==d.isoformat(),'exact year click');s=state();need(hov in ('',d.isoformat()),('year hover',hov,d));ev(370,46);ev(932,46);awaitcase(lambda:state()['year_months'][0]['iso'].startswith(str(today.year)),'this year');return [hov or 'no WM_MOUSEMOVE hover reported on inactive desktop; live Slint hover probe required',s['selected'],y0]
def yearside():
    nav(3);b=state()['selected'];ev(49,333+extra_nav);awaitcase(lambda:state()['selected']!=b,'year sidebar applied exact date');s=state();need(s['view_kind']==3,('sidebar date navigated to view',s['view_kind'],s['selected']));return oldfmt(s)
def yearwheel():
    from PIL import ImageChops
    nav(0);s=nav(3);ev(660,460,False);before=capture('year-wheel-before')
    ev(660,460,delta=-360);time.sleep(.25);after=capture('year-wheel-down')
    def changed(a,b):
        v=ImageChops.difference(a,b).crop((215,110,950,638)).convert('L').histogram()
        return sum(v[20:])
    need(changed(before,after)>3000,('year visible content did not scroll down',changed(before,after)))
    y1=state()['scroll_offset'];ev(660,460,delta=360);time.sleep(.25);up=capture('year-wheel-up');y2=state()['scroll_offset']
    need(changed(after,up)>3000,('year visible content did not scroll back',changed(after,up)))
    return [y1,y2,changed(before,after),changed(after,up)]
def lists():
    nav(4);capture('lists');ev(169,251+extra_nav);capture('list-add-form');ev(70,282+extra_nav);typeword('qatest');ev(168,282+extra_nav)
    rows=query('select id,name from task_lists where lower(name)=?', 'qatest');need(bool(rows),('new-list input/save',query('select id,name from task_lists')))
    lid=rows[0][0];need(state()['active_list_id']==str(lid),('new list not selected',lid,oldfmt(state())))
    ev(350,91);typeword('draft');ev(230,91);rows=query('select id,title from tasks where list_id=?',lid);need(len(rows)==1 and rows[0][1].lower()=='draft',('new-task',rows));tid=rows[0][0]
    ev(356,168);capture('list-editor');ev(900,340);typeword('notes');ev(940,491);row=query('select title,notes from tasks where id=?',tid);need(row[0][1].lower()=='notes',('note edit/save',row))
    ev(227,168);need(query('select done from tasks where id=?',tid)==[(1,)],'list task completion');ev(227,168);need(query('select done from tasks where id=?',tid)==[(0,)],'list task reopen')
    close();start();nav(4);ev(80,322+extra_nav);need(state()['active_list_id']==str(lid),'saved list inaccessible after restart')
    ev(355,168);ev(835,82);endfield();typeword('edited');ev(940,491)
    need(query('select title,notes from tasks where id=?',tid)==[('draftedited','notes')],('edit after restart',query('select title,notes from tasks where id=?',tid)))
    ev(355,168);ev(773,491);need(len(query('select id from tasks where id=?',tid))==1,'first delete bypassed confirmation');ev(773,491);need(not query('select id from tasks where id=?',tid),'confirm task deletion')
    # Deleting a nonempty list should keep the user's task in Inbox.
    ev(350,91);typeword('keep');ev(230,91);kept=query("select id from tasks where list_id=? and title='keep'",lid)
    need(len(kept)==1,('survivor fixture',kept))
    ev(140,250+extra_nav); manage_y=leftcontrol('list-manage');ev(43,manage_y);capture('list-rename');ev(65,manage_y-35);endfield();typeword('updated');ev(166,manage_y-35)
    need(query('select name from task_lists where id=?',lid)==[('qatestupdated',)],('rename result',query('select name from task_lists where id=?',lid)))
    ev(106,manage_y);need(bool(query('select id from task_lists where id=?',lid)),'first list delete bypassed confirm');confirm_y=leftcontrol('list-delete-confirm');ev(106,confirm_y)
    awaitcase(lambda:not query('select id from task_lists where id=?',lid),'confirm list deletion')
    need(query('select coalesce(list_id,1), title from tasks where id=?',kept[0][0])==[(1,'keep')],'deleting list discarded or mistargeted remaining task');need(abs(manage_y-confirm_y)<=2,('Delete confirmation button jumps',manage_y,confirm_y));return [lid,tid,row,manage_y,confirm_y,'renamed; task/list delete confirmed']
def narrowdetails():
    assert w in windows()
    _,_,ww,hh=G.GetClientRect(w);l,t,r,bb=G.GetWindowRect(w);dw,dh=r-l-ww,bb-t-hh
    G.SetWindowPos(w,None,0,0,round(790*scale)+dw,round(650*scale)+dh,C.SWP_NOACTIVATE|C.SWP_NOZORDER)
    try:
        time.sleep(.5);nav(0);nav(4);ev(55,285+extra_nav)
        capture('narrow-inbox');ev(350,168);capture('narrow-detail')
        original=query("select count(*) from tasks where done<>0")[0][0]
        ev(229,168);need(query("select count(*) from tasks where done<>0")[0][0]==original,'covered task checkbox was activated below inspector')
        ev(352,81);endfield();typeword('narrow');ev(730,474)
        awaitcase(lambda:bool(query("select id from tasks where title like '%narrow'")),'narrow overlay edit saved')
        ev(350,168);ev(750,42);ev(228,168)
        awaitcase(lambda:query("select count(*) from tasks where done<>0")[0][0]==original+1,'overlay close returns pointer control to task list')
        return [G.GetClientRect(w)[2:], 'behind-overlay toggle blocked; edited title saved; close restored row click']
    finally:G.SetWindowPos(w,None,0,0,ww+dw,hh+dh,C.SWP_NOACTIVATE|C.SWP_NOZORDER);time.sleep(.22)
def run():
    global db,env,sf,today
    with tempfile.TemporaryDirectory(prefix='dorelay-calendar-qa-independent-',ignore_cleanup_errors=True) as tmp:
        db=Path(tmp)/'fixture.sqlite3';sf=Path(tmp)/'calendar-qa-state.json';env=dict(os.environ, DORELAY_DB=str(db),LOCALAPPDATA=tmp,APPDATA=tmp,SLINT_SCALE_FACTOR=str(scale),DORELAY_CALENDAR_QA='1')
        start();close()
        today=dt.date.today();mon=today-dt.timedelta(days=today.weekday())
        with closing(sqlite3.connect(db)) as con:
            con.executemany('insert into tasks(title,day) values(?,?)',[(f'Fixture {i}-{j}',str(mon+dt.timedelta(days=i))) for i in range(7) for j in range(17 if i==today.weekday() else 2)])
            for k,v in [('lang_mode',3),('animation_speed',0),('show_completed',1)]:con.execute('insert or replace into app_preferences(key,value) values(?,?)',(k,v))
            con.commit()
        start();print('Geometry',scale,G.GetClientRect(w),flush=True)
        for key,fn in [('real_navigation',smoke),('collapse_persistence',sidebar),('today_check_undo',today_toggle),('today_wheel',todaywheel),('week_header_wheel',week),('week_task_stays_in_week',weekrow),('month_active_blank',month),('month_wheel_recenter',monthwheel),('year_hover_click_arrows',year),('year_scene_hover',yearhover),('year_sidebar_stays',yearside),('year_wheel',yearwheel),('lists_crud',lists),('narrow_details',narrowdetails)]:
            if not os.environ.get('DQA_CASES') or key in os.environ['DQA_CASES'].split(','):case(key,fn)
        capture('last');close()
try:
    for s in (sys.argv[3:] or ['1','1.25','1.5']):
        scale=float(s);run()
finally:
    for h in handles:
        if P.GetExitCodeProcess(h)==259:win32api.TerminateProcess(h,1);win32event.WaitForSingleObject(h,2500)
        h.Close()
    desk.CloseDesktop()
if any(not r['pass'] for r in report):sys.exit(1)
