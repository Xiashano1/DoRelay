// SPDX-License-Identifier: GPL-3.0-only
use anyhow::{bail, ensure, Context, Result};
use dorelay_core::storage;
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::{Path,PathBuf}, process::Command, ptr::null_mut};
use windows_sys::Win32::{System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},UI::{Shell::{BROWSEINFOW,SHBrowseForFolderW,SHGetPathFromIDListW,BIF_RETURNONLYFSDIRS,BIF_NEWDIALOGSTYLE,BIF_EDITBOX},WindowsAndMessaging::*}};
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn question(text:&str, title:&str)->bool { unsafe{MessageBoxW(null_mut(),wide(text).as_ptr(),wide(title).as_ptr(),MB_YESNO|MB_DEFBUTTON2|MB_ICONWARNING|MB_SETFOREGROUND)==IDYES} }
fn picker(lang:i64)->Result<Option<PathBuf>>{
    let title=wide(crate::ui_locale::label(lang,"选择存储 DoRelay 用户数据的文件夹","選擇儲存 DoRelay 使用者資料的資料夾","Choose a folder for DoRelay data"));let mut out=[0u16;260];let mut name=[0u16;260];
    unsafe{
        let init=CoInitializeEx(std::ptr::null(),COINIT_APARTMENTTHREADED as u32);
        if init<0{bail!("{}: {init:#x}",crate::ui_locale::label(lang,"无法打开文件夹选择器","無法開啟資料夾選擇視窗","Folder picker unavailable"))}
        let mut bi:BROWSEINFOW=std::mem::zeroed();bi.hwndOwner=windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();bi.lpszTitle=title.as_ptr();bi.pszDisplayName=name.as_mut_ptr();bi.ulFlags=BIF_RETURNONLYFSDIRS|BIF_NEWDIALOGSTYLE|BIF_EDITBOX;
        let id=SHBrowseForFolderW(&bi);let selected=if id.is_null(){Ok(None)}else{
            let ok=SHGetPathFromIDListW(id,out.as_mut_ptr());CoTaskMemFree(id.cast());
            if ok==0{Err(anyhow::anyhow!("{}",crate::ui_locale::label(lang,"请选择本地磁盘文件夹","請選擇本機磁碟上的資料夾","Choose a local folder")))}else{Ok(Some(PathBuf::from(OsString::from_wide(&out[..out.iter().position(|n|*n==0).unwrap_or(out.len())]))))}
        };CoUninitialize();selected
    }
}
pub fn open_dir()->Result<()>{let db=storage::active_path()?;let dir=db.parent().context("Invalid data folder")?;ensure!(dir.is_dir(),"Folder unavailable");
    let shell=PathBuf::from(std::env::var_os("SystemRoot").context("Windows folder not found")?).join("explorer.exe");Command::new(shell).arg(dir).spawn()?;Ok(())}
pub fn choose(lang:i64)->Result<()>{
    ensure!(storage::override_path().is_none(),"{}",crate::ui_locale::label(lang,"测试数据库不能在此迁移","無法在這裡移動測試資料庫","A test database cannot be moved here"));let old=storage::active_path()?;
    let Some(dir)=picker(lang)? else{return Ok(())};
    let exe=std::env::current_exe()?;let absolute=std::fs::canonicalize(&dir)?;
    ensure!(!absolute.starts_with(std::fs::canonicalize(exe.parent().context("Install folder missing")?)?),"{}",crate::ui_locale::label(lang,"请勿将数据放入程序安装目录","請勿將資料放入程式安裝資料夾","Keep data outside the install folder"));
    if old.parent().and_then(|p|std::fs::canonicalize(p).ok()).as_ref()==Some(&absolute){return Ok(())}
    let msg=if lang==1{format!("Move your tasks and settings to the following folder and restart DoRelay?\n\n{}\n\nThe current database is retained until the new copy is verified. Existing backups stay where they are.",dir.display())}
            else if lang==2{format!("要將任務和設定移至以下資料夾，然後重新啟動 DoRelay 嗎？\n\n{}\n\n新資料庫通過驗證後才會切換；現有的備份仍會保留在原處。",dir.display())}
            else{format!("将任务和设置迁移到以下文件夹，并重新打开 DoRelay？\n\n{}\n\n新数据库校验成功后才切换，已有备份保留在原处。",dir.display())};
    if question(&msg,crate::ui_locale::label(lang,"迁移 DoRelay 用户数据","移動 DoRelay 使用者資料","Move DoRelay data")){
        Command::new(exe).arg("--relocate-data").arg(&old).arg(&dir).spawn().context("Cannot start migration")?;
        slint::quit_event_loop()?;
    }Ok(())
}
pub fn run_move(old:&Path,dir:&Path)->Result<()>{
    ensure!(storage::override_path().is_none()&&storage::active_path()?==old,"Location changed or environment-managed");
    let exe=std::env::current_exe()?;
    ensure!(!std::fs::canonicalize(dir)?.starts_with(std::fs::canonicalize(exe.parent().context("Install folder missing")?)?),"不能选择程序目录");
    super::windows::request_quit(old)?;
    let res=storage::migrate(old,dir);
    // Relaunch on both outcomes: if copying failed the original locator was never switched.
    let launched=Command::new(exe).spawn();res?;launched?;Ok(())
}
pub fn uninstall()->Result<()>{
    ensure!(storage::override_path().is_none(),"环境变量指定的数据库已保留 / Environment-managed data was kept");
    let p=storage::active_path()?;
    if !p.exists(){return Ok(())}
    let prompt=format!("永久删除以下 DoRelay 数据库中的任务、清单与设置？\nPermanently delete the tasks, lists and settings in this database?\n\n{}\n\n选择「否」保留数据。历史备份、旧版 DayCue 备份及目录中其他文件均不删除。\nNo keeps your data. Backups, legacy copies and other files are not deleted.",p.display());
    if question(&prompt,"DoRelay · 确认删除 / Confirm data deletion"){
        super::windows::request_quit(&p)?;storage::erase_active(&p)?
    }
    Ok(())
}
