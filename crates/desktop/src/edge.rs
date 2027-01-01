// SPDX-License-Identifier: GPL-3.0-only
//! Small GDI tool window on the existing tray thread. No browser, separate UI process,
//! global hooks, always-on animation, or capture surface on other monitors.
use anyhow::{ensure, Result};
use chrono::Local;
use dorelay_core::{Preferences, Store};
use std::{
    cell::RefCell,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Media::{
        timeBeginPeriod, timeEndPeriod, timeKillEvent, timeSetEvent, TIME_KILL_SYNCHRONOUS,
        TIME_PERIODIC,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
const INPUT: u32 = WM_APP + 211;
const LAYOUT: u32 = WM_APP + 212;
const QA_CURSOR: u32 = WM_APP + 220;
const FRAME_TICK: u32 = WM_APP + 213;
// Stable boxed state shared only with the multimedia timer callback. There is
// at most one outstanding frame on the UI queue; no drawing, database access
// or application state mutation takes place on the callback thread.
struct FrameWake {
    hwnd: usize,
    pending: AtomicBool,
}
unsafe extern "system" fn post_frame(_: u32, _: u32, context: usize, _: usize, _: usize) {
    let wake = &*(context as *const FrameWake);
    if !wake.pending.swap(true, Ordering::AcqRel)
        && PostMessageW(wake.hwnd as HWND, FRAME_TICK, 0, 0) == 0
    {
        wake.pending.store(false, Ordering::Release);
    }
}
const TIMER: usize = 0xED61;
#[cfg(test)]
const DW: i32 = 344;
#[cfg(test)]
const DH: i32 = 382;
const DELAY: Duration = Duration::from_millis(180);
const DWELL: Duration = Duration::from_millis(55);
const POLL_MS: u32 = 32;
const CORNER: i32 = 11;
const FRAME_MS: u32 = 10;
fn travel_ms(speed: i64, open: bool) -> f32 {
    match (speed, open) {
        (0, _) => 0.,
        (1, true) => 125.,
        (1, false) => 100.,
        (3, true) => 330.,
        (3, false) => 265.,
        (_, true) => 205.,
        (_, false) => 165.,
    }
}
fn land_ms(speed: i64) -> f32 {
    match speed {
        0 => 0.,
        1 => 75.,
        3 => 190.,
        _ => 120.,
    }
}
const SNAP_FLASH: Duration = Duration::from_millis(650);
const CLASS: &str = "DoRelayEdgeDrawerV1";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Box2 {
    i: i32,
    j: i32,
    w: i32,
    h: i32,
}
impl Box2 {
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.i && y >= self.j && x < self.i + self.w && y < self.j + self.h
    }
    fn within(self, area: Self) -> Self {
        Self {
            i: self.i.clamp(area.i, area.i + (area.w - self.w).max(0)),
            j: self.j.clamp(area.j, area.j + (area.h - self.h).max(0)),
            ..self
        }
    }
}
fn px(n: i32, s: f32) -> i32 {
    (n as f32 * s).round() as i32
}
fn lerp(a: i32, b: i32, k: f32) -> i32 {
    a + ((b - a) as f32 * k).round() as i32
}
fn monitor(x: i32, y: i32) -> (Box2, f32) {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as _;
        let mut dx = 96;
        let mut dy = 96;
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 {
            dx = 96;
        }
        if GetMonitorInfoW(m, &mut info) == 0 {
            return (
                Box2 {
                    i: 0,
                    j: 0,
                    w: GetSystemMetrics(SM_CXSCREEN).max(1),
                    h: GetSystemMetrics(SM_CYSCREEN).max(1),
                },
                dx as f32 / 96.,
            );
        }
        let r = info.rcWork;
        (
            Box2 {
                i: r.left,
                j: r.top,
                w: (r.right - r.left).max(1),
                h: (r.bottom - r.top).max(1),
            },
            dx as f32 / 96.,
        )
    }
}
pub fn dpi_aware() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}
#[cfg(test)]
fn anchor(work: Box2, scale: f32, x: i32, y: i32, side: i32) -> Box2 {
    anchor_size(work, scale, x, y, side, (DW, DH))
}
fn anchor_size(work: Box2, scale: f32, x: i32, y: i32, side: i32, size: (i32, i32)) -> Box2 {
    let mut a = Box2 {
        i: x,
        j: y,
        w: px(size.0, scale).min(work.w),
        h: px(size.1, scale).min(work.h),
    }
    .within(work);
    match side {
        1 => a.i = work.i,
        2 => a.i = work.i + work.w - a.w,
        3 => a.j = work.j,
        _ => (),
    }
    a
}
fn snap(work: Box2, b: Box2, x: i32, y: i32, s: f32, previous: i32) -> i32 {
    // Signed distances are positive on the *inside* of the work area
    // and negative when the dragged panel overshoots that edge. A negative
    // distance is still an eligible dock; only moving inward can undock.
    let right = work.i + work.w;
    let d = [
        (1, (b.i - work.i).min(x - work.i), (x - work.i).abs()),
        (
            2,
            (right - b.i - b.w).min(right - 1 - x),
            (right - 1 - x).abs(),
        ),
        (3, (b.j - work.j).min(y - work.j), (y - work.j).abs()),
    ];
    if previous != 0
        && d.iter()
            .any(|(side, gap, _)| *side == previous && *gap <= px(52, s))
    {
        return previous;
    }
    // At a corner prefer the previous dock; without one, compare actual
    // interior distances, then the physical pointer's nearest eligible edge.
    d.into_iter()
        .filter(|(_, gap, _)| *gap <= px(30, s))
        .min_by_key(|(_, gap, pointer_gap)| (0.max(*gap), *pointer_gap))
        .map(|r| r.0)
        .unwrap_or(0)
}

fn strip(b: Box2, side: i32, s: f32, depth: i32) -> Box2 {
    let span = px(112, s);
    match side {
        1 | 2 => {
            let h = span.min(b.h);
            Box2 {
                i: if side == 1 { b.i } else { b.i + b.w - depth },
                j: b.j + (b.h - h) / 2,
                w: depth,
                h,
            }
        }
        _ => {
            let w = span.min(b.w);
            Box2 {
                i: b.i + (b.w - w) / 2,
                j: b.j,
                w,
                h: depth,
            }
        }
    }
}
fn trigger(b: Box2, side: i32, s: f32) -> Box2 {
    // A hidden panel has no input-catching window; its own stored span is
    // watched with a narrow 12-DIP approach zone, not the entire screen edge.
    let dep = px(12, s).max(1);
    match side {
        1 => Box2 { w: dep, ..b },
        2 => Box2 {
            i: b.i + b.w - dep,
            w: dep,
            ..b
        },
        3 => Box2 { h: dep, ..b },
        _ => Box2::default(),
    }
}
fn frame(b: Box2, side: i32, s: f32, k: f32, full: bool) -> (Box2, (i32, i32)) {
    if side == 0 || k >= 1. {
        return (b, (0, 0));
    }
    let parked = if full { 0 } else { px(3, s).max(1) };
    if k <= 0. {
        return (strip(b, side, s, parked), (0, 0));
    }
    // Pure one-axis translation of an invariant, complete card. Clip the
    // moving card at the monitor work edge, so adjacent monitors never show it.
    if side == 1 || side == 2 {
        let width = lerp(parked, b.w, k).max(1);
        if side == 1 {
            (Box2 { w: width, ..b }, (width - b.w, 0))
        } else {
            (
                Box2 {
                    i: b.i + b.w - width,
                    w: width,
                    ..b
                },
                (0, 0),
            )
        }
    } else {
        let height = lerp(parked, b.h, k).max(1);
        (Box2 { h: height, ..b }, (0, height - b.h))
    }
}
/// A fixed-size native card is translated by the compositor. A cached rounded
/// region intersects the current local viewport; only the visible region can
/// paint or receive clicks, including at a multi-monitor seam.
struct RegionCache {
    key: Option<(i32, i32, i32)>,
    rounded: HRGN,
    clip: HRGN,
}
impl Default for RegionCache {
    fn default() -> Self {
        Self {
            key: None,
            rounded: null_mut(),
            clip: null_mut(),
        }
    }
}
impl Drop for RegionCache {
    fn drop(&mut self) {
        self.clear();
    }
}
impl RegionCache {
    fn clear(&mut self) {
        unsafe {
            if !self.rounded.is_null() {
                DeleteObject(self.rounded);
                self.rounded = null_mut();
            }
            if !self.clip.is_null() {
                DeleteObject(self.clip);
                self.clip = null_mut();
            }
            self.key = None;
        }
    }
    fn apply(&mut self, hwnd: HWND, dim: (i32, i32), visible: Box2, scale: f32) {
        unsafe {
            let (w, h) = dim;
            let diameter = (px(CORNER, scale).max(1) * 2).min(w).min(h).max(1);
            let key = (w, h, diameter);
            if self.key != Some(key) || self.rounded.is_null() {
                if !self.rounded.is_null() {
                    DeleteObject(self.rounded);
                }
                self.rounded = CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter);
                self.key = Some(key);
            }
            if self.clip.is_null() {
                self.clip = CreateRectRgn(0, 0, 0, 0);
            }
            if self.rounded.is_null() || self.clip.is_null() {
                return;
            }
            SetRectRgn(
                self.clip,
                visible.i,
                visible.j,
                visible.i + visible.w,
                visible.j + visible.h,
            );
            let region = CreateRectRgn(0, 0, 0, 0);
            if region.is_null() {
                return;
            }
            if CombineRgn(region, self.rounded, self.clip, RGN_AND) == 0
                || SetWindowRgn(hwnd, region, 0) == 0
            {
                DeleteObject(region);
            }
        }
    }
}

// All drag math is in physical pixels on the monitor hosting the start rectangle.
// The edge against the monitor is immutable while docked. Stored sizes are DIPs.
const MIN_W: i32 = 260;
const MIN_H: i32 = 210;
const MAX_W: i32 = 920;
const MAX_H: i32 = 1000;
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
struct Grip(i32, i32);
fn grip_at(x: i32, y: i32, w: i32, h: i32, side: i32) -> Grip {
    if x < 0 || y < 0 || x >= w || y >= h {
        return Grip::default();
    }
    let horiz = if x < 7 && side != 1 {
        -1
    } else if x >= w - 7 && side != 2 {
        1
    } else {
        0
    };
    let vert = if y < 7 && side != 3 {
        -1
    } else if y >= h - 7 {
        1
    } else {
        0
    };
    Grip(horiz, vert)
}
impl Grip {
    fn cursor(self) -> *const u16 {
        match (self.0, self.1) {
            (0, 0) => IDC_ARROW,
            (0, _) => IDC_SIZENS,
            (_, 0) => IDC_SIZEWE,
            (-1, -1) | (1, 1) => IDC_SIZENWSE,
            _ => IDC_SIZENESW,
        }
    }
}
#[derive(Clone, Copy)]
struct Resize {
    origin: Box2,
    cursor: (i32, i32),
    grip: Grip,
}
impl Resize {
    fn next(self, x: i32, y: i32, work: Box2, s: f32) -> Box2 {
        let a = self.origin;
        let axis =
            |lo: i32, len: i32, d: i32, dir: i32, wlo: i32, span: i32, min: i32, max: i32| {
                if dir == 0 {
                    return (lo, len);
                }
                let room = if dir > 0 {
                    wlo + span - lo
                } else {
                    lo + len - wlo
                };
                let upper = room.min(px(max, s)).max(1);
                let newlen = (len + dir * d).clamp(px(min, s).min(upper), upper);
                (if dir > 0 { lo } else { lo + len - newlen }, newlen)
            };
        let (i, w) = axis(
            a.i,
            a.w,
            x - self.cursor.0,
            self.grip.0,
            work.i,
            work.w,
            MIN_W,
            MAX_W,
        );
        let (j, h) = axis(
            a.j,
            a.h,
            y - self.cursor.1,
            self.grip.1,
            work.j,
            work.h,
            MIN_H,
            MAX_H,
        );
        Box2 { i, j, w, h }
    }
}
/// Bounds shared between painting and hit-testing. Leave the grip and right area draggable.
pub(crate) fn tab_at(x: i32, y: i32, w: i32) -> Option<bool> {
    let (_, mid, end) = tab_bounds(w);
    if y >= 7 && y < 34 && x >= 44 && x < end {
        Some(x >= mid)
    } else {
        None
    }
}
pub(crate) fn tab_bounds(w: i32) -> (i32, i32, i32) {
    let end = (w - 55).min(248).max(46);
    (44, 44 + (end - 44) / 2, end)
}
#[derive(Clone)]
pub(crate) struct Row {
    pub id: i64,
    pub title: String,
    pub time: Option<String>,
    pub done: bool,
    pub revision: i64,
}
#[derive(Default)]
pub(crate) struct Content {
    pub daily: bool,
    pub rows: Vec<Row>,
    pub done: usize,
    pub total: usize,
}
impl Content {
    fn load(db: &Store, day: &str, daily: bool, show_completed: bool) -> Result<Self> {
        let mut rows: Vec<Row> = if daily {
            db.daily_habits(day)?
                .into_iter()
                .map(|h| Row {
                    id: h.id,
                    title: h.title,
                    done: h.done,
                    revision: h.revision,
                    time: None,
                })
                .collect()
        } else {
            db.list(day)?
                .into_iter()
                .map(|t| {
                    let time = t.time.as_ref().map(|_| t.time_label());
                    Row {
                        id: t.id,
                        title: t.title,
                        done: t.done,
                        revision: t.revision,
                        time,
                    }
                })
                .collect()
        };
        let total = rows.len();
        let done = rows.iter().filter(|r| r.done).count();
        if !show_completed {
            rows.retain(|r| !r.done);
        }
        Ok(Self {
            daily,
            rows,
            done,
            total,
        })
    }
}
struct View {
    prefs: Preferences,
    content: Content,
    grip_side: i32,
    resizable: bool,
    scroll: usize,
    scale: f32,
    mode: i32,
    dim: (i32, i32),
    offset: (i32, i32),
    hover_pin: bool,
    snap: i32,
    cache: RefCell<crate::edge_paint::PaintCache>,
    revision: u64,
}
unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const RefCell<View>;
            if !p.is_null() {
                if let Ok(v) = (*p).try_borrow() {
                    crate::edge_paint::paint(
                        h,
                        &v.prefs,
                        &v.content,
                        v.scroll,
                        v.scale,
                        v.mode,
                        v.dim,
                        v.offset,
                        v.hover_pin,
                        v.snap,
                        &mut v.cache.borrow_mut(),
                        v.revision,
                    );
                    return 0;
                }
            }
            let mut ps = std::mem::zeroed();
            BeginPaint(h, &mut ps);
            EndPaint(h, &ps);
            0
        }
        WM_PRINT | WM_PRINTCLIENT => {
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const RefCell<View>;
            if !p.is_null() {
                if let Ok(v) = (*p).try_borrow() {
                    crate::edge_paint::paint_dc(
                        h,
                        w as HDC,
                        &v.prefs,
                        &v.content,
                        v.scroll,
                        v.scale,
                        v.mode,
                        v.dim,
                        v.offset,
                        v.hover_pin,
                        v.snap,
                        &mut v.cache.borrow_mut(),
                        v.revision,
                    );
                }
            }
            0
        }
        WM_SETCURSOR if (l as u32 & 0xffff) == HTCLIENT as u32 => {
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const RefCell<View>;
            if !p.is_null() {
                if let Ok(v) = (*p).try_borrow() {
                    if v.resizable {
                        let mut pt = POINT { x: 0, y: 0 };
                        if GetCursorPos(&mut pt) != 0 && ScreenToClient(h, &mut pt) != 0 {
                            let dip = |n: i32| (n as f32 / v.scale).floor() as i32;
                            let g = grip_at(
                                dip(pt.x),
                                dip(pt.y),
                                dip(v.dim.0),
                                dip(v.dim.1),
                                v.grip_side,
                            );
                            let (x, y, width, height) =
                                (dip(pt.x), dip(pt.y), dip(v.dim.0), dip(v.dim.1));
                            let active_row = y >= 64
                                && y < height - 28
                                && (y - 64) / 48 < ((height - 64 - 28).max(0) / 48)
                                && v.scroll + ((((y - 64).max(0)) / 48) as usize)
                                    < v.content.rows.len()
                                && x >= 10
                                && x < if v.content.daily { width - 12 } else { 48 };
                            let cursor = if g != Grip::default() {
                                g.cursor()
                            } else if tab_at(x, y, width).is_some()
                                || (y < 56 && x >= width - 52)
                                || active_row
                            {
                                IDC_HAND
                            } else if y < 56 {
                                IDC_SIZEALL
                            } else {
                                IDC_ARROW
                            };
                            SetCursor(LoadCursorW(null_mut(), cursor));
                            return 1;
                        }
                    }
                }
            }
            DefWindowProcW(h, m, w, l)
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as _,
        WM_CLOSE => 0,
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            PostMessageW(h, LAYOUT, 0, 0);
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_CAPTURECHANGED => {
            // Keep state mutations out of the reentrant window procedure.
            let tag = m as usize | ((w & 0xffff_0000) as usize);
            PostMessageW(h, INPUT, tag, l);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
pub struct Drawer {
    h: HWND,
    view: Box<RefCell<View>>,
    path: PathBuf,
    work: Box2,
    base: Box2,
    scale: f32,
    side: i32,
    fraction: f32,
    goal: bool,
    anim_from: f32,
    anim_at: Instant,
    rate: u32,
    high_res: bool,
    frame_timer: u32,
    frame_wake: Box<FrameWake>,
    visible: bool,
    last_box: Option<Box2>,
    last_window: Option<Box2>,
    last_clip: Option<Box2>,
    regions: RegionCache,
    away: Option<Instant>,
    over: Option<Instant>,
    grace: Instant,
    drag: Option<(f32, f32)>,
    resize: Option<Resize>,
    desired_size: (i32, i32),
    candidate: i32,
    landing: Option<(Box2, Box2, Instant)>,
    snap_flash: Option<(i32, Instant)>,
    press: Option<(i32, i32)>,
    day: String,
    qa: bool,
    trace: Option<BufWriter<std::fs::File>>,
    trace_at: Instant,
    virtual_ptr: Option<(i32, i32, bool)>,
}
impl Drop for Drawer {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.h, TIMER);
            if self.frame_timer != 0 {
                timeKillEvent(self.frame_timer);
            }
            if self.high_res {
                timeEndPeriod(1);
            }
            SetWindowLongPtrW(self.h, GWLP_USERDATA, 0);
            DestroyWindow(self.h);
        }
    }
}
impl Drawer {
    pub fn new(db: &Store, path: &Path, p: Preferences) -> Result<Self> {
        let cls = wide(CLASS);
        let title = wide("DoRelay Today");
        let h = unsafe {
            let module = GetModuleHandleW(null());
            let mut clsdef: WNDCLASSW = std::mem::zeroed();
            clsdef.lpfnWndProc = Some(proc_);
            clsdef.hInstance = module;
            clsdef.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            clsdef.lpszClassName = cls.as_ptr();
            let a = RegisterClassW(&clsdef);
            ensure!(
                a != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS,
                "Cannot register today drawer"
            );
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                cls.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                module,
                null(),
            )
        };
        ensure!(!h.is_null(), "Cannot create today drawer");
        let place = db.edge_placement()?;
        let (side, x, y) = place.unwrap_or((3, 0, 0));
        let (work, scale) = monitor(x, y);
        let size = db.edge_size()?;
        let daily = db.edge_habits_tab()?;
        let a = anchor_size(
            work,
            scale,
            if place.is_none() {
                work.i + (work.w - px(size.0, scale)) / 2
            } else {
                x
            },
            y,
            side,
            size,
        );
        let v = Box::new(RefCell::new(View {
            prefs: p,
            content: Content {
                daily,
                ..Content::default()
            },
            grip_side: side,
            resizable: true,
            scroll: 0,
            scale,
            mode: 0,
            dim: (a.w, a.h),
            offset: (0, 0),
            hover_pin: false,
            snap: 0,
            cache: RefCell::new(crate::edge_paint::PaintCache::default()),
            revision: 0,
        }));
        unsafe {
            SetWindowLongPtrW(h, GWLP_USERDATA, (&*v as *const RefCell<View>) as _);
        }
        let now = Instant::now();
        let qa = std::env::var("DORELAY_EDGE_QA").as_deref() == Ok("1")
            && std::env::var_os("DORELAY_DB").is_some()
            && path
                .canonicalize()
                .ok()
                .zip(std::env::temp_dir().canonicalize().ok())
                .is_some_and(|(p, t)| p.starts_with(t));
        let mut trace = if qa {
            path.parent()
                .and_then(|p| std::fs::File::create(p.join("edge-qa-frames.csv")).ok())
                .map(BufWriter::new)
        } else {
            None
        };
        if let Some(t) = trace.as_mut() {
            let _=writeln!(t,"elapsed_us,draw_us,region_us,paint_us,fraction,visible_w,visible_h,window_w,window_h,speed,side,fps");
        }
        let mut d = Self {
            h,
            view: v,
            path: path.into(),
            work,
            base: a,
            scale,
            side,
            fraction: 1.,
            goal: true,
            anim_from: 1.,
            anim_at: now,
            rate: 0,
            high_res: false,
            frame_timer: 0,
            frame_wake: Box::new(FrameWake {
                hwnd: h as usize,
                pending: AtomicBool::new(false),
            }),
            visible: false,
            last_box: None,
            last_window: None,
            last_clip: None,
            regions: RegionCache::default(),
            away: None,
            over: None,
            grace: now + Duration::from_millis(1000),
            drag: None,
            resize: None,
            desired_size: size,
            candidate: 0,
            landing: None,
            snap_flash: None,
            press: None,
            day: String::new(),
            qa,
            trace,
            trace_at: now,
            virtual_ptr: None,
        };
        d.refresh(db, p)?;
        d.draw();
        d.cadence(POLL_MS);
        Ok(d)
    }
    fn pointer(&self) -> Option<(i32, i32, bool)> {
        if self.qa {
            return self
                .virtual_ptr
                .or(Some((i32::MIN / 2, i32::MIN / 2, false)));
        }
        unsafe {
            let mut p = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut p) == 0 {
                return None;
            }
            Some((
                p.x,
                p.y,
                [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                    .iter()
                    .any(|k| GetAsyncKeyState(*k as i32) < 0),
            ))
        }
    }
    fn cadence(&mut self, ms: u32) {
        let active = ms == FRAME_MS;
        let ms = if active {
            1000u32.div_ceil(self.view.borrow().prefs.animation_fps.max(1) as u32)
        } else {
            ms
        };
        if self.rate == ms {
            return;
        }
        unsafe {
            KillTimer(self.h, TIMER);
            if self.frame_timer != 0 {
                // TIME_KILL_SYNCHRONOUS: no callback can touch this Box after cancellation.
                timeKillEvent(self.frame_timer);
                self.frame_timer = 0;
            }
            if active {
                if !self.high_res {
                    self.high_res = timeBeginPeriod(1) == 0;
                }
                self.frame_timer = timeSetEvent(
                    ms,
                    1,
                    Some(post_frame),
                    (&*self.frame_wake as *const FrameWake) as usize,
                    TIME_PERIODIC | TIME_KILL_SYNCHRONOUS,
                );
            } else if self.high_res {
                timeEndPeriod(1);
                self.high_res = false;
            }
            // Small bounded polling window is needed only for the dock reveal.
            // Never use the precision clock for parked, pinned or hidden states.
            if self.frame_timer == 0 {
                SetTimer(self.h, TIMER, ms, None);
            }
        }
        self.rate = ms;
    }
    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.h, null(), 0);
        }
    }
    fn draw(&mut self) {
        let started = Instant::now();
        let p = self.view.borrow().prefs;
        let (visible, ofs) = frame(
            self.base,
            self.side,
            self.scale,
            self.fraction,
            p.edge_fully_hidden,
        );
        if visible.w <= 0 || visible.h <= 0 {
            if self.visible {
                unsafe {
                    ShowWindow(self.h, SW_HIDE);
                }
                self.visible = false;
                self.view.borrow().cache.borrow_mut().clear();
                self.regions.clear();
            }
            self.last_box = None;
            self.last_window = None;
            self.last_clip = None;
            return;
        }
        let thin = self.side != 0 && self.fraction <= 0.;
        // Only the parked indicator is small. During motion all pixels retain
        // their original positions in one immutable, full-size backing bitmap.
        let window = if thin {
            visible
        } else {
            Box2 {
                i: visible.i + ofs.0,
                j: visible.j + ofs.1,
                w: self.base.w,
                h: self.base.h,
            }
        };
        let clip = Box2 {
            i: visible.i - window.i,
            j: visible.j - window.j,
            w: visible.w,
            h: visible.h,
        };
        let dim = (window.w, window.h);
        let current_snap = if self.drag.is_some() {
            self.candidate
        } else {
            self.snap_flash.map(|s| s.0).unwrap_or(0)
        };
        let (shape_changed, style_changed) = {
            let mut v = self.view.borrow_mut();
            let mode = if thin { 1 } else { 0 };
            let shape_changed = v.scale != self.scale
                || v.dim != dim
                || v.mode != mode
                || self.last_clip != Some(clip);
            let style_changed = v.snap != current_snap;
            v.scale = self.scale;
            v.dim = dim;
            v.offset = (0, 0);
            v.mode = mode;
            v.resizable = self.fraction == 1. && self.drag.is_none() && self.landing.is_none();
            v.grip_side = self.side;
            v.snap = current_snap;
            (shape_changed, style_changed)
        };
        let move_changed = self.last_window != Some(window) || !self.visible;
        let is_closing = !self.goal;
        let mut region_us = 0;
        let mut apply = |regions: &mut RegionCache| {
            let t = Instant::now();
            regions.apply(self.h, dim, clip, self.scale);
            region_us += t.elapsed().as_micros();
        };
        let old_size = self.last_window.map(|w| (w.w, w.h));
        let size_changed = old_size != Some(dim);
        // Apply a shrinking clip before moving outward; move inward before
        // enlarging the clip. A neighbor display never receives a stray frame.
        let clip_first = shape_changed && (is_closing || size_changed || !self.visible);
        if clip_first {
            apply(&mut self.regions);
        }
        if move_changed {
            unsafe {
                let flags = SWP_NOACTIVATE
                    | SWP_NOOWNERZORDER
                    | SWP_SHOWWINDOW
                    | if !size_changed { SWP_NOSIZE } else { 0 };
                SetWindowPos(
                    self.h,
                    HWND_TOPMOST,
                    window.i,
                    window.j,
                    window.w,
                    window.h,
                    flags,
                );
            }
        }
        if shape_changed && !clip_first {
            apply(&mut self.regions);
        }
        self.last_box = Some(visible);
        self.last_window = Some(window);
        self.last_clip = Some(clip);
        self.visible = true;
        let mut paint_us = 0;
        if shape_changed || style_changed {
            let t = Instant::now();
            // Exposed pixels come from a cached full-size bitmap. The GDI
            // paint path allocates no fonts, brushes, DCs or bitmaps per frame.
            unsafe {
                RedrawWindow(
                    self.h,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_UPDATENOW | RDW_NOERASE,
                );
            }
            paint_us = t.elapsed().as_micros();
        }
        if let Some(t) = self.trace.as_mut() {
            if shape_changed || style_changed || move_changed {
                let _ = writeln!(
                    t,
                    "{},{},{},{},{:.5},{},{},{},{},{},{},{}",
                    self.trace_at.elapsed().as_micros(),
                    started.elapsed().as_micros(),
                    region_us,
                    paint_us,
                    self.fraction,
                    visible.w,
                    visible.h,
                    window.w,
                    window.h,
                    p.animation_speed,
                    self.side,
                    p.animation_fps
                );
            }
        }
    }
    pub fn refresh(&mut self, db: &Store, p: Preferences) -> Result<()> {
        let p = crate::settings_host::resolve(p);
        let selected = db.ui_font()?;
        crate::edge_paint::set_font(selected, p.language);
        let day = Local::now().date_naive().to_string();
        let daily = self.view.borrow().content.daily;
        let content = Content::load(db, &day, daily, p.show_completed)?;
        {
            let mut v = self.view.borrow_mut();
            if v.prefs.animation_speed != p.animation_speed {
                self.anim_at = Instant::now();
                self.anim_from = self.fraction;
            }
            v.prefs = p;
            v.content = content;
            v.revision = v.revision.wrapping_add(1);
            v.scroll = v
                .scroll
                .min(v.content.rows.len().saturating_sub(self.page_rows()));
        }
        self.day = day;
        if p.edge_pinned || self.side == 0 {
            self.target(true);
        }
        if p.reduced_motion {
            if let Some((_, to, _)) = self.landing.take() {
                self.base = to;
            }
            self.fraction = if self.goal { 1. } else { 0. };
        }
        self.draw();
        self.invalidate();
        Ok(())
    }
    pub fn rollover(&mut self, db: &Store) -> Result<()> {
        if self.day != Local::now().date_naive().to_string() {
            self.refresh(db, db.preferences()?)?;
        }
        Ok(())
    }
    fn page_rows(&self) -> usize {
        (((self.base.h as f32 / self.scale) as i32 - 64 - 28) / 48).max(1) as usize
    }
    fn target(&mut self, open: bool) {
        if self.goal == open {
            return;
        }
        self.goal = open;
        self.anim_from = self.fraction;
        self.anim_at = Instant::now();
        self.over = None;
        self.away = None;
        if self.view.borrow().prefs.reduced_motion {
            self.fraction = if open { 1. } else { 0. };
            self.draw();
        } else {
            self.cadence(FRAME_MS);
        }
    }
    fn step(&mut self) {
        let now = Instant::now();
        let p = self.view.borrow().prefs;
        if self.snap_flash.is_some_and(|(_, until)| now >= until) {
            self.snap_flash = None;
            self.draw();
        }
        if let Some((from, to, at)) = self.landing {
            let t = (now.duration_since(at).as_secs_f32()
                / (land_ms(p.animation_speed).max(1.) / 1000.))
                .min(1.);
            let k = if p.reduced_motion {
                1.
            } else {
                1. - (1. - t).powi(3)
            };
            self.base = Box2 {
                i: lerp(from.i, to.i, k),
                j: lerp(from.j, to.j, k),
                ..to
            };
            if k >= 1. {
                self.landing = None;
            }
            self.draw();
        }
        if let Some((x, y, held)) = self.pointer() {
            let inside = self.last_box.is_some_and(|b| {
                let m = px(8, self.scale);
                Box2 {
                    i: b.i - m,
                    j: b.j - m,
                    w: b.w + 2 * m,
                    h: b.h + 2 * m,
                }
                .contains(x, y)
                    && self.work.contains(x, y)
            });
            let trigger = trigger(self.base, self.side, self.scale).contains(x, y);
            let hover = self.fraction == 1.
                && self.base.contains(x, y)
                && x >= self.base.i + self.base.w - px(52, self.scale)
                && y < self.base.j + px(56, self.scale);
            if self.view.borrow().hover_pin != hover {
                self.view.borrow_mut().hover_pin = hover;
                self.invalidate();
            }
            if self.drag.is_none()
                && self.resize.is_none()
                && self.landing.is_none()
                && self.side != 0
                && !p.edge_pinned
            {
                if self.goal {
                    if inside || trigger || held || now < self.grace {
                        self.away = None;
                    } else if now.duration_since(*self.away.get_or_insert(now)) >= DELAY {
                        self.target(false);
                    }
                } else if !held && (trigger || (self.fraction > 0. && inside)) {
                    if now.duration_since(*self.over.get_or_insert(now)) >= DWELL {
                        self.target(true);
                    }
                } else {
                    self.over = None;
                }
            }
        }
        let dest = if self.goal { 1. } else { 0. };
        if self.fraction != dest {
            // If the pointer returns mid-transition, start from the exact
            // current position and shorten duration for the remaining travel.
            let remaining = (self.anim_from - dest).abs().max(0.22);
            let duration = (travel_ms(p.animation_speed, self.goal) * remaining).max(1.) / 1000.;
            // Decelerating entrance, accelerating exit, both interpolating
            // actual translation distance from the current interrupted frame.
            let t = (self.anim_at.elapsed().as_secs_f32() / duration).min(1.);
            let k = if self.goal {
                1. - (1. - t).powi(2)
            } else {
                t * t
            };
            self.fraction = if t >= 1. || p.reduced_motion {
                dest
            } else {
                self.anim_from + (dest - self.anim_from) * k
            };
            self.draw();
        }
        self.cadence(
            if self.fraction != dest
                || self.drag.is_some()
                || self.resize.is_some()
                || self.landing.is_some()
            {
                FRAME_MS
            } else if self.snap_flash.is_some() {
                POLL_MS
            } else if self.side == 0 || p.edge_pinned {
                125
            } else {
                POLL_MS
            },
        );
    }
    fn cursor_logical(&self, l: LPARAM) -> (i32, i32) {
        let x = (l as u16 as i16) as i32;
        let y = ((l as usize >> 16) as u16 as i16) as i32;
        (
            (x as f32 / self.scale) as i32,
            (y as f32 / self.scale) as i32,
        )
    }
    fn drag_to(&mut self, ax: f32, ay: f32) -> Option<(i32, i32, Box2)> {
        let (x, y, _) = self.pointer()?;
        let (work, s) = monitor(x, y);
        let raw = Box2 {
            i: x - (ax * s) as i32,
            j: y - (ay * s) as i32,
            w: px(self.desired_size.0, s).min(work.w),
            h: px(self.desired_size.1, s).min(work.h),
        };
        if work != self.work {
            self.candidate = 0;
        }
        self.work = work;
        self.scale = s;
        self.candidate = snap(work, raw, x, y, s, self.candidate);
        let floating = raw.within(work);
        let dock = anchor_size(work, s, raw.i, raw.j, self.candidate, self.desired_size);
        // Magnetic preview lets the user feel the approach while still allowing
        // deliberate release. Accent and direction label show the destination.
        self.base = Box2 {
            i: lerp(floating.i, dock.i, 0.65),
            j: lerp(floating.j, dock.j, 0.65),
            ..floating
        };
        self.side = 0;
        self.draw();
        Some((x, y, raw))
    }
    fn finish_drag(&mut self, db: &Store) -> Result<()> {
        if let Some((ax, ay)) = self.drag {
            if let Some((_, _, raw)) = self.drag_to(ax, ay) {
                self.side = self.candidate;
                let end = anchor_size(
                    self.work,
                    self.scale,
                    raw.i,
                    raw.j,
                    self.side,
                    self.desired_size,
                );
                if self.side != 0 {
                    self.snap_flash = Some((self.side, Instant::now() + SNAP_FLASH));
                    if self.base != end && !self.view.borrow().prefs.reduced_motion {
                        self.landing = Some((self.base, end, Instant::now()));
                        self.cadence(FRAME_MS);
                    } else {
                        self.base = end;
                    }
                } else {
                    self.base = end;
                    self.snap_flash = None;
                }
                db.set_edge_placement(self.side, end.i, end.j)?;
            }
            self.drag = None;
            self.candidate = 0;
            unsafe {
                ReleaseCapture();
            }
            self.grace = Instant::now() + Duration::from_millis(350);
            self.away = None;
            self.draw();
        }
        Ok(())
    }
    fn resize_to(&mut self) {
        let (Some(r), Some((x, y, _))) = (self.resize, self.pointer()) else {
            return;
        };
        let next = r.next(x, y, self.work, self.scale);
        if next != self.base {
            self.base = next;
            {
                let mut v = self.view.borrow_mut();
                v.scroll = v
                    .scroll
                    .min(v.content.rows.len().saturating_sub(self.page_rows()));
            }
            self.draw();
        }
    }
    fn finish_resize(&mut self, db: &Store) -> Result<()> {
        self.resize_to();
        let Some(r) = self.resize.take() else {
            return Ok(());
        };
        unsafe {
            if GetCapture() == self.h {
                ReleaseCapture();
            }
        }
        self.press = None;
        self.away = None;
        self.grace = Instant::now() + Duration::from_millis(350);
        if self.base != r.origin {
            let dip = |n: i32| (n as f32 / self.scale).round() as i32;
            let size = (
                if r.grip.0 != 0 {
                    dip(self.base.w).clamp(MIN_W, MAX_W)
                } else {
                    self.desired_size.0
                },
                if r.grip.1 != 0 {
                    dip(self.base.h).clamp(MIN_H, MAX_H)
                } else {
                    self.desired_size.1
                },
            );
            db.set_edge_size(size.0, size.1)?;
            self.desired_size = size;
            db.set_edge_placement(self.side, self.base.i, self.base.j)?;
        }
        self.draw();
        Ok(())
    }
    fn input(&mut self, db: &Store, kind: u32, w: usize, l: LPARAM) -> Result<()> {
        let (cx, cy) = self.cursor_logical(l);
        let width = (self.base.w as f32 / self.scale) as i32;
        match kind {
            WM_LBUTTONDOWN => {
                if self.fraction != 1. {
                    self.target(true);
                    return Ok(());
                }
                let grip = grip_at(
                    cx,
                    cy,
                    width,
                    (self.base.h as f32 / self.scale) as i32,
                    self.side,
                );
                if grip != Grip::default() {
                    if let Some((x, y, _)) = self.pointer() {
                        self.press = None;
                        self.landing = None;
                        self.snap_flash = None;
                        self.away = None;
                        self.resize = Some(Resize {
                            origin: self.base,
                            cursor: (x, y),
                            grip,
                        });
                        unsafe {
                            SetCapture(self.h);
                            SetCursor(LoadCursorW(null_mut(), grip.cursor()));
                        }
                        self.cadence(FRAME_MS);
                    }
                } else if tab_at(cx, cy, width).is_some() {
                    self.press = Some((cx, cy));
                } else if cy < 56 && cx < width - 52 {
                    self.press = None;
                    self.landing = None;
                    self.snap_flash = None;
                    self.candidate = 0;
                    self.drag = Some((cx as f32, cy as f32));
                    unsafe {
                        SetCapture(self.h);
                    }
                    self.cadence(FRAME_MS);
                } else {
                    self.press = Some((cx, cy));
                }
            }
            WM_MOUSEMOVE => {
                if self.resize.is_some() {
                    self.resize_to();
                } else if let Some((ax, ay)) = self.drag {
                    self.drag_to(ax, ay);
                }
            }
            WM_LBUTTONUP => {
                if self.resize.is_some() {
                    self.finish_resize(db)?;
                } else if self.drag.is_some() {
                    self.finish_drag(db)?;
                } else if self.fraction == 1.
                    && self
                        .press
                        .take()
                        .is_some_and(|(x, y)| (x - cx).abs() < 8 && (y - cy).abs() < 8)
                {
                    if let Some(daily) = tab_at(cx, cy, width) {
                        if self.view.borrow().content.daily != daily {
                            db.set_edge_habits_tab(daily)?;
                            {
                                let mut v = self.view.borrow_mut();
                                v.content.daily = daily;
                                v.scroll = 0;
                            }
                            self.refresh(db, db.preferences()?)?;
                        }
                    } else if cy < 56 && cx >= width - 52 {
                        let next = !self.view.borrow().prefs.edge_pinned;
                        db.set_preference("edge_pinned", next as _)?;
                        self.view.borrow_mut().prefs.edge_pinned = next;
                        self.away = None;
                        self.target(true);
                        self.invalidate();
                        dorelay_core::signal::changed(&self.path);
                    } else if cx >= 10
                        && cx
                            < if self.view.borrow().content.daily {
                                width - 12
                            } else {
                                48
                            }
                        && (cy - 64) / 48
                            < ((self.base.h as f32 / self.scale) as i32 - 64 - 28).max(0) / 48
                        && cy >= 64
                        && cy < (self.base.h as f32 / self.scale) as i32 - 28
                    {
                        let t = {
                            let v = self.view.borrow();
                            v.content
                                .rows
                                .get(v.scroll + ((cy - 64) / 48) as usize)
                                .cloned()
                        };
                        if let Some(t) = t {
                            // A click on yesterday's stale frame must never silently mark today.
                            let changed = if self.day != Local::now().date_naive().to_string() {
                                false
                            } else if self.view.borrow().content.daily {
                                db.set_habit_done(t.id, &self.day, t.revision, !t.done)
                                    .is_ok()
                            } else {
                                db.complete_from_ui(t.id, t.revision, !t.done).is_ok()
                            };
                            self.refresh(db, db.preferences()?)?;
                            if changed {
                                dorelay_core::signal::changed(&self.path);
                            }
                        }
                    }
                }
            }
            WM_CAPTURECHANGED => {
                if self.resize.is_some() {
                    self.finish_resize(db)?;
                }
                // Finalize the owned drag on lost capture only if the pointer
                // was released; otherwise polling handles it without a hook.
                if self.drag.is_some() && self.pointer().is_some_and(|(_, _, held)| !held) {
                    self.finish_drag(db)?;
                }
                self.press = None;
            }
            WM_MOUSEWHEEL if self.fraction == 1. => {
                let d = ((w >> 16) as u16 as i16) as i32;
                if d != 0 {
                    let mut v = self.view.borrow_mut();
                    let max = v.content.rows.len().saturating_sub(self.page_rows());
                    v.scroll = (v.scroll as i32 - d.signum() * 2).max(0).min(max as i32) as usize;
                    drop(v);
                    self.invalidate();
                }
            }
            _ => (),
        }
        Ok(())
    }
    pub fn owns(&self, msg: &MSG) -> bool {
        msg.hwnd == self.h
            && matches!(
                msg.message,
                WM_TIMER | FRAME_TICK | INPUT | LAYOUT | QA_CURSOR
            )
    }
    pub fn message(&mut self, msg: &MSG, db: &Store) -> Result<()> {
        match msg.message {
            WM_TIMER | FRAME_TICK => {
                if msg.message == FRAME_TICK {
                    self.frame_wake.pending.store(false, Ordering::Release);
                    if self.frame_timer == 0 {
                        return Ok(());
                    }
                } else if self.frame_timer != 0 {
                    return Ok(());
                }
                if self.resize.is_some() {
                    if self.pointer().is_some_and(|(_, _, held)| held) {
                        self.resize_to()
                    } else {
                        self.finish_resize(db)?;
                    }
                }
                // Non-activating tool windows do not own foreground mouse capture
                // on every Windows configuration. Poll only during our own drag,
                // so a fast motion/release on another monitor cannot strand it.
                if let Some((ax, ay)) = self.drag {
                    if let Some((_, _, held)) = self.pointer() {
                        if held {
                            self.drag_to(ax, ay);
                        } else {
                            self.finish_drag(db)?;
                        }
                    }
                }
                self.step();
            }
            INPUT => self.input(db, (msg.wParam as u32) & 0xffff, msg.wParam, msg.lParam)?,
            LAYOUT => {
                if self.resize.is_some() {
                    self.finish_resize(db)?;
                }
                let (w, s) = monitor(self.base.i + self.base.w / 2, self.base.j + self.base.h / 2);
                self.work = w;
                self.scale = s;
                self.landing = None;
                self.snap_flash = None;
                self.candidate = 0;
                self.base =
                    anchor_size(w, s, self.base.i, self.base.j, self.side, self.desired_size);
                self.draw();
            }
            QA_CURSOR if self.qa => {
                self.virtual_ptr = if msg.wParam == 3 {
                    None
                } else {
                    Some((
                        msg.lParam as u16 as i16 as i32,
                        ((msg.lParam as usize >> 16) as u16 as i16) as i32,
                        msg.wParam == 1,
                    ))
                };
            }
            _ => (),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_clipped_frames_never_bleed_to_adjacent_monitors() {
        for (work, scale) in [
            (
                Box2 {
                    i: -1920,
                    j: -250,
                    w: 1920,
                    h: 1040,
                },
                1.0,
            ),
            (
                Box2 {
                    i: 1280,
                    j: 0,
                    w: 2560,
                    h: 1400,
                },
                1.5,
            ),
        ] {
            for side in [1, 2, 3] {
                let b = anchor(work, scale, work.i + 900, work.j + 30, side);
                for full in [false, true] {
                    for n in 0..=100 {
                        let (r, ofs) = frame(b, side, scale, n as f32 / 100., full);
                        if n > 0 {
                            if side == 3 {
                                assert_eq!(r.w, b.w);
                                assert_eq!(ofs, (0, r.h - b.h));
                            } else {
                                assert_eq!(r.h, b.h);
                                assert_eq!(ofs.1, 0);
                            }
                        }
                        assert!(
                            r.i >= work.i
                                && r.j >= work.j
                                && r.i + r.w <= work.i + work.w + 1
                                && r.j + r.h <= work.j + work.h + 1
                        );
                    }
                    let (r, _) = frame(b, side, scale, 0., full);
                    assert_eq!(r.w.min(r.h), if full { 0 } else { px(3, scale) });
                }
                let z = strip(b, side, scale, px(5, scale));
                assert!(z.w.max(z.h) < b.w.max(b.h));
                assert_eq!(frame(b, side, scale, 1., true), (b, (0, 0)));
            }
        }
    }
    #[test]
    fn free_position_and_snap_use_correct_monitor() {
        let w = Box2 {
            i: -1920,
            j: -200,
            w: 1920,
            h: 1040,
        };
        let b = anchor(w, 1., -1800, -100, 0);
        assert_eq!(snap(w, b, -1760, -80, 1., 0), 0);
        for side in [1, 2, 3] {
            let b = anchor(w, 1., -1600, -80, side);
            assert_eq!(snap(w, b, b.i + 40, b.j + 30, 1., 0), side);
        }
        assert_eq!(frame(b, 0, 1., 0., true), (b, (0, 0)));
    }
    #[test]
    fn magnet_hysteresis_and_bounded_hot_zone() {
        let w = Box2 {
            i: 0,
            j: 0,
            w: 1920,
            h: 1040,
        };
        let b = anchor(w, 1., 0, 200, 1);
        assert_eq!(snap(w, Box2 { i: 25, ..b }, 60, 230, 1., 0), 1);
        assert_eq!(snap(w, Box2 { i: 41, ..b }, 76, 230, 1., 1), 1);
        assert_eq!(snap(w, Box2 { i: 60, ..b }, 95, 230, 1., 1), 0);
        let hot = trigger(b, 1, 1.);
        assert!(hot.contains(10, b.j + 25));
        assert!(!hot.contains(13, b.j + 25));
        assert!(!hot.contains(10, b.j + b.h));
    }
    #[test]
    fn extreme_overshoot_and_corner_keep_signed_dock() {
        let w = Box2 {
            i: -1600,
            j: -200,
            w: 1600,
            h: 1040,
        };
        let b = anchor(w, 1., -800, 250, 0);
        let right_over = Box2 {
            i: -35,
            j: w.j + w.h - 20,
            ..b
        };
        assert_eq!(snap(w, right_over, -1, w.j + w.h - 1, 1., 2), 2);
        assert_eq!(snap(w, right_over, -70, w.j + w.h - 1, 1., 2), 2);
        assert_eq!(snap(w, right_over, -1, w.j + w.h - 1, 1., 0), 2);
        let left_over = Box2 {
            i: w.i - 300,
            j: 350,
            ..b
        };
        assert_eq!(snap(w, left_over, w.i, 370, 1., 1), 1);
        let top_over = Box2 {
            i: -800,
            j: w.j - 250,
            ..b
        };
        assert_eq!(snap(w, top_over, -760, w.j, 1., 3), 3);
        assert_eq!(snap(w, Box2 { i: w.i + 65, ..b }, w.i + 100, 350, 1., 1), 0);
    }
    #[test]
    fn resize_anchors_respect_each_monitor_at_multiple_scales() {
        let work = Box2 {
            i: -1920,
            j: -120,
            w: 1920,
            h: 1080,
        };
        for scale in [1., 1.25, 1.5, 2.] {
            for side in 0..=3 {
                let start = anchor_size(work, scale, -1500, 80, side, (DW, DH));
                let gx = if side == 2 { -1 } else { 1 };
                let r = Resize {
                    origin: start,
                    cursor: (0, 0),
                    grip: Grip(gx, 1),
                };
                for delta in [12, 90, 5000, -5000] {
                    let a = r.next(delta * gx, delta, work, scale);
                    assert_eq!(a.j, start.j);
                    assert!(
                        a.i >= work.i
                            && a.i + a.w <= work.i + work.w
                            && a.j + a.h <= work.j + work.h
                    );
                    assert!(a.w >= px(MIN_W, scale) && a.h >= px(MIN_H, scale));
                    if side == 1 {
                        assert_eq!(a.i, work.i);
                    }
                    if side == 2 {
                        assert_eq!(a.i + a.w, work.i + work.w);
                    }
                    if side == 3 {
                        assert_eq!(a.j, work.j);
                    }
                }
            }
        }
        assert_eq!(grip_at(1, 20, DW, DH, 1), Grip(0, 0));
        assert_eq!(grip_at(DW - 2, 20, DW, DH, 2), Grip(0, 0));
        assert_eq!(grip_at(20, 1, DW, DH, 3), Grip(0, 0));
        assert_eq!(grip_at(DW - 4, DH - 3, DW, DH, 0), Grip(1, 1));
        for w in [MIN_W, DW, MAX_W] {
            assert_eq!(tab_at(75, 20, w), Some(false));
            assert_eq!(tab_at(185, 20, w), Some(true));
            assert_eq!(tab_at(35, 20, w), None);
            assert_eq!(tab_at(w - 25, 20, w), None);
        }
    }
    #[test]
    fn displayed_habits_roll_over_without_changing_history_or_tasks() {
        let db = Store::memory().unwrap();
        let today = Local::now().date_naive();
        let d = today.to_string();
        let next = today.succ_opt().unwrap().to_string();
        let h = db.create_habit("Synthetic daily walk").unwrap();
        db.set_habit_done(h.id, &d, h.revision, true).unwrap();
        let filtered = Content::load(&db, &d, true, false).unwrap();
        assert!(filtered.rows.is_empty());
        assert_eq!((filtered.done, filtered.total), (1, 1));
        let tomorrow = Content::load(&db, &next, true, false).unwrap();
        assert_eq!(tomorrow.rows.len(), 1);
        assert!(!tomorrow.rows[0].done);
        assert_eq!((tomorrow.done, tomorrow.total), (0, 1));
        assert!(Content::load(&db, &d, false, true).unwrap().rows.is_empty());
        assert!(Content::load(&db, &d, true, true).unwrap().rows[0].done);
    }
    #[test]
    fn speed_order_and_off() {
        for reveal in [true, false] {
            assert_eq!(travel_ms(0, reveal), 0.);
            assert!(
                travel_ms(1, reveal) < travel_ms(2, reveal)
                    && travel_ms(2, reveal) < travel_ms(3, reveal)
            );
        }
    }
}
