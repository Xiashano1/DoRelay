// SPDX-License-Identifier: Apache-2.0
//! Lists organize the same task IDs as the planner. NULL list_id is Inbox for
//! legacy INSERTs, and the original NOT NULL day uses an empty string for no
//! schedule (not a real/sentinel date). The public ListTask uses Option.
use super::*;
pub const INBOX_ID: i64 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct TaskList {
    pub id: i64,
    pub name: String,
    pub revision: i64,
    pub open_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListTask {
    pub id: i64,
    pub revision: i64,
    pub list_id: i64,
    pub title: String,
    pub date: Option<String>,
    /// Formatted 24-hour clock or time interval; round-trips through schedule().
    pub time: Option<String>,
    pub notes: String,
    pub done: bool,
}

pub(super) fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS task_lists(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL COLLATE NOCASE UNIQUE, rev INTEGER NOT NULL DEFAULT 1);
        INSERT OR IGNORE INTO task_lists(id,name) VALUES(1,'Inbox');")?;
    for (column, decl) in [
        ("list_id", "INTEGER REFERENCES task_lists(id)"),
        ("notes", "TEXT NOT NULL DEFAULT ''"),
    ] {
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('tasks') WHERE name=?)",
            [column],
            |r| r.get(0),
        )?;
        if !exists {
            db.execute_batch(&format!("ALTER TABLE tasks ADD COLUMN {column} {decl}"))?;
        }
    }
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS tasks_by_list ON tasks(COALESCE(list_id,1),done,day,id);",
    )?;
    Ok(())
}

const SUMMARY: &str = "SELECT l.id,l.name,l.rev, (SELECT count(*) FROM tasks WHERE coalesce(list_id,1)=l.id AND done=0), (SELECT count(*) FROM tasks WHERE coalesce(list_id,1)=l.id) FROM task_lists AS l";
fn list_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TaskList> {
    Ok(TaskList {
        id: r.get(0)?,
        name: r.get(1)?,
        revision: r.get(2)?,
        open_count: r.get(3)?,
        total_count: r.get(4)?,
    })
}
fn entry_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ListTask> {
    let t = task_row(r)?;
    let time = t.time.as_ref().map(|_| t.time_label());
    Ok(ListTask {
        id: t.id,
        revision: t.revision,
        list_id: r.get(8)?,
        title: t.title,
        date: (!t.date.is_empty()).then_some(t.date),
        time,
        notes: r.get(9)?,
        done: t.done,
    })
}
fn list_name(name: &str) -> Result<&str> {
    let s = name.trim();
    ensure!(
        !s.is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control),
        "List name must be 1–80 printable characters"
    );
    Ok(s)
}
fn check_notes(notes: &str) -> Result<()> {
    ensure!(notes.chars().count()<=8192 && !notes.chars().any(|c|c.is_control() && !matches!(c,'\r'|'\n'|'\t')),"Notes must be at most 8192 characters, with no control characters other than line breaks and tabs");
    Ok(())
}
type ListSchedule<'a> = (&'a str, Option<String>, Option<i64>, Option<i64>);
pub(super) fn list_schedule<'a>(
    day: Option<&'a str>,
    time: Option<&str>,
) -> Result<ListSchedule<'a>> {
    match day.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            let (c, s, m) = schedule(d, time)?;
            Ok((d, c, s, m))
        }
        None => {
            ensure!(
                time.unwrap_or("").trim().is_empty(),
                "Choose a date before setting a time"
            );
            Ok(("", None, None, None))
        }
    }
}
impl Store {
    fn list_exists(&self, id: i64) -> Result<()> {
        ensure!(
            self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM task_lists WHERE id=?)",
                [id],
                |r| r.get::<_, bool>(0)
            )?,
            "List not found"
        );
        Ok(())
    }
    pub fn task_lists(&self) -> Result<Vec<TaskList>> {
        let mut q = self.db.prepare(&format!("{SUMMARY} ORDER BY l.id"))?;
        let rows = q
            .query_map([], list_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    fn list_summary(&self, id: i64) -> Result<TaskList> {
        Ok(self
            .db
            .query_row(&format!("{SUMMARY} WHERE l.id=?"), [id], list_row)?)
    }
    pub fn create_list(&self, name: &str) -> Result<TaskList> {
        let tx = self.db.unchecked_transaction()?;
        self.db
            .execute("INSERT INTO task_lists(name) VALUES(?)", [list_name(name)?])
            .context("Could not create list (the name may already be in use)")?;
        let row = self.list_summary(self.db.last_insert_rowid())?;
        tx.commit()?;
        Ok(row)
    }
    pub fn rename_list(&self, id: i64, revision: i64, name: &str) -> Result<TaskList> {
        ensure!(id != INBOX_ID, "The built-in Inbox cannot be renamed");
        let tx = self.db.unchecked_transaction()?;
        let changed = self
            .db
            .execute(
                "UPDATE task_lists SET name=?,rev=rev+1 WHERE id=? AND rev=?",
                params![list_name(name)?, id, revision],
            )
            .context("Could not rename list (the name may already be in use)")?;
        ensure!(
            changed == 1,
            "List changed or no longer exists; refresh before retrying"
        );
        let row = self.list_summary(id)?;
        tx.commit()?;
        Ok(row)
    }
    /// Never delete tasks when removing a custom list. Existing task revisions
    /// are invalidated so another client cannot unknowingly restore membership.
    pub fn delete_list(&self, id: i64, revision: i64) -> Result<()> {
        ensure!(id != INBOX_ID, "The built-in Inbox cannot be deleted");
        let tx = self.db.unchecked_transaction()?;
        self.db.execute(
            "UPDATE tasks SET list_id=NULL,rev=rev+1 WHERE list_id=?",
            [id],
        )?;
        let n = self.db.execute(
            "DELETE FROM task_lists WHERE id=? AND rev=?",
            params![id, revision],
        )?;
        ensure!(
            n == 1,
            "List changed or no longer exists; refresh before retrying"
        );
        tx.commit()?;
        Ok(())
    }
    pub fn delete_list_task(&self, id: i64, revision: i64) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        let n = self.db.execute(
            "DELETE FROM tasks WHERE id=? AND rev=?",
            params![id, revision],
        )?;
        ensure!(
            n == 1,
            "Task changed or no longer exists; refresh before retrying"
        );
        self.db.execute(
            "UPDATE day_focus SET task_id=NULL,source='',rev=rev+1 WHERE task_id=?",
            [id],
        )?;
        self.db
            .execute("DELETE FROM ui_undo WHERE task_id=?", [id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn list_task(&self, id: i64) -> Result<ListTask> {
        Ok(self
            .db
            .query_row(
                &format!("SELECT {TASK_FIELDS},COALESCE(list_id,1),notes FROM tasks WHERE id=?"),
                [id],
                entry_row,
            )
            .context("Task not found")?)
    }
    pub fn list_tasks(&self, list_id: i64) -> Result<Vec<ListTask>> {
        self.list_page(list_id, 0, -1, false)
    }
    pub fn list_task_page(
        &self,
        list_id: i64,
        offset: usize,
        limit: usize,
        undated_only: bool,
    ) -> Result<Vec<ListTask>> {
        ensure!(
            (1..=100).contains(&limit),
            "Use a page size between 1 and 100"
        );
        self.list_page(list_id, offset, limit as i64, undated_only)
    }
    fn list_page(
        &self,
        list_id: i64,
        offset: usize,
        limit: i64,
        undated_only: bool,
    ) -> Result<Vec<ListTask>> {
        self.list_exists(list_id)?;
        let filter = if undated_only { " AND day=''" } else { "" };
        let mut s=self.db.prepare(&format!("SELECT {TASK_FIELDS},COALESCE(list_id,1),notes FROM tasks WHERE COALESCE(list_id,1)=?{filter} ORDER BY done,day='',day,clock IS NULL,clock,id LIMIT ? OFFSET ?"))?;
        let rows = s
            .query_map(params![list_id, limit, i64::try_from(offset)?], entry_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    pub fn add_list_task(
        &self,
        list_id: i64,
        text: &str,
        date: Option<&str>,
        time: Option<&str>,
        notes: &str,
    ) -> Result<ListTask> {
        let name = title(text)?;
        check_notes(notes)?;
        let (d, c, ts, m) = list_schedule(date, time)?;
        let tx = self.db.unchecked_transaction()?;
        self.list_exists(list_id)?;
        self.db.execute("INSERT INTO tasks(title,day,clock,due_at,duration_minutes,list_id,notes) VALUES(?,?,?,?,?,NULLIF(?,1),?)",params![name,d,c,ts,m,list_id,notes])?;
        let row = self.list_task(self.db.last_insert_rowid())?;
        tx.commit()?;
        Ok(row)
    }
    pub fn edit_list_task(
        &self,
        id: i64,
        revision: i64,
        list_id: i64,
        text: &str,
        date: Option<&str>,
        time: Option<&str>,
        notes: &str,
    ) -> Result<ListTask> {
        let name = title(text)?;
        check_notes(notes)?;
        let (d, c, ts, m) = list_schedule(date, time)?;
        let tx = self.db.unchecked_transaction()?;
        self.list_exists(list_id)?;
        // A metadata-only edit must not drop acknowledgement or lose exact
        // snooze seconds; clearing the schedule must also clear any reminder.
        let n=self.db.execute("UPDATE tasks SET title=?1,day=?2,clock=?3,due_at=CASE WHEN day=?2 AND clock IS ?3 THEN due_at ELSE ?4 END,notified=CASE WHEN day=?2 AND clock IS ?3 THEN notified ELSE 0 END,duration_minutes=?5,list_id=NULLIF(?6,1),notes=?7,rev=rev+1 WHERE id=?8 AND rev=?9",params![name,d,c,ts,m,list_id,notes,id,revision])?;
        ensure!(
            n == 1,
            "Task changed or no longer exists; refresh before retrying"
        );
        let row = self.list_task(id)?;
        tx.commit()?;
        Ok(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_preserves_existing_rows_and_legacy_writes() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE tasks (id INTEGER PRIMARY KEY AUTOINCREMENT,title TEXT NOT NULL,day TEXT NOT NULL,clock TEXT,due_at INTEGER,done INTEGER NOT NULL DEFAULT 0,notified INTEGER NOT NULL DEFAULT 0,rev INTEGER NOT NULL DEFAULT 1);
            INSERT INTO tasks(id,title,day,rev) VALUES(67,'existing','2027-01-02',9); PRAGMA user_version=1;").unwrap();
        let db = Store::init(conn).unwrap();
        let before = db.list_task(67).unwrap();
        assert_eq!(
            (
                before.id,
                before.revision,
                before.list_id,
                before.date.as_deref(),
                before.notes.as_str()
            ),
            (67, 9, INBOX_ID, Some("2027-01-02"), "")
        );
        db.db
            .execute(
                "INSERT INTO tasks(title,day) VALUES(?,?)",
                params!["legacy client", "2027-01-03"],
            )
            .unwrap();
        let inbox = db.task_lists().unwrap();
        assert_eq!(
            (inbox.len(), inbox[0].open_count, inbox[0].total_count),
            (1, 2, 2)
        );
        assert_eq!(db.list_tasks(INBOX_ID).unwrap().len(), 2);
        assert!(Store::schema_ready(&db.db).unwrap());
    }
    #[test]
    fn undated_task_has_no_time_or_pinned_or_calendar_presence() {
        let db = Store::memory().unwrap();
        let a = db.create_list("Project").unwrap();
        let t = db
            .add_list_task(a.id, "Idea", None, None, "first note")
            .unwrap();
        assert!(t.date.is_none() && t.time.is_none());
        assert_eq!(t.notes, "first note");
        assert!(db
            .add_list_task(a.id, "Bad", None, Some("08:30"), "")
            .is_err());
        let day = today();
        assert!(db.list(&day).unwrap().is_empty());
        assert!(db.focus_overview(&day).unwrap().current.is_none());
        assert!(db.calendar_summary(&day, &day, 2).unwrap().is_empty());
        assert!(db.day_counts(&day, &day).unwrap().is_empty());
        assert_eq!(db.next_due().unwrap(), None);
        assert!(db.set_focus(&day, 0, t.id, t.revision, "ai").is_err());
        assert_eq!(db.list_task_page(a.id, 0, 50, true).unwrap().len(), 1);
        assert!(db.list_task_page(a.id, 0, 101, false).is_err());
        let t = db
            .edit_list_task(
                t.id,
                t.revision,
                a.id,
                "Scheduled",
                Some(&day),
                Some("09:00-10:00"),
                "new",
            )
            .unwrap();
        assert_eq!(db.list(&day).unwrap()[0].id, t.id);
        assert!(db.next_due().unwrap().is_some());
        assert!(db.list_task_page(a.id, 0, 50, true).unwrap().is_empty());
        let t = db
            .edit_list_task(t.id, t.revision, INBOX_ID, &t.title, None, None, &t.notes)
            .unwrap();
        assert_eq!(db.next_due().unwrap(), None);
        assert!(db.list(&day).unwrap().is_empty());
        assert!(db.list_tasks(a.id).unwrap().is_empty());
        let done = db.complete_from_ui(t.id, t.revision, true).unwrap();
        assert!(done.done);
        assert!(db.has_ui_undo().unwrap());
        assert!(!db.undo_ui().unwrap().done);
        let t = db.list_task(t.id).unwrap();
        let raw = db
            .edit(t.id, t.revision, Some("legacy rename"), None, None)
            .unwrap();
        assert_eq!(raw.title, "legacy rename");
        assert!(db.list_task(t.id).unwrap().date.is_none());
    }
    #[test]
    fn changes_are_revision_checked_and_removing_list_preserves_members() {
        let db = Store::memory().unwrap();
        assert!(db.rename_list(INBOX_ID, 1, "Main").is_err());
        assert!(db.delete_list(INBOX_ID, 1).is_err());
        let a = db.create_list(" Archive ").unwrap();
        assert_eq!(a.name, "Archive");
        assert!(db.create_list("archive").is_err());
        assert!(db.create_list(" ").is_err());
        let t = db.add_list_task(a.id, "One", None, None, "two").unwrap();
        let stale = t.revision;
        let t = db
            .edit_list_task(t.id, t.revision, a.id, "change", None, None, "two")
            .unwrap();
        assert!(db
            .edit_list_task(t.id, stale, INBOX_ID, "oops", None, None, "")
            .is_err());
        assert!(db.delete_list_task(t.id, stale).is_err());
        assert!(db
            .edit_list_task(t.id, t.revision, 999, "oops", None, None, "")
            .is_err());
        let a2 = db.rename_list(a.id, a.revision, "Renamed").unwrap();
        assert!(db.delete_list(a.id, a.revision).is_err());
        assert_eq!(db.list_task(t.id).unwrap().revision, t.revision);
        db.delete_list(a2.id, a2.revision).unwrap();
        let moved = db.list_task(t.id).unwrap();
        assert_eq!(
            (moved.id, moved.list_id, moved.notes.as_str()),
            (t.id, INBOX_ID, "two")
        );
        assert!(moved.revision > t.revision);
        db.delete_list_task(moved.id, moved.revision).unwrap();
        assert!(db.list_task(t.id).is_err());
    }
}
