// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in diagnostics used only on an isolated, explicitly selected test DB.
//! No file is created for normal users; synthetic QA views have no private data.
use super::*;
use slint::Model;
use std::path::{Path, PathBuf};
pub fn directory(path: &Path) -> Option<PathBuf> {
    if std::env::var("DORELAY_CALENDAR_QA").as_deref() != Ok("1")
        || std::env::var_os("DORELAY_DB").is_none()
    {
        return None;
    }
    let dir = path.parent()?.canonicalize().ok()?;
    let temp = std::env::temp_dir().canonicalize().ok()?;
    if dir == temp || !dir.starts_with(temp) {
        return None;
    }
    let name = dir.file_name()?.to_string_lossy();
    if !name.starts_with("dorelay-calendar-qa-") && !name.starts_with("dorelay-demo-qa-") {
        return None;
    }
    Some(dir)
}
pub fn start(a: &Rc<App>, path: &Path) -> Option<Timer> {
    let file = directory(path)?.join("calendar-qa-state.json");
    let weak = Rc::downgrade(a);
    let last = RefCell::new(String::new());
    let timer = Timer::default();
    timer.start(TimerMode::Repeated,Duration::from_millis(70),move||{
        let Some(a)=weak.upgrade()else{return;};
        let Some(u)=a.ui.upgrade()else{return;};
        let months=u.get_year_months().iter().map(|m|serde_json::json!({
            "iso":m.iso.as_str(),"days":m.days.iter().map(|d|serde_json::json!({"iso":d.iso.as_str(),"label":d.label.as_str(),"row":d.row,"col":d.col})).collect::<Vec<_>>()
        })).collect::<Vec<_>>();
        let snapshot=serde_json::json!({
            "view_kind":u.get_view_kind(),"editing_task":u.get_edit_id().as_str(),"settings_open":u.get_settings_open(),"selected":a.day.get().to_string(),
            "lang_mode":u.get_lang_mode(),"theme_mode":u.get_theme_mode(),
            "settings_query":u.get_settings_query().as_str(),"about_open":u.get_about_open(),"settings_section":u.get_settings_active_section(),"settings_offset":u.get_settings_offset(),"diagnostics_open":u.get_diagnostics_open(),
            "picker_owner":u.global::<PickerState>().get_owner(),"picker_query":u.global::<PickerState>().get_query().as_str(),"pick_matches":u.global::<PickerState>().get_indices().row_count(),
            "ui_font":u.get_chosen_font().as_str(),"mono_font":u.get_chosen_mono_font().as_str(),"latin_face":u.global::<Design>().get_latin_font().as_str(),"cjk_face":u.global::<Design>().get_cjk_font().as_str(),"mono_face":u.global::<Design>().get_mono_font().as_str(),
            "english":u.global::<Design>().get_english(),"traditional":u.global::<Design>().get_traditional(),
            "dark":u.global::<Design>().get_dark(),
            "heading":u.get_calendar_heading().as_str(),"year_hovered":u.get_year_hovered().as_str(),"year_selected":u.get_year_selected().as_str(),
            "month_center":a.month_center.get().to_string(),"month_offset":u.get_month_offset(),"scroll_offset":u.get_scroll_offset(),
            "month_days":u.get_month_days().iter().map(|d|serde_json::json!({"iso":d.iso.as_str(),"day":d.day.as_str(),"active":d.active_month,"selected":d.selected,"summary":d.summary.as_str(),"count":d.count.as_str(),"row":d.row,"col":d.col})).collect::<Vec<_>>(),
            "week_cells":u.get_week_cells().iter().map(|d|serde_json::json!({"iso":d.iso.as_str(),"selected":d.selected})).collect::<Vec<_>>(),
            "year_months":months, "active_list_id":u.get_active_list_id().as_str(),"list_total":u.get_active_list_total(),
            "task_count":u.get_tasks().row_count(),"demo":a.demo,
        });
        let s=snapshot.to_string();if s!=*last.borrow(){if std::fs::write(&file,&s).is_ok(){*last.borrow_mut()=s;}}
    });
    Some(timer)
}
