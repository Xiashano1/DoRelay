// SPDX-License-Identifier: Apache-2.0
//! Local UI preferences, separate from task revisions and the MCP interface.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub dark: bool,
    pub reduced_motion: bool,
    pub show_completed: bool,
    pub snooze_minutes: i64,
    pub accent_rgb: i64,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            dark: false,
            reduced_motion: false,
            show_completed: true,
            snooze_minutes: 10,
            accent_rgb: 0x5967b6,
        }
    }
}
impl Store {
    pub fn preferences(&self) -> Result<Preferences> {
        let mut p = Preferences::default();
        let mut q = self.db.prepare("SELECT key,value FROM app_preferences")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            match (k.as_str(), v) {
                ("dark", 0 | 1) => p.dark = v == 1,
                ("reduced_motion", 0 | 1) => p.reduced_motion = v == 1,
                ("show_completed", 0 | 1) => p.show_completed = v == 1,
                ("snooze_minutes", 5 | 10 | 15 | 30) => p.snooze_minutes = v,
                ("accent_rgb", 0..=0xffffff) => p.accent_rgb = v,
                _ => {}
            }
        }
        Ok(p)
    }
    pub fn set_preference(&self, key: &str, value: i64) -> Result<()> {
        ensure!(
            matches!(
                (key, value),
                ("dark" | "reduced_motion" | "show_completed", 0 | 1)
                    | ("snooze_minutes", 5 | 10 | 15 | 30)
                    | ("accent_rgb", 0..=0xffffff)
            ),
            "无效的设置选项"
        );
        self.db.execute("INSERT INTO app_preferences(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value])?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_persist_and_validate_without_changing_tasks() {
        let db = Store::memory().unwrap();
        assert_eq!(db.preferences().unwrap(), Preferences::default());
        let t = db.add("test", "2026-12-31", None).unwrap();
        db.set_preference("dark", 1).unwrap();
        db.set_preference("reduced_motion", 1).unwrap();
        db.set_preference("show_completed", 0).unwrap();
        db.set_preference("snooze_minutes", 15).unwrap();
        db.set_preference("accent_rgb", 0xac6542).unwrap();
        assert!(db.set_preference("accent_rgb", 0x1000000).is_err());
        assert!(db.set_preference("unknown", 1).is_err());
        assert!(db.set_preference("snooze_minutes", 0).is_err());
        let db = Store::init(db.db).unwrap();
        assert_eq!(
            db.preferences().unwrap(),
            Preferences {
                dark: true,
                reduced_motion: true,
                show_completed: false,
                snooze_minutes: 15,
                accent_rgb: 0xac6542
            }
        );
        assert_eq!(db.one(t.id).unwrap().revision, t.revision);
    }
}
