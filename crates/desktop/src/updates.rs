//! Manual and opt-in daily update discovery. This module never downloads assets or installs updates.
use anyhow::{anyhow, ensure, Context, Result};
use serde_json::Value;
use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub prerelease: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    NoRelease,
    Current(Release),
    Available(Release),
    Ahead(Release),
}

type Version = [u64; 3];

fn version(s: &str) -> Option<Version> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        if part.is_empty()
            || (part.starts_with('0') && part.len() > 1)
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

// GitHub can return numeric tags marked as prereleases, which are valid DoRelay previews.
// Compare the tag, not the release creation date, list position, or arbitrary display name.
fn scan_page(body: &[u8], best: &mut Option<(Version, Release)>) -> Result<usize> {
    let page: Value = serde_json::from_slice(body).context("invalid release JSON")?;
    let entries = page.as_array().context("release response is not a list")?;
    for entry in entries {
        let draft = entry["draft"]
            .as_bool()
            .context("missing release draft status")?;
        if draft || entry["published_at"].as_str().is_none_or(str::is_empty) {
            continue;
        }
        let tag = entry["tag_name"].as_str().context("missing release tag")?;
        let Some(v) = tag.strip_prefix('v').and_then(version) else {
            continue;
        };
        let prerelease = entry["prerelease"]
            .as_bool()
            .context("missing prerelease flag")?;
        if best.as_ref().is_none_or(|(old, _)| v > *old) {
            *best = Some((
                v,
                Release {
                    tag: tag.to_owned(),
                    prerelease,
                },
            ));
        }
    }
    Ok(entries.len())
}

fn compare(local: &str, best: Option<(Version, Release)>) -> Result<Outcome> {
    let local = version(local).context("invalid application version")?;
    Ok(match best {
        None => Outcome::NoRelease,
        Some((remote, release)) => match remote.cmp(&local) {
            Ordering::Greater => Outcome::Available(release),
            Ordering::Equal => Outcome::Current(release),
            Ordering::Less => Outcome::Ahead(release),
        },
    })
}

pub fn self_check() -> Result<()> {
    let mixed = br#"[
        {"draft":true,"tag_name":"v99.0.0"},
        {"draft":false,"published_at":null,"tag_name":"v8.0.0","prerelease":false},
        {"draft":false,"published_at":"2026-01-01","tag_name":"v0.2.9","prerelease":false},
        {"draft":false,"published_at":"2026-01-02","tag_name":"v0.2.10","prerelease":true},
        {"draft":false,"published_at":"2026-01-03","tag_name":"v3.0.0/other","prerelease":false},
        {"draft":false,"published_at":"2026-01-04","tag_name":"v0.2.2","prerelease":false}
    ]"#;
    let mut best = None;
    ensure!(scan_page(mixed, &mut best)? == 6);
    let r = Release {
        tag: "v0.2.10".into(),
        prerelease: true,
    };
    ensure!(compare("0.2.9", best.clone())? == Outcome::Available(r.clone()));
    ensure!(compare("0.2.10", best.clone())? == Outcome::Current(r.clone()));
    ensure!(compare("0.3.0", best.clone())? == Outcome::Ahead(r));
    ensure!(scan_page(b"[]", &mut best)? == 0 && best.is_some());
    ensure!(compare("0.2.9", None)? == Outcome::NoRelease);
    ensure!(scan_page(b"{}", &mut None).is_err());
    ensure!(scan_page(br#"[{"tag_name":"v9.9.9"}]"#, &mut None).is_err());
    for bad in [
        "1.2",
        "1.2.3.4",
        "1.2.3-beta",
        "1.2.03",
        "+1.2.3",
        "1.2.3 ",
        "18446744073709551616.0.0",
    ] {
        ensure!(version(bad).is_none());
    }
    Ok(())
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Networking::WinHttp::*;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    const MAX_BYTES: usize = 4 * 1024 * 1024; // All pages combined.
    const PAGE_SIZE: usize = 30;
    const MAX_PAGES: usize = 8;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    struct Handle(*mut c_void);
    impl Handle {
        fn new(raw: *mut c_void, operation: &'static str) -> Result<Self> {
            if raw.is_null() {
                return Err(std::io::Error::last_os_error()).context(operation);
            }
            Ok(Self(raw))
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            // Each non-null synchronous WinHTTP handle is owned by exactly one Handle.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    fn ok(result: i32, operation: &'static str) -> Result<()> {
        if result == 0 {
            Err(std::io::Error::last_os_error()).context(operation)
        } else {
            Ok(())
        }
    }

    pub(super) fn check() -> Result<Outcome> {
        let deadline = Instant::now() + Duration::from_secs(25);
        // No credentials, task data, local identifiers or version are included in this request.
        let ua = wide("DoRelay");
        let host = wide("api.github.com");
        let get = wide("GET");
        let hdr = wide("Accept: application/vnd.github+json\r\n");
        // Handles outlive dependent calls; pointer arguments refer to live buffers.
        unsafe {
            let session = Handle::new(
                WinHttpOpen(
                    ua.as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    null(),
                    null(),
                    0,
                ),
                "open WinHTTP",
            )?;
            ok(
                WinHttpSetTimeouts(session.0, 4000, 4000, 4000, 5000),
                "configure update timeouts",
            )?;
            let connection = Handle::new(
                WinHttpConnect(session.0, host.as_ptr(), 443, 0),
                "connect to GitHub",
            )?;
            let mut total = 0usize;
            let mut best = None;
            for page in 1..=MAX_PAGES {
                ensure!(Instant::now() < deadline, "update request timed out");
                let path = wide(&format!(
                    "/repos/Xiashano1/DoRelay/releases?per_page={PAGE_SIZE}&page={page}"
                ));
                let req = Handle::new(
                    WinHttpOpenRequest(
                        connection.0,
                        get.as_ptr(),
                        path.as_ptr(),
                        null(),
                        null(),
                        null(),
                        WINHTTP_FLAG_SECURE,
                    ),
                    "prepare HTTPS release request",
                )?;
                let disable = WINHTTP_DISABLE_COOKIES
                    | WINHTTP_DISABLE_AUTHENTICATION
                    | WINHTTP_DISABLE_REDIRECTS;
                ok(
                    WinHttpSetOption(
                        req.0,
                        WINHTTP_OPTION_DISABLE_FEATURE,
                        (&disable as *const u32).cast(),
                        size_of::<u32>() as u32,
                    ),
                    "disable credentials and redirects",
                )?;
                ok(
                    WinHttpSendRequest(
                        req.0,
                        hdr.as_ptr(),
                        (hdr.len() - 1) as u32,
                        null(),
                        0,
                        0,
                        0,
                    ),
                    "send release request",
                )?;
                ok(
                    WinHttpReceiveResponse(req.0, null_mut()),
                    "receive release response",
                )?;
                let mut status: u32 = 0;
                let mut size = size_of::<u32>() as u32;
                ok(
                    WinHttpQueryHeaders(
                        req.0,
                        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                        null(),
                        (&mut status as *mut u32).cast(),
                        &mut size,
                        null_mut(),
                    ),
                    "read release HTTP status",
                )?;
                ensure!(status == 200, "GitHub returned HTTP {status}");
                let mut body = Vec::new();
                let mut buffer = [0u8; 8192];
                loop {
                    ensure!(Instant::now() < deadline, "update request timed out");
                    let mut n = 0u32;
                    ok(
                        WinHttpReadData(
                            req.0,
                            buffer.as_mut_ptr().cast(),
                            buffer.len() as u32,
                            &mut n,
                        ),
                        "read release data",
                    )?;
                    let n = n as usize;
                    if n == 0 {
                        break;
                    }
                    ensure!(
                        n <= buffer.len() && n <= MAX_BYTES - total,
                        "release response exceeds size limit"
                    );
                    total += n;
                    body.extend_from_slice(&buffer[..n]);
                }
                if scan_page(&body, &mut best)? < PAGE_SIZE {
                    return compare(env!("CARGO_PKG_VERSION"), best);
                }
            }
        }
        Err(anyhow!("release list exceeds page limit"))
    }

    pub(super) fn open_releases() -> Result<()> {
        let verb = wide("open");
        let url = wide("https://github.com/Xiashano1/DoRelay/releases");
        let code = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                url.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        ensure!(code > 32, "cannot open release page ({code})");
        Ok(())
    }
}

/// Make a single user-initiated check. Call on a worker, not the UI thread.
pub fn check() -> Result<Outcome> {
    #[cfg(windows)]
    {
        native::check()
    }
    #[cfg(not(windows))]
    {
        Err(anyhow!("Windows update checks only"))
    }
}

/// Existing UI status codes are maintained across panel restarts.
pub fn panel_state(db: &dorelay_core::Store) -> Result<(i32, String, bool)> {
    if db.update_request_pending()? {
        return Ok((1, String::new(), false));
    }
    let (state, v, preview) = db.update_snapshot()?;
    // An installed newer build must never display a stale update as available.
    let local = version(env!("CARGO_PKG_VERSION")).context("invalid local version")?;
    if state == 3 && v.is_none_or(|remote| remote <= local) {
        return Ok((0, String::new(), false));
    }
    Ok((
        state,
        v.map(|[a, b, c]| format!("v{a}.{b}.{c}"))
            .unwrap_or_default(),
        preview,
    ))
}
const DAILY_SECONDS: i64 = 24 * 60 * 60;
fn daily_due(opt_in: bool, last: Option<i64>, now: i64) -> bool {
    opt_in && last.is_none_or(|last| now.saturating_sub(last) >= DAILY_SECONDS)
}

/// Runs on the existing host event loop. Only the network worker is threaded;
/// no polling thread, extra timer, or SQLite access from that worker.
#[cfg(windows)]
pub struct Scheduler {
    pending: Option<std::sync::mpsc::Receiver<Result<Outcome>>>,
    manual: bool,
    allow_network: bool,
}
#[cfg(windows)]
impl Scheduler {
    pub fn new(path: &std::path::Path, db: &dorelay_core::Store) -> Result<Self> {
        let synthetic = std::env::var_os("DORELAY_DB").is_some()
            && path
                .canonicalize()
                .ok()
                .zip(std::env::temp_dir().canonicalize().ok())
                .is_some_and(|(db, temp)| db.starts_with(temp));
        // A terminated host's in-flight manual status cannot remain forever.
        if db.update_snapshot()?.0 == 1 {
            db.set_update_snapshot(0, None, false)?;
        }
        Ok(Self {
            pending: None,
            manual: false,
            allow_network: !synthetic
                && std::env::var_os("DORELAY_EDGE_QA").is_none()
                && std::env::var_os("DORELAY_DEMO").is_none(),
        })
    }
    /// Returns true if a persisted UI state changed. The caller notifies any
    /// open panel using its existing event. Automatic checks respect durable
    /// last-attempt timing, including failed attempts and host restarts.
    pub fn tick(
        &mut self,
        db: &dorelay_core::Store,
        now: i64,
        notify: impl FnOnce() + Send + 'static,
    ) -> Result<bool> {
        let requested = db.take_update_request()?;
        if self.pending.is_some() {
            let mut changed = false;
            if requested && !self.manual {
                self.manual = true;
                db.set_update_snapshot(1, None, false)?;
                changed = true;
            }
            let result = match self.pending.as_ref().unwrap().try_recv() {
                Ok(r) => Some(r),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err(anyhow!("update worker stopped")))
                }
            };
            if let Some(result) = result {
                self.pending = None;
                let manual = std::mem::take(&mut self.manual);
                if manual || db.preferences()?.auto_check_updates {
                    changed |= publish(db, manual, result)?;
                }
            }
            return Ok(changed);
        }
        let due = daily_due(
            db.preferences()?.auto_check_updates,
            db.last_update_attempt()?,
            now,
        );
        if !requested && !due {
            return Ok(false);
        }
        if !self.allow_network {
            // No test fixture request makes an Internet connection.
            if requested {
                db.set_update_snapshot(0, None, false)?;
                return Ok(true);
            }
            return Ok(false);
        }
        db.record_update_attempt(now)?;
        if requested {
            db.set_update_snapshot(1, None, false)?;
        }
        self.manual = requested;
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(check());
            notify();
        });
        Ok(requested)
    }
}
#[cfg(windows)]
fn publish(db: &dorelay_core::Store, manual: bool, result: Result<Outcome>) -> Result<bool> {
    let (state, release) = match result {
        Ok(Outcome::Available(r)) => (3, Some(r)),
        Ok(Outcome::Current(r)) if manual => (2, Some(r)),
        Ok(Outcome::Ahead(r)) if manual => (5, Some(r)),
        Ok(Outcome::NoRelease) if manual => (6, None),
        Err(_) if manual => (4, None),
        // A successful background response no longer advertises an old
        // available release. Failures quietly retain the last known result.
        Ok(_) if db.update_snapshot()?.0 == 3 => (0, None),
        _ => return Ok(false),
    };
    let (v, preview) = match release {
        Some(r) => (
            r.tag
                .strip_prefix('v')
                .and_then(version)
                .filter(|components| components.iter().all(|n| *n <= i64::MAX as u64)),
            r.prerelease,
        ),
        None => (None, false),
    };
    let state = if matches!(state, 2 | 3 | 5) && v.is_none() {
        if manual {
            4
        } else {
            return Ok(false);
        }
    } else {
        state
    };
    db.set_update_snapshot(state, v, preview)?;
    Ok(true)
}

/// User-initiated browser navigation. Never opens a URL from remote JSON.
pub fn open_releases() -> Result<()> {
    #[cfg(windows)]
    {
        native::open_releases()
    }
    #[cfg(not(windows))]
    {
        Err(anyhow!("Windows release-page launch only"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn release_fixtures() {
        super::self_check().unwrap();
    }

    #[test]
    fn durable_daily_check_intervals() {
        use super::*;
        assert!(!daily_due(false, None, 100));
        assert!(daily_due(true, None, 100));
        assert!(!daily_due(true, Some(100), 100 + DAILY_SECONDS - 1));
        assert!(daily_due(true, Some(100), 100 + DAILY_SECONDS));
        assert!(!daily_due(true, Some(100), 99));
    }
    #[cfg(windows)]
    #[test]
    fn automatic_only_surfaces_newer_release() {
        use super::*;
        let db = dorelay_core::Store::memory().unwrap();
        let release = Release {
            tag: "v123.4.5".into(),
            prerelease: false,
        };
        assert!(!publish(&db, false, Ok(Outcome::NoRelease)).unwrap());
        assert!(publish(&db, false, Ok(Outcome::Available(release.clone()))).unwrap());
        assert_eq!(db.update_snapshot().unwrap(), (3, Some([123, 4, 5]), false));
        assert!(!publish(&db, false, Err(anyhow!("offline"))).unwrap());
        assert_eq!(db.update_snapshot().unwrap().0, 3);
        assert!(publish(&db, false, Ok(Outcome::Current(release))).unwrap());
        assert_eq!(db.update_snapshot().unwrap().0, 0);
        assert!(publish(&db, true, Err(anyhow!("offline"))).unwrap());
        assert_eq!(db.update_snapshot().unwrap().0, 4);
    }
}
