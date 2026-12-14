use crate::{open, picker, policy, tabs, AppHandle, Manager, Url, WebviewWindow, HOME};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::OnceLock,
};

static APP: OnceLock<AppHandle> = OnceLock::new();
extern "C" {
    fn fp_install(
        window: *mut c_void,
        source: *const c_char,
        action: extern "C" fn(*const c_char, *const c_char),
    );
    fn fp_history(web: *mut c_void, forward: i32);
    fn fp_begin_home(window: *mut c_void) -> i32;
    fn fp_row(window: *mut c_void, group: i32, title: *const c_char, key: *const c_char);
    fn fp_show_home(window: *mut c_void);
    fn fp_check_home(window: *mut c_void) -> i32;
}

pub fn history(w: &WebviewWindow, forward: bool) -> tauri::Result<()> {
    // The callback borrows the live WKWebView only on the main thread.
    w.with_webview(move |web| unsafe { fp_history(web.inner().cast(), forward.into()) })
}

pub fn install(w: &WebviewWindow) -> tauri::Result<()> {
    APP.get_or_init(|| w.app_handle().clone());
    let id = CString::new(w.label()).unwrap();
    // AppKit retains the controller and copies the label before returning.
    unsafe { fp_install(w.ns_window()?, id.as_ptr(), dispatch) }
    Ok(())
}

extern "C" fn dispatch(source: *const c_char, command: *const c_char) {
    let Some(app) = APP.get() else { return };
    if source.is_null() || command.is_null() {
        return;
    }
    // Commands and labels originate from native buttons, never from page content.
    let source = unsafe { CStr::from_ptr(source) }.to_string_lossy();
    let command = unsafe { CStr::from_ptr(command) }.to_string_lossy();
    if let Some(w) = app.get_webview_window(&source) {
        if action(&w, &command).is_err() {
            objc2_app_kit::NSBeep()
        }
    }
}

fn action(w: &WebviewWindow, cmd: &str) -> tauri::Result<()> {
    let app = w.app_handle();
    if let Some(label) = cmd.strip_prefix("switch/") {
        if let Some(target) = app.get_webview_window(label) {
            tabs::native(&target)?.makeKeyAndOrderFront(None);
        }
    } else if let Some(label) = cmd.strip_prefix("recent/") {
        let state = app.state::<policy::State>();
        let target = state
            .lock()
            .unwrap()
            .closed
            .iter()
            .find(|item| item.id == label)
            .cloned();
        if let Some(item) = target {
            open(app, item.url, Some(w.clone()), false, false)?;
            state.lock().unwrap().closed.retain(|item| item.id != label);
        }
    } else if cmd == "files" {
        if let Some(files) = app
            .webview_windows()
            .into_values()
            .find(|tab| picker::address(tab).is_some_and(|u| policy::files(&u)))
        {
            tabs::native(&files)?.makeKeyAndOrderFront(None);
        } else {
            open(
                app,
                Url::parse(HOME).unwrap(),
                Some(w.clone()),
                false,
                false,
            )?;
        }
    } else if cmd == "home" {
        home(w)?;
    } else if matches!(cmd, "back" | "forward" | "find" | "new-tab" | "paste-link") {
        tabs::action(app, cmd)?;
    }
    Ok(())
}

fn group(raw: *mut c_void, kind: i32, rows: Vec<(String, String)>) {
    if rows.is_empty() {
        return;
    }
    // fp_row copies both strings, and a null pair inserts a section heading.
    unsafe { fp_row(raw, kind, std::ptr::null(), std::ptr::null()) }
    for (name, key) in rows {
        let name = CString::new(name.replace('\0', "")).unwrap();
        let key = CString::new(key).unwrap();
        unsafe { fp_row(raw, kind, name.as_ptr(), key.as_ptr()) }
    }
}

pub fn home(w: &WebviewWindow) -> tauri::Result<()> {
    let raw = w.ns_window()?;
    if unsafe { fp_begin_home(raw) } == 0 {
        return Ok(());
    }
    let app = w.app_handle();
    let mut windows: Vec<_> = app.webview_windows().into_values().collect();
    windows.sort_by_key(|t| t.label().to_owned());
    let mut pins = Vec::new();
    let mut others = Vec::new();
    for tab in windows {
        let title = tab.title().unwrap_or_default();
        let rows = if policy::pinned(app, tab.label()) {
            &mut pins
        } else {
            &mut others
        };
        rows.push((title, format!("switch/{}", tab.label())));
    }
    group(raw, 0, pins);
    group(raw, 1, others);
    let recent = app
        .state::<policy::State>()
        .lock()
        .unwrap()
        .closed
        .iter()
        .filter(|item| item.url.as_str() != HOME)
        .map(|item| (item.title.clone(), format!("recent/{}", item.id)))
        .collect();
    group(raw, 2, recent);
    unsafe { fp_show_home(raw) }
    Ok(())
}

pub fn smoke(w: &WebviewWindow) -> tauri::Result<()> {
    assert_ne!(unsafe { fp_check_home(w.ns_window()?) }, 0);
    home(w)?;
    eprintln!("AppKit toolbar and Home panel OK");
    Ok(())
}
