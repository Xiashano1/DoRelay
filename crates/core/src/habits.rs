// SPDX-License-Identifier: Apache-2.0
//! Habit definitions and local-date check-ins. No generated task copies, reset timer
//! or 24-hour arithmetic; a new calendar date simply has no check-in yet.
use super::*;

#[derive(Debug, Clone, Serialize)]
pub struct Habit {
    pub id: i64,
    pub title: String,
    pub revision: i64,
    pub archived: bool,
    pub start_date: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct HabitDay {
    pub id: i64,
    pub title: String,
    pub date: String,
    pub done: bool,
    pub revision: i64,
}
pub(super) fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS habits (
        id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, rev INTEGER NOT NULL DEFAULT 1,
        archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN(0,1)), start_day TEXT NOT NULL,
        source_key TEXT UNIQUE);
        CREATE UNIQUE INDEX IF NOT EXISTS habits_live_name ON habits(title COLLATE NOCASE) WHERE archived=0;
        CREATE TABLE IF NOT EXISTS habit_schedule (habit_id INTEGER NOT NULL REFERENCES habits(id),
        day TEXT NOT NULL, active INTEGER NOT NULL CHECK(active IN(0,1)), PRIMARY KEY(habit_id,day)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS habit_checks (habit_id INTEGER NOT NULL REFERENCES habits(id),
        day TEXT NOT NULL, PRIMARY KEY(habit_id,day)) WITHOUT ROWID;")?;
    Ok(())
}
const DEF: &str = "SELECT id,title,rev,archived,start_day FROM habits";
const DAY: &str = "SELECT h.id,h.title,?1,
    EXISTS(SELECT 1 FROM habit_checks c WHERE c.habit_id=h.id AND c.day=?1),h.rev
    FROM habits h WHERE (SELECT s.active FROM habit_schedule s WHERE s.habit_id=h.id AND s.day<=?1
        ORDER BY s.day DESC LIMIT 1)=1";
fn def_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Habit> {
    Ok(Habit {
        id: r.get(0)?,
        title: r.get(1)?,
        revision: r.get(2)?,
        archived: r.get(3)?,
        start_date: r.get(4)?,
    })
}
fn day_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<HabitDay> {
    Ok(HabitDay {
        id: r.get(0)?,
        title: r.get(1)?,
        date: r.get(2)?,
        done: r.get(3)?,
        revision: r.get(4)?,
    })
}
fn def(db: &Connection, id: i64) -> Result<Habit> {
    db.query_row(&format!("{DEF} WHERE id=?"), [id], def_row)
        .context("Habit not found")
}
fn on_day(db: &Connection, id: i64, day: &str) -> Result<HabitDay> {
    db.query_row(&format!("{DAY} AND h.id=?2"), params![day, id], day_row)
        .context("Habit does not exist or was not active on that date")
}
fn immediate(db: &Connection) -> Result<rusqlite::Transaction<'_>> {
    Ok(rusqlite::Transaction::new_unchecked(
        db,
        rusqlite::TransactionBehavior::Immediate,
    )?)
}
fn page(limit: usize, offset: usize) -> Result<(i64, i64)> {
    ensure!((1..=100).contains(&limit), "Page limit must be 1–100");
    Ok((limit as i64, i64::try_from(offset)?))
}

impl Store {
    /// The full view is used by native UI; MCP clients should use the bounded pages.
    pub fn daily_habits(&self, day: &str) -> Result<Vec<HabitDay>> {
        self.query_habit_day(day, -1, 0)
    }
    pub fn daily_habits_page(
        &self,
        day: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<HabitDay>> {
        let (limit, offset) = page(limit, offset)?;
        self.query_habit_day(day, limit, offset)
    }
    fn query_habit_day(&self, day: &str, limit: i64, offset: i64) -> Result<Vec<HabitDay>> {
        parse_date(day)?;
        let mut q = self
            .db
            .prepare(&format!("{DAY} ORDER BY h.id LIMIT ?2 OFFSET ?3"))?;
        let rows = q
            .query_map(params![day, limit, offset], day_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
    pub fn habit_definitions(&self, include_archived: bool) -> Result<Vec<Habit>> {
        self.query_habit_defs(include_archived, -1, 0)
    }
    pub fn habit_definitions_page(
        &self,
        include_archived: bool,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Habit>> {
        let (limit, offset) = page(limit, offset)?;
        self.query_habit_defs(include_archived, limit, offset)
    }
    fn query_habit_defs(
        &self,
        include_archived: bool,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Habit>> {
        let mut q = self.db.prepare(&format!(
            "{DEF} WHERE ?1 OR archived=0 ORDER BY archived,id LIMIT ?2 OFFSET ?3"
        ))?;
        let rows = q
            .query_map(params![include_archived, limit, offset], def_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
    pub fn create_habit(&self, text: &str) -> Result<Habit> {
        self.create_habit_at(text, &today(), None)
    }
    /// For a deliberate, caller-controlled local import. Repeating a stable source key cannot
    /// duplicate a habit, restore an archived one, or overwrite subsequent edits.
    pub fn import_habit_once(
        &self,
        source_key: &str,
        text: &str,
        start_day: &str,
    ) -> Result<Habit> {
        ensure!(
            !source_key.trim().is_empty()
                && source_key.len() <= 256
                && !source_key.chars().any(char::is_control),
            "Invalid source key"
        );
        self.create_habit_at(text, start_day, Some(source_key))
    }
    fn create_habit_at(
        &self,
        text: &str,
        start_day: &str,
        source_key: Option<&str>,
    ) -> Result<Habit> {
        let text = title(text)?;
        parse_date(start_day)?;
        let tx = immediate(&self.db)?;
        if let Some(key) = source_key {
            if let Some(h) = tx
                .query_row(&format!("{DEF} WHERE source_key=?"), [key], def_row)
                .optional()?
            {
                tx.commit()?;
                return Ok(h);
            }
        }
        tx.execute(
            "INSERT INTO habits(title,start_day,source_key) VALUES(?,?,?)",
            params![text, start_day, source_key],
        )
        .context("Could not create habit (an active habit may already have this name)")?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO habit_schedule(habit_id,day,active)VALUES(?,?,1)",
            params![id, start_day],
        )?;
        let h = def(&tx, id)?;
        tx.commit()?;
        Ok(h)
    }
    pub fn rename_habit(&self, id: i64, revision: i64, text: &str) -> Result<Habit> {
        let text = title(text)?;
        let tx = immediate(&self.db)?;
        let old = def(&tx, id)?;
        if old.title != text {
            ensure!(
                old.revision == revision,
                "Habit changed; refresh before retrying"
            );
            tx.execute(
                "UPDATE habits SET title=?,rev=rev+1 WHERE id=?",
                params![text, id],
            )
            .context("Could not rename habit (an active habit may already have this name)")?;
        }
        let h = def(&tx, id)?;
        tx.commit()?;
        Ok(h)
    }
    /// Archiving is the non-destructive alternative to deletion. Intervals before
    /// archive and after restoration remain distinguishable; existing check-ins survive.
    pub fn set_habit_archived(&self, id: i64, revision: i64, archived: bool) -> Result<Habit> {
        self.archive_at(id, revision, archived, &today())
    }
    fn archive_at(&self, id: i64, revision: i64, archived: bool, day: &str) -> Result<Habit> {
        parse_date(day)?;
        let tx = immediate(&self.db)?;
        let old = def(&tx, id)?;
        if old.archived != archived {
            ensure!(
                old.revision == revision,
                "Habit changed; refresh before retrying"
            );
            let latest: String = tx.query_row(
                "SELECT MAX(day) FROM habit_schedule WHERE habit_id=?",
                [id],
                |r| r.get(0),
            )?;
            ensure!(
                day >= latest.as_str(),
                "Local date precedes the latest activation change"
            );
            tx.execute(
                "UPDATE habits SET archived=?,rev=rev+1 WHERE id=?",
                params![archived, id],
            )
            .context("Could not change habit (an active habit may already have this name)")?;
            tx.execute(
                "INSERT INTO habit_schedule(habit_id,day,active) VALUES(?,?,?)
                ON CONFLICT(habit_id,day) DO UPDATE SET active=excluded.active",
                params![id, day, !archived],
            )?;
        }
        let h = def(&tx, id)?;
        tx.commit()?;
        Ok(h)
    }
    /// Set rather than toggle. Holding an absolute local date prevents cross-midnight
    /// clicks from unintentionally changing the newly visible occurrence.
    pub fn set_habit_done(
        &self,
        id: i64,
        day: &str,
        revision: i64,
        done: bool,
    ) -> Result<HabitDay> {
        parse_date(day)?;
        ensure!(
            day <= today().as_str(),
            "A future occurrence cannot be checked in"
        );
        let tx = immediate(&self.db)?;
        let before = on_day(&tx, id, day)?;
        if before.done != done {
            ensure!(
                before.revision == revision,
                "Habit changed; refresh before retrying"
            );
            if done {
                tx.execute(
                    "INSERT INTO habit_checks(habit_id,day) VALUES(?,?)",
                    params![id, day],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM habit_checks WHERE habit_id=? AND day=?",
                    params![id, day],
                )?;
            }
            tx.execute("UPDATE habits SET rev=rev+1 WHERE id=?", [id])?;
        }
        let h = on_day(&tx, id, day)?;
        tx.commit()?;
        Ok(h)
    }
    /// Only actual check-in dates are returned, including for archived habits.
    pub fn habit_history(&self, id: i64, from: &str, through: &str) -> Result<Vec<String>> {
        let span = parse_date(through)?
            .signed_duration_since(parse_date(from)?)
            .num_days();
        ensure!(
            (0..=365).contains(&span),
            "Choose an inclusive range of 1–366 local dates"
        );
        def(&self.db, id)?;
        let mut q = self.db.prepare(
            "SELECT day FROM habit_checks WHERE habit_id=? AND day BETWEEN ? AND ? ORDER BY day",
        )?;
        let rows = q
            .query_map(params![id, from, through], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn different_local_dates_are_independent_and_deduplicated() {
        let s = Store::memory().unwrap();
        let h = s.create_habit_at("Fixture", "2020-02-28", None).unwrap();
        assert!(s.daily_habits("2020-02-27").unwrap().is_empty());
        let d = s
            .set_habit_done(h.id, "2020-02-29", h.revision, true)
            .unwrap();
        assert!(d.done);
        assert_eq!(
            s.set_habit_done(h.id, "2020-02-29", h.revision, true)
                .unwrap()
                .revision,
            d.revision
        );
        assert!(s
            .set_habit_done(h.id, "2020-02-29", h.revision, false)
            .is_err());
        assert!(!s.daily_habits("2020-03-01").unwrap()[0].done);
        let e = s
            .set_habit_done(h.id, "2020-03-01", d.revision, true)
            .unwrap();
        s.set_habit_done(h.id, "2020-03-01", e.revision, false)
            .unwrap();
        assert_eq!(
            s.habit_history(h.id, "2020-02-01", "2020-03-01").unwrap(),
            ["2020-02-29"]
        );
        assert!(s
            .set_habit_done(h.id, "2999-01-01", d.revision, true)
            .is_err());
        assert!(s.daily_habits("2021-02-29").is_err());
        assert!(s.list("2020-02-29").unwrap().is_empty());
    }
    #[test]
    fn archive_restore_preserves_history_and_frozen_gap() {
        let s = Store::memory().unwrap();
        let h = s.create_habit_at("Fixture", "2020-01-01", None).unwrap();
        let h = s
            .set_habit_done(h.id, "2020-01-01", h.revision, true)
            .unwrap();
        let h = s.archive_at(h.id, h.revision, true, "2020-01-02").unwrap();
        assert!(s.habit_definitions(false).unwrap().is_empty());
        assert_eq!(s.habit_definitions(true).unwrap().len(), 1);
        assert_eq!(
            s.habit_history(h.id, "2020-01-01", "2020-01-04").unwrap(),
            ["2020-01-01"]
        );
        assert!(s.daily_habits("2020-01-02").unwrap().is_empty());
        assert!(s
            .set_habit_done(h.id, "2020-01-02", h.revision, true)
            .is_err());
        let h = s.archive_at(h.id, h.revision, false, "2020-01-04").unwrap();
        assert!(s.daily_habits("2020-01-03").unwrap().is_empty());
        assert!(s.daily_habits("2020-01-01").unwrap()[0].done);
        assert!(!s.daily_habits("2020-01-04").unwrap()[0].done);
        assert!(s.archive_at(h.id, h.revision, true, "2020-01-02").is_err());
        assert!(s.habit_history(h.id, "2019-01-01", "2020-01-03").is_err());
        assert!(s.daily_habits_page("2020-01-04", 0, 0).is_err());
    }
    #[test]
    fn repeated_import_and_concurrent_edits_do_not_duplicate_or_undelete() {
        let s = Store::memory().unwrap();
        assert!(s.create_habit(" ").is_err());
        let h = s
            .import_habit_once("fixture:7", "Fixture", "2020-01-01")
            .unwrap();
        let h2 = s.rename_habit(h.id, h.revision, "Changed").unwrap();
        assert!(s.rename_habit(h.id, h.revision, "Stale").is_err());
        s.set_habit_archived(h.id, h2.revision, true).unwrap();
        let h = s
            .import_habit_once("fixture:7", "Fixture", "2020-01-01")
            .unwrap();
        assert!(h.archived);
        assert_eq!(h.title, "Changed");
        assert_eq!(s.habit_definitions(true).unwrap().len(), 1);
        let other = s.create_habit("Changed").unwrap();
        assert!(s.set_habit_archived(h.id, h.revision, false).is_err());
        assert_ne!(h.id, other.id);
    }
    #[test]
    fn v052_fast_path_upgrade_keeps_old_records_and_drawer_preferences() {
        let s = Store::memory().unwrap();
        let old = s.add("Old dated task", "2020-01-01", None).unwrap();
        let list = s.create_list("Old list").unwrap();
        s.set_ui_font("Arial").unwrap();
        s.db.execute_batch(
            "DROP TABLE habit_checks; DROP TABLE habit_schedule; DROP TABLE habits;",
        )
        .unwrap();
        assert!(!Store::schema_ready(&s.db).unwrap());
        let s = Store::init(s.db).unwrap();
        assert!(Store::schema_ready(&s.db).unwrap());
        assert_eq!(s.one(old.id).unwrap().title, "Old dated task");
        assert!(s.task_lists().unwrap().iter().any(|l| l.id == list.id));
        assert_eq!(s.ui_font().unwrap(), "Arial");
        let h = s.create_habit("Daily fixture").unwrap();
        s.set_habit_done(h.id, &today(), h.revision, true).unwrap();
        assert_eq!(s.edge_size().unwrap(), (344, 382));
        assert!(!s.edge_habits_tab().unwrap());
        s.set_edge_size(466, 260).unwrap();
        s.set_edge_habits_tab(true).unwrap();
        assert!(s.set_edge_size(256, 900).is_err());
        let s = Store::init(s.db).unwrap();
        assert_eq!(s.edge_size().unwrap(), (466, 260));
        assert!(s.edge_habits_tab().unwrap());
        assert!(s.daily_habits(&today()).unwrap()[0].done);
        assert_eq!(s.list("2020-01-01").unwrap().len(), 1);
    }
}
