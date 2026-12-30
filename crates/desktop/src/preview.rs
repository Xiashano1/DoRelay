// SPDX-License-Identifier: GPL-3.0-only
use super::*;
pub fn save(a: &Rc<App>, u: &DayWindow, path: &str) -> Result<()> {
    let d = Local::now().date_naive();
    a.day.set(d);
    for (t, c) in [
        ("梳理本周主线", Some("09:30")),
        ("把今天的主线交给 AI", None),
        ("留一点时间整理笔记", None),
    ] {
        let item = a.db.add(t, &d.to_string(), c)?;
        if c == Some("09:30") {
            a.db.complete(item.id, item.revision, true)?;
        } else if t.contains("主线") {
            a.db.set_focus(&d.to_string(), 0, item.id, item.revision, "ai")?;
        }
    }
    a.refresh()?;
    u.window().set_size(slint::LogicalSize::new(850., 680.));
    let snap = u.window().take_snapshot()?;
    use std::io::Write;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(f, "P6\n{} {}\n255", snap.width(), snap.height())?;
    for p in snap.as_slice() {
        f.write_all(&[p.r, p.g, p.b])?
    }
    f.flush()?;
    Ok(())
}
