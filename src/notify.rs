use crate::{
    allowed, build_tab, node_link, picker, preload, session, strip, AppHandle, Manager, Tab, Url,
};
use std::{
    collections::VecDeque,
    ffi::{c_char, CStr},
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

static APP: OnceLock<AppHandle> = OnceLock::new();
static RECENT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

fn preference() -> Option<PathBuf> {
    Some(
        APP.get()?
            .path()
            .app_local_data_dir()
            .ok()?
            .join("figma-notifications"),
    )
}

#[no_mangle]
extern "C" fn fp_notify_enabled() -> bool {
    preference().is_some_and(|p| p.is_file())
}

#[no_mangle]
extern "C" fn fp_notify_save(enabled: bool) {
    if let Some(path) = preference() {
        if enabled {
            let _ = session::save(&path, "on");
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[no_mangle]
extern "C" fn fp_notify_script() -> *const c_char {
    concat!(include_str!("notify.js"), "\0").as_ptr().cast()
}

pub fn ram(id: &str, name: &str, bytes: u64) {
    if APP.get().is_none() {
        return;
    }
    extern "C" {
        fn fp_ram_notify(id: *const c_char, name: *const c_char, gib: f64);
    }
    let id = std::ffi::CString::new(id).unwrap();
    let name = std::ffi::CString::new(name.replace('\0', "")).unwrap();
    // The bridge copies both strings before requesting permission.
    unsafe {
        fp_ram_notify(
            id.as_ptr(),
            name.as_ptr(),
            bytes as f64 / (1u64 << 30) as f64,
        )
    }
}

#[no_mangle]
unsafe extern "C" fn fp_ram_open(raw: *const c_char) {
    let Some(app) = APP.get() else { return };
    let id = CStr::from_ptr(raw).to_string_lossy();
    if let Some(tab) = Tab::get(app, &id) {
        let _ = app.show();
        crate::desktop::activate();
        let _ = strip::select(&tab);
        let _ = tab.window().set_focus();
    }
}

#[test]
fn notification_kinds() {
    extern "C" {
        fn fp_check_notification_kinds() -> bool;
    }
    assert!(unsafe { fp_check_notification_kinds() });
}

fn regular(app: &AppHandle) -> Option<Tab> {
    Tab::all(app)
        .into_iter()
        .find(|t| !t.private() && !preload::hidden(t))
}

#[no_mangle]
extern "C" fn fp_notify_regular() -> bool {
    APP.get().and_then(regular).is_some()
}

// The native bridge passes validated, NUL-free NSString.UTF8String values.
fn link(input: &str) -> Option<Url> {
    Url::parse(input).ok().filter(allowed)
}

fn open_notification(app: &AppHandle, url: Url) -> tauri::Result<Tab> {
    if let Some(tab) = picker::existing_where(app, &url, picker::Search::Regular) {
        node_link::select(&tab, &url)?;
        return Ok(tab);
    }
    let host = match strip::active_in(app, &strip::focused(app))
        .filter(|t| !t.private() && !preload::hidden(t))
        .or_else(|| regular(app))
    {
        Some(tab) => tab,
        None => strip::new_window(app, false)?,
    };
    build_tab(&host.window(), url, false, false, false)
}

#[no_mangle]
unsafe extern "C" fn fp_notify_link(raw: *const c_char, follow: bool) -> bool {
    let Some(url) = link(&CStr::from_ptr(raw).to_string_lossy()) else {
        return false;
    };
    if follow {
        if let Some(app) = APP.get() {
            if let Ok(tab) = open_notification(app, url) {
                let _ = app.show();
                let _ = tab.window().set_focus();
            }
        }
    }
    true
}

fn file_key(key: &str, url: &str) -> String {
    if !key.is_empty() {
        return key.to_owned();
    }
    link(url)
        .and_then(|url| session::document(&url))
        .and_then(|doc| doc.rsplit_once('/').map(|(_, key)| key.to_owned()))
        .unwrap_or_default()
}

fn display(
    recent: &mut VecDeque<String>,
    id: &str,
    official: bool,
    active: Option<&str>,
    key: &str,
) -> bool {
    if recent.iter().any(|seen| seen == id) {
        return false;
    }
    if recent.len() >= 512 {
        recent.pop_front();
    }
    recent.push_back(id.to_owned());
    !official && active != Some(key)
}

fn viewing_window(active: bool, key: usize, visible: bool, minimized: bool, window: usize) -> bool {
    active && key != 0 && key == window && visible && !minimized
}

#[no_mangle]
unsafe extern "C" fn fp_notify_display(
    id: *const c_char,
    key: *const c_char,
    url: *const c_char,
    active: bool,
    key_window: usize,
    visible: bool,
    minimized: bool,
    official: bool,
) -> bool {
    let Some(app) = APP.get() else { return false };
    let document = app
        .windows()
        .into_values()
        .find(|window| {
            window.ns_window().is_ok_and(|ptr| {
                viewing_window(active, key_window, visible, minimized, ptr as usize)
            })
        })
        .and_then(|window| {
            strip::active_in(app, window.label())
                .filter(|tab| tab.window().label() == window.label())
        })
        .and_then(|tab| picker::address(&tab))
        .and_then(|url| session::document(&url));
    display(
        &mut RECENT.lock().unwrap(),
        &CStr::from_ptr(id).to_string_lossy(),
        official,
        document.as_deref().and_then(|d| d.rsplit('/').next()),
        &file_key(
            &CStr::from_ptr(key).to_string_lossy(),
            &CStr::from_ptr(url).to_string_lossy(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notification_links() {
        assert_eq!(
            link("https://www.figma.com/design/A?node-id=1-2")
                .unwrap()
                .query(),
            Some("node-id=1-2")
        );
        for bad in [
            "http://figma.com",
            "https://figma.com.evil",
            "https://x@figma.com",
            "https://figma.com:80",
            "javascript:alert(1)",
        ] {
            assert!(link(bad).is_none());
        }
    }
    #[test]
    fn notification_file_key() {
        assert_eq!(file_key("B", "https://figma.com/design/A"), "B");
        assert_eq!(
            file_key("", "https://figma.com/file/A/title?node-id=1-2"),
            "A"
        );
        assert_eq!(file_key("", "https://figma.com/design/bad.key"), "");
        let key = file_key("", "https://www.figma.com/files/team/123");
        assert_eq!(key, "");
        assert!(display(
            &mut VecDeque::new(),
            "a",
            false,
            Some("team"),
            &key
        ));
    }
    #[test]
    fn notification_window_state() {
        for (state, active, key, visible, minimized, show) in [
            ("minimized", true, 1, true, true, true),
            ("hidden", true, 1, false, false, true),
            ("other window", true, 2, true, false, true),
            ("no key window", true, 0, true, false, true),
            ("inactive", false, 1, true, false, true),
            ("viewing", true, 1, true, false, false),
        ] {
            let file = viewing_window(active, key, visible, minimized, 1).then_some("A");
            let mut ids = VecDeque::new();
            assert_eq!(display(&mut ids, "id", false, file, "A"), show, "{state}");
            assert!(!display(&mut ids, "id", false, None, "A"), "{state}");
        }
    }

    #[test]
    fn suppression_and_replay() {
        let mut ids = VecDeque::new();
        assert!(!display(&mut ids, "a", true, None, "A"));
        assert!(!display(&mut ids, "b", false, Some("A"), "A"));
        assert!(!display(&mut ids, "b", false, None, "A"));
        assert!(display(&mut ids, "c", false, Some("B"), "A"));
        assert!(!display(&mut ids, "c", false, None, "A"));
        for n in 0..512 {
            display(&mut ids, &n.to_string(), false, None, "");
        }
        assert_eq!(ids.len(), 512);
        assert!(display(&mut ids, "c", false, None, "A"));
    }
}
