// SPDX-License-Identifier: Apache-2.0
//! DoRelay's UI-independent task domain and local SQLite storage.
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub date: String,
    pub time: Option<String>,
    pub due_at: Option<i64>,
    pub done: bool,
    pub revision: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_minutes: Option<i64>,
}
impl Task {
    pub fn time_label(&self) -> String {
        let Some(start) = &self.time else {
            return String::new();
        };
        let Some(minutes) = self.duration_minutes else {
            return start.clone();
        };
        let Ok(clock) = NaiveTime::parse_from_str(start, "%H:%M") else {
            return start.clone();
        };
        let (end, extra) = clock.overflowing_add_signed(chrono::Duration::minutes(minutes));
        format!(
            "{start}–{}{}",
            if extra > 0 { "次日" } else { "" },
            end.format("%H:%M")
        )
    }
}
/// A bounded sample of a calendar day, with the exact count of all tasks.
pub struct CalendarSummary {
    pub date: String,
    pub count: i64,
    pub samples: Vec<Task>,
}
pub struct Store {
    db: Connection,
}
pub mod storage;
pub mod habits;
mod edge_prefs;
pub fn db_path() -> PathBuf {
    // Interactive entrypoints validate the locator before opening any DB.
    storage::active_path().unwrap_or_else(|_| storage::base().join("DoRelay").join("dorelay.sqlite3"))
}
/// Preview compatibility: prefer the new database, or use the existing old one in place.
/// Never move/copy/read the old file merely to determine its location.
fn default_db_path(base: &Path) -> PathBuf {
    let current = base.join("DoRelay").join("dorelay.sqlite3");
    let legacy = base.join("DayCue").join("daycue.sqlite3");
    if !current.exists() && legacy.is_file() {
        legacy
    } else {
        current
    }
}
pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}
pub fn parse_date(s: &str) -> Result<NaiveDate> {
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").context("日期格式应为 YYYY-MM-DD")?;
    ensure!(
        d.format("%Y-%m-%d").to_string() == s,
        "请输入完整日期 YYYY-MM-DD"
    );
    Ok(d)
}
fn due(date: &str, time: Option<&str>) -> Result<(Option<String>, Option<i64>)> {
    let d = parse_date(date)?;
    if let Some(s) = time.map(str::trim).filter(|x| !x.is_empty()) {
        let t = NaiveTime::parse_from_str(s, "%H:%M").context("时间格式应为 HH:MM，例如 09:30")?;
        let fmt = t.format("%H:%M").to_string();
        ensure!(fmt == s, "请使用 24 小时制 HH:MM，例如 09:30");
        let ts = Local
            .from_local_datetime(&d.and_time(t))
            .single()
            .context("此当地时间不存在或有歧义，请另选时间")?;
        Ok((Some(fmt), Some(ts.timestamp())))
    } else {
        Ok((None, None))
    }
}
/// Accept a clock point or a local time interval. Earlier end times mean next day.
fn schedule(date: &str, time: Option<&str>) -> Result<(Option<String>, Option<i64>, Option<i64>)> {
    let input = time.unwrap_or("").trim();
    if let Some((start, end)) = input.split_once(['-', '–', '—', '~', '至']) {
        let start = start.trim();
        let end = end.trim().trim_start_matches("次日").trim();
        let (clock, ts) = due(date, Some(start))?;
        ensure!(clock.is_some(), "区间必须填写开始时间");
        let a = NaiveTime::parse_from_str(start, "%H:%M")?;
        let b = NaiveTime::parse_from_str(end, "%H:%M").context("结束时间应为 HH:MM")?;
        ensure!(b.format("%H:%M").to_string() == end, "结束时间应为 HH:MM");
        let mut duration = b.signed_duration_since(a).num_minutes();
        if duration < 0 {
            duration += 1440;
        }
        ensure!((1..1440).contains(&duration), "开始与结束时间不能相同");
        return Ok((clock, ts, Some(duration)));
    }
    let (clock, ts) = due(date, time)?;
    Ok((clock, ts, None))
}
fn title(s: &str) -> Result<&str> {
    let v = s.trim();
    ensure!(
        !v.is_empty() && v.chars().count() <= 240 && !v.chars().any(char::is_control),
        "标题应为 1–240 个非控制字符"
    );
    Ok(v)
}
const TASK_FIELDS: &str =
    "id,title,day,clock,due_at,done,rev,CASE WHEN clock IS NOT NULL THEN duration_minutes END";
const SELECT: &str = "SELECT id,title,day,clock,due_at,done,rev,CASE WHEN clock IS NOT NULL THEN duration_minutes END FROM tasks";
fn task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        title: r.get(1)?,
        date: r.get(2)?,
        time: r.get(3)?,
        due_at: r.get(4)?,
        done: r.get(5)?,
        revision: r.get(6)?,
        duration_minutes: r.get(7)?,
    })
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(p)?
        }
        Self::init(Connection::open(path)?)
    }
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }
    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(3))?;
        let ver: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(ver <= 1, "数据库版本较新，请升级 DoRelay");
        let mode: String = db.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        if mode != "wal" && mode != "memory" {
            db.execute_batch("PRAGMA journal_mode=WAL;")?;
        }
        db.execute_batch("PRAGMA foreign_keys=ON;")?;
        // The common, already-migrated path must not acquire a writer lock or
        // bump data_version every time a UI or MCP process opens the database.
        if ver == 1 && Self::schema_ready(&db)? {
            return Ok(Self { db });
        }
        let tx =
            rusqlite::Transaction::new_unchecked(&db, rusqlite::TransactionBehavior::Immediate)?;
        let locked_ver: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(locked_ver <= 1, "数据库版本较新，请升级 DoRelay");
        tx.execute_batch("CREATE TABLE IF NOT EXISTS tasks (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, day TEXT NOT NULL, clock TEXT, due_at INTEGER, done INTEGER NOT NULL DEFAULT 0, notified INTEGER NOT NULL DEFAULT 0, rev INTEGER NOT NULL DEFAULT 1);
        CREATE INDEX IF NOT EXISTS tasks_day ON tasks(day,done,due_at);
        CREATE INDEX IF NOT EXISTS tasks_due ON tasks(done,notified,due_at);
        CREATE TABLE IF NOT EXISTS ui_undo (
            slot INTEGER PRIMARY KEY CHECK(slot=1), task_id INTEGER NOT NULL,
            title TEXT NOT NULL, day TEXT NOT NULL, clock TEXT, due_at INTEGER, done INTEGER NOT NULL,
            notified INTEGER NOT NULL, expected_rev INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS day_focus(day TEXT PRIMARY KEY, task_id INTEGER, source TEXT NOT NULL, rev INTEGER NOT NULL DEFAULT 1);
        CREATE TABLE IF NOT EXISTS batch_requests(request_id TEXT PRIMARY KEY, payload TEXT NOT NULL, ids TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS app_text_preferences(key TEXT PRIMARY KEY,value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS app_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
        PRAGMA user_version=1;")?;
        // Additive v1 migration: existing public clients still read the original columns.
        for table in ["tasks", "ui_undo"] {
            let count:i64=tx.query_row(&format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name='duration_minutes'"),[],|r|r.get(0))?;
            if count == 0 {
                tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN duration_minutes INTEGER CHECK(duration_minutes IS NULL OR duration_minutes BETWEEN 1 AND 1439)"))?;
            }
        }
        lists::migrate(&tx)?;
        habits::migrate(&tx)?;
        tx.commit()?;
        Ok(Self { db })
    }
    fn schema_ready(db: &Connection) -> Result<bool> {
        let tables: i64 = db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('tasks','ui_undo','day_focus','batch_requests','app_preferences','app_text_preferences','task_lists','habits','habit_schedule','habit_checks')",
            [], |r| r.get(0),
        )?;
        let indexes: i64 = db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name IN ('tasks_day','tasks_due','tasks_by_list','habits_live_name')",
            [], |r| r.get(0),
        )?;
        if tables != 10 || indexes != 4 {
            return Ok(false);
        }
        for table in ["tasks", "ui_undo"] {
            let count: i64 = db.query_row(&format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name='duration_minutes'"), [], |r| r.get(0))?;
            if count == 0 {
                return Ok(false);
            }
        }
        let cols: i64 = db.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('tasks') WHERE name IN ('list_id','notes')",
            [],
            |r| r.get(0),
        )?;
        Ok(cols == 2)
    }
    pub fn add(&self, text: &str, day: &str, clock: Option<&str>) -> Result<Task> {
        let t = title(text)?;
        let (c, ts, duration) = schedule(day, clock)?;
        self.db.execute(
            "INSERT INTO tasks(title,day,clock,due_at,duration_minutes)VALUES(?,?,?,?,?)",
            params![t, day, c, ts, duration],
        )?;
        self.one(self.db.last_insert_rowid())
    }
    pub fn one(&self, id: i64) -> Result<Task> {
        self.db
            .query_row(&format!("{SELECT} WHERE id=?"), [id], task_row)
            .context("找不到这项任务")
    }
    pub fn list(&self, day: &str) -> Result<Vec<Task>> {
        parse_date(day)?;
        let mut q = self.db.prepare(&format!(
            "{SELECT} WHERE day=? ORDER BY done, due_at IS NULL, due_at, id"
        ))?;
        let rs = q
            .query_map([day], task_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rs)
    }
    pub fn edit(
        &self,
        id: i64,
        rev: i64,
        text: Option<&str>,
        day: Option<&str>,
        clock: Option<&str>,
    ) -> Result<Task> {
        let old = self.one(id)?;
        let t = title(text.unwrap_or(&old.title))?;
        let d = day.unwrap_or(&old.date);
        let (c, parsed_ts, duration) = match clock {
            // An existing list-only task may be renamed through older tools.
            // Do not silently clear a dated task through the legacy edit API.
            _ if old.date.is_empty() && d.is_empty() => {
                let (_, c, ts, m) = lists::list_schedule(None, clock)?;
                (c, ts, m)
            }
            Some(v) => schedule(d, Some(v))?,
            None => {
                let (c, ts) = due(d, old.time.as_deref())?;
                (c, ts, old.duration_minutes)
            }
        };
        // Snooze keeps second-level precision. A title-only edit must not
        // silently move the reminder or reset its acknowledgment.
        let ts = if d == old.date && c == old.time {
            old.due_at
        } else {
            parsed_ts
        };
        let n=self.db.execute("UPDATE tasks SET title=?1,day=?2,clock=?3,due_at=?4,notified=CASE WHEN due_at IS ?4 THEN notified ELSE 0 END,duration_minutes=?5,rev=rev+1 WHERE id=?6 AND rev=?7",params![t,d,c,ts,duration,id,rev])?;
        ensure!(n == 1, "任务已经被修改，请刷新后再试");
        self.one(id)
    }
    pub fn complete(&self, id: i64, rev: i64, done: bool) -> Result<Task> {
        let n = self.db.execute(
            "UPDATE tasks SET done=?,rev=rev+1 WHERE id=? AND rev=?",
            params![done, id, rev],
        )?;
        ensure!(n == 1, "任务已变更或不存在，请刷新后再试");
        self.one(id)
    }
    pub fn snooze(&self, id: i64, rev: i64, minutes: i64) -> Result<Task> {
        ensure!((1..=10080).contains(&minutes), "推迟范围 1 分钟至 7 天");
        let when = Local::now() + chrono::Duration::minutes(minutes);
        let n=self.db.execute("UPDATE tasks SET day=?,clock=?,due_at=?,notified=0,rev=rev+1 WHERE id=? AND rev=? AND done=0",params![when.format("%Y-%m-%d").to_string(),when.format("%H:%M").to_string(),when.timestamp(),id,rev])?;
        ensure!(n == 1, "任务已完成、变更或不存在");
        self.one(id)
    }
    /// Store the one latest local panel change atomically alongside the mutation.
    /// The added table is optional to v0.1 clients (schema version remains 1).
    fn with_ui_undo(
        &self,
        id: i64,
        rev: i64,
        apply: impl FnOnce() -> Result<Task>,
    ) -> Result<Task> {
        let tx = self.db.unchecked_transaction()?;
        let n = self.db.execute(
            "INSERT OR REPLACE INTO ui_undo(slot,task_id,title,day,clock,due_at,done,notified,expected_rev,duration_minutes)
             SELECT 1,id,title,day,clock,due_at,done,notified,rev+1,duration_minutes FROM tasks WHERE id=? AND rev=?",
            params![id,rev],
        )?;
        ensure!(n == 1, "任务已更新，请刷新后再试");
        let result = apply()?;
        tx.commit()?;
        Ok(result)
    }
    pub fn edit_from_ui(&self, id: i64, rev: i64, text: &str, clock: &str) -> Result<Task> {
        self.with_ui_undo(id, rev, || {
            self.edit(id, rev, Some(text), None, Some(clock))
        })
    }
    /// Reschedule from the desktop without recreating a task or losing its identity.
    pub fn edit_on_day_from_ui(
        &self,
        id: i64,
        rev: i64,
        text: &str,
        day: &str,
        clock: &str,
    ) -> Result<Task> {
        self.with_ui_undo(id, rev, || {
            self.edit(id, rev, Some(text), Some(day), Some(clock))
        })
    }
    pub fn complete_from_ui(&self, id: i64, rev: i64, done: bool) -> Result<Task> {
        self.with_ui_undo(id, rev, || self.complete(id, rev, done))
    }
    pub fn snooze_from_ui(&self, id: i64, rev: i64, minutes: i64) -> Result<Task> {
        self.with_ui_undo(id, rev, || self.snooze(id, rev, minutes))
    }
    pub fn has_ui_undo(&self) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM ui_undo u JOIN tasks t ON t.id=u.task_id AND t.rev=u.expected_rev)",[],|r|r.get(0))?)
    }
    /// Never overwrite newer AI/client writes. Restarting the panel does not lose the undo slot.
    pub fn undo_ui(&self) -> Result<Task> {
        let tx = self.db.unchecked_transaction()?;
        let (id, rev): (i64, i64) = self
            .db
            .query_row(
                "SELECT task_id,expected_rev FROM ui_undo WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .context("没有可以撤销的修改")?;
        let n = self.db.execute(
            "UPDATE tasks SET
             title=(SELECT title FROM ui_undo WHERE slot=1),
             day=(SELECT day FROM ui_undo WHERE slot=1),
             clock=(SELECT clock FROM ui_undo WHERE slot=1),
             notified=CASE WHEN due_at IS (SELECT due_at FROM ui_undo WHERE slot=1)
                         THEN MAX(notified,(SELECT notified FROM ui_undo WHERE slot=1))
                         ELSE (SELECT notified FROM ui_undo WHERE slot=1) END,
             due_at=(SELECT due_at FROM ui_undo WHERE slot=1),
             duration_minutes=(SELECT duration_minutes FROM ui_undo WHERE slot=1),
             done=(SELECT done FROM ui_undo WHERE slot=1), rev=rev+1 WHERE id=? AND rev=?",
            params![id, rev],
        )?;
        ensure!(n == 1, "任务已有更新，为保护数据，本次撤销已取消");
        self.db.execute("DELETE FROM ui_undo WHERE slot=1", [])?;
        let result = self.one(id)?;
        tx.commit()?;
        Ok(result)
    }
    pub fn next_due(&self) -> Result<Option<i64>> {
        Ok(self.db.query_row(
            "SELECT MIN(due_at) FROM tasks WHERE done=0 AND notified=0 AND due_at IS NOT NULL",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn earliest_due(&self, now: i64) -> Result<Option<Task>> {
        Ok(self
            .db
            .query_row(
                &format!(
                    "{SELECT} WHERE done=0 AND notified=0 AND due_at<=? ORDER BY due_at,id LIMIT 1"
                ),
                [now],
                task_row,
            )
            .optional()?)
    }
    pub fn acknowledge(&self, id: i64, rev: i64) -> Result<()> {
        self.db.execute(
            "UPDATE tasks SET notified=1 WHERE id=? AND rev=? AND done=0",
            params![id, rev],
        )?;
        Ok(())
    }
    /// Bounded date-range tasks for calendar views; a year overview uses summaries.
    pub fn list_range(&self, first: &str, last: &str) -> Result<Vec<Task>> {
        let a = parse_date(first)?;
        let b = parse_date(last)?;
        ensure!(b >= a && (b - a).num_days() <= 42, "日历明细范围最多 43 天");
        let mut q = self.db.prepare(&format!(
            "{SELECT} WHERE day BETWEEN ? AND ? ORDER BY day,done,due_at IS NULL,due_at,id"
        ))?;
        let rows = q
            .query_map(params![first, last], task_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    /// Read at most two task records per day into the UI, even with thousands
    /// of archived tasks. Counts and ordering come from the same SQL snapshot.
    pub fn calendar_summary(
        &self,
        first: &str,
        last: &str,
        samples: usize,
    ) -> Result<Vec<CalendarSummary>> {
        let a = parse_date(first)?;
        let b = parse_date(last)?;
        ensure!(b >= a && (b - a).num_days() <= 42, "日历明细范围最多 43 天");
        ensure!((1..=2).contains(&samples), "日历摘要每日至多两项");
        let mut q = self.db.prepare(&format!(
            "SELECT * FROM (SELECT {TASK_FIELDS}, COUNT(*) OVER(PARTITION BY day) AS day_count, ROW_NUMBER() OVER(PARTITION BY day ORDER BY done,due_at IS NULL,due_at,id) AS pos FROM tasks WHERE day BETWEEN ? AND ?) WHERE pos <= ? ORDER BY day,pos",
        ))?;
        let mut rows = q.query(params![first, last, samples as i64])?;
        let mut days: Vec<CalendarSummary> = Vec::new();
        while let Some(row) = rows.next()? {
            let t = task_row(row)?;
            let count: i64 = row.get(8)?;
            if let Some(last) = days.last_mut().filter(|last| last.date == t.date) {
                last.samples.push(t);
            } else {
                days.push(CalendarSummary {
                    date: t.date.clone(),
                    count,
                    samples: vec![t],
                });
            }
        }
        Ok(days)
    }
    pub fn day_counts(&self, first: &str, last: &str) -> Result<Vec<(String, i64)>> {
        let mut q = self
            .db
            .prepare("SELECT day,COUNT(*) FROM tasks WHERE day>=? AND day<=? GROUP BY day")?;
        let rs = q
            .query_map(params![first, last], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rs)
    }
    pub fn change_stamp(&self) -> Result<(i64, u64)> {
        Ok((self.change_version()?, self.db.total_changes()))
    }
    pub fn change_version(&self) -> Result<i64> {
        Ok(self.db.query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }
}
pub fn local_stamp(ts: i64) -> Result<String> {
    if let Some(t) = DateTime::from_timestamp(ts, 0) {
        Ok(t.with_timezone(&Local).format("%m-%d  %H:%M").to_string())
    } else {
        bail!("无效时间戳")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_summary_is_bounded_and_matches_full_list() {
        let db = Store::memory().unwrap();
        let day = "2026-12-31";
        let tx = db.db.unchecked_transaction().unwrap();
        for i in 0..2000 {
            tx.execute(
                "INSERT INTO tasks(title,day,done,due_at) VALUES(?,?,?,?)",
                params![
                    format!("QA {i}"),
                    day,
                    i % 3 == 0,
                    (i % 4 != 0).then_some(i as i64)
                ],
            )
            .unwrap();
        }
        tx.execute(
            "INSERT INTO tasks(title,day) VALUES('other','2027-01-01')",
            [],
        )
        .unwrap();
        tx.commit().unwrap();
        let full = db.list(day).unwrap();
        for n in 1..=2 {
            let days = db.calendar_summary(day, "2027-01-01", n).unwrap();
            assert_eq!(days.len(), 2);
            assert_eq!(days[0].count, 2000);
            assert_eq!(
                days[0].samples.iter().map(|t| t.id).collect::<Vec<_>>(),
                full.iter().take(n).map(|t| t.id).collect::<Vec<_>>()
            );
            assert_eq!(days[1].count, 1);
            assert_eq!(days[1].samples.len(), 1);
        }
        assert!(db.calendar_summary(day, "2027-03-01", 2).is_err());
    }
    #[test]
    fn reopen_does_not_write_or_wait_for_another_writer() {
        let dir = std::env::temp_dir().join(format!(
            "dorelay-schema-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("fixture.sqlite3");
        {
            let observer = Store::open(&path).unwrap();
            let version = observer.change_version().unwrap();
            let writer = Store::open(&path).unwrap();
            assert_eq!(observer.change_version().unwrap(), version);
            let tx = rusqlite::Transaction::new_unchecked(
                &writer.db,
                rusqlite::TransactionBehavior::Immediate,
            )
            .unwrap();
            let opened = Store::open(&path).unwrap();
            assert!(opened.list("2026-12-31").unwrap().is_empty());
            tx.rollback().unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn shared_lifecycle() {
        let db = Store::memory().unwrap();
        let t = db.add("  review  ", "2026-12-31", Some("08:30")).unwrap();
        assert_eq!(t.title, "review");
        let e = db
            .edit(t.id, t.revision, Some("review notes"), None, Some(""))
            .unwrap();
        assert_eq!(e.time, None);
        assert!(db.edit(t.id, t.revision, None, None, None).is_err());
        let z = db.snooze(e.id, e.revision, 10).unwrap();
        assert!(!z.done);
        let d = db.complete(z.id, z.revision, true).unwrap();
        assert!(d.done);
        assert_eq!(db.next_due().unwrap(), None);
        assert!(db.snooze(d.id, d.revision, 10).is_err());
    }
    #[test]
    fn undo_never_overwrites_ai_and_failed_edit_preserves_undo() {
        let db = Store::memory().unwrap();
        let t = db.add("first", "2026-12-31", Some("11:25")).unwrap();
        let t = db.edit_from_ui(t.id, t.revision, "second", "").unwrap();
        assert!(db.has_ui_undo().unwrap());
        assert!(db.edit_from_ui(t.id, t.revision, "bad", "99:99").is_err());
        let restored = db.undo_ui().unwrap();
        assert_eq!(restored.title, "first");
        assert_eq!(restored.time.as_deref(), Some("11:25"));
        assert!(!db.has_ui_undo().unwrap());
        let done = db
            .complete_from_ui(restored.id, restored.revision, true)
            .unwrap();
        let reopened = db.undo_ui().unwrap();
        assert!(!reopened.done);
        assert!(reopened.revision > done.revision);
        let ui = db
            .edit_from_ui(reopened.id, reopened.revision, "panel", "13:00")
            .unwrap();
        let external = db.edit(ui.id, ui.revision, Some("AI"), None, None).unwrap();
        assert!(!db.has_ui_undo().unwrap());
        assert!(db.undo_ui().is_err());
        assert_eq!(db.one(external.id).unwrap().title, "AI");
    }
    #[test]
    fn full_v046_db_without_text_preferences_upgrades_once_and_retains_data() {
        let old = Store::memory().unwrap();
        let task = old.add("fixture", "2027-01-01", None).unwrap();
        let edited = old.edit_from_ui(task.id, task.revision, "fixture edit", "13:00").unwrap();
        old.set_preference("snooze_minutes", 30).unwrap();
        // v0.4.6 already had all six old tables, extension columns and indexes.
        // This fixture differs from a fresh v0.5 DB by *only* the new table.
        old.db.execute_batch("DROP TABLE app_text_preferences").unwrap();
        assert!(!Store::schema_ready(&old.db).unwrap());
        let migrated = Store::init(old.db).unwrap();
        assert!(migrated.ui_font().unwrap().is_empty());
        assert!(migrated.mono_font().unwrap().is_empty());
        assert_eq!(migrated.one(task.id).unwrap().revision, edited.revision);
        assert_eq!(migrated.preferences().unwrap().snooze_minutes, 30);
        assert!(migrated.has_ui_undo().unwrap());
        migrated.set_ui_font("Fixture UI").unwrap();
        migrated.set_mono_font("Fixture Mono").unwrap();
        // Opening again must not issue any SQL write once the schema is ready.
        migrated.db.execute_batch("PRAGMA query_only=ON").unwrap();
        let reopened = Store::init(migrated.db).unwrap();
        assert_eq!(reopened.ui_font().unwrap(), "Fixture UI");
        assert_eq!(reopened.mono_font().unwrap(), "Fixture Mono");
        assert_eq!(reopened.one(task.id).unwrap().title, "fixture edit");
    }
    #[test]
    fn migration_v1_keeps_tasks_and_restarts_can_undo() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY AUTOINCREMENT,title TEXT NOT NULL,day TEXT NOT NULL,clock TEXT,due_at INTEGER,done INTEGER NOT NULL DEFAULT 0,notified INTEGER NOT NULL DEFAULT 0,rev INTEGER NOT NULL DEFAULT 1); INSERT INTO tasks(title,day) VALUES('legacy','2026-12-31'); PRAGMA user_version=1;").unwrap();
        let db = Store::init(c).unwrap();
        assert_eq!(db.list("2026-12-31").unwrap()[0].title, "legacy");
        let edited = db.edit_from_ui(1, 1, "new", "10:30").unwrap();
        let db = Store::init(db.db).unwrap();
        assert!(db.has_ui_undo().unwrap());
        assert_eq!(db.undo_ui().unwrap().title, "legacy");
        assert_eq!(db.one(edited.id).unwrap().time, None);
    }
    #[test]
    fn cross_day_edit_is_revision_safe_and_undoable() {
        let db = Store::memory().unwrap();
        let t = db.add("plan", "2026-12-31", Some("09:00")).unwrap();
        let edited = db
            .edit_on_day_from_ui(t.id, t.revision, "plan", "2027-01-01", "10:30")
            .unwrap();
        assert_eq!(edited.id, t.id);
        assert_eq!(edited.date, "2027-01-01");
        assert!(db.list("2026-12-31").unwrap().is_empty());
        assert_eq!(db.list("2027-01-01").unwrap().len(), 1);
        assert!(db
            .edit_on_day_from_ui(t.id, t.revision, "stale", "2027-01-03", "")
            .is_err());
        assert!(db
            .edit_on_day_from_ui(t.id, edited.revision, "bad", "2027-02-30", "")
            .is_err());
        let original = db.undo_ui().unwrap();
        assert_eq!(original.date, t.date);
        assert_eq!(original.time, t.time);
        assert_eq!(original.due_at, t.due_at);
        assert!(db.list("2027-01-01").unwrap().is_empty());
    }
    #[test]
    fn renaming_snoozed_task_preserves_precise_time_and_acknowledgment() {
        let db = Store::memory().unwrap();
        let t = db.add("plan", "2026-12-31", Some("09:00")).unwrap();
        // Model an existing snooze that ends 27 seconds into a minute.
        let exact = t.due_at.unwrap() + 27;
        db.db
            .execute(
                "UPDATE tasks SET due_at=?,notified=1 WHERE id=?",
                params![exact, t.id],
            )
            .unwrap();
        let edited = db
            .edit(t.id, t.revision, Some("renamed"), None, None)
            .unwrap();
        assert_eq!(edited.due_at, Some(exact));
        assert_eq!(db.next_due().unwrap(), None);
        let moved = db
            .edit(edited.id, edited.revision, None, Some("2027-01-01"), None)
            .unwrap();
        assert_ne!(moved.due_at, Some(exact));
        assert_eq!(db.next_due().unwrap(), moved.due_at);
    }
    #[test]
    fn intervals_preserve_start_reminder_and_undo() {
        let db = Store::memory().unwrap();
        let t = db.add("work", "2026-12-31", Some("09:00–10:30")).unwrap();
        assert_eq!(t.time.as_deref(), Some("09:00"));
        assert_eq!(t.duration_minutes, Some(90));
        assert_eq!(t.time_label(), "09:00–10:30");
        let edited = db
            .edit(t.id, t.revision, Some("rename"), None, None)
            .unwrap();
        assert_eq!(edited.duration_minutes, Some(90));
        let moved = db
            .edit_on_day_from_ui(
                edited.id,
                edited.revision,
                "night",
                "2027-01-01",
                "23:00-01:00",
            )
            .unwrap();
        assert_eq!(moved.time_label(), "23:00–次日01:00");
        let restored = db.undo_ui().unwrap();
        assert_eq!(restored.time_label(), "09:00–10:30");
        let cleared = db
            .edit(restored.id, restored.revision, None, None, Some(""))
            .unwrap();
        assert_eq!(cleared.duration_minutes, None);
        assert!(db.add("bad", "2027-01-01", Some("09:00-09:00")).is_err());
        assert_eq!(db.list_range("2026-12-30", "2027-01-02").unwrap().len(), 1);
    }
    #[test]
    fn validates() {
        let db = Store::memory().unwrap();
        for (d, t) in [
            ("2026-02-30", "08:30"),
            ("2026-03-10", "99:99"),
            ("2026-03-10", "9:5"),
        ] {
            assert!(db.add("task", d, Some(t)).is_err())
        }
        assert!(db.add(" ", "2026-03-10", None).is_err());
    }
    #[test]
    fn reminder_claim() {
        let db = Store::memory().unwrap();
        let t = db.add("a", "2020-01-01", Some("10:00")).unwrap();
        let ts = t.due_at.unwrap();
        assert!(db.earliest_due(ts - 1).unwrap().is_none());
        assert_eq!(db.earliest_due(ts).unwrap().unwrap().id, t.id);
        db.acknowledge(t.id, t.revision).unwrap();
        assert!(db.earliest_due(ts).unwrap().is_none());
        assert!(!db.one(t.id).unwrap().done);
    }
}
mod lists;
pub use lists::{ListTask, TaskList, INBOX_ID};
mod settings;
pub use settings::Preferences;
mod focus;
pub mod signal;
pub use focus::{BatchItem, FocusOverview, FocusPin, TaskAdjustment};
