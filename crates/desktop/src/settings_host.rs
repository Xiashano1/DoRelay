// SPDX-License-Identifier: GPL-3.0-only
//! Desktop-only settings. Keep device/OS observations out of the task database and MCP.
use anyhow::{ensure,Context,Result};
use dorelay_core::Preferences;
use std::{path::Path, sync::{OnceLock,atomic::{AtomicI64,Ordering}},time::{Duration,Instant}};
use slint::winit_030::{winit,EventResult,WinitWindowAccessor};
static UI_ZOOM:AtomicI64=AtomicI64::new(100);
static FPS:AtomicI64=AtomicI64::new(60);

pub fn resolve(mut p:Preferences)->Preferences {
    p.language=match p.lang_mode {1=>0,2=>2,3=>1,_=>sys_language()};
    p.dark=match p.theme_mode {1=>false,2=>true,_=>sys_dark()};
    p
}
#[cfg(windows)] pub fn sys_language()->i64{
    // Primary language ID + sublanguage: Taiwan, Hong Kong and Macau use Hant.
    let l=unsafe{windows_sys::Win32::Globalization::GetUserDefaultUILanguage()};
    if l & 0x3ff !=4 {1} else if matches!(l>>10,1|3|5){2}else{0}
}
#[cfg(not(windows))] pub fn sys_language()->i64{1}
#[cfg(windows)] pub fn sys_dark()->bool{native::read_dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize","AppsUseLightTheme")==Some(0)}
#[cfg(not(windows))] pub fn sys_dark()->bool{false}

// Called only for fixed application labels, never user-authored text or data.
#[cfg(windows)] #[allow(dead_code)] pub fn traditional(s:&str)->String{
    use windows_sys::Win32::Globalization::{LCMapStringEx,LCMAP_TRADITIONAL_CHINESE};
    if s.is_empty(){return String::new();}
    let src:Vec<u16>=s.encode_utf16().collect();
    let loc=native::wide("zh-TW");
    unsafe{
        let n=LCMapStringEx(loc.as_ptr(),LCMAP_TRADITIONAL_CHINESE,src.as_ptr(),src.len() as _,std::ptr::null_mut(),0,std::ptr::null(),std::ptr::null(),0);
        if n<=0{return s.to_owned();}
        let mut out=vec![0u16;n as usize];
        let n=LCMapStringEx(loc.as_ptr(),LCMAP_TRADITIONAL_CHINESE,src.as_ptr(),src.len() as _,out.as_mut_ptr(),n,std::ptr::null(),std::ptr::null(),0);
        if n>0{String::from_utf16_lossy(&out[..n as usize])}else{s.into()}
    }
}
#[cfg(not(windows))] #[allow(dead_code)] pub fn traditional(s:&str)->String{s.into()}
pub fn families()->&'static [String]{
    static ITEMS:OnceLock<Vec<String>>=OnceLock::new();
    ITEMS.get_or_init(||{
        #[cfg(windows)] {native::enumerate_fonts(false)}
        #[cfg(not(windows))] {Vec::new()}
    })
}
pub fn mono_families()->&'static [String]{
    static FAMILIES:OnceLock<Vec<String>>=OnceLock::new();
    FAMILIES.get_or_init(||{
        #[cfg(windows)] {native::enumerate_fonts(true)}
        #[cfg(not(windows))] {Vec::new()}
    })
}
pub fn mono_face(chosen:&str)->&'static str{
    let list=mono_families();
    [chosen,"Cascadia Mono","Consolas","Courier New"].iter()
        .find_map(|n|list.iter().find(|v|v.eq_ignore_ascii_case(n)).map(String::as_str)).unwrap_or("monospace")
}
pub fn fonts(request:&str,language:i64)->(&'static str,&'static str){
    let installed=families();
    let find=|name:&str|installed.iter().find(|s|s.eq_ignore_ascii_case(name)).map(String::as_str);
    let (latin,cjk)=crate::theme::platform_fonts();
    let fallback=if language==2 {find("Microsoft JhengHei UI").unwrap_or(cjk)}else{cjk};
    if let Some(name)=find(request){
        #[cfg(windows)] let readable=native::covers_han(name,language==2);
        #[cfg(not(windows))] let readable=true;
        // Some software renderers cannot synthesize Chinese glyphs in a Latin-only face.
        return(name,if readable{name}else{fallback});
    }
    (latin,fallback)
}

fn scale_at(win:&slint::Window,native:f32){
    // Honor the same process-scale override that Slint/winit uses at startup.
    // Otherwise the first locale refresh can silently enlarge the entire UI.
    let base=std::env::var("SLINT_SCALE_FACTOR").ok().and_then(|v|v.parse::<f32>().ok())
        .filter(|f|f.is_finite() && *f>0.).unwrap_or(native);
    let factor=base*UI_ZOOM.load(Ordering::Relaxed) as f32/100.;
    if (win.scale_factor()-factor).abs() < 0.0001 || !factor.is_finite() || factor<=0. {return;}
    let size=win.size();
    let _=win.try_dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged{scale_factor:factor});
    if size.width>0 && size.height>0 {
        let _=win.try_dispatch_event(slint::platform::WindowEvent::Resized{size:size.to_logical(factor)});
    }
    win.request_redraw();
}
pub fn apply_timing(win:&slint::Window,p:&Preferences){
    FPS.store(p.animation_fps,Ordering::Relaxed);
    UI_ZOOM.store(p.ui_scale_percent,Ordering::Relaxed);
    if let Some(scale)=win.with_winit_window(|w|w.scale_factor()){ scale_at(win,scale as f32); }
}
// Demand-driven: no independent repeated timer and never spin at idle. On a 60 Hz screen
// 120 is an upper bound, not a promise of a 120 Hz display. Use monotonic timestamps.
pub fn hook_window<C:slint::ComponentHandle+'static>(component:&C){
    let win=component.window();
    let weak=component.as_weak();
    let mut previous:Option<Instant>=None;
    let retry=std::rc::Rc::new(slint::Timer::default());
    win.on_winit_window_event(move|window,event|{
        match event{
            winit::event::WindowEvent::RedrawRequested if window.has_active_animations()=>{
                let t=Instant::now();
                let interval=Duration::from_secs_f64(1. / FPS.load(Ordering::Relaxed).max(1) as f64);
                if let Some(rem)=previous.and_then(|last|interval.checked_sub(t.saturating_duration_since(last))){
                    // Coalesce early frames; do not consume pending content on the final frame.
                    if !rem.is_zero(){
                        if !retry.running(){
                                let weak=weak.clone();
                                let delay=Duration::from_millis(rem.as_micros().div_ceil(1000).max(1) as u64);
                                retry.start(slint::TimerMode::SingleShot,delay,move||{if let Some(ui)=weak.upgrade(){ui.window().with_winit_window(|w| w.request_redraw());}});
                        }
                        return EventResult::PreventDefault;
                    }
                }
                previous=Some(t);
                retry.stop();
            }
            winit::event::WindowEvent::ScaleFactorChanged{scale_factor,..}=>{
                scale_at(window,*scale_factor as f32);
                return EventResult::PreventDefault;
            }
            _=>{}
        }
        EventResult::Propagate
    });
}
pub fn diagnostics(p:&Preferences)->String{
    format!("DoRelay {}\nPlatform: {}/{}\nUI: Slint native / winit\nHardware acceleration (configured): {}\nTheme: {}\nLanguage: {}\nUI zoom: {}%\nBase text size: {} px\nAnimation: {} / {} FPS cap",
        env!("CARGO_PKG_VERSION"),std::env::consts::OS,std::env::consts::ARCH,
        if p.renderer_mode==0{"on (software fallback)"}else{"off"},
        if p.dark{"dark"}else{"light"},match p.language{1=>"en",2=>"zh-Hant",_=>"zh-Hans"},
        p.ui_scale_percent,p.base_font_size,match p.animation_speed{0=>"off",1=>"fast",3=>"slow",_=>"medium"},p.animation_fps)
}
/// Mark only renderer/window initialization errors; never retry database or mutation errors.
#[derive(Debug)] pub struct RendererStart;
impl std::fmt::Display for RendererStart{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("Cannot initialize the native window renderer")}}
impl std::error::Error for RendererStart{}
#[cfg(windows)]
pub fn software_retry(error:&anyhow::Error)->Option<i32>{
    use std::process::Command;
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    if error.downcast_ref::<RendererStart>().is_none() ||!args.iter().any(|a|a=="--panel"||a=="--reminder")||
        args.iter().any(|a|a=="--gpu"||a=="--software")||std::env::var("SLINT_BACKEND").as_deref()==Ok("winit-software"){return None;}
    // Hold the child handle until the replacement exits so the tray host still owns
    // the same tracked process. The replacement uses the same single-instance IPC.
    let status=Command::new(std::env::current_exe().ok()?).args(args).arg("--software").status().ok()?;
    Some(status.code().unwrap_or(1))
}
#[derive(Debug,PartialEq,Eq)] enum StartupChange{Noop,Enable,Disable}
fn startup_change(current:Option<&str>,desired:bool,cmd:&str)->Result<StartupChange>{
    ensure!(!current.is_some_and(|value|!value.eq_ignore_ascii_case(cmd)),"Another DoRelay installation owns the startup entry");
    Ok(match(current.is_some(),desired){(false,true)=>StartupChange::Enable,(true,false)=>StartupChange::Disable,_=>StartupChange::Noop})
}
pub fn startup_command(path:&Path)->Result<String>{
    let s=path.to_str().context("Unsupported executable path")?;
    ensure!(path.is_absolute()&&!s.contains(['"','\n','\r']),"Invalid executable path");
    Ok(format!("\"{s}\" --background"))
}
#[cfg(windows)] pub fn autostart()->bool{
    let Ok(exe)=std::env::current_exe() else{return false;};
    native::run_value().ok().flatten().zip(startup_command(&exe).ok())
        .is_some_and(|(old,cmd)|old.eq_ignore_ascii_case(&cmd))
}
#[cfg(not(windows))] pub fn autostart()->bool{false}
pub fn set_autostart(enabled:bool)->Result<()>{
    #[cfg(windows)] {native::set_run(enabled,&startup_command(&std::env::current_exe()?)?)}
    #[cfg(not(windows))] {let _=enabled;anyhow::bail!("Windows only")}
}
pub fn about(action:&str,diagnostics:&str)->Result<()>{
    #[cfg(windows)] {native::about(action,diagnostics)}
    #[cfg(not(windows))] {let _=(action,diagnostics);anyhow::bail!("Windows only")}
}

#[cfg(windows)] mod native{
    use super::*;
    use windows_sys::Win32::{Graphics::Gdi::*,System::Registry::*};
    use std::{collections::BTreeSet,ptr::{null,null_mut},os::windows::ffi::OsStrExt,ffi::OsStr};
    pub fn wide(s:impl AsRef<OsStr>)->Vec<u16>{s.as_ref().encode_wide().chain(Some(0)).collect()}
    const RUN:&str=r"Software\Microsoft\Windows\CurrentVersion\Run";
    pub fn read_dword(key:&str,name:&str)->Option<u32>{
        let mut out=0u32;let mut cb=4;
        let rc=unsafe{RegGetValueW(HKEY_CURRENT_USER,wide(key).as_ptr(),wide(name).as_ptr(),RRF_RT_REG_DWORD,null_mut(),(&mut out as *mut u32).cast(),&mut cb)};
        (rc==0&&cb==4).then_some(out)
    }
    pub fn run_value()->Result<Option<String>>{run_value_at(RUN)}
    fn run_value_at(key:&str)->Result<Option<String>>{
        let k=wide(key);let v=wide("DoRelay");let mut cb=0u32;
        let read=|dst,size:&mut u32|unsafe{RegGetValueW(HKEY_CURRENT_USER,k.as_ptr(),v.as_ptr(),RRF_RT_REG_SZ,null_mut(),dst,size)};
        let rc=read(null_mut(),&mut cb);
        if rc==2 || rc==3{return Ok(None);}
        ensure!(rc==0 && cb<=65536,"Cannot read startup entry ({rc})");
        let mut buf=vec![0u16;cb.div_ceil(2) as usize];
        let rc=read(buf.as_mut_ptr().cast(),&mut cb);ensure!(rc==0,"Cannot read startup entry ({rc})");
        Ok(Some(String::from_utf16_lossy(&buf[..buf.iter().position(|x|*x==0).unwrap_or(buf.len())])))
    }
    pub fn set_run(enabled:bool,cmd:&str)->Result<()>{set_run_at(RUN,enabled,cmd)}
    fn set_run_at(key:&str,enabled:bool,cmd:&str)->Result<()>{
        let old=run_value_at(key)?;
        if startup_change(old.as_deref(),enabled,cmd)?==StartupChange::Noop{return Ok(());}
        let mut h=null_mut();
        let rc=unsafe{RegCreateKeyExW(HKEY_CURRENT_USER,wide(key).as_ptr(),0,null(),0,KEY_SET_VALUE,null(),&mut h,null_mut())};
        ensure!(rc==0,"Cannot change startup setting ({rc})");
        let rc=unsafe{
            let v=wide("DoRelay");
            let rc=if enabled{
                let w=wide(cmd);
                RegSetValueExW(h,v.as_ptr(),0,REG_SZ,w.as_ptr().cast(),(w.len()*2) as u32)
            }else{RegDeleteValueW(h,v.as_ptr())};
            RegCloseKey(h);rc
        };
        ensure!(rc==0,"Cannot change startup setting ({rc})");
        Ok(())
    }
    #[cfg(test)]
    #[test]
    #[ignore="Explicit isolated Windows registry integration test: creates and removes one temporary non-startup key"]
    fn startup_registry_roundtrip_in_private_test_key()->Result<()>{
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let key=format!(r"Software\DoRelay-QA-{}-{nonce}",std::process::id());
        struct Cleanup(String);
        impl Drop for Cleanup{fn drop(&mut self){unsafe{RegDeleteKeyW(HKEY_CURRENT_USER,wide(&self.0).as_ptr());}}}
        // Never clean up a pre-existing key. This temporary sibling is not a startup location.
        let mut h=null_mut();let mut disposition=0;
        let rc=unsafe{RegCreateKeyExW(HKEY_CURRENT_USER,wide(&key).as_ptr(),0,null(),REG_OPTION_VOLATILE,KEY_SET_VALUE,null(),&mut h,&mut disposition)};
        ensure!(rc==0,"Cannot allocate volatile test key ({rc})");
        unsafe{RegCloseKey(h);}
        ensure!(disposition==REG_CREATED_NEW_KEY,"Test key collision");
        let _clean=Cleanup(key.clone());
        let command=r#""E:\Example Program\dorelay.exe" --background"#;
        assert!(run_value_at(&key)?.is_none());
        set_run_at(&key,true,command)?;
        assert_eq!(run_value_at(&key)?.as_deref(),Some(command));
        assert!(set_run_at(&key,false,"other exe").is_err());
        assert_eq!(run_value_at(&key)?.as_deref(),Some(command));
        set_run_at(&key,false,command)?;
        assert!(run_value_at(&key)?.is_none());Ok(())
    }
    pub fn covers_han(face:&'static str,hant:bool)->bool{
        use std::collections::HashMap;
        static CACHE:OnceLock<std::sync::Mutex<HashMap<(&'static str,bool),bool>>>=OnceLock::new();
        let cache=CACHE.get_or_init(Default::default);
        if let Ok(guard)=cache.lock(){if let Some(&val)=guard.get(&(face,hant)){return val;}}
        let chars:Vec<u16>=(if hant{"清單日曆"}else{"清单日历"}).encode_utf16().collect();
        let result=unsafe {
            let dc=GetDC(null_mut());
            if dc.is_null(){false}else{
                let mut lf:LOGFONTW=std::mem::zeroed();lf.lfHeight=-16;lf.lfCharSet=DEFAULT_CHARSET;
                for (dst,src) in lf.lfFaceName[..31].iter_mut().zip(face.encode_utf16()){*dst=src;}
                let handle=CreateFontIndirectW(&lf);
                let ok=if handle.is_null(){false}else{
                    let previous=SelectObject(dc,handle);
                    let mut ids=vec![0xffffu16;chars.len()];
                    let n=GetGlyphIndicesW(dc,chars.as_ptr(),chars.len()as i32,ids.as_mut_ptr(),GGI_MARK_NONEXISTING_GLYPHS);
                    if !previous.is_null(){SelectObject(dc,previous);}
                    DeleteObject(handle);
                    n==chars.len()as u32 && ids.iter().all(|v|*v!=0xffff && *v!=0)
                };
                ReleaseDC(null_mut(),dc);ok
            }
        };
        if let Ok(mut guard)=cache.lock(){guard.insert((face,hant),result);}
        result
    }
    pub fn enumerate_fonts(mono:bool)->Vec<String>{
        unsafe extern "system" fn collect(font:*const LOGFONTW,metric:*const TEXTMETRICW,_kind:u32,p:isize)->i32{
            if font.is_null(){return 1;}
            let (set,mono)=&mut *(p as *mut (BTreeSet<String>,bool));
            // TMPF_FIXED_PITCH is historically reversed: set means variable pitch.
            if *mono && (metric.is_null()||(*metric).tmPitchAndFamily & 1!=0){return 1;}
            let name=&(*font).lfFaceName;
            let s=String::from_utf16_lossy(&name[..name.iter().position(|c|*c==0).unwrap_or(name.len())]);
            if !s.is_empty()&&!s.starts_with('@')&&!s.chars().any(char::is_control){set.insert(s);}
            1
        }
        let mut set:(BTreeSet<String>,bool)=(BTreeSet::new(),mono);
        unsafe{
            let dc=GetDC(null_mut());
            if !dc.is_null(){
                let mut filter:LOGFONTW=std::mem::zeroed();filter.lfCharSet=DEFAULT_CHARSET;
                EnumFontFamiliesExW(dc,&filter,Some(collect),(&mut set as *mut (BTreeSet<String>,bool)) as isize,0);
                ReleaseDC(null_mut(),dc);
            }
        }
        // Prefer commonly available CJK UI faces; keep every other installed family searchable.
        let mut fonts:Vec<_>=set.0.into_iter().collect();
        if !mono {
            const ORDER:&[&str]=&["Microsoft YaHei UI","微软雅黑 UI","Microsoft YaHei","微软雅黑","Microsoft JhengHei UI","微軟正黑體 UI","SimSun","宋体","DengXian","等线","SimHei","黑体","Segoe UI Variable Text","Segoe UI"];
            fonts.sort_by_key(|s|ORDER.iter().position(|p|s.eq_ignore_ascii_case(p)).unwrap_or(usize::MAX));
        }
        fonts
    }

    pub fn about(action:&str,diagnostics:&str)->Result<()>{
        if action=="diagnostics"{return clip(diagnostics);}
        if matches!(action,"license"|"notices"){
            let name=if action=="license" {r"LICENSES\GPL-3.0-only.txt"}else{"THIRD_PARTY_NOTICES.txt"};
            let exe=std::env::current_exe()?;
            let file=exe.parent().context("Missing program directory")?.join(name);
            ensure!(file.is_file(),"Offline document not present in this build");
            let mut sys=[0u16;512];
            let n=unsafe{windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(sys.as_mut_ptr(),sys.len() as u32)}as usize;
            ensure!(n>0 && n<sys.len(),"Cannot find Windows text viewer");
            std::process::Command::new(std::path::PathBuf::from(String::from_utf16_lossy(&sys[..n])).join("notepad.exe")).arg(file).spawn()?;
            return Ok(());
        }
        let url=match action{
            "repo"=>"https://github.com/Xiashano1/DoRelay",
            "issues"=>"https://github.com/Xiashano1/DoRelay/issues",
            "releases"=>"https://github.com/Xiashano1/DoRelay/releases",
            _=>anyhow::bail!("Unknown About action")
        };
        let rc=unsafe{windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(),wide("open").as_ptr(),wide(url).as_ptr(),null(),null(),1)};
        ensure!(rc as isize>32,"Could not open the browser");Ok(())
    }
    fn clip(s:&str)->Result<()>{
        use windows_sys::Win32::{Foundation::GlobalFree,System::{DataExchange::*,Memory::*},UI::Input::KeyboardAndMouse::GetActiveWindow};
        let data=wide(s);
        unsafe{
            let h=GlobalAlloc(GMEM_MOVEABLE,data.len()*2);
            ensure!(!h.is_null(),"Could not allocate clipboard buffer");
            let p=GlobalLock(h);
            if p.is_null(){GlobalFree(h);anyhow::bail!("Could not prepare clipboard");}
            std::ptr::copy_nonoverlapping(data.as_ptr(),p.cast(),data.len());GlobalUnlock(h);
            if OpenClipboard(GetActiveWindow())==0 {GlobalFree(h);anyhow::bail!("Clipboard is busy");}
            let ok=EmptyClipboard()!=0 && !SetClipboardData(13,h).is_null();
            CloseClipboard();
            if !ok{GlobalFree(h);anyhow::bail!("Could not set clipboard");}
        }
        Ok(())
    }
}

#[cfg(test)] mod tests{
    use super::*;
    #[test] fn diagnostic_is_structured_and_contains_no_local_details(){
        let p=Preferences{lang_mode:2,theme_mode:2,..Default::default()};
        let s=diagnostics(&resolve(p));
        assert!(s.contains("zh-Hant")&&s.contains("dark")&&s.contains("60 FPS"));
        assert!(!s.contains('\\')&&!s.contains('@')&&!s.contains("http"));
    }
    #[test] fn run_changes_are_scoped_and_idempotent(){
        let cmd="app --background";
        assert_eq!(startup_change(None,false,cmd).unwrap(),StartupChange::Noop);
        assert_eq!(startup_change(None,true,cmd).unwrap(),StartupChange::Enable);
        assert_eq!(startup_change(Some(cmd),true,cmd).unwrap(),StartupChange::Noop);
        assert_eq!(startup_change(Some(cmd),false,cmd).unwrap(),StartupChange::Disable);
        assert!(startup_change(Some("other app"),false,cmd).is_err());
    }
    #[cfg(windows)] #[test] fn startup_command_quotes_executable_and_is_hidden(){
        assert_eq!(startup_command(Path::new(r"E:\Some App\dorelay.exe")).unwrap(),r#""E:\Some App\dorelay.exe" --background"#);
        assert!(startup_command(Path::new("relative.exe")).is_err());
    }
}