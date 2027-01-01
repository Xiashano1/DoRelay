// SPDX-License-Identifier: GPL-3.0-only
//! Standalone, disposable sample workspace. Never opens the user's database.
use anyhow::Result;
use chrono::{Datelike, Days, NaiveDate};
use dorelay_core::{Store, INBOX_ID};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn demo_namespace() -> PathBuf {
    if let Some(p) = std::env::var_os("DORELAY_DB").map(PathBuf::from) {
        if crate::calendar_qa::directory(&p).is_some() {
            return p;
        }
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir()
        .join(format!("dorelay-demo-{}-{nonce}", std::process::id()))
        .join("memory-only.sqlite3")
}

pub fn seed(db: &Store, today: NaiveDate) -> Result<()> {
    db.set_preference("dark", 1)?;
    let project = db.create_list("项目计划")?.id;
    let study = db.create_list("学习清单")?.id;
    let life = db.create_list("生活安排")?.id;
    let ideas = db.create_list("灵感收集")?.id;
    let tasks = [
        (
            project,
            "09:00晨间项目检查",
            Some("09:00-09:25"),
            true,
            "检查看板和本周进度；这是演示内容。",
        ),
        (
            study,
            "阅读开发文档",
            Some("10:00-11:20"),
            true,
            "记录 API 设计和关键示例。",
        ),
        (
            project,
            "完善项目原型",
            Some("13:30-15:00"),
            false,
            "梳理主界面；整理三个待验证的交互。",
        ),
        (
            study,
            "整理学习笔记",
            Some("15:30-16:10"),
            false,
            "给每个知识点补一个例子。",
        ),
        (
            life,
            "晚间散步",
            Some("18:00-18:30"),
            false,
            "休息一下，随后再继续。",
        ),
        (
            project,
            "Review weekly plan",
            Some("20:00"),
            false,
            "Sample bilingual task.",
        ),
        (
            INBOX_ID,
            "收集本周想法",
            None,
            false,
            "没有具体时间的今日任务。",
        ),
        (
            INBOX_ID,
            "整理明天的清单",
            None,
            false,
            "示例日程：可尝试完成或修改。",
        ),
    ];
    let today_iso = today.to_string();
    for (list, title, clock, done, notes) in tasks {
        let t = db.add_list_task(list, title, Some(&today_iso), clock, notes)?;
        if done {
            db.complete(t.id, t.revision, true)?;
        }
    }
    for (list, title, done, notes) in [
        (
            INBOX_ID,
            "整理工作台截图",
            false,
            "未安排日期，留在收集箱。",
        ),
        (INBOX_ID, "试试任务分类", false, "点击右侧详情可指定日期。"),
        (
            INBOX_ID,
            "完成一次演示交互",
            true,
            "模拟已完成的收集箱条目。",
        ),
        (
            ideas,
            "设计一个轻量工具",
            false,
            "记录几个功能点和使用场景。",
        ),
        (ideas, "收集界面灵感", false, "无日期的想法可以以后再安排。"),
        (study, "阅读 Rust 基础章节", false, "安排一天专注阅读。"),
        (life, "采购日用品", false, "暂未确定日期。"),
        (project, "归档旧设计草稿", true, "示例已完成事项。"),
    ] {
        let t = db.add_list_task(list, title, None, None, notes)?;
        if done {
            db.complete(t.id, t.revision, true)?;
        }
    }
    let offsets = [
        -14, -8, -6, -4, -3, -2, -1, 1, 2, 3, 4, 5, 6, 7, 9, 12, 16, 21, 28, 35,
    ];
    let titles = [
        "整理项目需求",
        "学习新知识",
        "复盘进度",
        "准备下一阶段",
        "补充设计记录",
        "预留休息时间",
    ];
    let clocks = [
        Some("09:30-10:15"),
        Some("14:00-15:00"),
        Some("19:10"),
        None,
    ];
    for (i, offset) in offsets.into_iter().enumerate() {
        let day = if offset < 0 {
            today.checked_sub_days(Days::new((-offset) as u64))
        } else {
            today.checked_add_days(Days::new(offset as u64))
        };
        let Some(day) = day.filter(|d| (1900..=2200).contains(&d.year())) else {
            continue;
        };
        let list = [project, study, life][i % 3];
        let t = db.add_list_task(
            list,
            titles[i % titles.len()],
            Some(&day.to_string()),
            clocks[i % clocks.len()],
            "演示日历安排。",
        )?;
        if offset < 0 && i % 2 == 0 {
            db.complete(t.id, t.revision, true)?;
        }
    }
    for year in [today.year() - 1, today.year(), today.year() + 1] {
        if !(1900..=2200).contains(&year) {
            continue;
        }
        for month in 1..=12 {
            if year != today.year() && month % 3 != 0 {
                continue;
            }
            let day = NaiveDate::from_ymd_opt(year, month, 12).unwrap();
            let t = db.add_list_task(
                project,
                "月度计划检查",
                Some(&day.to_string()),
                Some("10:00-10:45"),
                "年度日历示例。",
            )?;
            if day < today {
                db.complete(t.id, t.revision, true)?;
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_has_safe_memory_only_coverage() {
        let db = Store::memory().unwrap();
        let day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        seed(&db, day).unwrap();
        let today = db.list(&day.to_string()).unwrap();
        assert!(
            today.len() >= 8
                && today.iter().any(|t| t.done)
                && today.iter().any(|t| t.duration_minutes.is_some())
        );
        assert!(db.task_lists().unwrap().len() >= 5);
        assert!(db
            .list_tasks(INBOX_ID)
            .unwrap()
            .iter()
            .any(|t| t.date.is_none()));
        assert!(db.day_counts("2027-02-01", "2027-12-31").unwrap().len() >= 11);
        assert!(!db.preferences().unwrap().auto_check_updates);
    }
}
