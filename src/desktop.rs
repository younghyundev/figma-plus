use crate::strip::{self, Caption};
use crate::{open, picker, policy, tabs, AppHandle, Manager, Tab, HOME};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::OnceLock,
};

static APP: OnceLock<AppHandle> = OnceLock::new();
extern "C" {
    fn fp_crash_screen(window: *mut c_void, show: i32);
    fn fp_check_crash(window: *mut c_void) -> i32;
    fn fp_link_menu() -> i32;
    fn fp_forward_to_figma(url: *const c_char) -> i32;
    fn fp_install_service(open: extern "C" fn(*const c_char) -> i32);
    fn fp_install(
        window: *mut c_void,
        source: *const c_char,
        action: extern "C" fn(*const c_char, *const c_char),
    );
    fn fp_update(
        window: *mut c_void,
        id: *const c_char,
        name: *const c_char,
        icon: *const c_char,
        ram: *const c_char,
        active: i32,
    );
    fn fp_remove(window: *mut c_void, id: *const c_char);
    fn fp_check_strip(window: *mut c_void, count: usize, measured: usize) -> i32;
    fn fp_history(web: *mut c_void, forward: i32);
    fn fp_begin_home(window: *mut c_void) -> i32;
    fn fp_row(window: *mut c_void, group: i32, title: *const c_char, key: *const c_char);
    fn fp_show_home(window: *mut c_void);
    fn fp_check_home(window: *mut c_void) -> i32;
}

pub fn crash_screen(w: &Tab) -> tauri::Result<()> {
    // AppKit borrows the live NSWindow for this main-thread call only.
    unsafe { fp_crash_screen(w.window().ns_window()?, w.crashed().into()) }
    Ok(())
}

pub fn history(w: &Tab, forward: bool) -> tauri::Result<()> {
    // The callback borrows the live WKWebView only on the main thread.
    w.view()?
        .with_webview(move |web| unsafe { fp_history(web.inner().cast(), forward.into()) })
}

pub fn install(w: &tauri::Window) -> tauri::Result<()> {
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
    if let Some(w) = Tab::get(app, &source).or_else(|| strip::active(app)) {
        if action(&w, &command).is_err() {
            objc2_app_kit::NSBeep()
        }
    }
}

fn action(w: &Tab, cmd: &str) -> tauri::Result<()> {
    let app = w.app_handle();
    if cmd == "reload-crashed" && w.selected() && w.crashed() {
        w.wake(false)?;
        strip::select(w)?;
    } else if cmd == "close-crashed" && w.selected() && w.crashed() {
        strip::close(w)?;
    } else if let Some((id, pos)) = cmd.strip_prefix("move/").and_then(|s| s.split_once('/')) {
        if let Ok(index) = pos.parse::<usize>() {
            strip::reorder(w, id, index);
        }
    } else if let Some(label) = cmd.strip_prefix("detach/") {
        if let Some(target) = Tab::get(app, label) {
            strip::transfer(&target, None)?;
        }
    } else if let Some((label, dest)) = cmd.strip_prefix("join/").and_then(|s| s.split_once('/')) {
        if let Some(target) = Tab::get(app, label) {
            strip::transfer(&target, Some(dest))?;
        }
    } else if let Some(label) = cmd.strip_prefix("close/") {
        if let Some(target) = Tab::get(app, label) {
            strip::close(&target)?;
        }
    } else if let Some(label) = cmd.strip_prefix("sleep/") {
        if let Some(target) = Tab::get(app, label) {
            policy::sleep_document(&target);
        }
    } else if let Some(label) = cmd.strip_prefix("pin/") {
        if let Some(target) = Tab::get(app, label) {
            policy::pin(&target, !policy::pinned(app, label));
        }
    } else if let Some(label) = cmd.strip_prefix("switch/") {
        if let Some(target) = Tab::get(app, label) {
            strip::select(&target)?;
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
            open(app, item.url, false, false)?;
            state.lock().unwrap().closed.retain(|item| item.id != label);
        }
    } else if matches!(cmd, "files" | "home") {
        home(w)?;
    } else if cmd == "new-tab" {
        tabs::new_file(w)?;
    } else if cmd == "overview" {
        overview(w)?;
    } else if matches!(
        cmd,
        "memory" | "reopen" | "close-tab" | "back" | "forward" | "find" | "paste-link"
    ) {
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

pub fn home(w: &Tab) -> tauri::Result<()> {
    crate::show_home(&w.window(), false).map(|_| ())
}

pub fn overview(w: &Tab) -> tauri::Result<()> {
    let raw = w.window().ns_window()?;
    if unsafe { fp_begin_home(raw) } == 0 {
        return Ok(());
    }
    let app = w.app_handle();
    let mut windows: Vec<_> = Tab::all(app);
    windows.sort_by_key(|t| t.label().to_owned());
    let mut pins = Vec::new();
    let mut others = Vec::new();
    for tab in windows
        .into_iter()
        .filter(|tab| !strip::is_home(tab.label()))
    {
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

pub fn smoke(w: &Tab) -> tauri::Result<()> {
    assert_ne!(unsafe { fp_check_home(w.window().ns_window()?) }, 0);
    overview(w)?;
    eprintln!("AppKit toolbar and Home panel OK");
    Ok(())
}

pub fn update(w: &Tab, ram: Option<&str>) {
    let Ok(raw) = w.window().ns_window() else {
        return;
    };
    let id = CString::new(w.label()).unwrap();
    let title = CString::new(w.title().unwrap_or_default().replace('\0', "")).unwrap();
    let icon = CString::new(picker::symbol(w)).unwrap();
    let ram = if w.crashed() {
        Some("⚠")
    } else if w.sleeping() {
        Some("◌")
    } else {
        ram
    };
    let ram = ram.map(|s| CString::new(s).unwrap());
    unsafe {
        fp_update(
            raw,
            id.as_ptr(),
            title.as_ptr(),
            icon.as_ptr(),
            ram.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            w.selected().into(),
        )
    }
}
pub fn remove(window: &tauri::Window, label: &str) {
    let id = CString::new(label).unwrap();
    if let Ok(raw) = window.ns_window() {
        unsafe { fp_remove(raw, id.as_ptr()) }
    }
}
pub fn check_strip(app: &AppHandle, measured: usize) {
    let raw = app.get_window("workspace").unwrap().ns_window().unwrap();
    assert_ne!(
        unsafe { fp_check_strip(raw, Tab::all(app).len(), measured) },
        0
    );
}

pub fn install_service() {
    extern "C" fn receive(text: *const c_char) -> i32 {
        let Some(app) = APP.get() else { return 0 };
        if text.is_null() {
            return 0;
        }
        // The Services provider lends the string for this synchronous call only.
        let Ok(input) = (unsafe { CStr::from_ptr(text) }).to_str() else {
            return 0;
        };
        crate::links::receive(app, input).into()
    }
    unsafe { fp_install_service(receive) }
}

pub fn install_link_menu() -> bool {
    // On the main thread after Tauri has created the application menu.
    unsafe { fp_link_menu() != 0 }
}

pub fn forward_to_figma(url: &crate::Url) -> bool {
    let Ok(text) = CString::new(url.as_str()) else {
        return false;
    };
    // AppKit copies the URL before scheduling its asynchronous open.
    unsafe { fp_forward_to_figma(text.as_ptr()) != 0 }
}

#[derive(Default)]
pub struct CrashSmoke {
    fixture: Option<String>,
    before: Option<(Vec<String>, String, crate::Url)>,
}

impl CrashSmoke {
    pub fn step(&mut self, app: &AppHandle, step: usize) -> tauri::Result<()> {
        let tab = strip::active(app).unwrap();
        assert!(tab.private());
        match step {
            7 => {
                let view = tab.view()?;
                self.fixture = Some(view.label().to_owned());
                view.eval(
                    r#"(() => {
                function download(suffix) {
                    const a = document.createElement('a');
                    a.href = URL.createObjectURL(new Blob(['figma-plus' + suffix], {type:'text/plain'}));
                    a.download = 'fixture' + suffix + '.txt';
                    document.body.append(a);
                    a.click();
                    a.remove();
                }
                download('');
                setTimeout(() => download('-2'), 400);
            })()"#,
                )?;
            }
            8 => {
                app.state::<crate::export::Smoke>().check();
                let view = tab.view()?;
                assert_eq!(self.fixture.as_deref(), Some(view.label()));
                let url = tab.url()?;
                assert_eq!(url.path(), "/design/Fixture/New");
                let order = strip::all_tabs(app);
                let Some(pid) = crate::memory::renderer(&tab) else {
                    eprintln!("Skipping crash check: could not get renderer PID");
                    return Ok(());
                };
                // Signal only the private fixture's live renderer, never a process group.
                assert!(pid > 1 && pid as u32 != std::process::id());
                if unsafe { libc::kill(pid, libc::SIGKILL) } != 0 {
                    return Err(std::io::Error::last_os_error().into());
                }
                self.before = Some((order, view.label().into(), url));
            }
            9 | 10 => {
                let Some((order, old, url)) = &self.before else {
                    return Ok(());
                };
                assert_eq!(&strip::all_tabs(app), order);
                let raw = tab.window().ns_window()?;
                if step == 9 {
                    assert!(tab.crashed() && tab.view().is_err());
                    assert_eq!(&tab.url()?, url);
                    assert_ne!(unsafe { fp_check_crash(raw) }, 0);
                    strip::cycle_from(&tab, 1)?;
                    strip::select(&tab)?;
                    assert!(tab.crashed() && tab.view().is_err());
                    action(&tab, "reload-crashed")?;
                } else {
                    assert!(!tab.crashed());
                    assert_ne!(tab.view()?.label(), old);
                    assert!(tab.url().is_ok_and(|url| crate::allowed(&url)));
                    assert_eq!(unsafe { fp_check_crash(raw) }, 0);
                    eprintln!("Crash screen, explicit reload and tab order OK");
                }
            }
            _ => (),
        }
        Ok(())
    }
}
