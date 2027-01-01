// SPDX-License-Identifier: GPL-3.0-only
//! Anchored scrolling is independent of render-backend animation ticks.
//! No idle polling: the timer is started only by a category navigation action.
use super::DayWindow;
use slint::{ComponentHandle, Timer, TimerMode};
use std::{rc::Rc,time::{Duration,Instant}};
pub(super) fn connect(w:&DayWindow){
    let timer=Rc::new(Timer::default());
    let cancel=timer.clone();
    w.on_cancel_settings_scroll(move||cancel.stop());
    let win=w.as_weak();
    w.on_seek_settings_scroll(move|from,to,speed,fps|{
        timer.stop();
        let Some(w)=win.upgrade() else{return};
        if speed==0 || (from-to).abs()<0.5 {w.set_settings_viewport_y(to);return}
        let duration=Duration::from_millis(match speed{1=>120,3=>340,_=>190});
        let start=Instant::now(); let weak=win.clone();let clock=Rc::downgrade(&timer);
        let interval=Duration::from_secs_f64(1.0/f64::from(fps.clamp(1,240)));
        timer.start(TimerMode::Repeated,interval,move||{
            let Some(t)=clock.upgrade() else{return};
            let Some(w)=weak.upgrade() else{t.stop();return};
            if !w.get_settings_open()||w.get_about_open(){t.stop();return}
            let pos=(start.elapsed().as_secs_f32()/duration.as_secs_f32()).min(1.);
            w.set_settings_viewport_y(if pos>=1.{to}else{to+(from-to)*(1.-pos).powi(3)});
            if pos>=1.{t.stop();}
        });
    });
}
