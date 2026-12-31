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
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE},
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
    let n = dorelay_core::signal::name(path, key);
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, n.as_ptr());
        if !h.is_null() {
            SetEvent(h);
            CloseHandle(h);
        }
    }
}
fn single(path: &Path) -> Result<Option<Handle>> {
    let n = dorelay_core::signal::name(path, "instance");
    unsafe {
        let m = CreateMutexW(null(), 0, n.as_ptr());
        ensure!(!m.is_null(), "无法创建本机实例锁");
        let m = Handle(m);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let e = event(path, "show")?;
            SetEvent(e.0);
            return Ok(None);
        }
        Ok(Some(m))
    }
}
fn tray(tid: u32) -> Result<TrayIcon> {
    let menu = Menu::new();
    let open = MenuItem::new("显示 / 隐藏", true, None);
    let quit = MenuItem::new("退出 DoRelay", true, None);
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
    let mut p = vec![];
    for y in 0i32..32 {
        for x in 0i32..32 {
            let clear = ((x < 5 || x > 26) && (y < 5 || y > 26))
                && ((x - 5).min(26 - x).min(0).pow(2) + (y - 5).min(26 - y).min(0).pow(2) > 25);
            let mark = (x >= 8 && x <= 11 && y >= 7 && y <= 25)
                || (x >= 11 && x <= 18 && (y >= 7 && y <= 10 || y >= 22 && y <= 25))
                || ((x - 17).pow(2) + (y - 16).pow(2) >= 42
                    && (x - 17).pow(2) + (y - 16).pow(2) <= 86
                    && x >= 17);
            p.extend_from_slice(if clear {
                &[0, 0, 0, 0]
            } else if mark {
                &[239, 244, 255, 255]
            } else {
                &[82, 101, 179, 255]
            })
        }
    }
    Ok(TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("DoRelay 任务接力 · Ctrl+Alt+Space")
        .with_icon(Icon::from_rgba(p, 32, 32)?)
        .build()?)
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
    let Some(_single) = single(path)? else {
        return Ok(());
    };
    let db = Store::open(path)?;
    let exe = std::env::current_exe()?;
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
    }
    let tid = unsafe { GetCurrentThreadId() };
    let _tray = tray(tid)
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
        } else if m == CHANGE || m == WM_TIMER {
            if m == CHANGE && alive(&mut panel) {
                unsafe {
                    SetEvent(events[4].0);
                }
            }
            let now = Local::now().timestamp();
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
    let w = ReminderWindow::new()?;
    let prefs = db.preferences()?;
    w.global::<Design>().set_dark(prefs.dark);
    w.global::<Design>()
        .set_reduced_motion(prefs.reduced_motion);
    let c = crate::theme::colors(prefs.accent_rgb, prefs.dark);
    w.global::<Design>().set_accent(c.accent);
    w.global::<Design>().set_button_fill(c.accent);
    w.global::<Design>().set_accent_ink(c.ink);
    w.global::<Design>().set_accent_soft(c.soft);
    w.global::<Design>().set_active_border(c.border);
    w.set_snooze_label(format!("推迟 {} 分钟", prefs.snooze_minutes).into());
    w.set_title_text(t.title.clone().into());
    w.set_when_text(
        format!(
            "计划时间  {}  {}",
            t.date,
            t.time.clone().unwrap_or_default()
        )
        .into(),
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
    w.run()?;
    Ok(())
}
