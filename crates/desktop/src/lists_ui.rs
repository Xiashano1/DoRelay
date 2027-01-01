// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use dorelay_core::{INBOX_ID, ListTask};
use slint::Model;

fn clean_optional(s: &str) -> Option<&str> {
    let s = s.trim();
    (!s.is_empty()).then_some(s)
}

fn notify(a: &App) {
    if !a.test { dorelay_core::signal::changed(&db_path()); }
}

pub fn refresh(a: &App, u: &DayWindow) -> Result<()> {
    let categories=a.db.task_lists()?;
    let requested=u.get_active_list_id().parse::<i64>().unwrap_or(INBOX_ID);
    let selected=categories.iter().find(|c| c.id==requested)
        .or_else(||categories.iter().find(|c|c.id==INBOX_ID)).context("Inbox missing")?;
    let destination=u.get_lists().row_data(u.get_list_edit_category().max(0) as usize).map(|c|c.id);
    let design=u.global::<Design>();
    let lang=ui_locale::from_flags(design.get_english(),design.get_traditional());
    u.set_list_names(ModelRc::new(VecModel::from(categories.iter().map(|c|{
        ui_locale::list_name(lang,c.id==INBOX_ID,&c.name).into()
    }).collect::<Vec<_>>())));
    u.set_lists(ModelRc::new(VecModel::from(categories.iter().map(|c|UiList{
        id:c.id.to_string().into(),revision:c.revision.to_string().into(),
        name:ui_locale::list_name(lang,c.id==INBOX_ID,&c.name).into(),pending:c.open_count.clamp(0,i32::MAX as i64) as i32,total:c.total_count.clamp(0,i32::MAX as i64) as i32,inbox:c.id==INBOX_ID,
    }).collect::<Vec<_>>())));
    u.set_active_list_id(selected.id.to_string().into());
    u.set_active_list_revision(selected.revision.to_string().into());
    u.set_active_list_name(ui_locale::list_name(lang,selected.id==INBOX_ID,&selected.name).into());
    u.set_active_list_inbox(selected.id==INBOX_ID);
    let mut tasks=a.db.list_tasks(selected.id)?;
    tasks.sort_by(|x,y|x.done.cmp(&y.done).then_with(||x.date.is_none().cmp(&y.date.is_none())).then_with(||x.date.cmp(&y.date)).then_with(||x.time.cmp(&y.time)).then_with(||x.id.cmp(&y.id)));
    let total=tasks.len().min(i32::MAX as usize) as i32;
    let pending=tasks.iter().filter(|t|!t.done).count().min(i32::MAX as usize) as i32;
    u.set_active_list_total(total);
    u.set_active_list_pending(pending);
    if !u.get_list_edit_id().is_empty()&&!tasks.iter().any(|t|t.id.to_string()==u.get_list_edit_id().as_str()){
        u.set_list_edit_id("".into());
        u.set_list_task_delete_confirm(false);
    }
    if let Some(id)=destination {
        if let Some(index)=categories.iter().position(|c|c.id.to_string()==id.as_str()){
            u.set_list_edit_category(index as i32);
        }else{
            let index=categories.iter().position(|c|c.id==INBOX_ID).unwrap_or(0);
            u.set_list_edit_category(index as i32);
        }
    }
    u.set_list_tasks(ModelRc::new(VecModel::from(tasks.into_iter().filter(|t|u.get_show_completed()||!t.done).map(|t|UiListTask{
        id:t.id.to_string().into(),revision:t.revision.to_string().into(),title:t.title.into(),
        date:t.date.unwrap_or_default().into(),clock:t.time.unwrap_or_default().into(),
        notes:t.notes.into(),done:t.done,category:t.list_id.to_string().into(),
    }).collect::<Vec<_>>())));
    Ok(())
}

fn open_task(u:&DayWindow,t:ListTask) {
    u.set_list_edit_id(t.id.to_string().into());
    u.set_list_edit_revision(t.revision.to_string().into());
    u.set_list_edit_title(t.title.into());
    u.set_list_edit_date(t.date.unwrap_or_default().into());
    u.set_list_edit_clock(t.time.unwrap_or_default().into());
    u.set_list_edit_notes(t.notes.into());
    let index=(0..u.get_lists().row_count()).find(|i|u.get_lists().row_data(*i).is_some_and(|c|c.id.as_str()==t.list_id.to_string())).unwrap_or(0);
    u.set_list_edit_category(index as i32);
    u.set_list_task_delete_confirm(false);
}

pub fn events(a:&Rc<App>,u:&DayWindow) {
    let a=a.clone();
    let b=a.clone();
    u.on_list_select(move |id|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            let id_i=id.parse::<i64>()?;
            anyhow::ensure!(b.db.task_lists()?.iter().any(|c|c.id==id_i),"List no longer exists");
            u.set_active_list_id(id);u.set_list_edit_id("".into());
            u.set_list_rename_open(false);u.set_list_delete_confirm(false);u.set_list_task_delete_confirm(false);
            b.refresh()
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_create(move |name|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            let list=b.db.create_list(name.trim())?;
            u.set_list_new_name("".into());
            u.set_active_list_id(list.id.to_string().into());
            u.set_list_edit_id("".into());u.set_list_rename_open(false);u.set_list_delete_confirm(false);
            notify(&b);b.refresh()
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_rename(move |name|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            b.db.rename_list(u.get_active_list_id().parse()?,u.get_active_list_revision().parse()?,name.trim())?;
            u.set_list_rename_open(false);notify(&b);b.refresh()
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_delete(move ||{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            if !u.get_list_delete_confirm(){u.set_list_delete_confirm(true);return Ok(());}
            b.db.delete_list(u.get_active_list_id().parse()?,u.get_active_list_revision().parse()?)?;
            u.set_active_list_id(INBOX_ID.to_string().into());u.set_list_edit_id("".into());
            u.set_list_delete_confirm(false);u.set_list_rename_open(false);notify(&b);b.refresh()
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_add_task(move |title|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            b.db.add_list_task(u.get_active_list_id().parse()?,title.trim(),None,None,"")?;
            u.set_list_new_task("".into());notify(&b);b.refresh()
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_open_task(move |id,rev|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            let id=id.parse::<i64>()?;let rev=rev.parse::<i64>()?;
            let task=b.db.list_tasks(u.get_active_list_id().parse()?)?.into_iter().find(|t|t.id==id&&t.revision==rev).context("Task changed; select again")?;
            open_task(&u,task);
            Ok(())
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_toggle(move |id,rev,done|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            let changed=b.db.complete(id.parse()?,rev.parse()?,done)?;
            if u.get_list_edit_id()==id{u.set_list_edit_revision(changed.revision.to_string().into());}
            notify(&b);b.refresh()?;u.invoke_pulse_task(id);Ok(())
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_save_task(move |id,rev,title,date,clock,destination|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            let dest=u.get_lists().row_data(destination.max(0) as usize).context("List no longer exists")?.id.parse()?;
            b.db.edit_list_task(id.parse()?,rev.parse()?,dest,title.trim(),clean_optional(date.as_str()),clean_optional(clock.as_str()),u.get_list_edit_notes().as_str())?;
            u.set_list_edit_id("".into());u.set_list_task_delete_confirm(false);notify(&b);b.refresh()
        })();b.report(r);
    });
    let b=a.clone();
    u.on_list_delete_task(move |id,rev|{
        let r=(||{
            let u=b.ui.upgrade().context("Window closed")?;
            if !u.get_list_task_delete_confirm(){u.set_list_task_delete_confirm(true);return Ok(());}
            b.db.delete_list_task(id.parse()?,rev.parse()?)?;
            u.set_list_edit_id("".into());u.set_list_task_delete_confirm(false);notify(&b);b.refresh()
        })();b.report(r);
    });
}

pub fn self_check(a:&Rc<App>, u:&DayWindow)->Result<()>{
    let today=Local::now().date_naive().to_string();
    u.invoke_open_view(4);
    anyhow::ensure!(u.get_view_kind()==4 && u.get_active_list_id().as_str()=="1");
    u.invoke_list_create("Fixture list".into());
    let list_id=u.get_active_list_id().parse::<i64>()?;
    anyhow::ensure!(list_id!=INBOX_ID);
    u.invoke_list_add_task("Unscheduled fixture".into());
    let item=u.get_list_tasks().row_data(0).context("List task missing")?;
    let id=item.id.parse::<i64>()?;
    anyhow::ensure!(item.date.is_empty() && a.db.list_range(&today,&today)?.iter().all(|t|t.id!=id));
    u.invoke_list_open_task(item.id.clone(),item.revision.clone());
    u.set_list_edit_notes("Fixture notes".into());
    u.invoke_list_save_task(item.id.clone(),item.revision.clone(),"Scheduled fixture".into(),today.clone().into(),"09:10-09:40".into(),u.get_list_edit_category());
    let entry=a.db.list_tasks(list_id)?.into_iter().find(|t|t.id==id).context("Edited entry missing")?;
    anyhow::ensure!(entry.notes=="Fixture notes" && entry.date.as_deref()==Some(today.as_str()) && a.db.list_range(&today,&today)?.iter().any(|t|t.id==id));
    u.invoke_list_toggle(id.to_string().into(),entry.revision.to_string().into(),true);
    anyhow::ensure!(a.db.list_tasks(list_id)?.iter().find(|t|t.id==id).is_some_and(|t|t.done));
    u.invoke_list_rename("Renamed fixture".into());
    anyhow::ensure!(a.db.task_lists()?.iter().find(|c|c.id==list_id).is_some_and(|c|c.name=="Renamed fixture"));
    u.invoke_list_delete();u.invoke_list_delete();
    anyhow::ensure!(a.db.task_lists()?.iter().all(|c|c.id!=list_id));
    let moved=a.db.list_tasks(INBOX_ID)?.into_iter().find(|t|t.id==id).context("Task must survive list deletion")?;
    u.invoke_list_delete_task(id.to_string().into(),moved.revision.to_string().into());
    u.invoke_list_delete_task(id.to_string().into(),moved.revision.to_string().into());
    anyhow::ensure!(a.db.list_tasks(INBOX_ID)?.iter().all(|t|t.id!=id));
    Ok(())
}
