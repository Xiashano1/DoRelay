// SPDX-License-Identifier: Apache-2.0
//! Private drawer preferences. The size is in device-independent pixels, never physical pixels.
use super::*;
impl Store {
    pub fn edge_size(&self) -> Result<(i32, i32)> {
        let (w, h): (i64, i64) = self.db.query_row(
            "SELECT
            COALESCE((SELECT value FROM app_preferences WHERE key='edge_width_dip'),344),
            COALESCE((SELECT value FROM app_preferences WHERE key='edge_height_dip'),382)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((w.clamp(260, 920) as i32, h.clamp(210, 1000) as i32))
    }
    pub fn set_edge_size(&self, width: i32, height: i32) -> Result<()> {
        ensure!(
            (260..=920).contains(&width) && (210..=1000).contains(&height),
            "Floating panel size is outside its bounds"
        );
        self.db.execute("INSERT INTO app_preferences(key,value) VALUES('edge_width_dip',?1),('edge_height_dip',?2)
           ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value!=excluded.value",params![width,height])?;
        Ok(())
    }
    pub fn edge_habits_tab(&self) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM app_preferences WHERE key='edge_habits_tab' AND value=1)",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn set_edge_habits_tab(&self, habits: bool) -> Result<()> {
        self.db.execute(
            "INSERT INTO app_preferences(key,value) VALUES('edge_habits_tab',?)
           ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value!=excluded.value",
            [habits],
        )?;
        Ok(())
    }
}
