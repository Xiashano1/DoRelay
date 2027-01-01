// SPDX-License-Identifier: GPL-3.0-only
//! Small Win32 message pump: no Slint window, renderer or font cache in the idle host.
use crate::{DayWindow, Design, ReminderWindow};
use anyhow::{ensure, Context, Result};
use chrono::Local;
use dorelay_core::{db_path, Store};
use slint::ComponentHandle;
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr::{null, null_mut},
    rc::Rc,
    thread,
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HANDLE},
    System::Threading::{
        CreateEventW, CreateMutexW, GetCurrentThreadId, OpenEventW, ResetEvent, SetEvent,
        WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE,
    },
    UI::{
        Input::KeyboardAndMouse::{
            RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_SPACE,
        },
        WindowsAndMessaging::*,
    },
};
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn event(path: &Path, key: &str) -> Result<Handle> {
    let n = dorelay_core::signal::name(path, key);
    let e = unsafe { CreateEventW(null(), 0, 0, n.as_ptr()) };
    ensure!(!e.is_null(), "无法创建桌面事件");
    Ok(Handle(e))
}
pub fn signal(path: &Path, key: &str) {
    let _ = signal_existing(path,key);
}
fn signal_existing(path:&Path,key:&str)->Result<bool>{
    let n=dorelay_core::signal::name(path,key);
    unsafe{
        let h=OpenEventW(EVENT_MODIFY_STATE,0,n.as_ptr());
        if h.is_null(){
            if GetLastError()==ERROR_FILE_NOT_FOUND{return Ok(false);}
            return Err(std::io::Error::last_os_error()).context("Open DoRelay event");
        }
        let h=Handle(h);
        ensure!(SetEvent(h.0)!=0,"Could not signal DoRelay");
        Ok(true)
    }
}
pub fn request_quit(path:&Path)->Result<bool>{signal_existing(path,"quit")}
fn single(path: &Path, show_existing:bool) -> Result<Option<Handle>> {
    let n = dorelay_core::signal::name(path, "instance");
    unsafe {
        let m = CreateMutexW(null(), 0, n.as_ptr());
        ensure!(!m.is_null(), "无法创建本机实例锁");
        let m = Handle(m);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if show_existing {let e = event(path, "show")?; SetEvent(e.0);}
            return Ok(None);
        }
        Ok(Some(m))
    }
}
// Both native windows and the tray use the same original mark as the EXE.
fn brand_rgba() -> Vec<u8> {
    include_bytes!("../assets/dorelay-64.rgba").to_vec()
}
pub fn set_window_brand(window: &slint::Window) {
    use slint::winit_030::{
        winit::{platform::windows::WindowExtWindows, window::Icon as WindowIcon},
        WinitWindowAccessor,
    };
    window.with_winit_window(|w| {
        if let Ok(icon) = WindowIcon::from_rgba(brand_rgba(), 64, 64) {
            w.set_window_icon(Some(icon.clone()));
            w.set_taskbar_icon(Some(icon));
        }
    });
}
struct TrayState{
    _icon:TrayIcon,
    open:MenuItem,
    quit:MenuItem,
}
fn open_label(lang:i64)->&'static str {crate::ui_locale::label(lang,"显示 / 隐藏","顯示 / 隱藏","Show / Hide")}
fn quit_label(lang:i64)->&'static str {crate::ui_locale::label(lang,"退出 DoRelay","結束 DoRelay","Quit DoRelay")}
fn set_tray_labels(open:&MenuItem,quit:&MenuItem,lang:i64){
    open.set_text(open_label(lang));
    quit.set_text(quit_label(lang));
}
impl TrayState{
    fn set_language(&self,lang:i64){set_tray_labels(&self.open,&self.quit,lang);}
}
pub fn tray_menu_self_check()->Result<()>{
    use tray_icon::menu::ContextMenu;
    // Use the exact subclass + WM_COMMAND delivery of a real tray menu, but
    // on our own hidden window. This test does not need Explorer or real input.
    let menu=Menu::new();
    let open=MenuItem::with_id("dorelay.toggle",open_label(0),true,None);
    let quit=MenuItem::with_id("dorelay.quit",quit_label(0),true,None);
    menu.append(&open)?;menu.append(&quit)?;
    let a=open.id().clone();let b=quit.id().clone();
    let class:Vec<u16>="STATIC".encode_utf16().chain(Some(0)).collect();
    unsafe {
        let w=CreateWindowExW(0,class.as_ptr(),null(),0,0,0,0,0,null_mut(),null_mut(),null_mut(),null());
        ensure!(!w.is_null(),"Cannot create private tray test window");
        menu.attach_menu_subclass_for_hwnd(w as isize);
        let test=(||->Result<()>{
            for lang in [1,2,0,2,1,0]{
                set_tray_labels(&open,&quit,lang);
                ensure!(open.id()==&a&&quit.id()==&b,"Tray command IDs changed");
                ensure!(open.text()==open_label(lang)&&quit.text()==quit_label(lang),"Tray labels not updated");
                for (pos,expected) in [(0,&a),(1,&b)] {
                    let id=GetMenuItemID(menu.hpopupmenu() as HMENU,pos);
                    ensure!(id!=u32::MAX,"Missing native tray item");
                    SendMessageW(w,WM_COMMAND,id as usize,0);
                    ensure!(MenuEvent::receiver().try_recv()?.id==*expected,"Native tray command not dispatched");
                }
            }
            Ok(())
        })();
        menu.detach_menu_subclass_from_hwnd(w as isize);
        DestroyWindow(w);
        test
    }
}
fn tray(tid: u32, lang:i64) -> Result<TrayState> {
    let menu = Menu::new();
    let open = MenuItem::with_id("dorelay.toggle",open_label(lang),true,None);
    let quit = MenuItem::with_id("dorelay.quit",quit_label(lang),true,None);
    menu.append(&open)?;
    menu.append(&quit)?;
    let a = open.id().clone();
    let b = quit.id().clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| unsafe {
        if e.id == a {
            PostThreadMessageW(tid, TOGGLE, 0, 0);
        } else if e.id == b {
            PostThreadMessageW(tid, QUIT, 0, 0);
        }
    }));
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if matches!(
            e,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            unsafe {
                PostThreadMessageW(tid, TOGGLE, 0, 0);
            }
        }
    }));
    let icon=TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("DoRelay | Ctrl+Alt+Space")
        .with_icon(Icon::from_rgba(brand_rgba(), 64, 64)?)
        .build()?;
    Ok(TrayState{_icon:icon,open,quit})
}
const CHANGE: u32 = WM_APP + 101;
const SHOW: u32 = WM_APP + 102;
const QUIT: u32 = WM_APP + 103;
const TOGGLE: u32 = WM_APP + 104;
fn alive(c: &mut Option<Child>) -> bool {
    if let Some(x) = c.as_mut() {
        if matches!(x.try_wait(), Ok(None)) {
            return true;
        }
    }
    *c = None;
    false
}
fn spawn(exe: &Path, args: &[&str]) -> Result<Child> {
    Ok(Command::new(exe)
        .args(args)
        .spawn()
        .context("无法启动原生窗口")?)
}
pub fn host(path: &Path, hidden: bool) -> Result<()> {
    crate::edge::dpi_aware();
    let Some(_single) = single(path,!hidden)? else {
        return Ok(());
    };
    let db = Store::open(path)?;
    let exe = std::env::current_exe()?;
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
    }
    let tid = unsafe { GetCurrentThreadId() };
    let mut tray_prefs=db.preferences()?;
    let mut tray_language=crate::settings_host::resolve(tray_prefs).language;
    let _tray = tray(tid,tray_language)
        .map_err(|e| eprintln!("System tray unavailable: {e}"))
        .ok();
    let hot = unsafe {
        RegisterHotKey(
            null_mut(),
            0x4411,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE as u32,
        )
    } != 0;
    let events: Vec<_> = [
        "changed",
        "show",
        "quit",
        "panel-close",
        "panel-refresh",
        "panel-show",
        "rem-close",
    ]
    .iter()
    .map(|k| event(path, k))
    .collect::<Result<_>>()?;
    // Objects are kept alive by host until its event loop ends.
    let ipc = [
        events[0].0 as usize,
        events[1].0 as usize,
        events[2].0 as usize,
    ];
    thread::spawn(move || {
        let h = [ipc[0] as HANDLE, ipc[1] as HANDLE, ipc[2] as HANDLE];
        loop {
            let n = unsafe { WaitForMultipleObjects(3, h.as_ptr(), 0, INFINITE) };
            if n >= 3 {
                break;
            }
            unsafe {
                PostThreadMessageW(tid, [CHANGE, SHOW, QUIT][n as usize], 0, 0);
            }
            if n == 2 {
                break;
            }
        }
    });
    let mut panel: Option<Child> = None;
    let mut popup: Option<Child> = None;
    let mut showing: Option<(i64, i64)> = None;
    let mut tick: usize = 0;
    let mut drawer: Option<crate::edge::Drawer> = None;
    let mut update_scheduler=crate::updates::Scheduler::new(path,&db)?;
    let open_panel = || -> Result<Child> {
        unsafe {
            ResetEvent(events[3].0);
        }
        if hot {
            spawn(&exe, &["--panel"])
        } else {
            spawn(&exe, &["--panel", "--hotkey-busy"])
        }
    };
    if !hidden {
        panel = Some(open_panel()?)
    }
    unsafe {
        PostThreadMessageW(tid, CHANGE, 0, 0);
    }
    loop {
        let ret = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        let m = msg.message;
        if let Some(d)=drawer.as_mut(){if d.owns(&msg){if let Err(e)=d.message(&msg,&db){eprintln!("Today drawer: {e}");}continue;}}
        if m == QUIT {
            break;
        }
        if m == WM_HOTKEY || m == TOGGLE {
            if alive(&mut panel) {
                unsafe {
                    SetEvent(events[3].0);
                }
            } else {
                panel = Some(open_panel()?)
            }
        } else if m == SHOW {
            if alive(&mut panel) {
                unsafe {
                    SetEvent(events[5].0);
                }
            } else {
                panel = Some(open_panel()?)
            }
        } else if m == CHANGE || (m == WM_TIMER && msg.hwnd.is_null() && msg.wParam==tick) {
            if m == CHANGE {
                let prefs=db.preferences()?;
                if !prefs.edge_enabled {drawer=None;} else if let Some(d)=drawer.as_mut(){
                    if let Err(e)=d.refresh(&db,prefs){eprintln!("Today drawer: {e}");}
                }else{match crate::edge::Drawer::new(&db,path,prefs){Ok(d)=>drawer=Some(d),Err(e)=>eprintln!("Today drawer: {e}")}}
                tray_prefs=prefs;
            }
            // Use the existing wake to pick up an OS language change in follow-system mode.
            let next=crate::settings_host::resolve(tray_prefs).language;
            if tray_language!=next {
                tray_language=next;
                if let Some(tray)=_tray.as_ref(){tray.set_language(next);}
                if m!=CHANGE && alive(&mut panel){unsafe {SetEvent(events[4].0);}}
            }
            if m == CHANGE && alive(&mut panel) {
                unsafe {
                    SetEvent(events[4].0);
                }
            }
            if let Some(d)=drawer.as_mut(){if let Err(e)=d.rollover(&db){eprintln!("Today drawer: {e}");}}
            let now = Local::now().timestamp();
            // The existing reminder timer and preference-change event also
            // drive the daily update scheduler; no additional idle timer.
            match update_scheduler.tick(&db,now,move||unsafe{
                PostThreadMessageW(tid,CHANGE,0,0);
            }){
                Ok(true) if alive(&mut panel)=>unsafe{SetEvent(events[4].0);},
                Ok(_)=>{},
                Err(e)=>eprintln!("Update scheduler: {e}"),
            }
            let due = db.earliest_due(now)?;
            let next_id = due.as_ref().map(|t| (t.id, t.revision));
            let open = alive(&mut popup);
            if !open {
                showing = None
            }
            let mut wait_ms = 60000;
            if open && next_id != showing {
                unsafe {
                    SetEvent(events[6].0);
                }
                wait_ms = 200
            } else if !open {
                if let Some(t) = due {
                    unsafe {
                        ResetEvent(events[6].0);
                    }
                    popup = Some(spawn(
                        &exe,
                        &["--reminder", &t.id.to_string(), &t.revision.to_string()],
                    )?);
                    showing = next_id;
                } else if let Some(ts) = db.next_due()? {
                    wait_ms = ((ts - now) * 1000).clamp(100, 60000) as u32
                }
            }
            if tick != 0 {
                unsafe {
                    KillTimer(null_mut(), tick);
                }
            }
            tick = unsafe { SetTimer(null_mut(), 0, wait_ms, None) };
        } else {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    unsafe {
        if tick != 0 {
            KillTimer(null_mut(), tick);
        }
        if hot {
            UnregisterHotKey(null_mut(), 0x4411);
        }
        SetEvent(events[3].0);
        SetEvent(events[6].0);
    }
    drop(drawer);
    // Let the on-demand UI receive its normal close event before the scheduler
    // exits. No forced termination or task-data write is needed.
    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(2);
    while std::time::Instant::now()<deadline {
        let panel_alive=alive(&mut panel);
        let popup_alive=alive(&mut popup);
        if !panel_alive&&!popup_alive{break;}
        thread::sleep(std::time::Duration::from_millis(30));
    }
    Ok(())
}
/// An active UI owns the renderer. Once it exits, the OS releases all native UI caches.
pub fn panel_events(u: &DayWindow, path: &Path) -> Result<()> {
    let d = event(path, "panel-close")?;
    let f = event(path, "panel-refresh")?;
    let s = event(path, "panel-show")?;
    let raw = [d.0 as usize, f.0 as usize, s.0 as usize];
    std::mem::forget((d, f, s));
    let weak = u.as_weak();
    thread::spawn(move || {
        let handles = raw.map(|n| n as HANDLE);
        loop {
            let n = unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, INFINITE) };
            if n >= 3 {
                break;
            }
            if weak
                .upgrade_in_event_loop(move |u| match n {
                    0 => {
                        u.invoke_hide_panel();
                    }
                    1 => {
                        u.invoke_refresh();
                    }
                    _ => {
                        let _ = u.show();
                    }
                })
                .is_err()
                || n == 0
            {
                break;
            }
        }
        for h in handles {
            unsafe {
                CloseHandle(h);
            }
        }
    });
    Ok(())
}
pub fn reminder(id: i64, rev: i64) -> Result<()> {
    let path = db_path();
    let db = Rc::new(Store::open(&path)?);
    let t = db.one(id)?;
    if t.done || t.revision != rev {
        return Ok(());
    }
    let initial=crate::settings_host::resolve(db.preferences()?);
    if std::env::var_os("SLINT_BACKEND").is_none() {std::env::set_var("SLINT_BACKEND",if initial.renderer_mode==1{"winit-software"}else{"winit"});}
    let w = ReminderWindow::new().context(crate::settings_host::RendererStart)?;
    crate::settings_host::hook_window(&w);
    crate::settings_host::apply_timing(w.window(),&initial);
    w.global::<Design>().set_font_factor(initial.base_font_size as f32/14.);
    let (latin,cjk)=crate::settings_host::fonts(&db.ui_font()?,initial.language);
    w.global::<Design>().set_latin_font(latin.into());
    w.global::<Design>().set_cjk_font(cjk.into());
    let prefs = initial;
    let english=prefs.language==1;
    w.global::<Design>().set_traditional(prefs.language==2);
    w.global::<Design>().set_english(english);
    w.global::<Design>().set_dark(prefs.dark);
    w.global::<Design>()
        .set_animation_speed(prefs.animation_speed as i32);
    let c = crate::theme::colors(prefs.accent_rgb, prefs.dark);
    w.global::<Design>().set_accent(c.accent);
    w.global::<Design>().set_button_fill(c.accent);
    w.global::<Design>().set_accent_ink(c.ink);
    w.global::<Design>().set_accent_soft(c.soft);
    w.global::<Design>().set_active_border(c.border);
    w.set_snooze_label(crate::ui_locale::snooze(prefs.language,prefs.snooze_minutes).into());
    w.set_title_text(t.title.clone().into());
    w.set_when_text(
        format!("{}  {}  {}",crate::ui_locale::label(prefs.language,"计划时间","預定時間","Scheduled"),t.date,t.time.clone().unwrap_or_default()).into(),
    );
    let action = |kind: u8| {
        let db = db.clone();
        let path: PathBuf = path.clone();
        move || {
            let res = match kind {
                0 => db.complete(id, rev, true).map(|_| ()),
                1 => db.snooze(id, rev, prefs.snooze_minutes).map(|_| ()),
                _ => db.acknowledge(id, rev),
            };
            if let Err(e) = res {
                eprintln!("{e}")
            }
            dorelay_core::signal::changed(&path);
            let _ = slint::quit_event_loop();
        }
    };
    w.on_done(action(0));
    w.on_snooze(action(1));
    w.on_dismiss(action(2));
    let ack = action(2);
    w.window().on_close_requested(move || {
        ack();
        slint::CloseRequestResponse::HideWindow
    });
    let close = event(&path, "rem-close")?;
    let raw = close.0 as usize;
    std::mem::forget(close);
    let weak = w.as_weak();
    thread::spawn(move || {
        let h = raw as HANDLE;
        unsafe {
            WaitForMultipleObjects(1, &h, 0, INFINITE);
            CloseHandle(h);
        }
        let _ = weak.upgrade_in_event_loop(|_| {
            let _ = slint::quit_event_loop();
        });
    });
    w.show().context(crate::settings_host::RendererStart)?;
    crate::settings_host::apply_timing(w.window(),&initial);
    set_window_brand(w.window());
    let weak_icon=w.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(80),move || {if let Some(w)=weak_icon.upgrade(){set_window_brand(w.window());}});
    slint::run_event_loop_until_quit()?;
    Ok(())
}

/// The OS owns caption buttons, hit testing, drag, snap and native resize.
/// Windows 11 can tint the actual non-client caption without custom controls;
/// unsupported DWM attributes simply keep the normal system title bar.
pub fn caption(u: &DayWindow, dark: bool, tint: slint::Color) {
    use slint::winit_030::{
        winit::raw_window_handle::{HasWindowHandle, RawWindowHandle},
        WinitWindowAccessor,
    };
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    u.window().with_winit_window(|w| {
        let Ok(handle) = w.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return;
        };
        let hwnd = raw.hwnd.get() as windows_sys::Win32::Foundation::HWND;
        let darkval = dark as i32;
        let rgb = tint.red() as u32 | ((tint.green() as u32) << 8) | ((tint.blue() as u32) << 16);
        let text: u32 = if dark { 0xebe6e4 } else { 0x2b2522 };
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, 20, &darkval as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hwnd, 35, &rgb as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hwnd, 36, &text as *const _ as _, 4);
        }
    });
}
