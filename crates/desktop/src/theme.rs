// SPDX-License-Identifier: GPL-3.0-only
use slint::Color;
pub struct Colors {
    pub accent: Color,
    pub raw: Color,
    pub soft: Color,
    pub border: Color,
    pub ink: Color,
    pub tint: Color,
    pub glow: Color,
}
fn mix(a: [u8; 3], b: [u8; 3], f: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 * (1.0 - f) + b[i] as f32 * f).round() as u8)
}
fn lum(v: [u8; 3]) -> f32 {
    let c = v.map(|x| {
        let x = x as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
}
fn ratio(a: [u8; 3], b: [u8; 3]) -> f32 {
    let a = lum(a);
    let b = lum(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn color(v: [u8; 3]) -> Color {
    Color::from_rgb_u8(v[0], v[1], v[2])
}
fn alpha(v: [u8; 3], a: u8) -> Color {
    Color::from_argb_u8(a, v[0], v[1], v[2])
}
pub fn colors(rgb: i64, dark: bool) -> Colors {
    let raw = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    let ink = if dark { [27, 34, 66] } else { [255, 255, 255] };
    let mut accent = raw;
    if dark {
        accent = mix(accent, [238, 239, 255], 0.40);
    }
    for _ in 0..25 {
        if ratio(accent, ink) >= 4.5 {
            break;
        }
        accent = mix(accent, if dark { [255; 3] } else { [15, 20, 35] }, 0.12);
    }
    Colors {
        accent: color(accent),
        raw: color(raw),
        soft: alpha(
            mix(
                raw,
                if dark { [39, 42, 60] } else { [248, 249, 255] },
                if dark { 0.68 } else { 0.82 },
            ),
            if dark { 200 } else { 210 },
        ),
        border: alpha(accent, 110),
        ink: color(ink),
        tint: color(mix(
            raw,
            if dark { [28, 30, 39] } else { [246, 247, 250] },
            if dark { 0.88 } else { 0.91 },
        )),
        glow: alpha(raw, if dark { 18 } else { 22 }),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extreme_colors_keep_text_contrast() {
        for rgb in [0, 0xffffff, 0xff0000, 0xffff00, 0x5967b6] {
            for dark in [false, true] {
                let c = colors(rgb, dark);
                let a = [c.accent.red(), c.accent.green(), c.accent.blue()];
                let b = [c.ink.red(), c.ink.green(), c.ink.blue()];
                assert!(ratio(a, b) >= 4.5);
            }
        }
    }
}

// Prefer installed static Windows UI fonts. The native Segoe UI family has
// Regular (400), Semibold (600), and Bold (700); Microsoft YaHei UI has
// Regular (400), Light (290), and Bold (700). Segoe UI does not cover CJK
// glyphs, so mixed or unknown user text and Chinese labels must select the
// CJK family explicitly when a renderer cannot fall back automatically.
// Keep these fonts system-provided; do not bundle proprietary font files.
pub fn platform_fonts() -> (&'static str, &'static str) {
    #[cfg(windows)]
    {
        ("Segoe UI", "Microsoft YaHei UI")
    }
    #[cfg(not(windows))]
    {
        ("sans-serif", "Noto Sans CJK SC")
    }
}
