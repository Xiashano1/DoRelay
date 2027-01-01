// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use chrono::Duration as Days;

pub fn refresh(a: &App, u: &DayWindow, selected: NaiveDate, now: NaiveDate) -> Result<()> {
    let mode = u.get_view_kind();
    let design = u.global::<Design>();
    let english = design.get_english();
    let lang = ui_locale::from_flags(english, design.get_traditional());
    u.set_year_selected(selected.to_string().into());
    if !(1..=3).contains(&mode) {
        return Ok(());
    }
    let week_start = selected - Days::days(selected.weekday().num_days_from_monday() as i64);
    if mode == 1 {
        let last = week_start + Days::days(6);
        let all =
            a.db.list_range(&week_start.to_string(), &last.to_string())?;
        let show_completed = u.get_show_completed();
        let mut group: HashMap<String, Vec<Task>> = HashMap::new();
        for t in all.into_iter().filter(|t| show_completed || !t.done) {
            group.entry(t.date.clone()).or_default().push(t);
        }
        let weekdays = if english { ["Mon","Tue","Wed","Thu","Fri","Sat","Sun"] } else if lang==2 { ["週一","週二","週三","週四","週五","週六","週日"] } else { ["周一","周二","周三","周四","周五","周六","周日"] };
        let mut cells = vec![];
        let mut total = 0;
        let mut columns: Vec<Vec<WeekTask>> = vec![];
        for i in 0..7 {
            let d = week_start + Days::days(i);
            let iso = d.to_string();
            let tasks = group.remove(&iso).unwrap_or_default();
            let count = tasks.len();
            total += count;
            cells.push(WeekCell {
                iso: iso.clone().into(),
                day: if english { d.format("%b %d").to_string() } else { format!("{}月{}日", d.month(), d.day()) }.into(),
                weekday: weekdays[i as usize].into(),
                count: ui_locale::count(lang,count).into(),
                current: d == now,
                selected: d == selected,
            });
            columns.push(
                tasks
                    .into_iter()
                    .map(|t| {
                        let clock = ui_locale::clock(lang, t.time_label());
                        WeekTask {
                            iso: iso.clone().into(),
                            title: t.title.into(),
                            clock: clock.into(),
                            id_text: t.id.to_string().into(),
                            rev_text: t.revision.to_string().into(),
                            done: t.done,
                        }
                    })
                    .collect(),
            );
        }
        let rows = (0..columns.iter().map(Vec::len).max().unwrap_or(0))
            .map(|i| WeekRow {
                cells: ModelRc::new(VecModel::from(
                    columns
                        .iter()
                        .map(|col| col.get(i).cloned().unwrap_or_default())
                        .collect::<Vec<_>>(),
                )),
            })
            .collect::<Vec<_>>();
        u.set_week_cells(ModelRc::new(VecModel::from(cells)));
        u.set_week_rows(ModelRc::new(VecModel::from(rows)));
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
        u.set_calendar_note(if english { format!("Week view | {total} tasks") } else if lang==2 { format!("週檢視 · 共 {total} 項安排") } else { format!("周视图 · 共 {total} 项安排") }.into());
    } else if mode == 2 {
        let center = a.month_center.get();
        let first = center.checked_sub_months(Months::new(2)).unwrap();
        let mut blocks = Vec::new();
        for i in 0..5 {
            let month = first.checked_add_months(Months::new(i)).unwrap();
            let base = month - Days::days(month.weekday().num_days_from_monday() as i64);
            // Align by weekday but project only this month's dates and tasks.
            // Adjacent months are independent blocks, so spilling those dates
            // into the previous/next block duplicates content and click targets.
            let lo=month.max(NaiveDate::from_ymd_opt(1900,1,1).unwrap());
            let hi=(month.checked_add_months(Months::new(1)).unwrap()-Days::days(1)).min(NaiveDate::from_ymd_opt(2200,12,31).unwrap());
            let group:HashMap<_,_>=if lo<=hi {a.db.calendar_summary(&lo.to_string(),&hi.to_string(),1)?.into_iter().map(|entry|(entry.date.clone(),entry)).collect()}else{HashMap::new()};
            let mut cells = Vec::new();
            for j in 0..42 {
                let d = base + Days::days(j);
                let active=d.year()==month.year()&&d.month()==month.month()&&(1900..=2200).contains(&d.year());
                if !active{
                    cells.push(MonthDay{day:"".into(),iso:"".into(),row:(j/7) as i32,col:(j%7) as i32,
                        active_month:false,current:false,selected:false,summary:"".into(),count:"".into()});
                    continue;
                }
                let iso=d.to_string();
                let tasks=group.get(&iso);
                let count=tasks.map_or(0,|t|t.count);
                let label=tasks.and_then(|ts|ts.samples.first()).map(|t|format!("{}{}",if t.done{"✓ "}else{""},t.title)).unwrap_or_default();
                cells.push(MonthDay{
                    day:d.day().to_string().into(),iso:iso.into(),row:(j/7) as i32,col:(j%7) as i32,
                    active_month:true,current:d==now,selected:d==selected,
                    summary:label.into(),count:if count==0{String::new()}else{ui_locale::count(lang,count)}.into(),
                });
            }
            let days=ModelRc::new(VecModel::from(cells));
            if i==2 {u.set_month_days(days.clone());}
            let label = if english {month.format("%B %Y").to_string()} else {format!("{}年 {}月",month.year(),month.month())};
            blocks.push(MonthBlock{label:label.into(),iso:month.to_string().into(),current:month.year()==now.year()&&month.month()==now.month(),days});
        }
        u.set_month_blocks(ModelRc::new(VecModel::from(blocks)));
        u.set_calendar_heading(if english {center.format("%B %Y").to_string()} else {format!("{}年 {}月",center.year(),center.month())}.into());
        u.set_calendar_note(ui_locale::label(lang,"滚动浏览月份，点击选中日期","捲動瀏覽月份，點選日期","Scroll to browse months; click to select a day").into());
    } else {
        let stamp = a.db.change_stamp()?;
        let key = (selected.year(), now, stamp.0, stamp.1, lang);
        if let Some((cached, total)) = a.year_cache.get() {
            if cached == key {
                u.set_calendar_heading(if english {selected.year().to_string()}else{format!("{}年",selected.year())}.into());
                u.set_calendar_note(year_note(lang,total,selected).into());
                return Ok(());
            }
        }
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
            let mut dates = Vec::new();
            let mut marks = Vec::new();
            for i in 0..42 {
                let date = start + Days::days(i);
                if date.month() != m {
                    continue;
                }
                let count = *values.get(&date.to_string()).unwrap_or(&0);
                n += count;
                let item = MiniDay {
                    iso: date.to_string().into(),
                    label: date.day().to_string().into(),
                    row: (i / 7) as i32,
                    col: (i % 7) as i32,
                    marked: count > 0,
                    current: date == now,
                };
                if item.marked {
                    marks.push(item.clone());
                }
                dates.push(item);
            }
            months.push(YearMonth {
                label: if english {f.format("%B").to_string()}else{format!("{m}月")}.into(),
                iso: f.to_string().into(),
                row: ((m - 1) / 3) as i32,
                col: ((m - 1) % 3) as i32,
                current: now.year() == selected.year() && now.month() == m,
                count: ui_locale::count(lang,n).into(),
                days: ModelRc::new(VecModel::from(dates)),
                marks: ModelRc::new(VecModel::from(marks)),
            });
        }
        let rows = months
            .chunks(3)
            .map(|chunk| YearRow {
                months: ModelRc::new(VecModel::from(chunk.to_vec())),
            })
            .collect::<Vec<_>>();
        u.set_year_rows(ModelRc::new(VecModel::from(rows)));
        u.set_year_months(ModelRc::new(VecModel::from(months)));
        let total = values.values().sum::<i64>();
        a.year_cache.set(Some((key, total)));
        u.set_calendar_heading(if english {selected.year().to_string()}else{format!("{}年",selected.year())}.into());
        u.set_calendar_note(year_note(lang,total,selected).into());
    }
    Ok(())
}

fn year_note(lang:i64,total:i64,selected:NaiveDate)->String {
    if lang==1 { format!("Year overview | {total} tasks | Selected: {selected}") }
    else if lang==2 { format!("全年概覽 · {total} 項安排 · 已選日期 {selected}") }
    else { format!("全年概览 · {total} 项安排 · 已选日期 {selected}") }
}
