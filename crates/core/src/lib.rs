// SPDX-License-Identifier: Apache-2.0
//! DoRelay's UI-independent task domain and local SQLite storage.
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    env,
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
}
pub struct Store {
    db: Connection,
}
pub fn db_path() -> PathBuf {
    if let Some(s) = env::var_os("DORELAY_DB")
        .filter(|s| !s.is_empty())
        .or_else(|| env::var_os("DAYCUE_DB").filter(|s| !s.is_empty()))
    {
        return s.into();
    }
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(env::temp_dir)
                .join(".local/share")
        });
    default_db_path(&base)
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
fn title(s: &str) -> Result<&str> {
    let v = s.trim();
    ensure!(
        !v.is_empty() && v.chars().count() <= 240 && !v.chars().any(char::is_control),
        "标题应为 1–240 个非控制字符"
    );
    Ok(v)
}
const SELECT: &str = "SELECT id,title,day,clock,due_at,done,rev FROM tasks";
fn task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        title: r.get(1)?,
        date: r.get(2)?,
        time: r.get(3)?,
        due_at: r.get(4)?,
        done: r.get(5)?,
        revision: r.get(6)?,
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
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS tasks (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, day TEXT NOT NULL, clock TEXT, due_at INTEGER, done INTEGER NOT NULL DEFAULT 0, notified INTEGER NOT NULL DEFAULT 0, rev INTEGER NOT NULL DEFAULT 1);
        CREATE INDEX IF NOT EXISTS tasks_day ON tasks(day,done,due_at);
        CREATE INDEX IF NOT EXISTS tasks_due ON tasks(done,notified,due_at);
        CREATE TABLE IF NOT EXISTS ui_undo (
            slot INTEGER PRIMARY KEY CHECK(slot=1), task_id INTEGER NOT NULL,
            title TEXT NOT NULL, day TEXT NOT NULL, clock TEXT, due_at INTEGER, done INTEGER NOT NULL,
            notified INTEGER NOT NULL, expected_rev INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS day_focus(day TEXT PRIMARY KEY, task_id INTEGER, source TEXT NOT NULL, rev INTEGER NOT NULL DEFAULT 1);
        CREATE TABLE IF NOT EXISTS batch_requests(request_id TEXT PRIMARY KEY, payload TEXT NOT NULL, ids TEXT NOT NULL);
        PRAGMA user_version=1;")?;
        Ok(Self { db })
    }
    pub fn add(&self, text: &str, day: &str, clock: Option<&str>) -> Result<Task> {
        let t = title(text)?;
        let (c, ts) = due(day, clock)?;
        self.db.execute(
            "INSERT INTO tasks(title,day,clock,due_at)VALUES(?,?,?,?)",
            params![t, day, c, ts],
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
        let (c, ts) = due(d, clock.or(old.time.as_deref()))?;
        let n=self.db.execute("UPDATE tasks SET title=?1,day=?2,clock=?3,due_at=?4,notified=CASE WHEN due_at IS ?4 THEN notified ELSE 0 END,rev=rev+1 WHERE id=?5 AND rev=?6",params![t,d,c,ts,id,rev])?;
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
            "INSERT OR REPLACE INTO ui_undo(slot,task_id,title,day,clock,due_at,done,notified,expected_rev)
             SELECT 1,id,title,day,clock,due_at,done,notified,rev+1 FROM tasks WHERE id=? AND rev=?",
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
    pub fn day_counts(&self, first: &str, last: &str) -> Result<Vec<(String, i64)>> {
        let mut q = self
            .db
            .prepare("SELECT day,COUNT(*) FROM tasks WHERE day>=? AND day<=? GROUP BY day")?;
        let rs = q
            .query_map(params![first, last], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rs)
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
mod focus;
pub mod signal;
pub use focus::{BatchItem, FocusOverview, FocusPin, TaskAdjustment};
