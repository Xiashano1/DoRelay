// SPDX-License-Identifier: GPL-3.0-only
use super::*;
pub fn save(a: &Rc<App>, u: &DayWindow, path: &str) -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let font_probe = args.iter().any(|x| x == "--preview-font-probe");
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
    if font_probe {
        a.db.add(
            "Review 中文 · 2027-01-01 / Mixed font",
            &d.to_string(),
            Some("11:00-12:00"),
        )?;
        a.db.add("Aa gG 123 · 中文測試", &d.to_string(), None)?;
    }
    a.refresh()?;
    if args.iter().any(|x| x == "--preview-yahei") {
        u.global::<Design>()
            .set_cjk_font("Microsoft YaHei UI".into());
    }
    if args.iter().any(|x| x == "--preview-noto") {
        u.global::<Design>().set_cjk_font("Noto Sans SC".into());
    }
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
        u.invoke_open_view(view);
    }
    if args.iter().any(|x| x == "--preview-rose") {
        a.db.set_preference("accent_rgb", 0xbb708f)?;
        a.refresh()?;
    }
    let has = |flag:&str| args.iter().any(|x|x==flag);
    let arg = |flag:&str| args.iter().position(|s|s==flag).and_then(|n|args.get(n+1)).map(String::as_str);
    if has("--preview-dark") || has("--preview-light") {
        u.invoke_change_preference("theme_mode".into(),if has("--preview-dark"){2}else{1});
        anyhow::ensure!(u.global::<Design>().get_dark()==has("--preview-dark"),"theme choice did not apply");
    }
    if has("--preview-en") || has("--preview-hant") || has("--preview-hans") {
        let mode=if has("--preview-en"){3}else if has("--preview-hant"){2}else{1};
        u.invoke_change_preference("lang_mode".into(),mode);
        anyhow::ensure!(u.get_lang_mode()==mode && u.global::<Design>().get_english()==(mode==3)
            && u.global::<Design>().get_traditional()==(mode==2),"language choice did not apply");
    }
    if has("--preview-habits") {
        // Deterministic synthetic names. Preview is always Store::memory(), never production data.
        anyhow::ensure!(a.test);
        let en=u.global::<Design>().get_english();
        let names=if en {["Read ten pages","Stretch for five minutes","Practice listening","Take a short walk","Write one line"]}
            else {["读十页书","做五分钟拉伸","练习听力","出门散步","写一句日记"]};
        for (i,name) in names.iter().enumerate() {
            let item=a.db.create_habit(name)?;
            if i==0||i==2 {a.db.set_habit_done(item.id,&d.to_string(),item.revision,true)?;}
        }
        u.invoke_open_view(5);
        anyhow::ensure!(u.global::<DailyState>().get_completed()==2 && u.global::<DailyState>().get_total()==5);
    }
    if has("--preview-settings-probe"){
        for (k,v) in [("animation_fps",120),("motion_speed_choice",3),("animations_enabled",0),
            ("base_font_size",15),("ui_scale_percent",110)] {
            u.invoke_change_preference(k.into(),v);
        }
        anyhow::ensure!(u.get_animation_fps()==120 && u.get_motion_speed_choice()==3 && u.global::<Design>().get_animation_speed()==0
            && u.get_base_font_size()==15 && u.get_ui_scale_percent()==110,"settings callback was not reflected in the panel");
        use slint::Model;
        let available=u.get_font_families();
        let family=(0..available.row_count()).filter_map(|i|available.row_data(i))
            .find(|v|v.as_str().eq_ignore_ascii_case("Segoe UI")).context("Expected Windows UI font missing")?;
        u.invoke_choose_font(family.clone());
        anyhow::ensure!(u.get_chosen_font()==family,"font picker did not apply an installed family");
        let diagnostics = u.get_diagnostics_text();
        anyhow::ensure!(diagnostics.contains("110%") && diagnostics.contains("120")
            && !diagnostics.contains('\\') && !diagnostics.contains('@'),
            "diagnostics omitted settings or included a personal path");
        let current=a.db.preferences()?;
        anyhow::ensure!(current.ui_scale_percent==110 && current.base_font_size==15 && current.animation_fps==120
            && current.animation_speed==0,"settings were not written to the fixture");
    }
    if args.iter().any(|x| x == "--preview-collapsed") {u.invoke_change_preference("sidebar_collapsed".into(), 1);}
    if args.iter().any(|x| x == "--preview-lists") {
        let en = u.global::<Design>().get_english();
        let list = a.db.create_list(if en { "Projects" } else { "项目" })?;
        a.db.create_list(if en { "Study" } else { "学习" })?;
        a.db.create_list(if en { "Shopping" } else { "购物" })?;
        a.db.add_list_task(
            list.id,
            if en {
                "Review project plan"
            } else {
                "整理项目计划"
            },
            Some(&d.to_string()),
            None,
            "",
        )?;
        a.db.add_list_task(
            list.id,
            if en {
                "Collect design ideas"
            } else {
                "收集设计灵感"
            },
            None,
            None,
            if en {
                "Ideas can stay unscheduled until ready."
            } else {
                "想法可以先放在清单里，等准备好再安排。"
            },
        )?;
        a.db.add_list_task(
            list.id,
            if en {
                "Prepare next milestone"
            } else {
                "准备下一个里程碑"
            },
            None,
            None,
            "",
        )?;
        let archived = a.db.add_list_task(list.id,if en {"Outline the first draft"}else{"整理第一版提纲"},None,None,"")?;
        a.db.complete(archived.id,archived.revision,true)?;
        if font_probe {
            a.db.add_list_task(
                list.id,
                "Review 中文 mixed task 09:45–10:30",
                Some(&d.to_string()),
                Some("09:45-10:30"),
                "Aa 123. 中文測試 English notes.",
            )?;
        }
        // Regression fixture for long imported notes: synthetic and memory-only.
        if has("--preview-list-note-stress") {
            let title=format!("Plan / 清单 {}","标题 Long Title ".repeat(12));
            let note=if has("--preview-note-short") {"Short note".to_owned()} else {
                (1..=32).map(|i|format!("{i:02} 备注内容，Mixed CJK / Latin with a long sentence.")).collect::<Vec<_>>().join("\n")
            };
            let entry=a.db.add_list_task(list.id,&title,Some(&d.to_string()),Some("09:45-10:30"),&note)?;
            u.invoke_open_view(4);u.invoke_list_select(list.id.to_string().into());
            u.invoke_list_open_task(entry.id.to_string().into(),entry.revision.to_string().into());
            anyhow::ensure!(u.get_list_edit_notes()==note.as_str(),"loaded notes were truncated");
            let updated=format!("{note}\nLast line: 编辑后保存");
            u.set_list_edit_notes(updated.clone().into());
            u.invoke_list_save_task(u.get_list_edit_id(),u.get_list_edit_revision(),u.get_list_edit_title(),u.get_list_edit_date(),u.get_list_edit_clock(),u.get_list_edit_category());
            anyhow::ensure!(a.db.list_task(entry.id)?.notes==updated,"save did not retain the complete notes");
        }
        u.invoke_open_view(4);
        u.invoke_list_select(list.id.to_string().into());
        if args.iter().any(|x| x == "--preview-list-detail") {
            use slint::Model;
            let tasks = u.get_list_tasks();
            let selected = if has("--preview-list-note-stress") {
                (0..tasks.row_count()).filter_map(|i|tasks.row_data(i)).find(|t|t.title.starts_with("Plan / 清单"))
            } else if font_probe {
                (0..tasks.row_count())
                    .filter_map(|i| tasks.row_data(i))
                    .find(|t| t.title.contains("Review 中文 mixed task"))
            } else {
                tasks.row_data(1)
            };
            if let Some(t) = selected {
                u.invoke_list_open_task(t.id, t.revision);
            }
        }
    }
    if args.iter().any(|x| x == "--preview-settings") {
        u.set_settings_open(true);
        if args.iter().any(|x| x == "--preview-picker") {
            u.set_picker_open(true);
        }
    }
    if has("--preview-settings") || has("--preview-about") {
        u.set_settings_open(true);
        u.set_about_open(has("--preview-about"));
        if let Some(section)=arg("--preview-section"){
            let n=section.parse::<i32>()?;
            anyhow::ensure!((0..=4).contains(&n),"invalid settings section");
            if !has("--preview-live"){u.set_settings_section(n);}
        }
        if let Some(query)=arg("--preview-query"){u.set_settings_query(query.into());}
        u.set_diagnostics_open(has("--preview-diagnostics"));
    }
    if args.iter().any(|x| x == "--preview-edit") {
        use slint::Model;
        let task = u.get_tasks().row_data(0).context("missing preview task")?;
        u.invoke_begin_edit(task.id_text, task.rev_text);
    }
    let size = if args.iter().any(|x| x == "--preview-small") {
        slint::LogicalSize::new(790., 650.)
    } else if args.iter().any(|x| x == "--preview-wide") {
        slint::LogicalSize::new(1250.,740.)
    } else {
        slint::LogicalSize::new(1000., 700.)
    };
    u.window().set_size(size);
    // GPU screenshots require an initialized, rendered window. The test script
    // launches this option on an isolated desktop, never on the user's desktop.
    if args.iter().any(|x| x == "--preview-live") {
        u.show()?;
        // Native category anchors only exist after first layout. Exercise a real navigation click.
        if let Some(n)=arg("--preview-section").and_then(|s|s.parse::<i32>().ok()){
            let weak=u.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(650),move||{
                if let Some(w)=weak.upgrade(){scroll_preview::click(&w,n);}
            });
        }
        let weak = u.as_weak();
        let target=path.to_string();
        let rail_probe=args.iter().any(|x|x=="--preview-sidebar-probe");
        let scroll_probe=has("--preview-settings-scroll-probe");
        let hover_probe=args.iter().any(|x|x=="--preview-year-hover");
        let delay=if arg("--preview-section").is_some(){1250}else{650};
        let note_wheel=has("--preview-note-wheel") && has("--preview-list-note-stress") && has("--preview-wide");
        let outcome = Rc::new(RefCell::new(None));
        let result = outcome.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(delay), move || {
            if scroll_probe {if let Some(ui)=weak.upgrade(){scroll_preview::run(&ui,&target,result);return;}}
            if rail_probe {if let Some(ui)=weak.upgrade(){sidebar_probe(&ui,&target,result);return;}}
            *result.borrow_mut() = Some((|| {
                let ui = weak.upgrade().context("preview window closed")?;
                if note_wheel {
                    use slint::platform::WindowEvent;
                    let p=slint::LogicalPosition::new(1100.,354.);
                    ui.window().dispatch_event(WindowEvent::PointerMoved{position:p});
                    ui.window().dispatch_event(WindowEvent::PointerScrolled{position:p,delta_x:0.,delta_y:-390.});
                    ui.window().dispatch_event(WindowEvent::PointerExited);
                }
                if hover_probe {year_hover_probe(&ui,&target)}else{write_snapshot(&ui,&target)}
            })());
            let _ = slint::quit_event_loop();
        });
        slint::run_event_loop()?;
        u.hide()?;
        return outcome
            .borrow_mut()
            .take()
            .context("live preview aborted")?;
    }
    write_snapshot(u, path)
}
fn write_snapshot(u: &DayWindow, path: &str) -> Result<()> {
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


// Test the actual visible Slint scene after a live render is initialized.
// This path is only used with synthetic --preview memory data.
fn year_hover_probe(u:&DayWindow,path:&str)->Result<()>{
    use slint::Model;
    use slint::platform::{WindowEvent,PointerEventButton};
    anyhow::ensure!(u.get_view_kind()==3,"Year hover preview requires --preview-year");
    let month=u.get_year_months().row_data(0).context("January missing")?;
    let before_iso=u.get_year_selected();
    let target=month.days.iter().find(|d|d.label.as_str()=="15"&&d.iso!=before_iso)
        .or_else(||month.days.iter().find(|d|d.label.as_str()=="16")).context("Year probe date missing")?;
    let pos=slint::LogicalPosition::new(220.+32.8*(target.col as f32+0.5),166.+21.5*(target.row as f32+0.5));
    u.window().dispatch_event(WindowEvent::PointerExited);
    let before=u.window().take_snapshot()?;
    u.window().dispatch_event(WindowEvent::PointerMoved{position:pos});
    let hovered=u.window().take_snapshot()?;
    write_snapshot(u,path)?;
    let (w,h)=(hovered.width() as usize,hovered.height() as usize);
    let x=(pos.x*w as f32/1000.).round() as usize;
    let y=(pos.y*h as f32/700.).round() as usize;
    let pixels=|one:&slint::SharedPixelBuffer<slint::Rgba8Pixel>,two:&slint::SharedPixelBuffer<slint::Rgba8Pixel>|{
        let mut changed=0;
        for yy in y.saturating_sub(8)..(y+8).min(h){for xx in x.saturating_sub(12)..(x+12).min(w){
            if one.as_slice()[yy*w+xx]!=two.as_slice()[yy*w+xx]{changed+=1;}
        }}
        changed
    };
    anyhow::ensure!(u.get_year_selected()==before_iso,"Hover changed selected date");
    anyhow::ensure!(pixels(&before,&hovered)>=3,"Year hover has no visible highlight at {} (diagnostic {})",target.iso,u.get_year_hovered());
    u.window().dispatch_event(WindowEvent::PointerExited);
    let cleared=u.window().take_snapshot()?;
    anyhow::ensure!(pixels(&before,&cleared)<=2,"Year hover highlight remained after pointer exit");
    u.window().dispatch_event(WindowEvent::PointerMoved{position:pos});
    u.window().dispatch_event(WindowEvent::PointerPressed{position:pos,button:PointerEventButton::Left});
    u.window().dispatch_event(WindowEvent::PointerReleased{position:pos,button:PointerEventButton::Left});
    anyhow::ensure!(u.get_view_kind()==3&&u.get_year_selected()==target.iso,"Year hover target clicked wrong date: expected {}, got {}",target.iso,u.get_year_selected());
    Ok(())
}

fn sidebar_probe(panel:&DayWindow,target:&str,done:Rc<RefCell<Option<Result<()>>>>){
    use slint::platform::{WindowEvent,PointerEventButton};
    // All operations are on preview's in-memory Store and its own native Window.
    fn next(ui:slint::Weak<DayWindow>,target:String,done:Rc<RefCell<Option<Result<()>>>>,speed:i32){
        let result=(||->Result<()>{
            let w=ui.upgrade().context("closed QA window")?;
            if speed>3 {write_snapshot(&w,&target)?;*done.borrow_mut()=Some(Ok(()));let _=slint::quit_event_loop();return Ok(())}
            let folded=speed%2==0;
            let wanted=if folded{56.0f32}else{194.0f32};
            let previous=if folded{194.0f32}else{56.0f32};
            w.invoke_change_preference("animation_speed".into(),speed);
            let _=w.window().take_snapshot()?;
            anyhow::ensure!((w.get_sidebar_visible_width()-previous).abs()<1.,"rail was not at previous endpoint before click: speed {speed}, observed {}",w.get_sidebar_visible_width());
            let p=slint::LogicalPosition::new(28.,26.);
            w.window().dispatch_event(WindowEvent::PointerMoved{position:p});
            w.window().dispatch_event(WindowEvent::PointerPressed{position:p,button:PointerEventButton::Left});
            w.window().dispatch_event(WindowEvent::PointerReleased{position:p,button:PointerEventButton::Left});
            anyhow::ensure!(w.get_sidebar_collapsed()==folded,"fold pointer did not activate at y={}",p.y);
            let _=w.window().take_snapshot()?;
            let start=w.get_sidebar_visible_width();
            if speed==0{anyhow::ensure!((start-wanted).abs()<1.,"off did not snap: {start}");}
            let t=std::time::Instant::now();let ui2=ui.clone();let done2=done.clone();let f=target.clone();
            slint::Timer::single_shot(std::time::Duration::from_millis(45),move||{
                let Some(u)=ui2.upgrade() else { return };
                let mid=u.get_sidebar_visible_width();let ms=t.elapsed().as_millis();let ui3=ui2.clone();
                slint::Timer::single_shot(std::time::Duration::from_millis(380),move||{
                    let r=(||->Result<()>{let u=ui3.upgrade().context("closed QA window")?;let end=u.get_sidebar_visible_width();
                        anyhow::ensure!((end-wanted).abs()<1.,"rail did not settle, speed {speed}: {end}");
                        if speed>0 && ms<75 {anyhow::ensure!(mid<194.&&mid>56.,"no intermediate frame, speed {speed}: {mid} at {ms} ms");}
                        use std::io::Write;
                        writeln!(std::fs::OpenOptions::new().create(true).append(true).open(format!("{f}.timings"))?,
                            "{speed} start={start:.1} at_{ms}ms={mid:.1} end={end:.1}")?;
                        next(ui3.clone(),f.clone(),done2.clone(),speed+1);Ok(())
                    })();
                    if let Err(e)=r {let _=std::fs::write(format!("{f}.error"),e.to_string());*done2.borrow_mut()=Some(Err(e));let _=slint::quit_event_loop();}
                });
            });Ok(())
        })();if let Err(e)=result {let _=std::fs::write(format!("{target}.error"),e.to_string());*done.borrow_mut()=Some(Err(e));let _=slint::quit_event_loop();}
    }
    next(panel.as_weak(),target.to_owned(),done,0);
}

#[path="settings_scroll_preview.rs"]
mod scroll_preview;
