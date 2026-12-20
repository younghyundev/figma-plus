use crate::strip::{self, Caption};
use crate::{picker, policy, tabs, AppHandle, Manager, Tab, HOME};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::OnceLock,
};

pub(crate) static APP: OnceLock<AppHandle> = OnceLock::new();
extern "C" {
    fn fp_crash_screen(window: *mut c_void, show: i32);
    fn fp_check_crash(window: *mut c_void) -> i32;
    fn fp_refresh_selected(web: *mut c_void, selected: i32);
    fn fp_refresh_menu();
    fn fp_refresh_check(web: *mut c_void, selected: i32, toggle: i32) -> i32;
    fn fp_link_menu() -> i32;
    fn fp_defer_wake(window: *mut c_void, key: *const c_char);
    fn fp_korean() -> i32;
    fn fp_figma_installed() -> i32;
    fn fp_forward_to_figma(url: *const c_char) -> i32;
    fn fp_install_service(open: extern "C" fn(*const c_char) -> i32);
    fn fp_install(
        window: *mut c_void,
        source: *const c_char,
        flags: extern "C" fn(*const c_char) -> i32,
        action: extern "C" fn(*const c_char, *const c_char),
    );
    fn fp_update(
        window: *mut c_void,
        id: *const c_char,
        name: *const c_char,
        alias: *const c_char,
        icon: *const c_char,
        ram: *const c_char,
        warning: u8,
        active: i32,
    );
    fn fp_remove(window: *mut c_void, id: *const c_char);
    fn fp_check_strip(window: *mut c_void, count: usize, measured: usize) -> i32;
    fn fp_cascade(window: *mut c_void, source: *mut c_void);
    fn fp_activate();
    fn fp_share(url: *const c_char, browser: i32) -> i32;
    fn fp_check_menus(window: *mut c_void) -> i32;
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

pub fn refresh_rate(view: &tauri::Webview, selected: bool) {
    // This optimization is optional. Never block switching tabs if unavailable.
    let _ = view.with_webview(move |web| unsafe {
        fp_refresh_selected(web.inner().cast(), selected.into());
    });
}

pub fn check_rate(tab: &Tab, selected: bool, toggle: bool) {
    tab.view()
        .unwrap()
        .with_webview(move |web| {
            let value =
                unsafe { fp_refresh_check(web.inner().cast(), selected.into(), toggle.into()) };
            assert_ne!(value, 0);
            eprintln!("Refresh check selected={selected} toggle={toggle} state={value}");
        })
        .unwrap();
}

pub fn history(w: &Tab, forward: bool) -> tauri::Result<()> {
    // The callback borrows the live WKWebView only on the main thread.
    w.view()?
        .with_webview(move |web| unsafe { fp_history(web.inner().cast(), forward.into()) })
}

pub fn cascade(window: &tauri::Window, source: &tauri::Window) {
    if let (Ok(raw), Ok(parent)) = (window.ns_window(), source.ns_window()) {
        // Main thread only. Neither window escapes the call.
        unsafe { fp_cascade(raw, parent) }
    }
}

pub fn activate() {
    // New windows are created on the main thread.
    unsafe { fp_activate() }
}

pub fn install(w: &tauri::Window) -> tauri::Result<()> {
    APP.get_or_init(|| w.app_handle().clone());
    let id = CString::new(w.label()).unwrap();
    // AppKit retains the controller and copies the label before returning.
    unsafe { fp_install(w.ns_window()?, id.as_ptr(), menu_flags, dispatch) }
    Ok(())
}

pub fn korean() -> bool {
    // Foundation reads the preferred languages synchronously and returns a scalar.
    unsafe { fp_korean() != 0 }
}

// AppKit lends the label while building the menu on the main thread.
extern "C" fn menu_flags(label: *const c_char) -> i32 {
    if label.is_null() {
        return 0;
    }
    let Some(app) = APP.get() else { return 0 };
    let Ok(id) = (unsafe { CStr::from_ptr(label) }).to_str() else {
        return 0;
    };
    let Some(tab) = Tab::get(app, id) else {
        return 0;
    };
    let link = tab.url().ok().and_then(|url| tabs::share_link(url, false));
    // AppKit queries NSWorkspace synchronously on the menu thread.
    let figma = link.as_ref().and_then(crate::session::document).is_some()
        && unsafe { fp_figma_installed() != 0 };
    i32::from(link.is_some()) | (i32::from(tab.view().is_ok()) << 1) | (i32::from(figma) << 2)
}

pub(crate) fn share(tab: Option<&Tab>, browser: bool) {
    let url = match tab {
        Some(tab) => tab.url().ok(),
        None => crate::Url::parse(HOME).ok(),
    };
    if let Some(url) = url.and_then(|url| tabs::share_link(url, browser)) {
        let text = CString::new(url.as_str()).unwrap();
        // AppKit copies the URL synchronously on this explicit menu action.
        if unsafe { fp_share(text.as_ptr(), browser.into()) } == 0 {
            objc2_app_kit::NSBeep();
        }
    }
}

fn show_dock_window(app: &AppHandle, host: &tauri::Window) -> tauri::Result<()> {
    app.show()?;
    host.show()?;
    activate();
    Ok(())
}

fn dock_recent(
    items: &[policy::Closed],
    id: &str,
    open: impl FnOnce(&policy::Closed) -> tauri::Result<()>,
) -> tauri::Result<()> {
    if let Some(item) = items.iter().find(|item| item.id == id) {
        open(item)?;
    }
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
    if command == "new-window" {
        if tabs::action(app, &command).is_err() {
            objc2_app_kit::NSBeep();
        }
        return;
    }
    if source.is_empty() {
        let result = if let Some(id) = command.strip_prefix("switch/") {
            let Some(tab) = Tab::get(app, id) else { return };
            show_dock_window(app, &tab.window()).and_then(|_| strip::select(&tab))
        } else if let Some(id) = command.strip_prefix("recent/") {
            dock_recent(&recent(app), id, |item| {
                // A live document takes precedence over its former group on reopen.
                let existing = item.rest.is_none() && picker::existing(app, &item.url).is_some();
                let label = strip::focused(app);
                let host = app.get_window(&label).ok_or(tauri::Error::WindowNotFound)?;
                show_dock_window(app, &host)?;
                reopen_item(app, item, &label)?;
                strip::dock::focus_reopened(app, item, existing)
            })
        } else {
            return;
        };
        if result.is_err() {
            objc2_app_kit::NSBeep();
        }
        return;
    }
    if let Some(w) = strip::menu_source(app, &source) {
        if action(&w, &command).is_err() {
            objc2_app_kit::NSBeep()
        }
    }
}

pub fn defer_wake(tab: &Tab) {
    if let Ok(raw) = tab.window().ns_window() {
        let key = CString::new(tab.label()).unwrap();
        // On the main thread AppKit copies the key and keeps only a weak controller.
        unsafe { fp_defer_wake(raw, key.as_ptr()) }
    }
}

pub fn smoke_command(host: &tauri::Window, cmd: &str) {
    let source = CString::new(host.label()).unwrap();
    let command = CString::new(cmd).unwrap();
    dispatch(source.as_ptr(), command.as_ptr());
}

fn should_wake(expected: &str, selected: &str, sleeping: bool) -> bool {
    expected == selected && sleeping
}

fn reopen_recent(app: &AppHandle, label: &str) -> tauri::Result<()> {
    let state = app.state::<policy::State>();
    let target = state
        .lock()
        .unwrap()
        .closed
        .iter()
        .find(|item| item.id == label)
        .cloned();
    if let Some(item) = target {
        reopen_item(app, &item, &strip::focused(app))?;
    }
    Ok(())
}

fn reopen_item(app: &AppHandle, item: &policy::Closed, host: &str) -> tauri::Result<()> {
    strip::groups::reopen(app, item, host)?;
    app.state::<policy::State>()
        .lock()
        .unwrap()
        .closed
        .retain(|entry| entry.id != item.id);
    Ok(())
}

fn action(w: &Tab, cmd: &str) -> tauri::Result<()> {
    let app = w.app_handle();
    let host = w.window();
    let menu_tab =
        |label: &str| Tab::get(app, label).filter(|tab| strip::in_menu_window(host.label(), tab));
    if let Some(name) = cmd.strip_prefix("worksets/open/") {
        return crate::worksets::load(app, name);
    }
    if let Some(command) = cmd.strip_prefix("alias/") {
        if let Some((id, input)) = command.split_once('/') {
            if let Some(tab) = menu_tab(id) {
                strip::alias::apply(&tab, input);
            }
        }
        return Ok(());
    }
    if let Some(group) = cmd.strip_prefix("group/") {
        return strip::groups::command(w, group);
    }
    if matches!(cmd, "copy-home" | "close-all" | "reload-home") {
        let home = Tab::get(app, &format!("home-{}", host.label()));
        if home
            .as_ref()
            .is_some_and(|tab| !strip::in_menu_window(host.label(), tab))
        {
            return Ok(());
        }
        match cmd {
            "copy-home" => share(home.as_ref(), false),
            "close-all" => strip::close_others(&crate::show_home(&host, w.private())?)?,
            "reload-home" if home.is_none() => {
                crate::show_home(&host, w.private())?;
            }
            _ => (),
        }
    } else if let Some((op, label)) = cmd.split_once('/').filter(|(op, _)| {
        matches!(
            *op,
            "copy" | "titled" | "browser" | "figma" | "reload" | "others"
        )
    }) {
        if let Some(target) = menu_tab(label) {
            match op {
                "titled" => crate::titled_link::copy(&target),
                "figma" => {
                    if let Some(url) = tabs::figma_link(target.url()?) {
                        if !forward_to_figma(&url) {
                            objc2_app_kit::NSBeep();
                        }
                    }
                }
                "others" => strip::close_others(&target)?,
                "reload" => crate::unsaved::navigate(&target, None),
                _ => share(Some(&target), op == "browser"),
            }
        }
    } else if let Some(expected) = cmd.strip_prefix("wake-selected/") {
        // dispatch resolved the current selection in the original key window.
        if should_wake(expected, w.label(), w.sleeping()) {
            strip::select(w)?;
        }
    } else if cmd == "reload-crashed" && w.selected() && w.crashed() {
        w.wake(false)?;
        strip::select(w)?;
    } else if cmd == "close-crashed" && w.selected() && w.crashed() {
        strip::close(w)?;
    } else if let Some((id, pos)) = cmd.strip_prefix("move/").and_then(|s| s.split_once('/')) {
        if let Ok(index) = pos.parse::<usize>() {
            strip::reorder(w, id, index);
        }
    } else if let Some(label) = cmd.strip_prefix("detach/") {
        if let Some(target) = menu_tab(label) {
            strip::transfer(&target, None)?;
        }
    } else if let Some((label, dest)) = cmd.strip_prefix("join/").and_then(|s| s.split_once('/')) {
        if let Some(target) = menu_tab(label) {
            strip::transfer(&target, Some(dest))?;
        }
    } else if let Some(label) = cmd.strip_prefix("close/") {
        if let Some(target) = menu_tab(label) {
            strip::close(&target)?;
        }
    } else if let Some(label) = cmd.strip_prefix("sleep/") {
        if let Some(target) = menu_tab(label) {
            policy::sleep_document(&target);
        }
    } else if let Some(label) = cmd.strip_prefix("pin/") {
        if let Some(target) = menu_tab(label) {
            policy::pin(&target, !policy::pinned(app, label));
        }
    } else if let Some(label) = cmd.strip_prefix("switch/") {
        if let Some(target) = Tab::get(app, label) {
            strip::select(&target)?;
        }
    } else if let Some(label) = cmd.strip_prefix("recent/") {
        reopen_recent(app, label)?;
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
    crate::show_home(&w.window(), w.private()).map(|_| ())
}

pub(crate) fn recent(app: &AppHandle) -> Vec<policy::Closed> {
    app.state::<policy::State>()
        .lock()
        .unwrap()
        .closed
        .iter()
        .filter(|item| item.rest.is_some() || item.url.as_str() != HOME)
        .cloned()
        .collect()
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
    let recent = recent(app)
        .into_iter()
        .map(|item| (item.title, format!("recent/{}", item.id)))
        .collect();
    group(raw, 2, recent);
    group(raw, 3, crate::worksets::rows(app));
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
    let (title, alias) = strip::alias::captions(w);
    let alias = alias.map(|name| CString::new(name).unwrap());
    let title = CString::new(title.replace('\0', "")).unwrap();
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
            alias.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            icon.as_ptr(),
            ram.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            crate::ram_warning::highlight(w),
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
    unsafe {
        let links = fp_link_menu() != 0;
        fp_refresh_menu();
        links
    }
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
    pub host: String,
    fixture: Option<String>,
    before: Option<(Vec<String>, String, crate::Url)>,
}

impl CrashSmoke {
    pub fn step(&mut self, app: &AppHandle, step: usize) -> tauri::Result<()> {
        let tab = strip::active_in(app, if step >= 12 { &self.host } else { "workspace" }).unwrap();
        assert!(tab.private());
        match step {
            7 => {
                let view = tab.view()?;
                self.fixture = Some(view.label().to_owned());
                view.eval(crate::export::Smoke::downloads())?;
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
            11 => {
                let home = strip::new_window(app, true)?;
                let host = home.window();
                self.host = host.label().to_owned();
                assert!(home.private() && home.selected() && strip::is_home(home.label()));
                assert!(host.is_visible()? && host.label() != tab.window().label());
                let add = || {
                    crate::build_tab(&host, crate::Url::parse(HOME).unwrap(), false, true, false)
                };
                let pin = add()?;
                policy::pin(&pin, true);
                add()?;
                add()?;
            }
            12 => {
                let ids = strip::order(app, &self.host);
                let keep = Tab::get(app, &ids[1]).unwrap();
                assert_eq!(tab.label(), ids[2]);
                action(&tab, &format!("others/{}", keep.label()))?;
                assert!(keep.selected());
            }
            13 => {
                let remaining = strip::order(app, &self.host);
                assert_eq!(remaining.len(), 2);
                assert!(policy::pinned(app, &remaining[0]));
                assert_eq!(remaining[1], tab.label());
                assert!(Tab::get(app, &format!("home-{}", self.host)).is_some());
                assert_ne!(unsafe { fp_check_menus(tab.window().ns_window()?) }, 0);
                action(&tab, "close-all")?;
            }
            14 => {
                assert!(tab.private() && strip::is_home(tab.label()) && tab.selected());
                let remaining = strip::order(app, &self.host);
                assert_eq!(remaining.len(), 1);
                assert!(policy::pinned(app, &remaining[0]));
                eprintln!("Private window, tab menus and bulk close OK");
            }
            _ => (),
        }
        Ok(())
    }
}

#[test]
fn delayed_wake_requires_the_same_sleeping_selection() {
    assert!(should_wake("a", "a", true));
    assert!(!should_wake("a", "b", true));
    assert!(!should_wake("a", "a", false));
}

#[test]
fn dock_ignores_expired_recent_command() {
    let items = [policy::Closed {
        id: "live".into(),
        title: "Design".into(),
        url: crate::Url::parse(HOME).unwrap(),
        group: None,
        color: None,
        rest: None,
    }];
    dock_recent(&items, "expired", |_| panic!("unexpected activation")).unwrap();
    let mut opened = false;
    dock_recent(&items, "live", |_| {
        opened = true;
        Ok(())
    })
    .unwrap();
    assert!(opened);
}
