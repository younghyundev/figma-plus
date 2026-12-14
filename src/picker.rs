use crate::{policy, session, tabs, AppHandle, Manager, Url, WebviewWindow};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::OnceLock,
};

static APP: OnceLock<AppHandle> = OnceLock::new();
extern "C" {
    fn fp_find(titles: *const *const c_char, count: usize, test: i32) -> isize;
    fn fp_status(text: *const c_char);
    fn fp_background(window: *mut c_void, switch_away: i32) -> i32;
    fn fp_decorate(
        window: *mut c_void,
        label: *const c_char,
        symbol: *const c_char,
        action: extern "C" fn(*const c_char),
    );
}

// The native menu keeps a copy of the Tauri label. Resolve the window again
// when clicked, since a tab may have closed while the menu was open.
extern "C" fn sleep_action(label: *const c_char) {
    let Some(app) = APP.get() else { return };
    if label.is_null() {
        return;
    }
    let Ok(label) = unsafe { CStr::from_ptr(label) }.to_str() else {
        return;
    };
    if let Some(w) = app.get_webview_window(label) {
        policy::sleep_document(&w)
    }
}

pub fn background(w: &WebviewWindow, switch: bool) -> bool {
    w.ns_window()
        .is_ok_and(|raw| unsafe { fp_background(raw, switch.into()) != 0 })
}

pub fn address(w: &WebviewWindow) -> Option<Url> {
    let saved = w
        .app_handle()
        .state::<tabs::Pending>()
        .lock()
        .unwrap()
        .get(w.label())
        .cloned();
    saved.or_else(|| w.url().ok())
}

fn symbol(w: &WebviewWindow) -> &'static str {
    if policy::scheduled(w) {
        return "◷";
    }
    let Some(url) = address(w) else { return "" };
    match url.path_segments().and_then(|mut x| x.next()) {
        Some("design" | "file") => "◆",
        Some("board") => "✳",
        Some("slides") => "▤",
        Some("proto") => "▶",
        _ => "",
    }
}

pub fn decorate(w: &WebviewWindow) {
    let Ok(raw) = w.ns_window() else { return };
    APP.get_or_init(|| w.app_handle().clone());
    let id = CString::new(w.label()).unwrap();
    let icon = CString::new(symbol(w)).unwrap();
    // Called on the AppKit thread; native code copies strings synchronously.
    unsafe { fp_decorate(raw, id.as_ptr(), icon.as_ptr(), sleep_action) }
}

pub fn status(text: Option<&str>) {
    let text = text.map(|s| CString::new(s).unwrap());
    unsafe { fp_status(text.as_ref().map_or(std::ptr::null(), |s| s.as_ptr())) }
}

fn pick(names: &[String], test: bool) -> Option<usize> {
    let strings: Vec<_> = names
        .iter()
        .map(|n| CString::new(n.replace('\0', "")).unwrap())
        .collect();
    let pointers: Vec<_> = strings.iter().map(|s| s.as_ptr()).collect();
    let index = unsafe { fp_find(pointers.as_ptr(), pointers.len(), test.into()) } as usize;
    (index < names.len()).then_some(index)
}

pub fn find(app: &AppHandle) -> tauri::Result<()> {
    let mut windows: Vec<_> = app.webview_windows().into_values().collect();
    windows.sort_by_key(|w| (!policy::pinned(app, w.label()), w.label().to_owned()));
    let names: Vec<_> = windows
        .iter()
        .map(|w| format!("{}  {}", symbol(w), w.title().unwrap_or_default()))
        .collect();
    if let Some(i) = pick(&names, false) {
        if let Some(w) = app.get_webview_window(windows[i].label()) {
            tabs::native(&w)?.makeKeyAndOrderFront(None);
        }
    }
    Ok(())
}

pub fn existing(app: &AppHandle, url: &Url) -> Option<WebviewWindow> {
    let key = session::identity(url)?;
    app.webview_windows()
        .into_values()
        .find(|w| address(w).and_then(|u| session::identity(&u)).as_ref() == Some(&key))
}

pub fn smoke() {
    assert_eq!(
        pick(&["Files".into(), "한글 문서".into(), "Design".into()], true),
        Some(1)
    );
    status(Some("128 MiB"));
    status(None);
    eprintln!("Native Korean tab search OK");
}
