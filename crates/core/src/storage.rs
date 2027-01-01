// SPDX-License-Identifier: Apache-2.0
//! The profile locator lives outside the installation and is common to desktop + MCP.
//! Explicit development DBs are neither migrated nor erased by the production workflow.
use super::{default_db_path, Store};
use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, OpenFlags};
use std::{env, fs::{self, File, OpenOptions}, io::Write, path::{Path, PathBuf}, time::{Duration, Instant}};

const DB: &str = "dorelay.sqlite3";
const LOC: &str = "data-location.json";
pub fn override_path() -> Option<PathBuf> {
    ["DORELAY_DB", "DAYCUE_DB"].iter().find_map(|k| env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from))
}
pub fn base() -> PathBuf {
    env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| env::var_os("HOME").map(PathBuf::from).unwrap_or_else(env::temp_dir).join(".local/share"))
}
fn control(b: &Path) -> PathBuf { b.join("DoRelay") }
fn located(b: &Path) -> Result<PathBuf> {
    let default = control(b).join(DB);
    let bytes = match fs::read(control(b).join(LOC)) {
        Ok(x) => x,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => return Ok(default_db_path(b)),
        Err(e) => return Err(e.into()),
    };
    let dir:Option<PathBuf> = serde_json::from_slice(&bytes).context("Invalid DoRelay data location")?;
    match dir {
        None => Ok(default),
        Some(p) => { ensure!(p.is_absolute(), "Invalid data path"); let db=p.join(DB);
            ensure!(db.is_file(), "配置的数据目录不可用；请连接原磁盘，不会创建空白库 / Data directory unavailable: {}",p.display()); Ok(db) }
    }
}
pub fn active_path() -> Result<PathBuf> { if let Some(p)=override_path(){Ok(p)}else{located(&base())} }
fn guard_at(b: &Path, exclusive: bool, timeout:Duration) -> Result<File> {
    let dir=control(b); fs::create_dir_all(&dir)?;
    let lock=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("profile.lock"))?;
    let start=Instant::now();
    loop {
        let r=if exclusive{lock.try_lock()}else{lock.try_lock_shared()};
        match r {
            Ok(())=>return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) if start.elapsed()<timeout=>std::thread::sleep(Duration::from_millis(35)),
            Err(e)=>return Err(anyhow::anyhow!("DoRelay 数据正在使用，请稍后重试 / Profile busy: {e}")),
        }
    }
}
pub fn session() -> Result<Option<File>> {
    if override_path().is_some(){return Ok(None)}
    Ok(Some(guard_at(&base(),false,Duration::from_secs(5))?))
}
fn set_locator(b:&Path,d:Option<&Path>)->Result<()> {
    let c=control(b); let tmp=c.join(format!(".data-location-{}.tmp", std::process::id()));
    let mut f=OpenOptions::new().create_new(true).write(true).open(&tmp)?;
    let result=(||->Result<()>{serde_json::to_writer(&mut f,&d)?; f.flush()?; f.sync_all()?;drop(f);fs::rename(&tmp,c.join(LOC))?;Ok(())})();
    if result.is_err(){let _=fs::remove_file(tmp);}result
}
fn no_links(p:&Path)->Result<()> {
    ensure!(p.is_absolute(),"请选择本地绝对路径 / Choose an absolute folder");
    for x in p.ancestors(){let m=fs::symlink_metadata(x)?;
        ensure!(!m.file_type().is_symlink(),"不支持链接目录 / Linked path not supported");
        #[cfg(windows)] {use std::os::windows::fs::MetadataExt;ensure!(m.file_attributes() & 0x400 == 0,"不支持重解析点 / Reparse point not supported");}
    } Ok(())
}
fn folder(p:&Path)->Result<()> {
    ensure!(p.is_dir(),"请选择一个已存在的文件夹 / Select an existing folder");no_links(p)?;
    ensure!(!p.components().any(|c|matches!(c,std::path::Component::ParentDir)),"无效路径");
    #[cfg(windows)] {use std::os::windows::ffi::OsStrExt;let root=p.ancestors().last().context("Invalid drive")?;
        let wide:Vec<u16>=root.as_os_str().encode_wide().chain(Some(0)).collect();ensure!(unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr())}==3,"请选择本地固定磁盘 / Select a local fixed drive");}
    ensure!(p.parent().is_some(),"请勿选择磁盘根目录 / Select a folder, not the drive root");
    Ok(())
}
fn inspect(db:&Connection)->Result<()> {
    let check:String=db.query_row("PRAGMA quick_check",[],|r|r.get(0))?;
    ensure!(check=="ok" && Store::schema_ready(db)?,"DoRelay 数据库验证失败 / Unrecognized or damaged DoRelay database"); Ok(())
}
fn open_existing(p:&Path,writable:bool)->Result<Connection>{
    no_links(p)?;
    let flags=if writable{OpenFlags::SQLITE_OPEN_READ_WRITE}else{OpenFlags::SQLITE_OPEN_READ_ONLY};
    let db=Connection::open_with_flags(p,flags)?;db.busy_timeout(Duration::from_millis(400))?; inspect(&db)?;Ok(db)
}
fn counts(db:&Connection)->Result<Vec<i64>> {
    ["tasks","task_lists","app_preferences","app_text_preferences","batch_requests","ui_undo","day_focus","habits","habit_schedule","habit_checks","sqlite_sequence"].iter()
        .map(|t|db.query_row(&format!("SELECT COUNT(*) FROM {t}"),[],|r|r.get(0)).map_err(Into::into)).collect()
}
fn restore_default_or_locate(b:&Path,d:&Path)->Result<()> {
    if fs::canonicalize(d)? == fs::canonicalize(control(b))? {set_locator(b,None)}else{set_locator(b,Some(d))}
}
fn no_artifacts(dest:&Path)->Result<()>{
    for suffix in ["","-wal","-shm","-journal"]{let mut n=dest.as_os_str().to_owned();n.push(suffix);
        match fs::symlink_metadata(n){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},_=>anyhow::bail!("目标目录已有同名数据库或临时文件，不会覆盖 / Destination database already exists")}}
    Ok(())
}
fn publish_new(src:&Path,dst:&Path)->Result<()>{
    #[cfg(windows)]{
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW,MOVEFILE_WRITE_THROUGH};
        let a:Vec<_>=src.as_os_str().encode_wide().chain(Some(0)).collect();let b:Vec<_>=dst.as_os_str().encode_wide().chain(Some(0)).collect();
        if unsafe{MoveFileExW(a.as_ptr(),b.as_ptr(),MOVEFILE_WRITE_THROUGH)}==0{return Err(std::io::Error::last_os_error()).context("Cannot publish new database")}
    }
    #[cfg(not(windows))]{fs::hard_link(src,dst)?;}
    Ok(())
}
pub fn migrate(expected:&Path,target:&Path)->Result<()> {
    ensure!(override_path().is_none(),"测试/环境变量指定的数据库不支持迁移 / Managed by environment");
    migrate_at(&base(),expected,target)
}
fn migrate_at(b:&Path,expected:&Path,target:&Path)->Result<()> {
    let _exclusive=guard_at(b,true,Duration::from_secs(6))?;let src=located(b)?;
    ensure!(src==expected,"数据目录已变化，请重新打开设置 / Location changed"); folder(target)?;
    let dest=target.join(DB);
    if src.file_name()==dest.file_name() && fs::canonicalize(src.parent().unwrap())?==fs::canonicalize(target)? {return Ok(())}
    no_artifacts(&dest)?;
    let old=open_existing(&src,true)?;
    // A writer transaction prevents concurrently active legacy writers from changing the snapshot.
    old.execute_batch("PRAGMA locking_mode=EXCLUSIVE;BEGIN EXCLUSIVE;COMMIT")?;
    let src_count=counts(&old)?;
    // The output file is reserved exclusively. VACUUM INTO accepts an empty file.
    let tmp=target.join(format!(".dorelay-transfer-{}.tmp",std::process::id()));
    drop(OpenOptions::new().create_new(true).write(true).open(&tmp)?);
    let mut made=false;
    let r=(|| ->Result<()>{
        old.execute("VACUUM INTO ?1",[tmp.to_str().context("Invalid path encoding")?])?;
        let check=open_existing(&tmp,false)?;ensure!(counts(&check)?==src_count,"迁移记录数不一致");drop(check); OpenOptions::new().write(true).open(&tmp)?.sync_all()?;
        // Publish without clobbering a file introduced since preflight.
        publish_new(&tmp,&dest)?;made=true;
        restore_default_or_locate(b,target)?;Ok(())
    })();
    let _=fs::remove_file(&tmp);
    if let Err(e)=r {if made{let _=fs::remove_file(&dest);}return Err(e)}
    drop(old);
    // The new DB and location are already durable. A failed cleanup never removes the new copy.
    fs::remove_file(&src).context("迁移已完成，但旧数据库未移除 / Migration complete; previous file retained")?;
    Ok(())
}
/// A reset only touches the verified active DoRelay database. Never delete a whole folder.
pub fn erase_active(expected:&Path)->Result<()> {
    ensure!(override_path().is_none(),"此数据库由环境变量管理，未删除 / Environment-managed DB retained");
    erase_at(&base(),expected)
}
fn erase_at(b:&Path,expected:&Path)->Result<()> {
    let _exclusive=guard_at(b,true,Duration::from_secs(6))?;let p=located(b)?;ensure!(p==expected,"Location changed");
    if p.exists(){
        let db=open_existing(&p,true)?;
        // Fail closed if a nonparticipating process still holds the DB or pending WAL.
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE;BEGIN EXCLUSIVE;ROLLBACK")?;
        let (busy,_,_):(i64,i64,i64)=db.query_row("PRAGMA wal_checkpoint(TRUNCATE)",[],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        ensure!(busy==0,"Database busy");drop(db);
        // Avoid resurrecting the legacy DB. Keep original locator if removal fails.
        fs::remove_file(&p)?;
        for suffix in ["-wal","-shm","-journal"]{let mut name=p.as_os_str().to_owned();name.push(suffix);let side=PathBuf::from(name);
            if side.exists(){no_links(&side)?;fs::remove_file(side)?;}}
    }
    set_locator(b,None)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture{
        fn new()->Self{let p=std::env::temp_dir().join(format!("dorelay-storage-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));fs::create_dir(&p).unwrap();Self(p)}
        fn db(&self)->PathBuf{let p=located(&self.0).unwrap();let db=Store::open(&p).unwrap();db.add("synthetic storage QA","2032-03-01",None).unwrap();db.set_preference("dark",1).unwrap();p}
    }
    impl Drop for Fixture{fn drop(&mut self){if let (Ok(c),Ok(t))=(fs::canonicalize(&self.0),fs::canonicalize(std::env::temp_dir())){if c.parent()==Some(&t)&&c.file_name().unwrap().to_string_lossy().starts_with("dorelay-storage-"){let _=fs::remove_dir_all(c);}}}}
    #[test]fn moving_and_deleting_never_touches_unrelated_files(){
        let f=Fixture::new();let source=f.db();
        let habit_id={
            let db=Store::open(&source).unwrap();
            let habit=db.import_habit_once("fixture:relocate","Relocation fixture","2020-01-01").unwrap();
            db.set_habit_done(habit.id,"2020-01-02",habit.revision,true).unwrap();habit.id
        };
        let new=f.0.join("新目录 with space");fs::create_dir(&new).unwrap();fs::write(new.join("other.txt"),b"unrelated").unwrap();
        migrate_at(&f.0,&source,&new).unwrap();let p=located(&f.0).unwrap();assert_eq!(p,new.join(DB));assert!(!source.exists());assert!(Store::open(&p).unwrap().one(1).unwrap().title.contains("synthetic"));assert_eq!(Store::open(&p).unwrap().preferences().unwrap().dark,true);
        {
            let relocated=Store::open(&p).unwrap();
            assert_eq!(relocated.habit_history(habit_id,"2020-01-01","2020-01-02").unwrap(),["2020-01-02"]);
            assert!(!relocated.daily_habits("2020-01-03").unwrap()[0].done);
        }
        // Never fall back to the old DayCue DB after a privacy reset.
        let legacy=f.0.join("DayCue/daycue.sqlite3");drop(Store::open(&legacy).unwrap());fs::create_dir(control(&f.0).join("backups")).unwrap();fs::write(control(&f.0).join("backups/manual.keep"),b"keep").unwrap();
        erase_at(&f.0,&p).unwrap();assert!(!p.exists());assert_eq!(located(&f.0).unwrap(),source);assert!(legacy.is_file());assert!(new.join("other.txt").is_file());assert!(control(&f.0).join("backups/manual.keep").exists());
    }
    #[test]fn occupied_or_missing_target_keeps_source_and_pointer(){
        let f=Fixture::new();let source=f.db();let dest=f.0.join("busy");fs::create_dir(&dest).unwrap();fs::write(dest.join(DB),b"foreign file").unwrap();
        assert!(migrate_at(&f.0,&source,&dest).is_err());assert_eq!(fs::read(dest.join(DB)).unwrap(),b"foreign file");assert_eq!(located(&f.0).unwrap(),source);
        let stale=f.0.join("different");assert!(migrate_at(&f.0,&stale,&dest).is_err());assert!(source.exists());assert!(!control(&f.0).join(LOC).exists());
        let share=guard_at(&f.0,false,Duration::ZERO).unwrap();assert!(guard_at(&f.0,true,Duration::ZERO).is_err());drop(share);assert!(guard_at(&f.0,true,Duration::ZERO).is_ok());
    }
    #[test]fn invalid_or_disconnected_location_fails_closed(){
        let f=Fixture::new();let base=f.0.as_path();fs::create_dir(control(base)).unwrap();
        fs::write(control(base).join(LOC),b"bad config").unwrap();assert!(located(base).is_err());
        set_locator(base,Some(&base.join("missing"))).unwrap();assert!(located(base).is_err());assert!(!control(base).join(DB).exists());
    }
    #[test]fn unrecognized_database_is_preserved(){let f=Fixture::new();let p=control(&f.0).join(DB);fs::create_dir(control(&f.0)).unwrap();fs::write(&p,b"another application file").unwrap();assert!(erase_at(&f.0,&p).is_err());assert!(p.is_file());}
}