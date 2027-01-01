// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use dorelay_core::today;
use slint::Model;

fn loc<'a>(u: &DayWindow, zh: &'a str, tw: &'a str, en: &'a str) -> &'a str {
    let d = u.global::<Design>();
    if d.get_english() { en } else if d.get_traditional() { tw } else { zh }
}

pub fn refresh(a: &App, u: &DayWindow) -> Result<()> {
    let day = today();
    let active = a.db.daily_habits(&day)?;
    let archived = a.db.habit_definitions(true)?.into_iter().filter(|h|h.archived).collect::<Vec<_>>();
    let s = u.global::<DailyState>();
    s.set_day(day.into());
    s.set_total(active.len().min(i32::MAX as usize) as i32);
    s.set_completed(active.iter().filter(|h|h.done).count().min(i32::MAX as usize) as i32);
    s.set_archive_count(archived.len().min(i32::MAX as usize) as i32);
    let rows = if s.get_show_archived() {
        archived.into_iter().map(|h|UiHabit {
            id:h.id.to_string().into(), revision:h.revision.to_string().into(),
            title:h.title.into(), done:false, archived:true
        }).collect::<Vec<_>>()
    } else {
        active.into_iter().map(|h|UiHabit {
            id:h.id.to_string().into(), revision:h.revision.to_string().into(),
            title:h.title.into(), done:h.done, archived:false
        }).collect::<Vec<_>>()
    };
    // Never silently update an in-flight editor's revision. A stale draft must not
    // overwrite a title which was changed in another window/client.
    s.set_rows(ModelRc::new(VecModel::from(rows)));
    Ok(())
}

fn clear_editor(s: &DailyState<'_>) {
    s.set_edit_id("".into()); s.set_edit_revision("".into()); s.set_draft("".into());
}

fn change<F>(a: &Rc<App>, edit: F)
where F: FnOnce(&App,&DayWindow)->Result<()>
{
    let Some(u)=a.ui.upgrade() else{return};
    let s=u.global::<DailyState>();
    s.set_message("".into());
    match edit(a,&u) {
        Ok(()) => {
            if !a.test&&!a.demo { dorelay_core::signal::changed(&db_path()); }
            a.report(a.refresh());
        }
        Err(e) => {
            // Reload the active model even on conflicts. Keep the draft so the
            // user may copy it or cancel/reopen the latest version.
            a.report(refresh(a,&u));
            let text=e.to_string();
            let reason=if text.contains("changed") || text.contains("not active") || text.contains("not found"){
                loc(&u,"习惯已变更，已刷新。请重新选择后再试。","習慣已變更，已重新整理。請重新選擇後再試。","This habit changed. Select the refreshed row and try again.")
            }else if text.contains("new date"){
                loc(&u,"日期已变更，请按新的日期重新打卡。","日期已變更，請按新的日期重新打卡。","The date changed. Please check in for the new day.")
            }else if text.contains("title") || text.contains("name") || text.contains("名称") || text.contains("标题") {
                loc(&u,"请使用有效且不与现有习惯重复的名称。","請使用有效且不與現有習慣重複的名稱。","Use a valid name that no other active habit is using.")
            }else{
                s.set_message(text.into());return;
            };
            s.set_message(reason.into());
        }
    }
}

pub fn events(a:&Rc<App>,u:&DayWindow) {
    let state=u.global::<DailyState>();
    let b=a.clone();
    state.on_display(move |archive|{
        if let Some(u)=b.ui.upgrade(){
            let s=u.global::<DailyState>();s.set_show_archived(archive);s.set_message("".into());
            clear_editor(&s);b.report(refresh(&b,&u));
        }
    });
    let b=a.clone();
    state.on_save(move |id,rev,name|{
        change(&b,|a,u|{
            if id.is_empty(){a.db.create_habit(name.trim())?;}
            else{a.db.rename_habit(id.parse()?,rev.parse()?,name.trim())?;}
            clear_editor(&u.global::<DailyState>());Ok(())
        });
    });
    let b=a.clone();
    state.on_check(move |id,rev,day,done|{
        change(&b,|a,_|{
            anyhow::ensure!(day.as_str()==today(),"new date");
            a.db.set_habit_done(id.parse()?,day.as_str(),rev.parse()?,done)?;Ok(())
        });
    });
    let b=a.clone();
    state.on_archive(move |id,rev,archive|{
        change(&b,|a,u|{
            a.db.set_habit_archived(id.parse()?,rev.parse()?,archive)?;
            let s=u.global::<DailyState>();
            if s.get_edit_id()==id{clear_editor(&s);}
            Ok(())
        });
    });
}

pub fn self_check(a:&Rc<App>,u:&DayWindow)->Result<()> {
    anyhow::ensure!(a.test,"Habit self-check requires the isolated test store");
    u.invoke_open_view(5);
    anyhow::ensure!(u.get_view_kind()==5);
    let s=u.global::<DailyState>();
    let before=s.get_total();
    s.invoke_save("".into(),"".into(),"Fixture daily habit".into());
    anyhow::ensure!(s.get_total()==before+1);
    let pick=||->Result<UiHabit>{
        (0..s.get_rows().row_count()).filter_map(|i|s.get_rows().row_data(i))
            .find(|h|h.title.starts_with("Fixture daily")).context("Habit missing from UI model")
    };
    let h=pick()?;let date=s.get_day();let previous=s.get_completed();
    s.invoke_check(h.id.clone(),h.revision.clone(),date.clone(),true);
    anyhow::ensure!(pick()?.done && s.get_completed()==previous+1);
    // Simulate a concurrently changed title and a rejected stale editor save.
    let checked=pick()?;
    a.db.rename_habit(checked.id.parse()?,checked.revision.parse()?,"Fixture daily external")?;
    s.invoke_save(checked.id.clone(),checked.revision,"Fixture daily stale overwrite".into());
    anyhow::ensure!(!s.get_message().is_empty()&&pick()?.title.as_str()=="Fixture daily external");
    let current=pick()?;
    s.invoke_save(current.id.clone(),current.revision,"Fixture daily renamed".into());
    let renamed=pick()?;anyhow::ensure!(renamed.title.as_str()=="Fixture daily renamed");
    let tomorrow=(Local::now().date_naive()+chrono::Duration::days(1)).to_string();
    anyhow::ensure!(a.db.daily_habits(&tomorrow)?.iter().any(|x|x.id.to_string()==renamed.id.as_str()&&!x.done));
    s.invoke_archive(renamed.id.clone(),renamed.revision,true);
    anyhow::ensure!(s.get_total()==before&&s.get_archive_count()>0);
    s.invoke_display(true);
    let archived=pick()?;anyhow::ensure!(archived.archived);
    s.invoke_archive(archived.id.clone(),archived.revision,false);s.invoke_display(false);
    let restored=pick()?;anyhow::ensure!(restored.done&&s.get_total()==before+1);
    s.invoke_check(restored.id.clone(),restored.revision,date,false);
    anyhow::ensure!(!pick()?.done&&s.get_completed()==previous);
    Ok(())
}
