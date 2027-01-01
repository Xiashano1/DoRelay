// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
slint::include_modules!();
mod calendar;
mod settings_host;
mod settings_scroll;
mod ui_locale;
mod demo;
#[cfg(windows)] mod data_ui;
mod calendar_qa;
mod lists_ui;
mod daily_ui;
mod updates;
mod preview;
mod theme;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod edge;
#[cfg(windows)]
mod edge_paint;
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
    month_center: Cell<NaiveDate>,
    last_today: Cell<NaiveDate>,
    rem_task: RefCell<Option<Task>>,
    timer: Timer,
    version: Cell<i64>,
    next_transition: Cell<Option<i64>>,
    last_refresh_at: Cell<i64>,
    year_cache: Cell<Option<((i32, NaiveDate, i64, u64, i64), i64)>>,
    last_info: RefCell<String>,
    test: bool,
    demo: bool,
}
impl App {
    fn info(&self, m: impl Into<String>) {
        let s = m.into();
        *self.last_info.borrow_mut() = s.clone();
        if let Some(u) = self.ui.upgrade() {
            u.set_info(ui_locale::status(ui_locale::from_flags(u.global::<Design>().get_english(),u.global::<Design>().get_traditional()),&s).into())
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
        let prefs = settings_host::resolve(self.db.preferences()?);
        let font=self.db.ui_font()?;
        let (latin,cjk)=settings_host::fonts(&font,prefs.language);
        let d=u.global::<Design>();
        let mono=self.db.mono_font()?;
        d.set_mono_font(settings_host::mono_face(&mono).into());
        u.set_chosen_mono_font(mono.into());
        d.set_traditional(prefs.language==2);
        d.set_font_factor(prefs.base_font_size as f32/14.);
        d.set_latin_font(latin.into());d.set_cjk_font(cjk.into());
        u.set_lang_mode(prefs.lang_mode as i32);u.set_theme_mode(prefs.theme_mode as i32);
        u.set_ui_scale_percent(prefs.ui_scale_percent as i32);u.set_base_font_size(prefs.base_font_size as i32);
        u.set_animation_fps(prefs.animation_fps as i32);u.set_motion_speed_choice(prefs.motion_speed_choice as i32);
        u.set_chosen_font(font.into());
        let isolated=self.test||self.demo||dorelay_core::storage::override_path().is_some();
        u.set_autostart(!isolated && settings_host::autostart());
        u.set_diagnostics_text(settings_host::diagnostics(&prefs).into());
        settings_host::apply_timing(u.window(),&prefs);
        let english = prefs.language == 1;
        let loc = |zh, tw, en| ui_locale::label(prefs.language,zh,tw,en);
        u.global::<Design>().set_english(english);
        u.set_info(ui_locale::status(prefs.language,&self.last_info.borrow()).into());
        u.global::<Design>().set_dark(prefs.dark);
        u.global::<Design>()
            .set_animation_speed(prefs.animation_speed as i32);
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
        u.set_auto_check_updates(prefs.auto_check_updates);
        u.set_sidebar_collapsed(prefs.sidebar_collapsed);
        if !self.demo {
            let (state,tag,preview)=updates::panel_state(&self.db)?;
            u.set_update_state(state);u.set_update_version(tag.into());u.set_update_preview(preview);
        }
        u.set_edge_enabled(prefs.edge_enabled);
        u.set_edge_fully_hidden(prefs.edge_fully_hidden);
        u.set_renderer_mode(prefs.renderer_mode as i32);
        #[cfg(windows)]
        if !self.test {
            windows::caption(&u, prefs.dark, colors.tint);
        }
        u.set_snooze_minutes(prefs.snooze_minutes as i32);
        u.set_snooze_label(ui_locale::snooze(prefs.language,prefs.snooze_minutes).into());
        if let Some(r) = self.rem.upgrade() {
            r.global::<Design>().set_traditional(prefs.language==2);
            r.global::<Design>().set_font_factor(prefs.base_font_size as f32/14.);
            r.global::<Design>().set_latin_font(latin.into());
            r.global::<Design>().set_cjk_font(cjk.into());
            settings_host::apply_timing(r.window(),&prefs);
            r.global::<Design>().set_english(english);
            r.global::<Design>().set_dark(prefs.dark);
            r.global::<Design>()
                .set_animation_speed(prefs.animation_speed as i32);
            r.global::<Design>().set_accent(colors.accent);
            r.global::<Design>().set_button_fill(colors.accent);
            r.global::<Design>().set_accent_ink(colors.ink);
            r.global::<Design>().set_accent_soft(colors.soft);
            r.global::<Design>().set_active_border(colors.border);
            r.set_snooze_label(ui_locale::snooze(prefs.language,prefs.snooze_minutes).into());
        }
        let selected = self.day.get();
        let now = Local::now().date_naive();
        if !u.get_settings_open() {
            if u.get_view_kind()==5 {daily_ui::refresh(self,&u)?;}else if u.get_view_kind()==4 {lists_ui::refresh(self,&u)?;}else{calendar::refresh(self, &u, selected, now)?;}
        }
        let iso = selected.to_string();
        let month = if u.get_view_kind()==2 {self.month_center.get()}else{selected.with_day(1).unwrap()};
        let base = month - chrono::Duration::days(month.weekday().num_days_from_monday() as i64);
        let lo=base.max(NaiveDate::from_ymd_opt(1900,1,1).unwrap());
        let hi=(base+chrono::Duration::days(41)).min(NaiveDate::from_ymd_opt(2200,12,31).unwrap());
        let counts:HashMap<_,_>=self.db.day_counts(&lo.to_string(),&hi.to_string())?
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
                    active_month: d.month() == month.month(),
                    marked: counts.contains_key(&s),
                }
            })
            .collect::<Vec<_>>();
        u.set_days(ModelRc::new(VecModel::from(dates)));
        u.set_month_label(if english {month.format("%b %Y").to_string()} else {format!("{}年{}月",month.year(),month.month())}.into());
        let wk = ["一", "二", "三", "四", "五", "六", "日"]
            [selected.weekday().num_days_from_monday() as usize];
        let prefix = if selected == now { "今天  ·  " } else { "" };
        u.set_selected_label(
            if english {format!("{}{}",if selected==now {"Today / "}else{""},selected.format("%b %d, %a"))}else{format!("{prefix}{}月{}日  {}{wk}", selected.month(), selected.day(),loc("周","週",""))}.into(),
        );
        // Calendar pages use their own bounded data models; no need to rebuild
        // the hidden daily list or query daily focus on each navigation.
        if !self.test && cfg!(windows) && (u.get_view_kind() != 0 || u.get_settings_open()) {
            self.version.set(data_version);
            self.next_transition.set(None);
            self.last_refresh_at.set(Local::now().timestamp());
            self.last_today.set(now);
            self.arm_poll();
            return Ok(());
        }
        let (tasks, focus) = self.db.daily_snapshot(&iso)?;
        let current = focus.current.as_ref();
        let chosen = current.or(focus.next.as_ref());
        let title = chosen.map(|t| t.title.clone()).unwrap_or_else(|| {
            if focus.context == "today" {
                loc("现在没有待办","目前沒有待辦事項","Nothing to do right now").into()
            } else {
                loc("这一天没有待办","這天沒有待辦事項","No tasks for this day").into()
            }
        });
        let label = if current.is_some() {
            match focus.current_source {
                "ai" => loc("现在该做 · AI 指定","現在該做 · AI 指定","Now · Chosen by AI"),
                "manual" => loc("现在该做 · 手动主线","現在該做 · 手動主線","Now · Manually pinned"),
                _ => loc("现在该做 · 自动排序","現在該做 · 自動排序","Now · Automatic order"),
            }
        } else if focus.context == "today" && chosen.is_some() {
            loc("等待开始 · 下一安排","等待開始 · 下一個安排","Coming up · Next task")
        } else if focus.context == "future" {
            loc("当天计划 · 尚未开始","當天計畫 · 尚未開始","Daily plan · Not started")
        } else if focus.context == "past" {
            loc("历史日期 · 未完成","過去的日期 · 未完成","Past date · Unfinished")
        } else {
            loc("现在该做","現在該做","Do now")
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
                    if english {format!("Starts at {}", t.time.as_deref().unwrap_or(""))} else {format!("{} {}", t.time.as_deref().unwrap_or(""),loc("开始","開始",""))}
                } else {
                    loc("已可做","可以開始","Ready to start").into()
                };
                format!("{}  ·  {}   {}", loc("下一件","下一件","Next"),t.title,time)
            } else if focus.next_kind == "scheduled" {
                if english {format!("Starts at {}; no action needed yet",t.time.as_deref().unwrap_or(""))} else {format!("{} {}", t.time.as_deref().unwrap_or(""),loc("开始，不必现在做","開始，不必現在做",""))}
            } else {
                format!("{}{}",loc("计划时间：","預定時間：","Scheduled: "),t.time.as_deref().unwrap_or(loc("全天","全天","All day")))
            }
        } else if current.is_some() {
            loc("完成这一件，今天就清空了。","完成這件事，就完成今天的安排了。","Finish this task and you are done for today.").into()
        } else {
            loc("可以先休息一下，或添加新的安排。","可以先休息一下，或加入新的安排。","Take a break or add a new task.").into()
        };
        u.set_next_line(next_line.into());
        let pin_label = focus
            .pin
            .as_ref()
            .map(|p| {
                format!(
                    "{}{}{}{}",
                    if p.source == "ai" {
                        loc("AI 指定主线","AI 指定主線","AI focus")
                    } else {
                        loc("手动主线","手動主線","Pinned focus")
                    },
                    loc("：","：",": "),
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
        u.set_stats(if english {format!("{} pending / {} completed",tasks.len()-done,done)}else if prefs.language==2 {format!("{} 項待辦    /    {} 項已完成",tasks.len()-done,done)}else{format!("{} 项待办    /    {} 项已完成", tasks.len()-done,done)}.into());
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
                    let clock = ui_locale::clock(prefs.language,t.time_label());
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
                            "{}  {}  {}",
                            ui_locale::label(ui_locale::from_flags(w.global::<Design>().get_english(),w.global::<Design>().get_traditional()),"计划时间","預定時間","Scheduled"),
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
        lists_ui::events(self,u);
        daily_ui::events(self,u);
        #[cfg(windows)] {
            let a=self.clone();u.on_open_data_folder(move ||{if !a.demo&&!a.test{a.report(data_ui::open_dir());}});
            let a=self.clone();u.on_move_data_folder(move ||{if !a.demo&&!a.test{a.report(a.db.preferences().and_then(|p|data_ui::choose(settings_host::resolve(p).language)));}});
        }
        let a=self.clone();
        u.on_select_month_day(move |iso| {
            if iso.is_empty(){return;}
            let result=(|| {
                let u=a.ui.upgrade().context("window closed")?;
                let old_offset=u.get_month_offset();
                a.day.set(parse_date(iso.as_str())?);
                a.refresh()?;
                u.set_month_offset(old_offset);
                Ok(())
            })();a.report(result);
        });
        let a=self.clone();
        u.on_select_week_day(move |iso|{
            let result=(||{
                let u=a.ui.upgrade().context("window closed")?;
                if u.get_view_kind()!=1||iso.is_empty(){return Ok(());}
                a.reset_edit();a.day.set(parse_date(iso.as_str())?);a.refresh()
            })();a.report(result);
        });
        let a=self.clone();
        u.on_check_updates(move ||{
            let result=(||{
                if a.demo||a.test{return Ok(());}
                a.db.request_update_check()?;
                dorelay_core::signal::changed(&db_path());a.refresh()
            })();a.report(result);
        });
        let a=self.clone();
        u.on_open_releases(move || {if !a.demo {a.report(updates::open_releases());}});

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
                u.set_view_kind(mode.clamp(0, 5));u.set_year_hovered("".into());
                if mode==0 { a.day.set(Local::now().date_naive()); }
                if mode==4 {u.set_list_edit_id("".into());}
                if mode==2 {a.month_center.set(a.day.get().with_day(1).unwrap());}
                a.report(a.refresh());
                if mode==2 {u.set_month_offset(-1072.);}
            }
        });
        let a = self.clone();
        u.on_shift_view(move |step| {
            let result = (|| {
                let u = a.ui.upgrade().context("window closed")?;
                let direction = if step < 0 { -1 } else { 1 };
                let d = if u.get_view_kind()==2 {a.month_center.get()}else{a.day.get()};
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
                if u.get_view_kind()==2 {a.month_center.set(next.with_day(1).unwrap());u.set_month_offset(-1072.);}else{a.day.set(next);if u.get_view_kind()==3{u.set_year_hovered("".into());}}
                a.refresh()
            })();
            a.report(result);
        });
        let a = self.clone();
        u.on_open_month(move |iso| {
            let result=(||{
                let u=a.ui.upgrade().context("window closed")?;
                a.day.set(parse_date(iso.as_str())?);
                a.month_center.set(a.day.get().with_day(1).unwrap());
                u.set_month_offset(-1072.);
                u.set_view_kind(2);u.set_settings_open(false);
                a.refresh()
            })();a.report(result);
        });
        let a=self.clone();
        u.on_pick_year_day(move |iso,row,col| {
            let result=(||{
                if !(0..6).contains(&row)||!(0..7).contains(&col){return Ok(());}
                let first=parse_date(iso.as_str())?;
                let base=first-chrono::Duration::days(first.weekday().num_days_from_monday() as i64);
                let day=base+chrono::Duration::days((row*7+col) as i64);
                if (0..6).contains(&row)&&(0..7).contains(&col)&&day.month()==first.month(){
                    a.day.set(day);a.refresh()?;
                }
                Ok(())
            })();a.report(result);
        });
        let a=self.clone();
        u.on_month_recenter(move |direction| {
            let result=(||{
                let u=a.ui.upgrade().context("window closed")?;
                let center=a.month_center.get();
                let target=if direction<0 {center.checked_sub_months(Months::new(1))}else{center.checked_add_months(Months::new(1))};
                if let Some(next)=target.filter(|d|(1900..=2200).contains(&d.year())){
                    let old_y=u.get_month_offset();
                    a.month_center.set(next);
                    a.refresh()?;
                    u.set_month_offset(old_y+direction as f32*536.);
                }
                Ok(())
            })();a.report(result);
        });
        let a = self.clone();
        u.on_matches_query(|hay,needle|hay.to_lowercase().contains(&needle.trim().to_lowercase()));
        u.on_choose_font(move|font|{
            let result=(||{
                anyhow::ensure!(font.is_empty()||settings_host::families().iter().any(|f|f==font.as_str()),"Font is not installed");
                a.db.set_ui_font(font.as_str())?;
                if !a.test&&!a.demo{dorelay_core::signal::changed(&db_path());}
                a.info("设置已保存");a.refresh()
            })();
            a.report(result);
        });
        let a=self.clone();
        u.on_choose_mono_font(move|font|{
            let result=(||{
                anyhow::ensure!(font.is_empty()||settings_host::mono_families().iter().any(|f|f==font.as_str()),"Font is not installed");
                a.db.set_mono_font(font.as_str())?;
                if !a.test&&!a.demo{dorelay_core::signal::changed(&db_path());}
                a.info("设置已保存");a.refresh()
            })();
            a.report(result);
        });
        let a=self.clone();
        u.on_about_action(move|key|{
            let result=(||{
                let u=a.ui.upgrade().context("Window closed")?;
                if a.test { return Ok(()); }
                settings_host::about(key.as_str(),u.get_diagnostics_text().as_str())?;
                if key.as_str()=="diagnostics"{a.info("诊断信息已复制");}
                Ok(())
            })();
            a.report(result);
        });
        let a=self.clone();
        u.on_change_preference(move |key, value| {
            let result = (|| {
                if a.demo&&key.as_str()=="auto_check_updates"{return Ok(());}
                if key.as_str()=="autostart" {
                    anyhow::ensure!(!a.demo&&!a.test&&dorelay_core::storage::override_path().is_none(),"演示或隔离配置不修改系统启动项");
                    settings_host::set_autostart(value!=0)?;
                }else{a.db.set_preference(key.as_str(), value as i64)?;}
                if key.as_str()=="sidebar_collapsed" {
                    if let Some(panel)=a.ui.upgrade(){panel.set_sidebar_collapsed(value!=0);}
                    return Ok(());
                }
                if !a.test {
                    dorelay_core::signal::changed(&db_path());
                }
                a.info(if key.as_str() == "renderer_mode" {
                    "渲染模式已保存，重新打开面板生效"
                } else {
                    "设置已保存"
                });
                // A live locale switch relayouts most of the focused control tree. Finish
                // dispatching the pointer/key event before rebuilding it. SQLite already
                // has the new value if the user closes the panel immediately.
                if !a.test && key.as_str()=="lang_mode" {
                    let weak=Rc::downgrade(&a);
                    Timer::single_shot(Duration::ZERO,move|| {
                        if let Some(a)=weak.upgrade(){a.report(a.refresh());}
                    });
                    return Ok(());
                }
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
                    // Sidebar mini-calendar selection is contextual in the year grid.
                    if u.get_view_kind() != 3 { u.set_view_kind(0); }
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
            a.month_center.set(a.day.get().with_day(1).unwrap());
            if let Some(u)=a.ui.upgrade(){u.set_month_offset(-1072.);u.set_year_hovered("".into());}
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
                a.month_center.set(d.with_day(1).unwrap());
                if let Some(u)=a.ui.upgrade(){u.set_month_offset(-1072.);}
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
    #[cfg(windows)] {
        let args: Vec<_> = std::env::args_os().collect();
        if args.get(1).is_some_and(|x|x=="--uninstall-data"){return data_ui::uninstall()}
        if args.get(1).is_some_and(|x|x=="--relocate-data") {anyhow::ensure!(args.len()==4,"Expected source and destination");return data_ui::run_move(std::path::Path::new(&args[2]),std::path::Path::new(&args[3]));}
    }
    let demo=std::env::args().any(|x|x=="--demo");
    if demo{
        // Do not resolve or open the user's normal DB in demo mode, even if
        // a personal DORELAY_DB/DAYCUE_DB environment variable is configured.
        let path=demo::demo_namespace();
        std::env::set_var("DORELAY_DB",path);
        std::env::set_var("DORELAY_DEMO","1");
    }
    if !demo&&std::env::args().any(|x|x=="--check-updates"){println!("{:?}",updates::check()?);return Ok(());}
    // Explicit CLI overrides affect only this process and its children.
    if std::env::args().any(|x| x == "--gpu") {
        std::env::set_var("SLINT_BACKEND", "winit-femtovg");
    } else if std::env::args().any(|x| x == "--software") {
        std::env::set_var("SLINT_BACKEND", "winit-software");
    }
    let isolated = demo || std::env::args().any(|x| x=="--self-check" || x=="--preview");
    let _profile = if isolated { None } else { dorelay_core::storage::session()? };
    let path = if isolated {db_path()} else {dorelay_core::storage::active_path()?};
    #[cfg(windows)]
    if !demo&&std::env::args().any(|x|x=="--quit"){
        let sent=windows::request_quit(&path)?;
        println!("{}",if sent {"DoRelay quit requested"}else{"DoRelay is not running"});
        return Ok(());
    }
    let preview=if demo{None}else{std::env::args().skip_while(|a|a!="--preview").nth(1)};
    let test=!demo&&(preview.is_some()||std::env::args().any(|a|a=="--self-check"));
    let hidden = std::env::args().any(|a| a == "--background");
    #[cfg(windows)]
    if !test&&!demo {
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
    let db=if test||demo{Store::memory()?}else{Store::open(&path)?};
    if demo{demo::seed(&db,Local::now().date_naive())?;}else if test{db.set_preference("lang_mode",1)?;}
    if std::env::var_os("SLINT_BACKEND").is_none() {
        // Winit selects the compiled native FemtoVG renderer, with software fallback.
        std::env::set_var(
            "SLINT_BACKEND",
            if test || db.preferences()?.renderer_mode == 1 {
                "winit-software"
            } else {
                "winit"
            },
        );
    }
    let u = DayWindow::new().context(settings_host::RendererStart)?;
    settings_host::hook_window(&u);
    settings_scroll::connect(&u);
    u.global::<PickerState>().on_filter(|choices,text|{
        use slint::Model;
        let term=text.trim().to_lowercase();
        ModelRc::new(VecModel::from(choices.iter().enumerate()
            .filter(|(_,v)|term.is_empty()||v.to_lowercase().contains(&term))
            .map(|(i,_)|i as i32).collect::<Vec<_>>()))
    });
    u.set_font_families(ModelRc::new(VecModel::from(settings_host::families().iter().map(|s|s.as_str().into()).collect::<Vec<_>>())));
    u.set_mono_families(ModelRc::new(VecModel::from(settings_host::mono_families().iter().map(|s|s.as_str().into()).collect::<Vec<_>>())));
    u.set_demo_mode(demo);
    u.set_data_directory(if test||demo{"—".into()}else{path.parent().map(|p|p.display().to_string()).unwrap_or_default().into()});
    u.set_can_move_data(cfg!(windows)&&!demo&&!test&&dorelay_core::storage::override_path().is_none());
    u.set_app_version(env!("CARGO_PKG_VERSION").into());
    let r = ReminderWindow::new()?;
    settings_host::hook_window(&r);
    let (latin,cjk)=theme::platform_fonts();
    u.global::<Design>().set_latin_font(latin.into());
    u.global::<Design>().set_cjk_font(cjk.into());
    r.global::<Design>().set_latin_font(latin.into());
    r.global::<Design>().set_cjk_font(cjk.into());
    let d = Local::now().date_naive();
    let a = Rc::new(App {
        ui: u.as_weak(),
        rem: r.as_weak(),
        db,
        day: Cell::new(d),
        month_center: Cell::new(d.with_day(1).unwrap()),
        last_today: Cell::new(d),
        rem_task: RefCell::new(None),
        timer: Timer::default(),
        version: Cell::new(0),
        next_transition: Cell::new(None),
        last_refresh_at: Cell::new(0),
        year_cache: Cell::new(None),
        last_info: RefCell::new(String::new()),
        test,demo,
    });
    a.events(&u, &r);
    a.info("时间可留空；支持 HH:MM 或 HH:MM-HH:MM");
    a.refresh()?;
    // Only observe Windows appearance while a panel exists. Idle tray hosts have no UI timer.
    let _os_timer=Timer::default();
    if !test&&!demo{
        let weak=Rc::downgrade(&a);
        _os_timer.start(TimerMode::Repeated,Duration::from_secs(3),move||{
            if let Some(a)=weak.upgrade(){if let Some(u)=a.ui.upgrade(){
                let d=u.global::<Design>();
                if (u.get_theme_mode()==0&&d.get_dark()!=settings_host::sys_dark())||
                    (u.get_lang_mode()==0&& {let lang=settings_host::sys_language(); d.get_english()!=(lang==1)||d.get_traditional()!=(lang==2)}) {
                    a.report(a.refresh());
                }
            }}
        });
    }
    let _qa_state_timer=calendar_qa::start(&a,&path);
    if let Some(path) = preview {
        return preview::save(&a, &u, &path);
    }
    if test {
        updates::self_check()?;
        #[cfg(windows)]
        windows::tray_menu_self_check()?;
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
        u.invoke_change_preference("language".into(),1);
        anyhow::ensure!(u.global::<Design>().get_english()&&a.db.preferences()?.language==1);
        u.invoke_change_preference("language".into(),0);
        anyhow::ensure!(!u.global::<Design>().get_english());
        u.invoke_change_preference("dark".into(), 1);
        for speed in [1,2,3,0] {
            u.invoke_change_preference("animation_speed".into(), speed);
            anyhow::ensure!(u.global::<Design>().get_animation_speed()==speed
                && r.global::<Design>().get_animation_speed()==speed
                && a.db.preferences()?.animation_speed==i64::from(speed)
                && u.global::<Design>().get_reduced_motion()==(speed==0));
        }
        anyhow::ensure!(!u.get_auto_check_updates()&&!a.db.preferences()?.auto_check_updates);
        u.invoke_change_preference("auto_check_updates".into(),1);
        anyhow::ensure!(u.get_auto_check_updates()&&a.db.preferences()?.auto_check_updates);
        u.invoke_change_preference("auto_check_updates".into(),0);
        anyhow::ensure!(!u.get_auto_check_updates()&&!a.db.preferences()?.auto_check_updates);
        u.invoke_change_preference("lang_mode".into(),2);
        anyhow::ensure!(u.global::<Design>().get_traditional()&&!u.global::<Design>().get_english());
        u.invoke_change_preference("lang_mode".into(),1);
        u.invoke_change_preference("animation_fps".into(),30);
        u.invoke_change_preference("base_font_size".into(),18);
        u.invoke_change_preference("ui_scale_percent".into(),125);
        anyhow::ensure!(u.get_animation_fps()==30&&u.get_ui_scale_percent()==125&&u.global::<Design>().get_font_factor()>1.25);
        u.invoke_change_preference("base_font_size".into(),14);
        u.invoke_change_preference("ui_scale_percent".into(),100);
        u.invoke_change_preference("animation_fps".into(),60);
        u.invoke_change_preference("edge_enabled".into(), 1);
        u.invoke_change_preference("edge_fully_hidden".into(), 1);
        anyhow::ensure!(u.get_edge_enabled() && u.get_edge_fully_hidden());
        u.invoke_change_preference("edge_enabled".into(), 0);
        anyhow::ensure!(!u.get_edge_enabled() && u.get_edge_fully_hidden());
        u.invoke_change_preference("edge_fully_hidden".into(), 0);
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
        anyhow::ensure!((a.day.get()-d).num_days()==7);
        let week_day=u.get_week_cells().row_data(2).context("Week day missing")?;
        u.invoke_select_week_day(week_day.iso.clone());
        anyhow::ensure!(u.get_view_kind()==1&&a.day.get().to_string()==week_day.iso.as_str());
        u.invoke_open_view(2);
        anyhow::ensure!(u.get_month_days().row_count()==42);
        for cell in u.get_month_days().iter(){
            if cell.active_month{anyhow::ensure!(!cell.iso.is_empty()&&!cell.day.is_empty());}
            else{anyhow::ensure!(cell.iso.is_empty()&&cell.day.is_empty()&&cell.summary.is_empty()&&cell.count.is_empty()&&!cell.selected&&!cell.current);}
        }
        let before_blank=a.day.get();u.invoke_select_month_day("".into());
        anyhow::ensure!(u.get_view_kind()==2&&a.day.get()==before_blank);
        u.invoke_open_view(3);
        anyhow::ensure!(u.get_year_months().row_count()==12);
        let old_year=a.day.get().year();
        u.invoke_shift_view(1);anyhow::ensure!(u.get_view_kind()==3&&a.day.get().year()==old_year+1);
        u.invoke_shift_view(-1);anyhow::ensure!(u.get_view_kind()==3&&a.day.get().year()==old_year);
        u.invoke_today();anyhow::ensure!(u.get_view_kind()==3&&a.day.get()==d);
        let month = u.get_year_months().row_data(0).unwrap();
        let jan=NaiveDate::from_ymd_opt(d.year(),1,15).unwrap();
        let first=NaiveDate::from_ymd_opt(d.year(),1,1).unwrap();
        let index=(jan-first).num_days()+first.weekday().num_days_from_monday() as i64;
        u.invoke_pick_year_day(month.iso.clone(),(index/7) as i32,(index%7) as i32);
        anyhow::ensure!(u.get_view_kind()==3&&a.day.get()==jan);
        u.invoke_open_month(month.iso);
        anyhow::ensure!(u.get_view_kind() == 2 && a.day.get().month() == 1);
        let offset=u.get_month_offset();
        u.invoke_select_month_day(jan.to_string().into());
        anyhow::ensure!(u.get_view_kind()==2&&a.day.get()==jan&&u.get_month_offset()==offset);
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
        // Test the actual Slint scene's wheel event and virtualized viewport,
        // not synthetic Windows messages to an inactive desktop.
        for i in 0..20 {
            a.db.add(&format!("Scroll fixture {i:02}"), &d.to_string(), None)?;
        }
        u.window().set_size(slint::LogicalSize::new(1000., 700.));
        for view in [1, 2, 3] {
            u.invoke_today();
            u.invoke_open_view(view);
            u.set_scroll_offset(0.);
            let _ = u.window().take_snapshot()?;
            if view == 1 {
                anyhow::ensure!(u.get_week_rows().row_count() >= 20);
            }
            if view==2 {
                let center=a.month_center.get();
                anyhow::ensure!((u.get_month_offset()+1072.).abs()<2.,"Month initial anchor {}",u.get_month_offset());
                for _ in 0..6 {
                    u.window().dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                        position:slint::LogicalPosition::new(700.,350.),delta_x:0.,delta_y:-120.
                    });
                    let _=u.window().take_snapshot()?;
                }
                anyhow::ensure!(a.month_center.get()>center,"Wheel should cross into next month");
                for _ in 0..12 {
                    u.window().dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                        position:slint::LogicalPosition::new(700.,350.),delta_x:0.,delta_y:120.
                    });
                    let _=u.window().take_snapshot()?;
                }
                anyhow::ensure!(a.month_center.get()<center,"Wheel should cross into previous month");
            }
            if view == 3 {
                anyhow::ensure!(u.get_year_rows().row_count()==4);
                // Exact hover and click pixels are additionally verified via
                // the live synthetic preview on a never-activated QA desktop.
                // Here the hidden smoke-check verifies virtualized year layout.

            }
            u.window().dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(700., 350.),
                delta_x: 0., delta_y: -120.,
            });
            anyhow::ensure!(u.get_scroll_offset() < 0., "Calendar wheel down failed: view {view}");
            u.window().dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(700., 350.),
                delta_x: 0., delta_y: 1000.,
            });
            if view==2 {
                let center=a.month_center.get();
                u.set_month_offset(-1609.);
                u.invoke_month_recenter(1);
                anyhow::ensure!(a.month_center.get()==center.checked_add_months(Months::new(1)).unwrap());
                u.set_month_offset(-535.);
                u.invoke_month_recenter(-1);
                anyhow::ensure!(a.month_center.get()==center);
                anyhow::ensure!(u.get_month_blocks().row_count()==5);
            }else{
                anyhow::ensure!(u.get_scroll_offset().abs() < 0.1, "Calendar wheel up failed: view {view}");
            }
        }
        lists_ui::self_check(&a,&u)?;
        daily_ui::self_check(&a,&u)?;
        return Ok(());
    }
    #[cfg(windows)]
    {
        if !demo{windows::panel_events(&u,&path)?;}
        let weak = u.as_weak();
        u.on_hide_panel(move || {
            if let Some(u) = weak.upgrade() {
                if u.get_closing() {
                    return;
                }
                u.set_closing(true);
                // Native Windows animations handle window motion; avoid animating a full
                // software-rendered client surface before releasing the process.
                let _ = slint::quit_event_loop();
            }
        });
        let owner = path.clone();
        u.on_quit(move || {
            if !demo{windows::signal(&owner,"quit");}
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
        u.show().context(settings_host::RendererStart)?;
        settings_host::apply_timing(u.window(),&a.db.preferences()?);
        windows::set_window_brand(u.window());
        let weak_icon=u.as_weak();
        Timer::single_shot(Duration::from_millis(80),move || {if let Some(u)=weak_icon.upgrade(){windows::set_window_brand(u.window());}});
        let prefs = settings_host::resolve(a.db.preferences()?);
        windows::caption(
            &u,
            prefs.dark,
            theme::colors(prefs.accent_rgb, prefs.dark).tint,
        );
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
        #[cfg(windows)] if let Some(exit)=settings_host::software_retry(&e){std::process::exit(exit);}
        let msg = format!("DoRelay 启动失败：{e:#}");
        eprintln!("{msg}");
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
            if !std::env::args().any(|s| s == "--self-check" || s == "--preview" || s=="--check-updates" || s=="--quit") {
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
