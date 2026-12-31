// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use chrono::Duration as Days;

pub fn refresh(a: &App, u: &DayWindow, selected: NaiveDate, now: NaiveDate) -> Result<()> {
    let mode = u.get_view_kind();
    if mode == 0 {
        return Ok(());
    }
    let week_start = selected - Days::days(selected.weekday().num_days_from_monday() as i64);
    let first = selected.with_day(1).context("invalid month")?;
    let base = first - Days::days(first.weekday().num_days_from_monday() as i64);
    if mode == 1 {
        let last = week_start + Days::days(6);
        let group: HashMap<_, _> =
            a.db.calendar_summary(&week_start.to_string(), &last.to_string(), 2)?
                .into_iter()
                .map(|entry| (entry.date.clone(), entry))
                .collect();
        let weekdays = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        let mut cells = vec![];
        let mut total = 0;
        for i in 0..7 {
            let d = week_start + Days::days(i);
            let tasks = group.get(&d.to_string());
            let count = tasks.map_or(0, |t| t.count);
            total += count;
            let summary = tasks
                .map(|ts| {
                    ts.samples
                        .iter()
                        .map(|t| {
                            format!(
                                "{}{}  {}",
                                if t.done { "· " } else { "" },
                                if t.time.is_none() {
                                    "全天".into()
                                } else {
                                    t.time_label()
                                },
                                t.title
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("   |   ")
                })
                .unwrap_or_else(|| "暂无安排".into());
            cells.push(WeekCell {
                iso: d.to_string().into(),
                day: format!("{}月{}日", d.month(), d.day()).into(),
                weekday: weekdays[i as usize].into(),
                summary: summary.into(),
                count: format!("{count} 项").into(),
                current: d == now,
                selected: d == selected,
            });
        }
        u.set_week_cells(ModelRc::new(VecModel::from(cells)));
        u.set_calendar_heading(
            format!(
                "{} / {} — {} / {}",
                week_start.month(),
                week_start.day(),
                last.month(),
                last.day()
            )
            .into(),
        );
        u.set_calendar_note(format!("周视图 · 共 {total} 项安排").into());
    } else if mode == 2 {
        let group: HashMap<_, _> =
            a.db.calendar_summary(&base.to_string(), &(base + Days::days(41)).to_string(), 1)?
                .into_iter()
                .map(|entry| (entry.date.clone(), entry))
                .collect();
        let mut cells = vec![];
        for i in 0..42 {
            let d = base + Days::days(i);
            let iso = d.to_string();
            let tasks = group.get(&iso);
            let count = tasks.map_or(0, |t| t.count);
            let label = tasks
                .and_then(|ts| ts.samples.first())
                .map(|t| format!("{}{}", if t.done { "· " } else { "" }, t.title))
                .unwrap_or_default();
            cells.push(MonthDay {
                day: d.day().to_string().into(),
                iso: iso.into(),
                row: (i / 7) as i32,
                col: (i % 7) as i32,
                active_month: d.month() == selected.month(),
                current: d == now,
                selected: d == selected,
                summary: label.into(),
                count: if count == 0 {
                    String::new().into()
                } else {
                    format!("{count} 项").into()
                },
            });
        }
        u.set_month_days(ModelRc::new(VecModel::from(cells)));
        u.set_calendar_heading(format!("{}年 {}月", selected.year(), selected.month()).into());
        u.set_calendar_note("月历 · 点击日期查看并调整任务".into());
    } else {
        let first = NaiveDate::from_ymd_opt(selected.year(), 1, 1).context("invalid year")?;
        let last = NaiveDate::from_ymd_opt(selected.year(), 12, 31).context("invalid year")?;
        let values: HashMap<_, _> =
            a.db.day_counts(&first.to_string(), &last.to_string())?
                .into_iter()
                .collect();
        let mut months = vec![];
        for m in 1..=12 {
            let f = NaiveDate::from_ymd_opt(selected.year(), m, 1).unwrap();
            let start = f - Days::days(f.weekday().num_days_from_monday() as i64);
            let mut n = 0;
            let dates = (0..42)
                .map(|i| {
                    let date = start + Days::days(i);
                    let iso = date.to_string();
                    let active = date.month() == m;
                    let count = if active {
                        *values.get(&iso).unwrap_or(&0)
                    } else {
                        0
                    };
                    n += count;
                    MiniDay {
                        label: if active {
                            date.day().to_string().into()
                        } else {
                            "".into()
                        },
                        row: (i / 7) as i32,
                        col: (i % 7) as i32,
                        marked: count > 0,
                        current: date == now && active,
                    }
                })
                .collect::<Vec<_>>();
            months.push(YearMonth {
                label: format!("{m}月").into(),
                iso: f.to_string().into(),
                row: ((m - 1) / 4) as i32,
                col: ((m - 1) % 4) as i32,
                current: now.year() == selected.year() && now.month() == m,
                count: format!("{n} 项").into(),
                days: ModelRc::new(VecModel::from(dates)),
            });
        }
        u.set_year_months(ModelRc::new(VecModel::from(months)));
        u.set_calendar_heading(format!("{}年", selected.year()).into());
        u.set_calendar_note(format!("全年概览 · {} 项安排", values.values().sum::<i64>()).into());
    }
    Ok(())
}
