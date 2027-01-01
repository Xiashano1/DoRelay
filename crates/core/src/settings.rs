// SPDX-License-Identifier: Apache-2.0
//! Local UI preferences, separate from task revisions and the MCP interface.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    /// 0: follow OS, 1: light, 2: dark. dark/language remain legacy projections.
    pub theme_mode: i64,
    /// 0: follow OS, 1: Simplified Chinese, 2: Traditional Chinese, 3: English.
    pub lang_mode: i64,
    pub ui_scale_percent: i64,
    pub base_font_size: i64,
    pub animation_fps: i64,
    pub motion_speed_choice: i64,
    pub dark: bool,
    pub reduced_motion: bool,
    /// 0 off, 1 fast, 2 medium, 3 slow.
    pub animation_speed: i64,
    pub show_completed: bool,
    pub snooze_minutes: i64,
    pub accent_rgb: i64,
    pub renderer_mode: i64,
    pub language: i64,
    pub edge_enabled: bool,
    pub edge_fully_hidden: bool,
    pub edge_pinned: bool,
    pub sidebar_collapsed: bool,
    pub auto_check_updates: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme_mode: 0,
            lang_mode: 0,
            ui_scale_percent: 100,
            base_font_size: 14,
            animation_fps: 60,
            motion_speed_choice: 2,
            dark: false,
            reduced_motion: false,
            animation_speed: 2,
            show_completed: true,
            snooze_minutes: 10,
            accent_rgb: 0x5967b6,
            renderer_mode: 0,
            language: 0,
            edge_enabled: false,
            edge_fully_hidden: false,
            edge_pinned: false,
            sidebar_collapsed: false,
            auto_check_updates: false,
        }
    }
}
impl Store {
    pub fn preferences(&self) -> Result<Preferences> {
        let mut p = Preferences::default();
        let mut explicit_animation_speed = None;
        let (mut lang,mut theme,mut last_speed)=(None,None,None);
        let (mut old_lang,mut old_theme)=(None,None);
        let mut q = self.db.prepare("SELECT key,value FROM app_preferences")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            match (k.as_str(), v) {
                ("dark", 0 | 1) => {p.dark=v==1;old_theme=Some(v+1);},
                ("lang_mode",0..=3) => lang=Some(v),
                ("theme_mode",0..=2) => theme=Some(v),
                ("ui_scale_percent",80..=150) => p.ui_scale_percent=v,
                ("base_font_size",11..=20) => p.base_font_size=v,
                ("animation_fps",30|60|120) => p.animation_fps=v,
                ("motion_speed_choice",1..=3) => last_speed=Some(v),
                ("reduced_motion", 0 | 1) => p.reduced_motion = v == 1,
                ("animation_speed", 0..=3) => explicit_animation_speed = Some(v),
                ("show_completed", 0 | 1) => p.show_completed = v == 1,
                ("snooze_minutes", 5 | 10 | 15 | 30) => p.snooze_minutes = v,
                ("accent_rgb", 0..=0xffffff) => p.accent_rgb = v,
                ("renderer_mode", 0 | 1) => p.renderer_mode = v,
                ("language", 0 | 1) => {p.language=v;old_lang=Some(if v==1 {3} else {1});},
                ("edge_enabled", 0 | 1) => p.edge_enabled = v == 1,
                ("edge_fully_hidden", 0 | 1) => p.edge_fully_hidden = v == 1,
                ("edge_pinned", 0 | 1) => p.edge_pinned = v == 1,
                ("sidebar_collapsed", 0 | 1) => p.sidebar_collapsed = v == 1,
                ("auto_check_updates", 0 | 1) => p.auto_check_updates = v == 1,
                _ => {}
            }
        }
        p.animation_speed =
            explicit_animation_speed.unwrap_or(if p.reduced_motion { 0 } else { 2 });
        p.reduced_motion = p.animation_speed == 0;
        p.motion_speed_choice=last_speed.or(explicit_animation_speed.filter(|v|*v>0)).unwrap_or(2);
        p.lang_mode=lang.or(old_lang).unwrap_or(0);
        p.theme_mode=theme.or(old_theme).unwrap_or(0);
        Ok(p)
    }
    pub fn set_preference(&self, key: &str, value: i64) -> Result<()> {
        ensure!(
            matches!(
                (key, value),
                (
                    "dark"
                        | "reduced_motion"
                        | "show_completed"
                        | "renderer_mode"
                        | "language"
                        | "edge_enabled"
                        | "edge_fully_hidden"
                        | "edge_pinned"
                        | "sidebar_collapsed"
                        | "auto_check_updates",
                    0 | 1
                ) | ("snooze_minutes", 5 | 10 | 15 | 30)
                    | ("accent_rgb", 0..=0xffffff)
                    | ("animation_speed", 0..=3)
                    | ("animations_enabled",0|1)
                    | ("motion_speed_choice",1..=3)
                    | ("lang_mode",0..=3)
                    | ("theme_mode",0..=2)
                    | ("ui_scale_percent",80..=150)
                    | ("base_font_size",11..=20)
                    | ("animation_fps",30|60|120)
            ),
            "无效的设置选项"
        );
        if key=="animations_enabled" {
            let speed=if value==0 {0} else {self.preferences()?.motion_speed_choice};
            return self.set_preference("animation_speed",speed);
        }
        if key=="motion_speed_choice" && !self.preferences()?.reduced_motion {
            return self.set_preference("animation_speed",value);
        }
        if value>0 && matches!(key,"lang_mode"|"theme_mode") {
            // Earlier releases understand only a binary language/theme preference.
            let (legacy,mapped)=if key=="theme_mode" {("dark",(value==2) as i64)}else{("language",(value==3) as i64)};
            self.db.execute("INSERT INTO app_preferences(key,value) VALUES(?,?),(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value,legacy,mapped])?;
            return Ok(());
        }
        if matches!(key,"language"|"dark") {
            let (mode,mapped)=if key=="dark"{("theme_mode",value+1)}else{("lang_mode",if value==1{3}else{1})};
            self.db.execute("INSERT INTO app_preferences(key,value) VALUES(?,?),(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value,mode,mapped])?;
            return Ok(());
        }
        if key == "animation_speed" {
            // Keep both keys in sync for earlier builds reading the same DB.
            self.db.execute(
                "INSERT INTO app_preferences(key,value) VALUES
                    ('animation_speed',?),('reduced_motion',?),('motion_speed_choice',?)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![value, if value == 0 { 1 } else { 0 }, if value>0 {value} else {self.preferences()?.motion_speed_choice}],
            )?;
        } else if key == "reduced_motion" {
            let p=self.preferences()?;
            let speed=if value==1{0}else if p.animation_speed>0{p.animation_speed}else{2};
            return self.set_preference("animation_speed",speed);
        } else {
            self.db.execute("INSERT INTO app_preferences(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value])?;
        }
        Ok(())
    }
    fn read_font(&self,key:&str) -> Result<String> {
        Ok(self.db.query_row("SELECT COALESCE((SELECT value FROM app_text_preferences WHERE key=?),'')",[key],|r|r.get(0))?)
    }
    fn save_font(&self,key:&str,name:&str) -> Result<()> {
        ensure!(name.chars().count()<=128 && !name.chars().any(char::is_control),"Invalid font family");
        self.db.execute("INSERT INTO app_text_preferences(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,name])?;
        Ok(())
    }
    pub fn ui_font(&self)->Result<String>{self.read_font("ui_font")}
    pub fn mono_font(&self)->Result<String>{self.read_font("mono_font")}
    pub fn set_ui_font(&self,name:&str)->Result<()>{self.save_font("ui_font",name)}
    pub fn set_mono_font(&self,name:&str)->Result<()>{self.save_font("mono_font",name)}
    /// Request a manual check from the existing single-instance tray host.
    pub fn request_update_check(&self) -> Result<()> {
        self.db.execute(
            "INSERT INTO app_preferences(key,value) VALUES('update_requested',1)
            ON CONFLICT(key) DO UPDATE SET value=1",
            [],
        )?;
        Ok(())
    }
    pub fn update_request_pending(&self) -> Result<bool> {
        let requested: i64 = self.db.query_row(
            "SELECT COALESCE(MAX(value),0) FROM app_preferences WHERE key='update_requested'",
            [],
            |r| r.get(0),
        )?;
        Ok(requested == 1)
    }
    pub fn take_update_request(&self) -> Result<bool> {
        Ok(self.db.execute(
            "UPDATE app_preferences SET value=0 WHERE key='update_requested' AND value=1",
            [],
        )? > 0)
    }
    pub fn last_update_attempt(&self) -> Result<Option<i64>> {
        Ok(self.db.query_row(
            "SELECT MAX(value) FROM app_preferences WHERE key='update_attempt'",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn record_update_attempt(&self, now: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO app_preferences(key,value) VALUES('update_attempt',?)
            ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [now],
        )?;
        Ok(())
    }
    /// State matches the UI's existing update_state; version components are
    /// stored numerically, never arbitrary remote text or URLs.
    pub fn update_snapshot(&self) -> Result<(i32, Option<[u64; 3]>, bool)> {
        let (state,a,b,c,preview):(i64,i64,i64,i64,i64)=self.db.query_row(
            "SELECT COALESCE(MAX(CASE WHEN key='update_state' THEN value END),0),
                    COALESCE(MAX(CASE WHEN key='update_major' THEN value END),-1),
                    COALESCE(MAX(CASE WHEN key='update_minor' THEN value END),-1),
                    COALESCE(MAX(CASE WHEN key='update_patch' THEN value END),-1),
                    COALESCE(MAX(CASE WHEN key='update_preview' THEN value END),0)
             FROM app_preferences WHERE key IN ('update_state','update_major','update_minor','update_patch','update_preview')",
            [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
        let v = if a >= 0 && b >= 0 && c >= 0 {
            Some([a as u64, b as u64, c as u64])
        } else {
            None
        };
        Ok((
            if (0..=6).contains(&state) {
                state as i32
            } else {
                0
            },
            v,
            preview == 1,
        ))
    }
    pub fn set_update_snapshot(
        &self,
        state: i32,
        version: Option<[u64; 3]>,
        preview: bool,
    ) -> Result<()> {
        ensure!((0..=6).contains(&state), "Invalid update state");
        let [a, b, c] = match version {
            Some([a, b, c]) => [i64::try_from(a)?, i64::try_from(b)?, i64::try_from(c)?],
            None => [-1, -1, -1],
        };
        self.db.execute("INSERT INTO app_preferences(key,value) VALUES
            ('update_state',?),('update_major',?),('update_minor',?),('update_patch',?),('update_preview',?)
            ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![state,a,b,c,preview as i32])?;
        Ok(())
    }
    /// A saved position in virtual-desktop coordinates. Edge IDs: 0 free,
    /// 1 left, 2 right, 3 top. Negative coordinates are valid on other monitors.
    /// A single SELECT provides a consistent placement snapshot.
    pub fn edge_placement(&self) -> Result<Option<(i32, i32, i32)>> {
        let (edge, x, y): (Option<i64>, Option<i64>, Option<i64>) = self.db.query_row(
            "SELECT MAX(CASE WHEN key='edge_placement_side' THEN value END),
                        MAX(CASE WHEN key='edge_placement_x' THEN value END),
                        MAX(CASE WHEN key='edge_placement_y' THEN value END)
                 FROM app_preferences WHERE key IN
                    ('edge_placement_side','edge_placement_x','edge_placement_y')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(match (edge, x, y) {
            (Some(edge @ 0..=3), Some(x), Some(y)) => match (i32::try_from(x), i32::try_from(y)) {
                (Ok(x), Ok(y)) => Some((edge as i32, x, y)),
                _ => None,
            },
            _ => None,
        })
    }

    /// All three coordinates are changed atomically; unrelated settings/tasks
    /// and their revisions are not touched.
    pub fn set_edge_placement(&self, edge: i32, x: i32, y: i32) -> Result<()> {
        ensure!((0..=3).contains(&edge), "Invalid desktop edge");
        self.db.execute(
            "INSERT INTO app_preferences(key,value) VALUES
                  ('edge_placement_side',?),('edge_placement_x',?),('edge_placement_y',?)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![edge, x, y],
        )?;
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
        db.set_preference("renderer_mode", 1).unwrap();
        db.set_preference("language", 1).unwrap();
        db.set_preference("edge_enabled", 1).unwrap();
        db.set_preference("edge_fully_hidden", 1).unwrap();
        db.set_preference("edge_pinned", 1).unwrap();
        db.set_preference("auto_check_updates", 1).unwrap();
        db.set_preference("sidebar_collapsed", 1).unwrap();
        for key in [
            "sidebar_collapsed",
            "edge_enabled",
            "edge_fully_hidden",
            "edge_pinned",
            "auto_check_updates",
        ] {
            assert!(db.set_preference(key, 2).is_err());
        }
        assert!(db.set_preference("language", 2).is_err());
        assert!(db.set_preference("accent_rgb", 0x1000000).is_err());
        assert!(db.set_preference("unknown", 1).is_err());
        assert!(db.set_preference("snooze_minutes", 0).is_err());
        let db = Store::init(db.db).unwrap();
        assert_eq!(
            db.preferences().unwrap(),
            Preferences {
                dark: true,
                reduced_motion: true,
                animation_speed: 0,
                show_completed: false,
                snooze_minutes: 15,
                accent_rgb: 0xac6542,
                renderer_mode: 1,
                language: 1,
                edge_enabled: true,
                edge_fully_hidden: true,
                edge_pinned: true,
                sidebar_collapsed: true,
                auto_check_updates: true,
                theme_mode:2,lang_mode:3,..Preferences::default()
            }
        );
        assert_eq!(db.one(t.id).unwrap().revision, t.revision);
    }

    #[test]
    fn follow_system_defaults_and_explicit_old_overrides_roundtrip() {
        let db = Store::memory().unwrap();
        let modes=|| {let p=db.preferences().unwrap();(p.lang_mode,p.theme_mode)};
        assert_eq!(modes(),(0,0));
        // A legacy profile with no appearance choices follows Windows; explicit
        // pre-0.5 English/dark selections survive, until the user chooses system.
        db.set_preference("snooze_minutes",30).unwrap();
        assert_eq!(modes(),(0,0));
        db.db.execute_batch("INSERT INTO app_preferences(key,value) VALUES('language',1),('dark',1)").unwrap();
        assert_eq!(modes(),(3,2));
        for v in [1,3,2,0]{db.set_preference("lang_mode",v).unwrap();assert_eq!(modes(),(v,2));}
        db.set_preference("theme_mode",0).unwrap();
        let reopened=Store::init(db.db).unwrap().preferences().unwrap();
        assert_eq!((reopened.lang_mode,reopened.theme_mode,reopened.snooze_minutes),(0,0,30));
    }
    #[test]
    fn typography_and_platform_settings_roundtrip() {
        let db=Store::memory().unwrap();
        db.set_preference("lang_mode",2).unwrap();
        db.set_preference("theme_mode",0).unwrap();
        db.set_preference("ui_scale_percent",125).unwrap();
        db.set_preference("base_font_size",18).unwrap();
        db.set_preference("animation_fps",30).unwrap();
        db.set_preference("animation_speed",3).unwrap();
        db.set_preference("animations_enabled",0).unwrap();
        assert_eq!(db.preferences().unwrap().motion_speed_choice,3);
        db.set_preference("motion_speed_choice",1).unwrap();
        assert_eq!(db.preferences().unwrap().animation_speed,0);
        db.set_preference("animations_enabled",1).unwrap();
        db.set_ui_font("Microsoft JhengHei UI").unwrap();
        db.set_mono_font("Consolas").unwrap();
        assert!(db.set_ui_font("invalid\nfont").is_err());
        let db=Store::init(db.db).unwrap();
        let p=db.preferences().unwrap();
        assert_eq!((p.lang_mode,p.theme_mode,p.ui_scale_percent,p.base_font_size,p.animation_fps,p.animation_speed),(2,0,125,18,30,1));
        assert_eq!(db.ui_font().unwrap(),"Microsoft JhengHei UI");
        assert_eq!(db.mono_font().unwrap(),"Consolas");
        for (key,value) in [("animation_fps",0),("ui_scale_percent",151),("lang_mode",4),("base_font_size",9)]{assert!(db.set_preference(key,value).is_err());}
    }
    #[test]
    fn update_preferences_are_opt_in_and_durable() {
        let db = Store::memory().unwrap();
        assert!(!db.preferences().unwrap().auto_check_updates);
        assert_eq!(db.last_update_attempt().unwrap(), None);
        assert!(!db.take_update_request().unwrap());
        db.request_update_check().unwrap();
        db.request_update_check().unwrap();
        assert!(db.take_update_request().unwrap());
        assert!(!db.take_update_request().unwrap());
        db.record_update_attempt(1000).unwrap();
        db.set_update_snapshot(3, Some([1, 2, 3]), true).unwrap();
        db.set_preference("auto_check_updates", 1).unwrap();
        let db = Store::init(db.db).unwrap();
        assert!(db.preferences().unwrap().auto_check_updates);
        assert_eq!(db.last_update_attempt().unwrap(), Some(1000));
        assert_eq!(db.update_snapshot().unwrap(), (3, Some([1, 2, 3]), true));
    }
    #[test]
    fn animation_speed_migrates_legacy_preferences_and_keeps_both_keys_consistent() {
        let db = Store::memory().unwrap();
        assert_eq!(db.preferences().unwrap().animation_speed, 2);
        db.db
            .execute(
                "INSERT INTO app_preferences(key,value) VALUES('reduced_motion',1)",
                [],
            )
            .unwrap();
        let p = db.preferences().unwrap();
        assert_eq!(p.animation_speed, 0);
        assert!(p.reduced_motion);
        db.db
            .execute(
                "UPDATE app_preferences SET value=0 WHERE key='reduced_motion'",
                [],
            )
            .unwrap();
        assert_eq!(db.preferences().unwrap().animation_speed, 2);
        for speed in 0..=3 {
            db.set_preference("animation_speed", speed).unwrap();
            let p = db.preferences().unwrap();
            assert_eq!(p.animation_speed, speed);
            assert_eq!(p.reduced_motion, speed == 0);
            let legacy: i64 = db
                .db
                .query_row(
                    "SELECT value FROM app_preferences WHERE key='reduced_motion'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(legacy, if speed == 0 { 1 } else { 0 });
        }
        assert!(db.set_preference("animation_speed", -1).is_err());
        assert!(db.set_preference("animation_speed", 4).is_err());
        // An older-format conflicting row is superseded by a valid new choice.
        db.db
            .execute(
                "UPDATE app_preferences SET value=1 WHERE key='reduced_motion'",
                [],
            )
            .unwrap();
        assert_eq!(db.preferences().unwrap().animation_speed, 3);
        assert!(!db.preferences().unwrap().reduced_motion);
        db.set_preference("reduced_motion", 0).unwrap();
        assert_eq!(db.preferences().unwrap().animation_speed, 3);
        db.set_preference("reduced_motion", 1).unwrap();
        assert_eq!(db.preferences().unwrap().animation_speed, 0);
        db.set_preference("reduced_motion", 0).unwrap();
        let db = Store::init(db.db).unwrap();
        assert_eq!(db.preferences().unwrap().animation_speed, 2);
        assert!(!db.preferences().unwrap().reduced_motion);
    }

    #[test]
    fn desktop_edge_placement_is_atomic_and_supports_negative_monitors() {
        let db = Store::memory().unwrap();
        assert_eq!(db.edge_placement().unwrap(), None);
        let t = db.add("unchanged", "2026-12-31", None).unwrap();
        db.set_edge_placement(2, -1920, -500).unwrap();
        assert!(db.set_edge_placement(4, 999, 999).is_err());
        let db = Store::init(db.db).unwrap();
        assert_eq!(db.edge_placement().unwrap(), Some((2, -1920, -500)));
        db.set_edge_placement(0, 150, 230).unwrap();
        assert_eq!(db.edge_placement().unwrap(), Some((0, 150, 230)));
        assert_eq!(db.preferences().unwrap(), Preferences::default());
        assert_eq!(db.one(t.id).unwrap().revision, t.revision);
    }
}
