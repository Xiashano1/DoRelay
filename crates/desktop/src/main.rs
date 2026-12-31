// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
slint::include_modules!();
mod calendar;
mod preview;
mod theme;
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
    next_transition: Cell<Option<i64>>,
    last_refresh_at: Cell<i64>,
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
        // Capture before reading, so an external write during this refresh is not lost.
        let data_version = self.db.change_version()?;
        let prefs = self.db.preferences()?;
        u.set_maximized(u.window().is_maximized());
        u.global::<Design>().set_dark(prefs.dark);
        u.global::<Design>()
            .set_reduced_motion(prefs.reduced_motion);
        let colors = theme::colors(prefs.accent_rgb, prefs.dark);
        u.global::<Design>().set_accent(colors.accent);
        u.global::<Design>().set_button_fill(colors.accent);
        u.global::<Design>().set_accent_ink(colors.ink);
        u.global::<Design>().set_accent_soft(colors.soft);
        u.global::<Design>().set_active_border(colors.border);
        u.global::<Design>().set_chosen_color(colors.raw);
        u.global::<Design>().set_tint(colors.tint);
        u.global::<Design>().set_glow(colors.glow);
        let hex = format!("#{:06X}", prefs.accent_rgb);
        if u.get_current_hex().as_str() != hex {
            u.set_current_hex(hex.clone().into());
            u.set_custom_hex(hex.into());
            u.set_red(colors.raw.red() as f32);
            u.set_green(colors.raw.green() as f32);
            u.set_blue(colors.raw.blue() as f32);
        }
        u.set_show_completed(prefs.show_completed);
        u.set_snooze_minutes(prefs.snooze_minutes as i32);
        u.set_snooze_label(format!("推迟 {} 分钟", prefs.snooze_minutes).into());
        if let Some(r) = self.rem.upgrade() {
            r.global::<Design>().set_dark(prefs.dark);
            r.global::<Design>()
                .set_reduced_motion(prefs.reduced_motion);
            r.global::<Design>().set_accent(colors.accent);
            r.global::<Design>().set_button_fill(colors.accent);
            r.global::<Design>().set_accent_ink(colors.ink);
            r.global::<Design>().set_accent_soft(colors.soft);
            r.global::<Design>().set_active_border(colors.border);
            r.set_snooze_label(format!("推迟 {} 分钟", prefs.snooze_minutes).into());
        }
        let selected = self.day.get();
        let now = Local::now().date_naive();
        calendar::refresh(self, &u, selected, now)?;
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
        let (tasks, focus) = self.db.daily_snapshot(&iso)?;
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
        self.next_transition.set(if selected == now {
            focus.upcoming.as_ref().and_then(|t| t.due_at)
        } else {
            None
        });
        let done = tasks.iter().filter(|t| t.done).count();
        u.set_stats(format!("{} 项待办    /    {} 项已完成", tasks.len() - done, done).into());
        u.set_pending_count((tasks.len() - done) as i32);
        u.set_completed_count(done as i32);
        let hidden = if prefs.show_completed { 0 } else { done };
        u.set_hidden_completed(hidden as i32);
        u.set_is_empty(tasks.len() == hidden);
        u.set_progress(if tasks.is_empty() {
            0.0
        } else {
            done as f32 / tasks.len() as f32
        });
        u.set_can_undo(self.db.has_ui_undo()?);
        u.set_tasks(ModelRc::new(VecModel::from(
            tasks
                .into_iter()
                .filter(|t| prefs.show_completed || !t.done)
                .map(|t| {
                    let clock = t.time_label();
                    TaskCard {
                        title: t.title.into(),
                        clock: clock.into(),
                        id_text: t.id.to_string().into(),
                        rev_text: t.revision.to_string().into(),
                        done: t.done,
                    }
                })
                .collect::<Vec<_>>(),
        )));
        self.version.set(data_version);
        self.last_refresh_at.set(Local::now().timestamp());
        self.last_today.set(now);
        if self.test || !cfg!(windows) {
            self.check_reminder()
        } else {
            self.arm_poll();
            Ok(())
        }
    }
    fn arm_poll(self: &Rc<Self>) {
        let now = Local::now().timestamp();
        let seconds = self
            .next_transition
            .get()
            .map(|t| (t - now).clamp(1, 60))
            .unwrap_or(60);
        let weak = Rc::downgrade(self);
        self.timer.start(
            TimerMode::SingleShot,
            Duration::from_secs(seconds as u64),
            move || {
                if let Some(a) = weak.upgrade() {
                    a.report(a.poll_panel());
                }
            },
        );
    }
    fn poll_panel(self: &Rc<Self>) -> Result<()> {
        if self.test || !cfg!(windows) {
            return self.refresh();
        }
        // Arm first so a transient database error cannot stop future updates.
        self.arm_poll();
        let now = Local::now();
        let today = now.date_naive();
        let previous = self.last_today.get();
        if previous != today && self.day.get() == previous {
            self.day.set(today);
        }
        let due = self
            .next_transition
            .get()
            .is_some_and(|t| t <= now.timestamp());
        if previous != today
            || due
            || now.timestamp() < self.last_refresh_at.get()
            || self.db.change_version()? != self.version.get()
        {
            self.refresh()
        } else {
            if let Some(u) = self.ui.upgrade() {
                u.set_maximized(u.window().is_maximized());
            }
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
                let mins = self.db.preferences()?.snooze_minutes;
                self.db.snooze(t.id, t.revision, mins)?;
                self.info(format!("已推迟 {mins} 分钟"));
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
            u.set_draft_date("".into());
            u.set_draft_title("".into());
            u.set_draft_time("".into());
        }
    }
    fn events(self: &Rc<Self>, u: &DayWindow, r: &ReminderWindow) {
        let a = self.clone();
        u.on_refresh(move || a.report(a.poll_panel()));
        let a = self.clone();
        u.on_apply_rgb(move |r, g, b| {
            let result = (|| {
                let value = ((r.round().clamp(0., 255.) as i64) << 16)
                    | ((g.round().clamp(0., 255.) as i64) << 8)
                    | (b.round().clamp(0., 255.) as i64);
                a.db.set_preference("accent_rgb", value)?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("主题色已保存");
                a.refresh()
            })();
            a.report(result)
        });
        let a = self.clone();
        u.on_apply_accent(move |hex| {
            let result = (|| {
                let h = hex.trim().trim_start_matches('#');
                anyhow::ensure!(
                    h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()),
                    "请输入 #RRGGBB 格式颜色，例如 #6578BD"
                );
                let color = i64::from_str_radix(h, 16)?;
                a.db.set_preference("accent_rgb", color)?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("主题色已保存");
                a.refresh()
            })();
            a.report(result);
        });
        let a = self.clone();
        u.on_open_view(move |mode| {
            if let Some(u) = a.ui.upgrade() {
                a.reset_edit();
                u.set_settings_open(false);
                u.set_view_kind(mode.clamp(0, 3));
                a.day.set(Local::now().date_naive());
                a.report(a.refresh());
            }
        });
        let a = self.clone();
        u.on_shift_view(move |step| {
            let result = (|| {
                let u = a.ui.upgrade().context("window closed")?;
                let direction = if step < 0 { -1 } else { 1 };
                let d = a.day.get();
                let next = match u.get_view_kind() {
                    1 => d.checked_add_signed(chrono::Duration::days(7 * direction)),
                    2 => {
                        if direction < 0 {
                            d.checked_sub_months(Months::new(1))
                        } else {
                            d.checked_add_months(Months::new(1))
                        }
                    }
                    3 => {
                        if direction < 0 {
                            d.checked_sub_months(Months::new(12))
                        } else {
                            d.checked_add_months(Months::new(12))
                        }
                    }
                    _ => d.checked_add_signed(chrono::Duration::days(direction)),
                }
                .context("日期超出范围")?;
                anyhow::ensure!(
                    (1900..=2200).contains(&next.year()),
                    "日期范围 1900–2200 年"
                );
                a.day.set(next);
                a.refresh()
            })();
            a.report(result);
        });
        let a = self.clone();
        u.on_open_month(move |iso| {
            let result = (|| {
                let u = a.ui.upgrade().context("window closed")?;
                a.reset_edit();
                a.day.set(parse_date(iso.as_str())?);
                u.set_view_kind(2);
                u.set_settings_open(false);
                a.refresh()
            })();
            a.report(result);
        });
        let a = self.clone();
        u.on_change_preference(move |key, value| {
            let result = (|| {
                a.db.set_preference(key.as_str(), value as i64)?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info("设置已保存");
                a.refresh()
            })();
            a.report(result)
        });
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
                let mins = a.db.preferences()?.snooze_minutes;
                a.db.snooze_from_ui(id.parse()?, rev.parse()?, mins)?;
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info(format!("主线已推迟 {mins} 分钟，可撤销"));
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
                let clock = t.time_label();
                u.set_draft_title(t.title.into());
                u.set_draft_date(t.date.into());
                u.set_draft_time(clock.into());
                a.info("可以调整日期和时间；时间留空表示不提醒");
                Ok(())
            })();
            a.report(res)
        });
        let a = self.clone();
        u.on_save_edit(move |id, rev, title, date, clock| {
            let res = (|| {
                let destination = parse_date(date.trim())?;
                anyhow::ensure!(
                    (1900..=2200).contains(&destination.year()),
                    "日期范围 1900–2200 年"
                );
                a.db.edit_on_day_from_ui(
                    id.parse()?,
                    rev.parse()?,
                    title.as_str(),
                    &destination.to_string(),
                    clock.as_str(),
                )?;
                a.day.set(destination);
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
                if let Some(u) = a.ui.upgrade() {
                    u.set_view_kind(0);
                    u.set_settings_open(false);
                }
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
    u.set_app_version(env!("CARGO_PKG_VERSION").into());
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
        next_transition: Cell::new(None),
        last_refresh_at: Cell::new(0),
        last_info: RefCell::new(String::new()),
        test,
    });
    a.events(&u, &r);
    a.info("时间可留空；支持 HH:MM 或 HH:MM-HH:MM");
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
        u.set_settings_open(true);
        u.invoke_change_preference("dark".into(), 1);
        u.invoke_change_preference("reduced_motion".into(), 1);
        u.invoke_change_preference("show_completed".into(), 0);
        u.invoke_change_preference("snooze_minutes".into(), 15);
        anyhow::ensure!(
            u.global::<Design>().get_dark() && u.global::<Design>().get_reduced_motion()
        );
        anyhow::ensure!(
            u.get_tasks().row_count() == 0 && u.get_hidden_completed() == 1 && u.get_is_empty()
        );
        anyhow::ensure!(u.get_snooze_minutes() == 15 && r.get_snooze_label().contains("15"));
        u.invoke_change_preference("show_completed".into(), 1);
        anyhow::ensure!(u.get_tasks().row_count() == 1);
        u.invoke_apply_accent("#CC7755".into());
        anyhow::ensure!(
            a.db.preferences()?.accent_rgb == 0xcc7755 && u.get_current_hex() == "#CC7755"
        );
        u.invoke_apply_rgb(255., 0., 25.);
        anyhow::ensure!(a.db.preferences()?.accent_rgb == 0xff0019);
        u.invoke_apply_accent("#CC7755".into());
        u.invoke_apply_accent("invalid".into());
        anyhow::ensure!(a.db.preferences()?.accent_rgb == 0xcc7755);
        u.set_settings_open(false);
        u.invoke_open_view(1);
        anyhow::ensure!(u.get_week_cells().row_count() == 7);
        u.invoke_shift_view(1);
        anyhow::ensure!((a.day.get() - d).num_days() == 7);
        u.invoke_open_view(2);
        anyhow::ensure!(u.get_month_days().row_count() == 42);
        u.invoke_open_view(3);
        anyhow::ensure!(u.get_year_months().row_count() == 12);
        let month = u.get_year_months().row_data(0).unwrap();
        u.invoke_open_month(month.iso);
        anyhow::ensure!(u.get_view_kind() == 2 && a.day.get().month() == 1);
        u.invoke_open_view(0);
        anyhow::ensure!(a.day.get() == d);
        u.invoke_undo_edit();
        let t = u.get_tasks().row_data(0).unwrap();
        anyhow::ensure!(!t.done);
        u.invoke_begin_edit(t.id_text, t.rev_text);
        anyhow::ensure!(u.get_draft_title() == "DoRelay smoke");
        u.invoke_save_edit(
            u.get_edit_id(),
            u.get_edit_rev(),
            "Edited".into(),
            u.get_draft_date(),
            "".into(),
        );
        anyhow::ensure!(u.get_tasks().row_data(0).unwrap().title == "Edited");
        u.invoke_undo_edit();
        anyhow::ensure!(u.get_tasks().row_data(0).unwrap().title == "DoRelay smoke");
        let t = u.get_tasks().row_data(0).unwrap();
        u.invoke_begin_edit(t.id_text.clone(), t.rev_text);
        let tomorrow = d.succ_opt().context("cannot select tomorrow")?.to_string();
        u.invoke_save_edit(
            u.get_edit_id(),
            u.get_edit_rev(),
            "Moved".into(),
            "2027-02-30".into(),
            "".into(),
        );
        anyhow::ensure!(u.get_edit_id() == t.id_text && a.day.get() == d);
        u.invoke_save_edit(
            u.get_edit_id(),
            u.get_edit_rev(),
            "Moved".into(),
            tomorrow.clone().into(),
            "09:30".into(),
        );
        anyhow::ensure!(a.day.get().to_string() == tomorrow);
        anyhow::ensure!(u.get_tasks().row_data(0).unwrap().title == "Moved");
        anyhow::ensure!(u.get_tasks().row_data(0).unwrap().id_text == t.id_text);
        u.invoke_undo_edit();
        anyhow::ensure!(
            a.day.get() == d && u.get_tasks().row_data(0).unwrap().title == "DoRelay smoke"
        );
        let past = "2020-01-01";
        a.db.add("测试提醒", past, Some("08:00"))?;
        a.refresh()?;
        anyhow::ensure!(r.get_title_text() == "测试提醒");
        let reminder_id = a.rem_task.borrow().as_ref().unwrap().id;
        let before = Local::now().timestamp();
        r.invoke_snooze();
        anyhow::ensure!(a.rem_task.borrow().is_none());
        anyhow::ensure!(
            (before + 899..=before + 905).contains(&a.db.one(reminder_id)?.due_at.unwrap())
        );
        u.invoke_select_day(past.into());
        anyhow::ensure!(u.get_is_empty());
        return Ok(());
    }
    #[cfg(windows)]
    {
        windows::panel_events(&u, &path)?;
        use slint::winit_030::{winit::window::ResizeDirection, WinitWindowAccessor};
        let weak = u.as_weak();
        u.on_window_minimize(move || {
            if let Some(u) = weak.upgrade() {
                u.window().set_minimized(true);
            }
        });
        let weak = u.as_weak();
        u.on_window_maximize(move || {
            if let Some(u) = weak.upgrade() {
                let v = !u.window().is_maximized();
                u.window().set_maximized(v);
                u.set_maximized(v);
            }
        });
        let weak = u.as_weak();
        u.on_window_drag(move || {
            if let Some(u) = weak.upgrade() {
                u.window().with_winit_window(|w| {
                    let _ = w.drag_window();
                });
            }
        });
        let weak = u.as_weak();
        u.on_window_resize(move |edge| {
            if let Some(u) = weak.upgrade() {
                let dir = [
                    ResizeDirection::West,
                    ResizeDirection::East,
                    ResizeDirection::North,
                    ResizeDirection::South,
                    ResizeDirection::NorthWest,
                    ResizeDirection::NorthEast,
                    ResizeDirection::SouthWest,
                    ResizeDirection::SouthEast,
                ];
                if let Some(d) = dir.get(edge as usize) {
                    u.window().with_winit_window(|w| {
                        let _ = w.drag_resize_window(*d);
                    });
                }
            }
        });

        let weak = u.as_weak();
        u.on_hide_panel(move || {
            if let Some(u) = weak.upgrade() {
                if u.get_closing() {
                    return;
                }
                u.set_closing(true);
                u.set_entered(false);
                let millis = if u.global::<Design>().get_reduced_motion() {
                    0
                } else {
                    190
                };
                Timer::single_shot(Duration::from_millis(millis), || {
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
