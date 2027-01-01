// SPDX-License-Identifier: GPL-3.0-only
//! Product-owned presentation strings only. Never transliterate user content.
pub(crate) fn label<'a>(lang: i64, hans: &'a str, hant: &'a str, en: &'a str) -> &'a str {
    match lang { 1 => en, 2 => hant, _ => hans }
}

pub(crate) fn from_flags(english: bool, traditional: bool) -> i64 {
    if english {1} else if traditional {2} else {0}
}

pub(crate) fn count(lang: i64, n: impl std::fmt::Display) -> String {
    format!("{n}{}", label(lang, " 项", " 項", ""))
}

pub(crate) fn snooze(lang:i64, minutes:i64)->String {
    match lang {1=>format!("Snooze {minutes} min"), 2=>format!("延後 {minutes} 分鐘"), _=>format!("推迟 {minutes} 分钟")}
}

pub(crate) fn clock(lang:i64, clock:String)->String {
    // Only replace our delimiter in a computed validated HH:MM–次日HH:MM range.
    if lang != 1 {return clock;}
    if let Some((a,b))=clock.split_once("–次日") {
        fn time(s:&str)->bool {let b=s.as_bytes();b.len()==5 && b[2]==b':' && b.iter().enumerate().all(|(i,c)|i==2||c.is_ascii_digit())}
        if time(a)&&time(b){return format!("{a}–next day {b}");}
    }
    clock
}

pub(crate) fn list_name<'a>(lang:i64,inbox:bool,original:&'a str)->&'a str{
    if inbox {label(lang,"收集箱","收件匣","Inbox")} else {original}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_labels_keep_user_names_and_invalid_times_intact(){
        assert_eq!(list_name(2,true,"Inbox"),"收件匣");
        assert_eq!(list_name(2,false,"我的计划"),"我的计划");
        assert_eq!(clock(1,"23:30–次日00:30".into()),"23:30–next day 00:30");
        assert_eq!(clock(1,"私人–次日计划".into()),"私人–次日计划");
        assert_eq!(from_flags(false,true),2);
    }
    #[test]
    fn localized_statuses_include_only_known_product_strings(){
        assert_eq!(status(2,"诊断信息已复制"),"已複製診斷資訊");
        assert_eq!(status(2,"已推迟 10 分钟"),"已延後 10 分鐘");
        assert_eq!(status(1,"主线已推迟 5 分钟，可撤销"),"Focus task snoozed for 5 min; undo is available");
        assert_eq!(status(2,"任意记录：我的计划"),"任意记录：我的计划");
        assert_eq!(snooze(2,15),"延後 15 分鐘");
        assert_eq!(count(2,8),"8 項");
    }
}


/// Status strings are external-error-safe: only localize known product templates.
pub(crate) fn status(lang:i64,text:&str)->String{
    for (prefix,suffix,focus) in [("已推迟 "," 分钟",false),("主线已推迟 "," 分钟，可撤销",true)] {
        if let Some(minutes)=text.strip_prefix(prefix).and_then(|s|s.strip_suffix(suffix)).and_then(|s|s.parse::<u32>().ok()) {
            return match (lang,focus) {
                (1,true)=>format!("Focus task snoozed for {minutes} min; undo is available"),
                (1,false)=>format!("Snoozed for {minutes} min"),
                (2,true)=>format!("主線已延後 {minutes} 分鐘，可以復原"),
                (2,false)=>format!("已延後 {minutes} 分鐘"),
                _=>text.to_owned()
            };
        }
    }
    match text {
        "时间可留空；支持 HH:MM 或 HH:MM-HH:MM" => label(lang,text,"時間可留空；支援 HH:MM 或 HH:MM-HH:MM","Time is optional; use HH:MM or HH:MM-HH:MM"),
        "设置已保存" => label(lang,text,"設定已儲存","Settings saved"),
        "渲染模式已保存，重新打开面板生效" => label(lang,text,"已儲存算繪模式，重新開啟面板後生效","Renderer saved; reopen the panel to apply"),
        "主题色已保存" => label(lang,text,"主題色已儲存","Accent color saved"),
        "请输入 #RRGGBB 格式颜色，例如 #6578BD" => label(lang,text,"請輸入 #RRGGBB 格式的色碼，例如 #6578BD","Enter a color in #RRGGBB format, e.g. #6578BD"),
        "已添加到当天计划" => label(lang,text,"已加入當天的計畫","Added to the daily plan"),
        "已完成，点勾可撤销" => label(lang,text,"已完成；再按一下核取方塊即可復原","Completed; click the checkbox to undo"),
        "已恢复为待办" => label(lang,text,"已恢復為待辦","Restored to pending"),
        "已指定当天主线，可随时取消" => label(lang,text,"已設為當天主線，隨時可以取消","Pinned for this day; unpin anytime"),
        "已恢复自动排序" => label(lang,text,"已恢復自動排序","Automatic ordering restored"),
        "任务已更新，请重新选择" => label(lang,text,"任務已更新，請重新選取","Task changed; select it again"),
        "可以调整日期和时间；时间留空表示不提醒" => label(lang,text,"可調整日期和時間；時間留空表示不提醒","Edit the date and time; leave time blank for no reminder"),
        "已保存修改，可撤销" => label(lang,text,"已儲存變更，可以復原","Changes saved; undo is available"),
        "已取消修改" => label(lang,text,"已取消編輯","Edit canceled"),
        "已撤销上一次本机面板的修改" => label(lang,text,"已復原上一次在此面板上的變更","Last local edit undone"),
        "没有待处理的提醒" => label(lang,text,"沒有待處理的提醒","No pending reminder"),
        "已完成任务" => label(lang,text,"已完成任務","Task completed"),
        "已收起提醒，任务仍未完成" => label(lang,text,"已收起提醒，任務仍未完成","Reminder dismissed; task still pending"),
        "快捷键已被占用；可点击托盘图标呼出面板" => label(lang,text,"快速鍵已被占用；按一下系統匣圖示即可開啟面板","Shortcut in use; click the tray icon to open the panel"),
        "日期超出范围" => label(lang,text,"日期超出範圍","Date out of range"),
        "日期范围 1900–2200 年" => label(lang,text,"日期範圍：1900–2200 年","Supported years: 1900-2200"),
        "诊断信息已复制" => label(lang,text,"已複製診斷資訊","Diagnostics copied"),
        "Task changed; select again" => label(lang,"任务已更新，请重新选择","任務已更新，請重新選取",text),
        "List no longer exists" => label(lang,"清单不存在","清單不存在",text),
        "Folder unavailable" => label(lang,"文件夹不可用","資料夾無法使用",text),
        _ => text,
    }.to_owned()
}
