// SPDX-License-Identifier: GPL-3.0-only
//! Native, double-buffered drawing for the small edge drawer.
//!
//! Rendering deliberately uses only GDI in the lightweight Win32 host. A
//! hidden drawer never initializes a Slint renderer or a second UI process.
use crate::edge::{tab_bounds, Content};
use chrono::Local;
use dorelay_core::Preferences;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::GetClientRect,
};

type Rgb = (u8, u8, u8);
fn rgb((r, g, b): Rgb) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}
fn slint_rgb(c: slint::Color) -> Rgb {
    (c.red(), c.green(), c.blue())
}
fn mix(a: Rgb, b: Rgb, f: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 * (1. - f) + y as f32 * f).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

struct Palette {
    surface: Rgb,
    background: Rgb,
    ink: Rgb,
    muted: Rgb,
    line: Rgb,
    accent: Rgb,
    accent_ink: Rgb,
    soft: Rgb,
}
impl Palette {
    fn from_preferences(p: &Preferences) -> Self {
        let (surface, background, ink, muted, line) = if p.dark {
            (
                (41, 44, 50),
                (32, 34, 38),
                (228, 230, 235),
                (169, 175, 185),
                (61, 65, 72),
            )
        } else {
            (
                (245, 246, 248),
                (252, 252, 253),
                (34, 37, 43),
                (102, 107, 117),
                (231, 232, 235),
            )
        };
        let theme = crate::theme::colors(p.accent_rgb, p.dark);
        let accent = slint_rgb(theme.accent);
        // A restrained wash of the chosen color gives the drawer the same
        // visual language as the main app without sacrificing text contrast.
        let tint = slint_rgb(theme.raw);
        let background = mix(background, tint, if p.dark { 0.04 } else { 0.025 });
        let surface = mix(surface, tint, if p.dark { 0.055 } else { 0.035 });
        let line = mix(line, tint, 0.07);
        Self {
            surface,
            background,
            ink,
            muted,
            line,
            accent,
            accent_ink: slint_rgb(theme.ink),
            soft: mix(accent, surface, 0.83),
        }
    }
}

struct Canvas {
    dc: HDC,
    scale: f32,
    offset: (i32, i32),
}
impl Canvas {
    fn x(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32 + self.offset.0
    }
    fn y(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32 + self.offset.1
    }
    fn px(&self, v: i32) -> i32 {
        ((v as f32 * self.scale).round() as i32).max(1)
    }
    fn rect(&self, coords: (i32, i32, i32, i32)) -> RECT {
        RECT {
            left: self.x(coords.0),
            top: self.y(coords.1),
            right: self.x(coords.2),
            bottom: self.y(coords.3),
        }
    }
    unsafe fn fill(&self, coords: (i32, i32, i32, i32), color: Rgb) {
        fill_raw(self.dc, &self.rect(coords), color);
    }
    unsafe fn round(
        &self,
        coords: (i32, i32, i32, i32),
        radius: i32,
        color: Rgb,
        border: Option<Rgb>,
    ) {
        let r = self.rect(coords);
        let brush = CreateSolidBrush(rgb(color));
        let pen = CreatePen(PS_SOLID, self.px(1), rgb(border.unwrap_or(color)));
        if !brush.is_null() && !pen.is_null() {
            let old_pen = SelectObject(self.dc, pen);
            let old_brush = SelectObject(self.dc, brush);
            RoundRect(
                self.dc,
                r.left,
                r.top,
                r.right,
                r.bottom,
                self.px(radius * 2),
                self.px(radius * 2),
            );
            SelectObject(self.dc, old_brush);
            SelectObject(self.dc, old_pen);
        }
        if !pen.is_null() {
            DeleteObject(pen);
        }
        if !brush.is_null() {
            DeleteObject(brush);
        }
    }
    unsafe fn line(&self, points: &[(i32, i32)], width: i32, color: Rgb) {
        if points.len() < 2 {
            return;
        }
        let pen = CreatePen(PS_SOLID, self.px(width), rgb(color));
        if pen.is_null() {
            return;
        }
        let old = SelectObject(self.dc, pen);
        MoveToEx(
            self.dc,
            self.x(points[0].0),
            self.y(points[0].1),
            null_mut(),
        );
        for &(x, y) in &points[1..] {
            LineTo(self.dc, self.x(x), self.y(y));
        }
        SelectObject(self.dc, old);
        DeleteObject(pen);
    }
    unsafe fn text(
        &self,
        coords: (i32, i32, i32, i32),
        text: &str,
        font: HFONT,
        color: Rgb,
        align: u32,
    ) {
        let mut r = self.rect(coords);
        let wide = text.encode_utf16().collect::<Vec<_>>();
        if wide.is_empty() || r.left >= r.right || r.top >= r.bottom {
            return;
        }
        let old = if font.is_null() {
            null_mut()
        } else {
            SelectObject(self.dc, font)
        };
        SetBkMode(self.dc, TRANSPARENT as i32);
        SetTextColor(self.dc, rgb(color));
        DrawTextW(
            self.dc,
            wide.as_ptr(),
            wide.len().min(i32::MAX as usize) as i32,
            &mut r,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
        );
        if !old.is_null() {
            SelectObject(self.dc, old);
        }
    }
    unsafe fn font(&self, size: i32, weight: i32, name: &str, strike: bool) -> HFONT {
        let mut wide = name.encode_utf16().collect::<Vec<_>>();
        wide.push(0);
        CreateFontW(
            -self.px(size),
            0,
            0,
            0,
            weight,
            0,
            0,
            strike as u32,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            wide.as_ptr(),
        )
    }
}

// All drawer instances and paint messages are owned by the host event-loop thread.
thread_local! {
    static DRAWER_FACES: std::cell::Cell<(&'static str,&'static str)> =
        std::cell::Cell::new(crate::theme::platform_fonts());
}
pub(crate) fn set_font(request: String, language: i64) {
    DRAWER_FACES.with(|f| f.set(crate::settings_host::fonts(&request, language)));
}
fn uses_cjk(text: &str) -> bool {
    text.chars().any(
        |c| matches!(c as u32,0x2e80..=0x9fff|0xac00..=0xd7af|0xf900..=0xfaff|0x20000..=0x323af),
    )
}

unsafe fn fill_raw(dc: HDC, r: &RECT, color: Rgb) {
    let brush = CreateSolidBrush(rgb(color));
    if !brush.is_null() {
        FillRect(dc, r, brush);
        DeleteObject(brush);
    }
}

fn visible_rows(height: i32) -> usize {
    ((height - 64 - 28).max(0) / 48) as usize
}

unsafe fn draw(
    canvas: &Canvas,
    p: &Preferences,
    content: &Content,
    scroll: usize,
    width: i32,
    height: i32,
    hover_pin: bool,
    pal: &Palette,
    snap: i32,
) {
    let rows = &content.rows;
    let c = canvas;
    let english = p.language == 1;
    let loc = |zh, tw, en| crate::ui_locale::label(p.language, zh, tw, en);
    let (latin, cjk) = DRAWER_FACES.with(|f| f.get());
    let face = if english { latin } else { cjk };
    let sz = |n: i32| ((n * p.base_font_size as i32 + 7) / 14).max(1);
    let heading = c.font(sz(13), 600, face, false);
    let caption = c.font(sz(12), 400, face, false);
    let normal = c.font(sz(14), 400, face, false);
    let strike = c.font(sz(14), 400, face, true);
    let alt = if english { cjk } else { latin };
    let alt_normal = c.font(sz(14), 400, alt, false);
    let alt_strike = c.font(sz(14), 400, alt, true);
    let footer = (height - 28).max(64);

    // One softly rounded surface with an inset divider and a subtle
    // outline that becomes the selected accent only during docking.
    // The host owns the matching rounded window region.
    let border = if snap != 0 { pal.accent } else { pal.line };
    c.round((0, 0, width, height), 11, pal.background, Some(border));
    c.fill((12, 55, width - 12, 56), pal.line);

    // Six small grip dots make the movable header discoverable without
    // resembling a resize boundary or dominating the title.
    let grip = mix(pal.muted, pal.background, 0.22);
    for gx in [15, 20] {
        for gy in [20, 25, 30] {
            c.round((gx, gy, gx + 2, gy + 2), 1, grip, None);
        }
    }
    // One segmented control, not a duplicated title. Keep a separate drag handle
    // and the date strip draggable even at the minimum supported width.
    let (start, middle, end) = tab_bounds(width);
    c.round((start, 7, end, 34), 7, pal.surface, Some(pal.line));
    let (sel0, sel1) = if content.daily {
        (middle, end)
    } else {
        (start, middle)
    };
    c.round((sel0 + 2, 9, sel1 - 2, 32), 5, pal.soft, None);
    c.text(
        (start + 2, 7, middle - 2, 34),
        loc("今日任务", "今日任務", "Today"),
        heading,
        if content.daily { pal.muted } else { pal.accent },
        DT_CENTER,
    );
    c.text(
        (middle + 2, 7, end - 2, 34),
        loc(
            "每日任务",
            "每日任務",
            if width < 310 {
                "Habits"
            } else {
                "Daily habits"
            },
        ),
        heading,
        if content.daily { pal.accent } else { pal.muted },
        DT_CENTER,
    );
    let date_text = if english {
        Local::now().format("%a, %b %d").to_string()
    } else {
        Local::now().format("%m月%d日").to_string()
    };
    let action_hint = if p.edge_pinned {
        loc(
            "取消固定 · 自动隐藏",
            "取消固定 · 自動隱藏",
            "Unpin • auto-hide",
        )
    } else {
        loc("固定 · 保持展开", "固定 · 保持展開", "Pin • keep open")
    };
    let docking_hint = match snap {
        1 => loc("松开吸附到左侧", "放開以吸附至左側", "Dock to left"),
        2 => loc("松开吸附到右侧", "放開以吸附至右側", "Dock to right"),
        3 => loc("松开吸附到顶部", "放開以吸附至頂端", "Dock to top"),
        _ => "",
    };
    c.text(
        (44, 34, width - 58, 54),
        if !docking_hint.is_empty() {
            docking_hint
        } else if hover_pin {
            action_hint
        } else {
            &date_text
        },
        caption,
        if snap != 0 { pal.accent } else { pal.muted },
        DT_LEFT,
    );

    let pin_x = width - 46;
    c.round(
        (pin_x, 10, width - 10, 46),
        9,
        if p.edge_pinned {
            pal.accent
        } else if hover_pin {
            pal.soft
        } else {
            pal.surface
        },
        Some(if p.edge_pinned { pal.accent } else { pal.line }),
    );
    let pin_color = if p.edge_pinned {
        pal.accent_ink
    } else if hover_pin {
        pal.accent
    } else {
        pal.muted
    };
    let x = pin_x + 18;
    // Compact vector pushpin. The active accent-filled button clearly
    // distinguishes persistent expansion from auto-hide.
    c.line(&[(x - 5, 19), (x + 6, 19)], 2, pin_color);
    c.line(
        &[
            (x - 3, 21),
            (x - 3, 26),
            (x - 7, 30),
            (x + 7, 30),
            (x + 3, 26),
            (x + 3, 21),
        ],
        1,
        pin_color,
    );
    c.line(&[(x, 30), (x, 37)], 2, pin_color);

    let count = visible_rows(height);
    let row_end = scroll.saturating_add(count).min(rows.len());
    if rows.is_empty() {
        let center = 64 + (footer - 64) / 2;
        c.text(
            (14, center - 22, width - 14, center + 2),
            if content.total > 0 {
                loc("今天已全部完成", "今天已全部完成", "All done for today")
            } else if content.daily {
                loc("还没有每日任务", "還沒有每日任務", "No daily habits yet")
            } else {
                loc("今天没有安排", "今天沒有安排", "Nothing scheduled")
            },
            normal,
            pal.ink,
            DT_CENTER,
        );
        c.text(
            (14, center + 3, width - 14, center + 24),
            if content.total > 0 {
                loc(
                    "所有项目均已勾选",
                    "所有項目均已勾選",
                    "Every item is checked off.",
                )
            } else if content.daily {
                loc(
                    "到主窗口的「每日任务」添加习惯",
                    "到主視窗的「每日任務」新增習慣",
                    "Add a habit in Daily habits in the main window.",
                )
            } else {
                loc(
                    "今日任务将自动显示在这里",
                    "今天的任務會顯示在這裡",
                    "Tasks added to today appear here.",
                )
            },
            caption,
            pal.muted,
            DT_CENTER,
        );
    } else {
        for (idx, task) in rows.iter().enumerate().skip(scroll).take(count) {
            let y = 64 + (idx - scroll) as i32 * 48;
            let timed = task.time.is_some();
            c.round((10, y + 1, width - 12, y + 43), 8, pal.surface, None);
            let checked = if task.done {
                pal.accent
            } else {
                pal.background
            };
            c.round(
                (16, y + 13, 34, y + 31),
                5,
                checked,
                Some(if task.done { pal.accent } else { pal.muted }),
            );
            if task.done {
                c.line(
                    &[(20, y + 22), (24, y + 26), (30, y + 18)],
                    2,
                    pal.accent_ink,
                );
            }
            let title = task.title.replace(['\r', '\n', '\t'], " ");
            let title_bounds = if timed {
                (44, y + 3, width - 22, y + 25)
            } else {
                (44, y + 4, width - 22, y + 40)
            };
            c.text(
                title_bounds,
                &title,
                match (uses_cjk(&title) == english, task.done) {
                    (true, true) => alt_strike,
                    (true, false) => alt_normal,
                    (false, true) => strike,
                    (false, false) => normal,
                },
                if task.done { pal.muted } else { pal.ink },
                DT_LEFT,
            );
            if timed {
                let label =
                    crate::ui_locale::clock(p.language, task.time.clone().unwrap_or_default());
                c.text(
                    (44, y + 24, width - 22, y + 42),
                    &label,
                    caption,
                    pal.muted,
                    DT_LEFT,
                );
            }
        }
        if count > 0 && rows.len() > count {
            let rail_top = 64;
            let rail_len = footer - rail_top - 5;
            let thumb = ((rail_len as f64 * count as f64 / rows.len() as f64).round() as i32)
                .clamp(14, rail_len);
            let available = rows.len().saturating_sub(count).max(1);
            let pos = ((rail_len - thumb) as f64 * scroll.min(available) as f64 / available as f64)
                .round() as i32;
            c.round(
                (width - 7, rail_top + pos, width - 4, rail_top + pos + thumb),
                2,
                pal.muted,
                None,
            );
        }
    }
    c.fill((12, footer, width - 12, footer + 1), pal.line);
    let tally = if english {
        format!(
            "{} of {} {}",
            content.done,
            content.total,
            if content.daily {
                "checked in"
            } else {
                "completed"
            }
        )
    } else if content.daily {
        format!(
            "{}  {} / {}",
            loc("今日打卡", "今日打卡", ""),
            content.done,
            content.total
        )
    } else {
        format!(
            "{}  {} / {}",
            loc("已完成", "已完成", ""),
            content.done,
            content.total
        )
    };
    c.text(
        (14, footer + 1, width - 14, height - 1),
        &tally,
        caption,
        pal.muted,
        DT_LEFT,
    );
    if rows.len() > count && count > 0 {
        let cursor = format!("{}–{}", scroll.saturating_add(1), row_end);
        c.text(
            (width - 90, footer + 1, width - 14, height - 1),
            &cursor,
            caption,
            pal.muted,
            DT_RIGHT,
        );
    }
    // Low-contrast grip: the whole border is interactive, not just this mark.
    c.line(
        &[(width - 15, height - 6), (width - 6, height - 15)],
        1,
        pal.muted,
    );
    c.line(
        &[(width - 11, height - 6), (width - 6, height - 11)],
        1,
        pal.muted,
    );
    for f in [heading, caption, normal, strike, alt_normal, alt_strike] {
        if !f.is_null() {
            DeleteObject(f);
        }
    }
}

/// One renderer-independent frame owned by a single drawer HWND. GDI
/// handles never leave the host message thread and are released on collapse.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FrameKey {
    revision: u64,
    dim: (i32, i32),
    scale: u32,
    scroll: usize,
    prefs: Preferences,
    hover_pin: bool,
    snap: i32,
}

pub struct PaintCache {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    key: Option<FrameKey>,
}
impl Default for PaintCache {
    fn default() -> Self {
        Self {
            dc: null_mut(),
            bitmap: null_mut(),
            old: null_mut(),
            key: None,
        }
    }
}
impl Drop for PaintCache {
    fn drop(&mut self) {
        self.clear();
    }
}
impl PaintCache {
    pub fn clear(&mut self) {
        unsafe {
            if !self.dc.is_null() && !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
        self.dc = null_mut();
        self.bitmap = null_mut();
        self.old = null_mut();
        self.key = None;
    }

    unsafe fn ensure(&mut self, target: HDC, key: FrameKey, content: &Content) -> bool {
        if self.key == Some(key) && !self.dc.is_null() {
            return true;
        }

        // Reuse the compatible surface when only content changed. Keep native
        // allocation bounded for extreme DPI/monitor geometries; if allocating
        // is impossible, the caller draws only the visible rectangle instead.
        if self.key.map(|k| k.dim) != Some(key.dim) || self.dc.is_null() {
            self.clear();
            let (w, h) = key.dim;
            if w <= 0 || h <= 0 || w as i64 * h as i64 > 4_194_304 {
                return false;
            }
            self.dc = CreateCompatibleDC(target);
            if self.dc.is_null() {
                self.clear();
                return false;
            }
            self.bitmap = CreateCompatibleBitmap(target, w, h);
            if self.bitmap.is_null() {
                self.clear();
                return false;
            }
            self.old = SelectObject(self.dc, self.bitmap);
            if self.old.is_null() || self.old as isize == -1 {
                self.old = null_mut();
                self.clear();
                return false;
            }
        }

        let pal = Palette::from_preferences(&key.prefs);
        let (w, h) = key.dim;
        let rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        fill_raw(self.dc, &rect, pal.background);
        let c = Canvas {
            dc: self.dc,
            scale: f32::from_bits(key.scale),
            offset: (0, 0),
        };
        let width = (w as f32 / c.scale).round() as i32;
        let height = (h as f32 / c.scale).round() as i32;
        draw(
            &c,
            &key.prefs,
            content,
            key.scroll,
            width,
            height,
            key.hover_pin,
            &pal,
            key.snap,
        );
        self.key = Some(key);
        true
    }
}

/// `dim` is the complete panel size in physical pixels; `offset` is the
/// content's physical translation from the cropped HWND's viewport origin.
/// Mode 1 is the collapsed edge indicator and drops the bitmap immediately.
/// A fully hidden drawer never paints, so the host calls cache.clear() then.
pub unsafe fn paint(
    hwnd: HWND,
    prefs: &Preferences,
    content: &Content,
    scroll: usize,
    scale: f32,
    mode: i32,
    dim: (i32, i32),
    offset: (i32, i32),
    hover_pin: bool,
    snap: i32,
    cache: &mut PaintCache,
    content_revision: u64,
) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    if dc.is_null() {
        return;
    }
    paint_dc(
        hwnd,
        dc,
        prefs,
        content,
        scroll,
        scale,
        mode,
        dim,
        offset,
        hover_pin,
        snap,
        cache,
        content_revision,
    );
    EndPaint(hwnd, &ps);
}

/// Shared with WM_PRINT/WM_PRINTCLIENT to capture the actual native drawing
/// in a caller-provided context, including on an inactive desktop.
pub unsafe fn paint_dc(
    hwnd: HWND,
    dc: HDC,
    prefs: &Preferences,
    content: &Content,
    scroll: usize,
    scale: f32,
    mode: i32,
    dim: (i32, i32),
    offset: (i32, i32),
    hover_pin: bool,
    snap: i32,
    cache: &mut PaintCache,
    content_revision: u64,
) {
    if dc.is_null() {
        return;
    }
    let mut view: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut view);
    let (w, h) = (view.right - view.left, view.bottom - view.top);
    if w <= 0 || h <= 0 {
        return;
    }

    if mode == 1 {
        cache.clear();
        let pal = Palette::from_preferences(prefs);
        fill_raw(dc, &view, pal.accent);
        return;
    }
    let scale = if scale.is_finite() {
        scale.clamp(0.5, 5.)
    } else {
        1.
    };
    let key = FrameKey {
        revision: content_revision,
        dim,
        scale: scale.to_bits(),
        scroll,
        prefs: *prefs,
        hover_pin,
        snap,
    };
    if cache.ensure(dc, key, content) {
        // During motion, the host simply moves and crops the viewport.
        // Blit its intersection with the complete cached frame; no font,
        // brush, DC, or bitmap allocation occurs in the usual slide frame.
        let left = offset.0.clamp(0, w);
        let top = offset.1.clamp(0, h);
        let right = offset.0.saturating_add(dim.0).clamp(0, w);
        let bottom = offset.1.saturating_add(dim.1).clamp(0, h);
        if left > 0 || top > 0 || right < w || bottom < h {
            fill_raw(dc, &view, Palette::from_preferences(prefs).background);
        }
        if right <= left || bottom <= top {
            return;
        }
        if BitBlt(
            dc,
            left,
            top,
            right - left,
            bottom - top,
            cache.dc,
            left - offset.0,
            top - offset.1,
            SRCCOPY,
        ) != 0
        {
            return;
        }
    }

    // Allocation pressure or an incompatible printer DC must not leave the
    // drawer blank. Use the same native drawing with the existing clip.
    let pal = Palette::from_preferences(prefs);
    fill_raw(dc, &view, pal.background);
    let canvas = Canvas { dc, scale, offset };
    let width = (dim.0 as f32 / scale).round() as i32;
    let height = (dim.1 as f32 / scale).round() as i32;
    draw(
        &canvas, prefs, content, scroll, width, height, hover_pin, &pal, snap,
    );
}
