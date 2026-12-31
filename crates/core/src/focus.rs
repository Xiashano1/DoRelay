// SPDX-License-Identifier: Apache-2.0
//! A daily priority is independent of the task's revision and never changes its reminder.
use super::*;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BatchItem {
    pub title: String,
    pub time: Option<String>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TaskAdjustment {
    pub id: i64,
    pub revision: i64,
    pub title: Option<String>,
    pub date: Option<String>,
    pub time: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct FocusPin {
    pub task: Task,
    pub source: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct FocusOverview {
    pub date: String,
    pub context: &'static str,
    pub focus_revision: i64,
    pub pin: Option<FocusPin>,
    pub current: Option<Task>,
    pub current_source: &'static str,
    pub next: Option<Task>,
    pub next_kind: &'static str,
    pub upcoming: Option<Task>,
}
impl Store {
    /// All-or-nothing revisions for adjustments to existing unfinished tasks.
    pub fn adjust_batch(&self, changes: &[TaskAdjustment]) -> Result<Vec<Task>> {
        ensure!(
            (1..=100).contains(&changes.len()),
            "每批调整必须包含 1–100 项"
        );
        let mut seen = std::collections::HashSet::new();
        for c in changes {
            ensure!(c.id > 0 && c.revision > 0, "无效任务或版本");
            ensure!(seen.insert(c.id), "同一任务不能在调整批次中出现两次");
            ensure!(
                c.title.is_some() || c.date.is_some() || c.time.is_some(),
                "每项调整至少包含一个字段"
            );
        }
        let tx = self.db.unchecked_transaction()?;
        let mut results = Vec::with_capacity(changes.len());
        for c in changes {
            let old = self.one(c.id)?;
            ensure!(!old.done, "批量计划调整不能更改已完成的任务");
            results.push(self.edit(
                c.id,
                c.revision,
                c.title.as_deref(),
                c.date.as_deref(),
                c.time.as_deref(),
            )?);
        }
        tx.commit()?;
        Ok(results)
    }
    /// Snapshot of a single day, with at most 100 returned list items.
    /// The focus and list are read in a consistent SQLite transaction.
    pub fn planning_snapshot(
        &self,
        day: &str,
        ts: i64,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<Task>, usize, FocusOverview)> {
        ensure!((1..=100).contains(&limit), "每页限制 1–100 项");
        ensure!(offset <= 1_000_000, "分页偏移过大");
        let tx = self.db.unchecked_transaction()?;
        let all = self.list(day)?;
        let total = all.len();
        let tasks = all.into_iter().skip(offset).take(limit).collect();
        let focus = self.focus_at(day, ts)?;
        tx.commit()?;
        Ok((tasks, total, focus))
    }
    /// 1–100 tasks, one day, transactionally. Same request ID + normalized payload
    /// returns the original task IDs (current values); a conflicting reuse is rejected.
    pub fn add_batch(
        &self,
        day: &str,
        items: &[BatchItem],
        request_id: Option<&str>,
    ) -> Result<Vec<Task>> {
        parse_date(day)?;
        ensure!(
            (1..=100).contains(&items.len()),
            "每批必须包含 1–100 项任务"
        );
        if let Some(key) = request_id {
            ensure!(
                !key.trim().is_empty()
                    && key.chars().count() <= 100
                    && !key.chars().any(char::is_control),
                "请求 ID 应为 1–100 个字符"
            );
        }
        let prepared = items
            .iter()
            .map(|item| {
                let (clock, ts, duration) = schedule(day, item.time.as_deref())?;
                Ok((title(&item.title)?.to_owned(), clock, ts, duration))
            })
            .collect::<Result<Vec<_>>>()?;
        // Preserve existing retry payloads for pre-interval callers.
        let payload = if prepared.iter().all(|p| p.3.is_none()) {
            serde_json::to_string(&(
                day,
                prepared
                    .iter()
                    .map(|p| (&p.0, &p.1, p.2))
                    .collect::<Vec<_>>(),
            ))?
        } else {
            serde_json::to_string(&(day, &prepared))?
        };
        let tx = self.db.unchecked_transaction()?;
        if let Some(key) = request_id {
            let old: Option<(String, String)> = self
                .db
                .query_row(
                    "SELECT payload,ids FROM batch_requests WHERE request_id=?",
                    [key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((old_payload, ids)) = old {
                ensure!(old_payload == payload, "同一请求 ID 不能用于不同任务批次");
                let ids: Vec<i64> = serde_json::from_str(&ids)?;
                let tasks = ids
                    .into_iter()
                    .map(|id| self.one(id))
                    .collect::<Result<Vec<_>>>()?;
                tx.commit()?;
                return Ok(tasks);
            }
        }
        let mut tasks = Vec::with_capacity(prepared.len());
        for (text, clock, ts, duration) in &prepared {
            self.db.execute(
                "INSERT INTO tasks(title,day,clock,due_at,duration_minutes) VALUES(?,?,?,?,?)",
                params![text, day, clock, ts, duration],
            )?;
            tasks.push(self.one(self.db.last_insert_rowid())?);
        }
        if let Some(key) = request_id {
            let ids = tasks.iter().map(|t| t.id).collect::<Vec<_>>();
            self.db.execute(
                "INSERT INTO batch_requests(request_id,payload,ids) VALUES(?,?,?)",
                params![key, payload, serde_json::to_string(&ids)?],
            )?;
        }
        tx.commit()?;
        Ok(tasks)
    }
    fn pin_row(&self, day: &str) -> Result<(Option<i64>, String, i64)> {
        Ok(self
            .db
            .query_row(
                "SELECT task_id,source,rev FROM day_focus WHERE day=?",
                [day],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .unwrap_or((None, String::new(), 0)))
    }
    /// Caller must use the fresh focus_revision and task revision from a read.
    pub fn set_focus(
        &self,
        day: &str,
        expected: i64,
        id: i64,
        task_rev: i64,
        source: &str,
    ) -> Result<FocusOverview> {
        parse_date(day)?;
        ensure!(source == "ai" || source == "manual", "无效主线来源");
        let tx = self.db.unchecked_transaction()?;
        let (_, _, rev) = self.pin_row(day)?;
        ensure!(rev == expected, "主线已被更新，请刷新后重试");
        let task = self.one(id)?;
        ensure!(
            task.date == day && !task.done && task.revision == task_rev,
            "任务已完成、日期不符或版本有变化"
        );
        self.db.execute("INSERT INTO day_focus(day,task_id,source,rev) VALUES(?1,?2,?3,?4) ON CONFLICT(day) DO UPDATE SET task_id=excluded.task_id,source=excluded.source,rev=excluded.rev",params![day,id,source,rev+1])?;
        tx.commit()?;
        self.focus_overview(day)
    }
    pub fn clear_focus(&self, day: &str, expected: i64) -> Result<FocusOverview> {
        parse_date(day)?;
        let tx = self.db.unchecked_transaction()?;
        let (id, _, rev) = self.pin_row(day)?;
        ensure!(rev == expected, "主线已被更新，请刷新后重试");
        if id.is_some() {
            self.db.execute(
                "UPDATE day_focus SET task_id=NULL,source='',rev=rev+1 WHERE day=?",
                [day],
            )?;
        }
        tx.commit()?;
        self.focus_overview(day)
    }
    pub fn focus_overview(&self, day: &str) -> Result<FocusOverview> {
        self.focus_at(day, Local::now().timestamp())
    }
    /// Selection is deterministic: ready scheduled tasks by due_at, then untimed
    /// tasks by insertion id, unless the valid daily pin is itself ready.
    fn focus_at(&self, day: &str, ts: i64) -> Result<FocusOverview> {
        let tasks = self.list(day)?;
        self.focus_for_tasks(day, ts, &tasks)
    }
    /// A consistent task list and focus decision, sharing one read snapshot.
    pub fn daily_snapshot(&self, day: &str) -> Result<(Vec<Task>, FocusOverview)> {
        let tx = self.db.unchecked_transaction()?;
        let tasks = self.list(day)?;
        let focus = self.focus_for_tasks(day, Local::now().timestamp(), &tasks)?;
        tx.commit()?;
        Ok((tasks, focus))
    }
    fn focus_for_tasks(&self, day: &str, ts: i64, all: &[Task]) -> Result<FocusOverview> {
        let d = parse_date(day)?;
        let now = DateTime::from_timestamp(ts, 0)
            .context("无效时刻")?
            .with_timezone(&Local);
        let context = if d < now.date_naive() {
            "past"
        } else if d > now.date_naive() {
            "future"
        } else {
            "today"
        };
        let tasks = all.iter().filter(|t| !t.done);
        let (pin_id, pin_source, focus_revision) = self.pin_row(day)?;
        let pin = tasks
            .clone()
            .find(|t| Some(t.id) == pin_id)
            .map(|t| FocusPin {
                task: t.clone(),
                source: pin_source,
            });
        let available = |t: &Task| t.due_at.is_none_or(|due| due <= ts);
        let upcoming = tasks
            .clone()
            .find(|t| t.due_at.is_some_and(|due| due > ts))
            .cloned();
        let current = if context == "today" {
            pin.as_ref()
                .map(|p| &p.task)
                .filter(|t| available(t))
                .or_else(|| tasks.clone().find(|t| available(t)))
                .cloned()
        } else {
            None
        };
        let current_source = match (&current, &pin) {
            (Some(t), Some(p)) if t.id == p.task.id => {
                if p.source == "ai" {
                    "ai"
                } else {
                    "manual"
                }
            }
            (Some(_), _) => "automatic",
            _ => "none",
        };
        let (next, next_kind) = if context == "today" {
            if let Some(t) = tasks
                .clone()
                .find(|t| available(t) && current.as_ref().is_none_or(|c| c.id != t.id))
            {
                (Some(t.clone()), "ready")
            } else if let Some(t) = upcoming.clone() {
                (Some(t), "scheduled")
            } else {
                (None, "none")
            }
        } else {
            (
                pin.as_ref()
                    .map(|p| p.task.clone())
                    .or_else(|| tasks.clone().next().cloned()),
                if context == "future" {
                    "planned"
                } else {
                    "history"
                },
            )
        };
        Ok(FocusOverview {
            date: day.to_owned(),
            context,
            focus_revision,
            pin,
            current,
            current_source,
            next,
            next_kind,
            upcoming,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn at(day: &str, clock: &str) -> i64 {
        due(day, Some(clock)).unwrap().1.unwrap()
    }
    #[test]
    fn batch_adjustment_atomic_and_pagination() {
        let db = Store::memory().unwrap();
        let day = "2026-12-31";
        let a = db.add("one", day, Some("08:00")).unwrap();
        let b = db.add("two", day, None).unwrap();
        let mut changes = vec![
            TaskAdjustment {
                id: a.id,
                revision: a.revision,
                title: None,
                date: None,
                time: Some("09:00".into()),
            },
            TaskAdjustment {
                id: b.id,
                revision: b.revision,
                title: Some("revised".into()),
                date: None,
                time: None,
            },
        ];
        let done = db.complete(b.id, b.revision, true).unwrap();
        assert!(db.adjust_batch(&changes).is_err());
        assert_eq!(db.one(a.id).unwrap().time, a.time);
        let reopened = db.complete(done.id, done.revision, false).unwrap();
        assert!(db.adjust_batch(&changes).is_err());
        assert_eq!(db.one(a.id).unwrap().revision, a.revision);
        changes[1].revision = reopened.revision;
        let mut duplicate = changes.clone();
        duplicate[1].id = a.id;
        assert!(db.adjust_batch(&duplicate).is_err());
        let result = db.adjust_batch(&changes).unwrap();
        assert_eq!(result[0].time.as_deref(), Some("09:00"));
        assert_eq!(result[1].title, "revised");
        let (items, total, focus) = db.planning_snapshot(day, at(day, "10:00"), 1, 1).unwrap();
        assert_eq!(total, 2);
        assert_eq!(items.len(), 1);
        assert_eq!(focus.current.unwrap().id, a.id);
        assert!(db.planning_snapshot(day, at(day, "10:00"), 0, 101).is_err());
    }
    #[test]
    fn batch_atomic_idempotent_and_conflict_safe() {
        let db = Store::memory().unwrap();
        let day = "2026-12-31";
        let items = vec![
            BatchItem {
                title: "one".into(),
                time: None,
            },
            BatchItem {
                title: "two".into(),
                time: Some("12:30".into()),
            },
        ];
        let mut invalid = items.clone();
        invalid[1].time = Some("88:30".into());
        assert!(db.add_batch(day, &invalid, Some("x")).is_err());
        assert!(db.list(day).unwrap().is_empty());
        let a = db.add_batch(day, &items, Some("x")).unwrap();
        let b = db.add_batch(day, &items, Some("x")).unwrap();
        assert_eq!(a[0].id, b[0].id);
        assert_eq!(db.list(day).unwrap().len(), 2);
        let mut conflict = items.clone();
        conflict[1].title = "different".into();
        assert!(db.add_batch(day, &conflict, Some("x")).is_err());
        assert!(db
            .add_batch(day, &vec![items[0].clone(); 101], None)
            .is_err());
    }
    #[test]
    fn focus_ready_and_future_and_conflicts() {
        let db = Store::memory().unwrap();
        let day = "2026-12-31";
        let ts = at(day, "10:00");
        let late = db.add("late", day, Some("12:00")).unwrap();
        let free = db.add("free", day, None).unwrap();
        let due = db.add("due", day, Some("09:00")).unwrap();
        let x = db.focus_at(day, ts).unwrap();
        assert_eq!(x.current.unwrap().id, due.id);
        assert_eq!(x.next.unwrap().id, free.id);
        assert_eq!(x.upcoming.unwrap().id, late.id);
        db.set_focus(day, 0, late.id, late.revision, "ai").unwrap();
        let x = db.focus_at(day, ts).unwrap();
        assert_eq!(x.current.unwrap().id, due.id);
        assert_eq!(x.pin.unwrap().task.id, late.id);
        assert!(db.clear_focus(day, 0).is_err());
        assert!(db.set_focus(day, 1, free.id, 9, "manual").is_err());
        db.set_focus(day, 1, free.id, free.revision, "manual")
            .unwrap();
        let x = db.focus_at(day, ts).unwrap();
        assert_eq!(x.current.unwrap().id, free.id);
        assert_eq!(x.current_source, "manual");
        db.complete(free.id, free.revision, true).unwrap();
        assert_eq!(db.focus_at(day, ts).unwrap().current.unwrap().id, due.id);
        db.clear_focus(day, 2).unwrap();
        db.complete(due.id, due.revision, true).unwrap();
        let x = db.focus_at(day, ts).unwrap();
        assert!(x.current.is_none());
        assert_eq!(x.next_kind, "scheduled");
        assert!(db
            .focus_at(day, at("2026-12-30", "10:00"))
            .unwrap()
            .current
            .is_none());
        assert!(db
            .focus_at(day, at("2027-01-01", "10:00"))
            .unwrap()
            .current
            .is_none());
        assert_eq!(
            db.focus_at(day, at(day, "12:00"))
                .unwrap()
                .current
                .unwrap()
                .id,
            late.id
        );
    }
}
