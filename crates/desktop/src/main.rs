// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
slint::include_modules!();
mod preview;
#[cfg(windows)]
mod windows;
use anyhow::{Context, Result};
use chrono::{Datelike, Local, Months, NaiveDate};
use dorelay_core::{db_path, parse_date, Store, Task};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};
struct App {
    ui: slint::Weak<DayWindow>,
    rem: slint::Weak<ReminderWindow>,
    db: Store,
    day: Cell<NaiveDate>,
    last_today: Cell<NaiveDate>,
    rem_task: RefCell<Option<Task>>,
    timer: Timer,
    version: Cell<i64>,
    last_info: RefCell<String>,
    test: bool,
}
impl App {
    fn info(&self, m: impl Into<String>) {
        let s = m.into();
        *self.last_info.borrow_mut() = s.clone();
        if let Some(u) = self.ui.upgrade() {
            u.set_info(s.into())
        }
    }
    fn report(&self, r: Result<()>) {
        if let Err(e) = r {
            self.info(e.to_string());
        }
    }
    fn refresh(self: &Rc<Self>) -> Result<()> {
        let u = self.ui.upgrade().context("窗口已关闭")?;
        let selected = self.day.get();
        let now = Local::now().date_naive();
        let iso = selected.to_string();
        let month = selected.with_day(1).unwrap();
        let base = month - chrono::Duration::days(month.weekday().num_days_from_monday() as i64);
        let counts: HashMap<_, _> = self
            .db
            .day_counts(
                &base.to_string(),
                &(base + chrono::Duration::days(41)).to_string(),
            )?
            .into_iter()
            .collect();
        let dates = (0..42)
            .map(|i| {
                let d = base + chrono::Duration::days(i);
                let s = d.to_string();
                DateCell {
                    day: d.day().to_string().into(),
                    iso: s.clone().into(),
                    row: (i / 7) as i32,
                    col: (i % 7) as i32,
                    selected: d == selected,
                    current: d == now,
                    active_month: d.month() == selected.month(),
                    marked: counts.contains_key(&s),
                }
            })
            .collect::<Vec<_>>();
        u.set_days(ModelRc::new(VecModel::from(dates)));
        u.set_month_label(format!("{}年{}月", selected.year(), selected.month()).into());
        let wk = ["一", "二", "三", "四", "五", "六", "日"]
            [selected.weekday().num_days_from_monday() as usize];
        let prefix = if selected == now { "今天  ·  " } else { "" };
        u.set_selected_label(
            format!("{prefix}{}月{}日  周{wk}", selected.month(), selected.day()).into(),
        );
        let focus = self.db.focus_overview(&iso)?;
        let current = focus.current.as_ref();
        let chosen = current.or(focus.next.as_ref());
        let title = chosen.map(|t| t.title.clone()).unwrap_or_else(|| {
            if focus.context == "today" {
                "现在没有待办".into()
            } else {
                "这一天没有待办".into()
            }
        });
        let label = if current.is_some() {
            match focus.current_source {
                "ai" => "现在该做 · AI 指定",
                "manual" => "现在该做 · 手动主线",
                _ => "现在该做 · 自动排序",
            }
        } else if focus.context == "today" && chosen.is_some() {
            "等待开始 · 下一安排"
        } else if focus.context == "future" {
            "当天计划 · 尚未开始"
        } else if focus.context == "past" {
            "历史日期 · 未完成"
        } else {
            "现在该做"
        };
        u.set_main_title(title.into());
        u.set_main_label(label.into());
        u.set_main_id(current.map(|t| t.id.to_string()).unwrap_or_default().into());
        u.set_main_rev(
            current
                .map(|t| t.revision.to_string())
                .unwrap_or_default()
                .into(),
        );
        let next_line = if let Some(t) = focus.next.as_ref() {
            if current.is_some() {
                let time = if focus.next_kind == "scheduled" {
                    format!("{} 开始", t.time.as_deref().unwrap_or(""))
                } else {
                    "已可做".into()
                };
                format!("下一件  ·  {}   {}", t.title, time)
            } else if focus.next_kind == "scheduled" {
                format!("{} 开始，不必现在做", t.time.as_deref().unwrap_or(""))
            } else {
                format!("计划时间：{}", t.time.as_deref().unwrap_or("全天"))
            }
        } else if current.is_some() {
            "完成这一件，今天就清空了。".into()
        } else {
            "可以先休息一下，或添加新的安排。".into()
        };
        u.set_next_line(next_line.into());
        let pin_label = focus
            .pin
            .as_ref()
            .map(|p| {
                format!(
                    "{}：{}{}",
                    if p.source == "ai" {
                        "AI 指定主线"
                    } else {
                        "手动主线"
                    },
                    p.task.title,
                    p.task
                        .time
                        .as_ref()
                        .map(|s| format!(" · {s}"))
                        .unwrap_or_default()
                )
            })
            .unwrap_or_default();
        u.set_pin_label(pin_label.into());
        u.set_pin_id(
            focus
                .pin
                .as_ref()
                .map(|p| p.task.id.to_string())
                .unwrap_or_default()
                .into(),
        );
        u.set_focus_rev(focus.focus_revision.to_string().into());
        let next_tick = focus
            .upcoming
            .as_ref()
            .and_then(|t| t.due_at)
            .map(|t| (t - Local::now().timestamp()).clamp(1, 60))
            .unwrap_or(60);
        let tasks = self.db.list(&iso)?;
        let done = tasks.iter().filter(|t| t.done).count();
        u.set_stats(format!("{} 项待办    /    {} 项已完成", tasks.len() - done, done).into());
        u.set_is_empty(tasks.is_empty());
        u.set_progress(if tasks.is_empty() {
            0.0
        } else {
            done as f32 / tasks.len() as f32
        });
        u.set_can_undo(self.db.has_ui_undo()?);
        u.set_tasks(ModelRc::new(VecModel::from(
            tasks
                .into_iter()
                .map(|t| TaskCard {
                    title: t.title.into(),
                    clock: t.time.unwrap_or_default().into(),
                    id_text: t.id.to_string().into(),
                    rev_text: t.revision.to_string().into(),
                    done: t.done,
                })
                .collect::<Vec<_>>(),
        )));
        self.version.set(self.db.change_version()?);
        if self.test || !cfg!(windows) {
            self.check_reminder()
        } else {
            // Only while the UI exists: a future task becomes ready even without user activity.
            let weak = Rc::downgrade(self);
            self.timer.start(
                TimerMode::SingleShot,
                Duration::from_secs(next_tick as u64),
                move || {
                    if let Some(a) = weak.upgrade() {
                        let today = Local::now().date_naive();
                        let previous = a.last_today.replace(today);
                        if previous != today && a.day.get() == previous {
                            a.day.set(today);
                        }
                        a.report(a.refresh());
                    }
                },
            );
            Ok(())
        }
    }
    fn check_reminder(self: &Rc<Self>) -> Result<()> {
        let now = Local::now().timestamp();
        let due = self.db.earliest_due(now)?;
        let active = self.rem_task.borrow().as_ref().map(|t| (t.id, t.revision));
        if active != due.as_ref().map(|t| (t.id, t.revision)) {
            if let Some(w) = self.rem.upgrade() {
                if let Some(t) = due.as_ref() {
                    w.set_title_text(t.title.clone().into());
                    w.set_when_text(
                        format!(
                            "计划时间  {}  {}",
                            t.date,
                            t.time.clone().unwrap_or_default()
                        )
                        .into(),
                    );
                    if !self.test {
                        w.show()?;
                    }
                } else if !self.test {
                    w.hide()?;
                }
            }
            *self.rem_task.borrow_mut() = due;
        }
        if !self.test {
            let next = self
                .db
                .next_due()?
                .map(|d| if d <= now { 60 } else { (d - now).min(60) })
                .unwrap_or(60)
                .max(1);
            let w = Rc::downgrade(self);
            self.timer.start(
                TimerMode::SingleShot,
                Duration::from_secs(next as u64),
                move || {
                    if let Some(a) = w.upgrade() {
                        let today = Local::now().date_naive();
                        let prev = a.last_today.replace(today);
                        let r = if today != prev
                            || a.db.change_version().ok() != Some(a.version.get())
                        {
                            if today != prev && a.day.get() == prev {
                                a.day.set(today)
                            }
                            a.refresh()
                        } else {
                            a.check_reminder()
                        };
                        a.report(r)
                    }
                },
            );
        }
        Ok(())
    }
    fn rem_action(self: &Rc<Self>, op: u8) -> Result<()> {
        let t = self.rem_task.borrow().clone().context("没有待处理的提醒")?;
        match op {
            0 => {
                self.db.complete(t.id, t.revision, true)?;
                self.info("已完成任务");
            }
            1 => {
                self.db.snooze(t.id, t.revision, 10)?;
                self.info("已推迟 10 分钟");
            }
            _ => {
                self.db.acknowledge(t.id, t.revision)?;
                self.info("已收起提醒，任务仍未完成");
            }
        }
        self.refresh()
    }
    fn reset_edit(&self) {
        if let Some(u) = self.ui.upgrade() {
            u.set_edit_id("".into());
            u.set_edit_rev("".into());
            u.set_draft_title("".into());
            u.set_draft_time("".into());
        }
    }
    fn events(self: &Rc<Self>, u: &DayWindow, r: &ReminderWindow) {
        let a = self.clone();
        u.on_refresh(move || a.report(a.refresh()));
        let a = self.clone();
        u.on_add(move |text, clock| {
            let res = (|| {
                a.db.add(
                    text.as_str(),
                    &a.day.get().to_string(),
                    Some(clock.as_str()),
                )?;
                if let Some(u) = a.ui.upgrade() {
                    u.set_draft_title("".into());
                    u.set_draft_time("".into());
                }
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("已添加到当天计划");
                a.refresh()
            })();
            a.report(res)
        });
        let a = self.clone();
        u.on_toggle(move |id, rev, done| {
            let res = (|| {
                a.db.complete_from_ui(id.parse()?, rev.parse()?, done)?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info(if done {
                    "已完成，点勾可撤销"
                } else {
                    "已恢复为待办"
                });
                a.refresh()
            })();
            a.report(res)
        });
        let a = self.clone();
        u.on_pin_task(move |id, rev, focus_rev| {
            let result = (|| {
                a.db.set_focus(
                    &a.day.get().to_string(),
                    focus_rev.parse()?,
                    id.parse()?,
                    rev.parse()?,
                    "manual",
                )?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("已指定当天主线，可随时取消");
                a.refresh()
            })();
            a.report(result)
        });
        let a = self.clone();
        u.on_clear_priority(move |focus_rev| {
            let result = (|| {
                a.db.clear_focus(&a.day.get().to_string(), focus_rev.parse()?)?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("已恢复自动排序");
                a.refresh()
            })();
            a.report(result)
        });
        let a = self.clone();
        u.on_snooze_focus(move |id, rev| {
            let result = (|| {
                a.db.snooze_from_ui(id.parse()?, rev.parse()?, 10)?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("主线已推迟 10 分钟，可撤销");
                a.refresh()
            })();
            a.report(result)
        });
        let a = self.clone();
        u.on_begin_edit(move |id, rev| {
            let res = (|| {
                let t = a.db.one(id.parse()?)?;
                anyhow::ensure!(t.revision == rev.parse::<i64>()?, "任务已更新，请重新选择");
                let u = a.ui.upgrade().context("界面已关闭")?;
                u.set_edit_id(id);
                u.set_edit_rev(rev);
                u.set_draft_title(t.title.into());
                u.set_draft_time(t.time.unwrap_or_default().into());
                a.info("正在修改任务，留空时间表示不提醒");
                Ok(())
            })();
            a.report(res)
        });
        let a = self.clone();
        u.on_save_edit(move |id, rev, title, clock| {
            let res = (|| {
                a.db.edit_from_ui(id.parse()?, rev.parse()?, title.as_str(), clock.as_str())?;
                a.reset_edit();
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("已保存修改，可撤销");
                a.refresh()
            })();
            a.report(res)
        });
        let a = self.clone();
        u.on_cancel_edit(move || {
            a.reset_edit();
            a.info("已取消修改");
        });
        let a = self.clone();
        u.on_undo_edit(move || {
            let res = (|| {
                let restored = a.db.undo_ui()?;
                a.reset_edit();
                a.day.set(parse_date(&restored.date)?);
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("已撤销上一次本机面板的修改");
                a.refresh()
            })();
            a.report(res)
        });
        let a = self.clone();
        u.on_select_day(move |s| {
            let res = (|| {
                a.reset_edit();
                a.day.set(parse_date(s.as_str())?);
                a.refresh()
            })();
            a.report(res)
        });
        let a = self.clone();
        u.on_today(move || {
            a.reset_edit();
            a.day.set(Local::now().date_naive());
            a.report(a.refresh())
        });
        let a = self.clone();
        u.on_month_shift(move |i| {
            let m = a.day.get().with_day(1).unwrap();
            let n = if i < 0 {
                m.checked_sub_months(Months::new(1))
            } else {
                m.checked_add_months(Months::new(1))
            };
            if let Some(d) = n.filter(|d| (1900..=2200).contains(&d.year())) {
                a.reset_edit();
                a.day.set(d);
                a.report(a.refresh())
            }
        });
        let a = self.clone();
        u.on_hide_panel(move || {
            if let Some(u) = a.ui.upgrade() {
                let _ = u.hide();
            }
        });
        let weak = u.as_weak();
        u.on_hotkey(move || {
            if let Some(u) = weak.upgrade() {
                if u.window().is_visible() {
                    let _ = u.hide();
                } else {
                    u.set_entered(false);
                    let _ = u.show();
                    u.invoke_refresh();
                    let w = u.as_weak();
                    Timer::single_shot(Duration::from_millis(1), move || {
                        if let Some(u) = w.upgrade() {
                            u.set_entered(true)
                        }
                    });
                }
            }
        });
        u.on_quit(|| {
            let _ = slint::quit_event_loop();
        });
        u.window()
            .on_close_requested(|| CloseRequestResponse::HideWindow);
        let a = self.clone();
        r.on_done(move || {
            let res = a.rem_action(0);
            a.report(res)
        });
        let a = self.clone();
        r.on_snooze(move || {
            let res = a.rem_action(1);
            a.report(res)
        });
        let a = self.clone();
        r.on_dismiss(move || {
            let res = a.rem_action(2);
            a.report(res)
        });
        let a = self.clone();
        r.window().on_close_requested(move || {
            let w = Rc::downgrade(&a);
            Timer::single_shot(Duration::from_millis(1), move || {
                if let Some(a) = w.upgrade() {
                    let res = a.rem_action(2);
                    a.report(res)
                }
            });
            CloseRequestResponse::HideWindow
        });
    }
}
fn run() -> Result<()> {
    // Only the current process and its children are affected; never alter Windows settings.
    // OpenGL can be selected after quitting an existing host. The default avoids waking a dGPU.
    if std::env::args().any(|x| x == "--gpu") {
        std::env::set_var("SLINT_BACKEND", "winit-femtovg");
    } else if std::env::args().any(|x| x == "--software")
        || std::env::var_os("SLINT_BACKEND").is_none()
    {
        std::env::set_var("SLINT_BACKEND", "winit-software");
    }
    let path = db_path();
    let preview = std::env::args().skip_while(|a| a != "--preview").nth(1);
    let test = preview.is_some() || std::env::args().any(|a| a == "--self-check");
    let hidden = std::env::args().any(|a| a == "--background");
    #[cfg(windows)]
    if !test {
        let argv: Vec<_> = std::env::args().collect();
        if let Some(i) = argv.iter().position(|x| x == "--reminder") {
            let id = argv.get(i + 1).context("缺少任务编号")?.parse::<i64>()?;
            let rev = argv.get(i + 2).context("缺少任务版本")?.parse::<i64>()?;
            return windows::reminder(id, rev);
        }
        if !argv.iter().any(|x| x == "--panel") {
            return windows::host(&path, hidden);
        }
    }
    let db = if test {
        Store::memory()?
    } else {
        Store::open(&path)?
    };
    let u = DayWindow::new()?;
    let r = ReminderWindow::new()?;
    let d = Local::now().date_naive();
    let a = Rc::new(App {
        ui: u.as_weak(),
        rem: r.as_weak(),
        db,
        day: Cell::new(d),
        last_today: Cell::new(d),
        rem_task: RefCell::new(None),
        timer: Timer::default(),
        version: Cell::new(0),
        last_info: RefCell::new(String::new()),
        test,
    });
    a.events(&u, &r);
    a.info("时间可留空；设置 HH:MM 即可到点提醒");
    a.refresh()?;
    if let Some(path) = preview {
        return preview::save(&a, &u, &path);
    }
    if test {
        use slint::Model;
        anyhow::ensure!(u.get_days().row_count() == 42 && u.get_is_empty());
        u.invoke_add("DoRelay smoke".into(), "".into());
        anyhow::ensure!(u.get_tasks().row_count() == 1 && !u.get_is_empty());
        let t = u.get_tasks().row_data(0).unwrap();
        anyhow::ensure!(u.get_main_id() == t.id_text);
        u.invoke_pin_task(t.id_text.clone(), t.rev_text.clone(), u.get_focus_rev());
        anyhow::ensure!(u.get_pin_id() == t.id_text && u.get_main_label().contains("手动主线"));
        u.invoke_clear_priority(u.get_focus_rev());
        anyhow::ensure!(u.get_pin_id().is_empty());
        u.invoke_snooze_focus(t.id_text.clone(), t.rev_text.clone());
        anyhow::ensure!(u.get_main_id().is_empty());
        u.invoke_undo_edit();
        let t = u.get_tasks().row_data(0).unwrap();
        anyhow::ensure!(u.get_main_id() == t.id_text);
        u.invoke_toggle(t.id_text, t.rev_text, true);
        anyhow::ensure!(u.get_tasks().row_data(0).unwrap().done);
        anyhow::ensure!(u.get_can_undo());
        u.invoke_undo_edit();
        let t = u.get_tasks().row_data(0).unwrap();
        anyhow::ensure!(!t.done);
        u.invoke_begin_edit(t.id_text, t.rev_text);
        anyhow::ensure!(u.get_draft_title() == "DoRelay smoke");
        u.invoke_save_edit(
            u.get_edit_id(),
            u.get_edit_rev(),
            "Edited".into(),
            "".into(),
        );
        anyhow::ensure!(u.get_tasks().row_data(0).unwrap().title == "Edited");
        u.invoke_undo_edit();
        anyhow::ensure!(u.get_tasks().row_data(0).unwrap().title == "DoRelay smoke");
        let past = "2020-01-01";
        a.db.add("测试提醒", past, Some("08:00"))?;
        a.refresh()?;
        anyhow::ensure!(r.get_title_text() == "测试提醒");
        r.invoke_snooze();
        anyhow::ensure!(a.rem_task.borrow().is_none());
        u.invoke_select_day(past.into());
        anyhow::ensure!(u.get_is_empty());
        return Ok(());
    }
    #[cfg(windows)]
    {
        windows::panel_events(&u, &path)?;
        let weak = u.as_weak();
        u.on_hide_panel(move || {
            if let Some(u) = weak.upgrade() {
                if u.get_closing() {
                    return;
                }
                u.set_closing(true);
                u.set_entered(false);
                Timer::single_shot(Duration::from_millis(180), || {
                    let _ = slint::quit_event_loop();
                });
            }
        });
        let owner = path.clone();
        u.on_quit(move || {
            windows::signal(&owner, "quit");
            let _ = slint::quit_event_loop();
        });
        let weak = u.as_weak();
        u.window().on_close_requested(move || {
            if let Some(u) = weak.upgrade() {
                u.invoke_hide_panel();
            }
            CloseRequestResponse::KeepWindowShown
        });
        if std::env::args().any(|x| x == "--hotkey-busy") {
            a.info("快捷键已被占用；可点击托盘图标呼出面板");
        }
        u.set_entered(false);
        u.show()?;
        let w = u.as_weak();
        Timer::single_shot(Duration::from_millis(8), move || {
            if let Some(u) = w.upgrade() {
                u.set_entered(true);
            }
        });
        slint::run_event_loop_until_quit()?;
    }
    #[cfg(not(windows))]
    {
        if !hidden {
            u.show()?;
        }
        slint::run_event_loop_until_quit()?;
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        let msg = format!("DoRelay 启动失败：{e:#}");
        eprintln!("{msg}");
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
            if !std::env::args().any(|s| s == "--self-check" || s == "--preview") {
                let t: Vec<_> = msg.encode_utf16().chain(Some(0)).collect();
                let cap: Vec<_> = "DoRelay".encode_utf16().chain(Some(0)).collect();
                unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        t.as_ptr(),
                        cap.as_ptr(),
                        MB_OK | MB_ICONERROR,
                    );
                }
            }
        }
        std::process::exit(1)
    }
}
