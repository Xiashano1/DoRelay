// SPDX-License-Identifier: Apache-2.0
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::Path,
};
pub fn name(path: &Path, kind: &str) -> Vec<u16> {
    let mut h = DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut h);
    // Stable internal IPC prefix, intentionally retained from the early preview.
    // Clients sharing a legacy database still deliver notifications / single-instance signals.
    format!("Local\\DayCue.{}.{:016x}", kind, h.finish())
        .encode_utf16()
        .chain(Some(0))
        .collect()
}
#[cfg(windows)]
pub fn changed(path: &Path) {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE},
    };
    let n = name(path, "changed");
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, n.as_ptr());
        if !h.is_null() {
            SetEvent(h);
            CloseHandle(h);
        }
    }
}
#[cfg(not(windows))]
pub fn changed(_: &Path) {}
