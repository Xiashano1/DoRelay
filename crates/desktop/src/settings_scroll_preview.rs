// SPDX-License-Identifier: GPL-3.0-only
//! Input regression on the native window, with in-memory sample data only.
use super::*;
use slint::platform::{PointerEventButton,WindowEvent};
use std::time::Duration;
type Outcome=Rc<RefCell<Option<Result<()>>>>;
pub(super) fn click(w:&DayWindow,idx:i32){
    // 1250x740 logical preview, 194px app rail and five 35px section links.
    let position=slint::LogicalPosition::new(266.,120.+40.*idx as f32);
    w.window().dispatch_event(WindowEvent::PointerMoved{position});
    w.window().dispatch_event(WindowEvent::PointerPressed{position,button:PointerEventButton::Left});
    w.window().dispatch_event(WindowEvent::PointerReleased{position,button:PointerEventButton::Left});
}
fn wheel(w:&DayWindow,delta:f32){
    let position=slint::LogicalPosition::new(860.,402.);
    w.window().dispatch_event(WindowEvent::PointerMoved{position});
    w.window().dispatch_event(WindowEvent::PointerScrolled{position,delta_x:0.,delta_y:delta});
}
pub(super) fn run(u:&DayWindow,path:&str,done:Outcome){stage(u.as_weak(),path.to_owned(),done,0,0.);}
fn stage(weak:slint::Weak<DayWindow>,path:String,done:Outcome,n:u8,last:f32){
    use std::io::Write;
    let r=(||->Result<()>{
        let w=weak.upgrade().context("window closed")?;
        let offset=-w.get_settings_viewport_y();let active=w.get_settings_active_section();
        anyhow::ensure!((offset-w.get_settings_offset()).abs()<1.0,"scroll spy diverged from native viewport");
        writeln!(std::fs::OpenOptions::new().create(true).append(true).open(format!("{path}.timings"))?,
            "stage={n} selected={} current={active} scroll={offset:.1} viewport={:.1} logical={:?} zoom={} speed={}",w.get_settings_section(),w.get_settings_viewport_y(),w.window().size().to_logical(w.window().scale_factor()),w.window().scale_factor(),w.global::<Design>().get_animation_speed())?;
        if n==4{write_snapshot(&w,&format!("{path}.mid.ppm"))?;}
        let (delay,next)=match n{
            0=>{anyhow::ensure!(offset<2.,"initial offset");w.invoke_change_preference("animation_speed".into(),0);click(&w,4);(35,offset)}
            1=>{anyhow::ensure!(active==4 && offset>600.,"no instantaneous jump to last section: {active}/{offset}");
                wheel(&w,540.);(240,offset)}
            2=>{anyhow::ensure!(offset<last-40. && active<4,"wheel/scroll spy failed: {active}/{offset} vs {last}");
                click(&w,0);(60,0.)}
            3=>{anyhow::ensure!(offset<2. && active==0,"top anchor");w.invoke_change_preference("animation_speed".into(),3);
                click(&w,4);(85,offset)}
            4=>{anyhow::ensure!(offset>10. && active<4,"missing intermediate animation frame: {offset}");(440,offset)}
            5=>{anyhow::ensure!(offset>last+5. && active==4,"slow anchor did not settle at final section");
                for _ in 0..3{wheel(&w,10000.);}(400,offset)}
            6=>{anyhow::ensure!(offset<2. && active==0,"wheel did not return to top");
                w.set_settings_query("Interface font".into());(110,0.)}
            7=>{anyhow::ensure!(w.get_settings_query().as_str()=="Interface font","search");
                click(&w,2);(550,0.)}
            8=>{anyhow::ensure!(w.get_settings_query().is_empty() && active==2 && offset>300.,"anchor from filtered search failed: {active}/{offset}");
                w.invoke_change_preference("animation_speed".into(),0);
                click(&w,1);(50,0.)}
            9=>{anyhow::ensure!(active==1,"startup anchor wrong");click(&w,3);(60,0.)}
            10=>{anyhow::ensure!(active==3,"reminders anchor wrong");w.invoke_change_preference("animation_speed".into(),3);
                click(&w,0);(90,offset)}
            11=>{anyhow::ensure!(offset<last && offset>20.,"interrupt needs an in-flight transition");
                wheel(&w,-50.);(460,offset)}
            12=>{anyhow::ensure!(offset>20.,"wheel failed to interrupt automatic scroll");
                write_snapshot(&w,&path)?;*done.borrow_mut()=Some(Ok(()));let _=slint::quit_event_loop();return Ok(())}
            _=>unreachable!()
        };
        let path2=path.clone();let done2=done.clone();
        slint::Timer::single_shot(Duration::from_millis(delay),move||stage(weak,path2,done2,n+1,next));
        Ok(())
    })();
    if let Err(e)=r{let _=std::fs::write(format!("{path}.error"),e.to_string());*done.borrow_mut()=Some(Err(e));let _=slint::quit_event_loop();}
}
