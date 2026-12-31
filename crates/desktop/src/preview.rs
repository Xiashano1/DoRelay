// SPDX-License-Identifier: GPL-3.0-only
use super::*;
pub fn save(a: &Rc<App>, u: &DayWindow, path: &str) -> Result<()> {
    let d = Local::now().date_naive();
    a.day.set(d);
    for (t, c) in [
        ("梳理本周主线", Some("09:30-10:15")),
        ("把今天的主线交给 AI", None),
        ("留一点时间整理笔记", Some("17:00-18:30")),
        ("阅读技术资料", Some("14:00-14:45")),
        ("检查项目进度", Some("15:30")),
        ("整理明日安排", None),
    ] {
        let item = a.db.add(t, &d.to_string(), c)?;
        if c == Some("09:30-10:15") {
            a.db.complete(item.id, item.revision, true)?;
        } else if t.contains("主线") {
            a.db.set_focus(&d.to_string(), 0, item.id, item.revision, "ai")?;
        }
    }
    a.refresh()?;
    let args: Vec<_> = std::env::args().collect();
    if args
        .iter()
        .any(|x| x == "--preview-week" || x == "--preview-month" || x == "--preview-year")
    {
        for (offset, title, time) in [
            (-3, "整理周计划", "09:00-10:00"),
            (-2, "阅读资料", "14:00-15:30"),
            (-1, "复盘设计", "19:00-20:00"),
            (1, "准备下一阶段", "10:00-11:00"),
            (2, "项目讨论", "14:00"),
            (3, "自由时间", ""),
            (5, "代码检查", "16:00-17:00"),
            (8, "整理月度资料", "10:30"),
            (22, "检查进度", "09:30"),
        ] {
            a.db.add(
                title,
                &(d + chrono::Duration::days(offset)).to_string(),
                Some(time),
            )?;
        }
        if args.iter().any(|x| x == "--preview-year") {
            for m in 1..=12 {
                let day = NaiveDate::from_ymd_opt(d.year(), m, 12).unwrap();
                for i in 0..(m % 4 + 1) {
                    a.db.add(
                        "样例任务",
                        &(day + chrono::Duration::days(i.into())).to_string(),
                        None,
                    )?;
                }
            }
        }
        let view = if args.iter().any(|x| x == "--preview-year") {
            3
        } else if args.iter().any(|x| x == "--preview-month") {
            2
        } else {
            1
        };
        u.set_view_kind(view);
        a.refresh()?;
    }
    if args.iter().any(|x| x == "--preview-rose") {
        a.db.set_preference("accent_rgb", 0xbb708f)?;
        a.refresh()?;
    }
    if args.iter().any(|x| x == "--preview-dark") {
        a.db.set_preference("dark", 1)?;
        a.refresh()?;
    }
    if args.iter().any(|x| x == "--preview-settings") {
        u.set_settings_open(true);
        if args.iter().any(|x| x == "--preview-picker") {
            u.set_picker_open(true);
        }
    }
    if args.iter().any(|x| x == "--preview-edit") {
        use slint::Model;
        let task = u.get_tasks().row_data(0).context("missing preview task")?;
        u.invoke_begin_edit(task.id_text, task.rev_text);
    }
    let size = if args.iter().any(|x| x == "--preview-small") {
        slint::LogicalSize::new(790., 650.)
    } else {
        slint::LogicalSize::new(1000., 700.)
    };
    u.window().set_size(size);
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
