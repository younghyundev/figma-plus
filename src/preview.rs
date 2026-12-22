use crate::{desktop, strip, AppHandle, Manager, Tab};
use std::ffi::{c_char, c_void, CStr, CString};
use tauri::{
    menu::{CheckMenuItem, MenuItemKind},
    Wry,
};

extern "C" {
    fn fp_capture_preview(
        key: *const c_char,
        label: *const c_char,
        web: *mut c_void,
        periodic: bool,
    );
    fn fp_forget_preview(key: *const c_char);
    fn fp_saved_tab_previews() -> bool;
    fn fp_tab_previews() -> bool;
    fn fp_set_tab_previews(enabled: bool, persist: bool);
    fn fp_preview_count() -> usize;
    fn fp_preview_seed(key: *const c_char);
}

pub const MENU_ID: &str = "tab-previews";
struct Item(CheckMenuItem<Wry>);

// On until restore() reads the saved choice, as in smoke and probe runs.
pub fn menu(app: &AppHandle) -> tauri::Result<CheckMenuItem<Wry>> {
    let title = if desktop::korean() {
        "탭 미리보기"
    } else {
        "Tab Previews"
    };
    let item = CheckMenuItem::with_id(app, MENU_ID, title, true, true, None::<&str>)?;
    app.manage(Item(item.clone()));
    Ok(item)
}

fn apply(app: &AppHandle, enabled: bool, persist: bool) -> tauri::Result<()> {
    unsafe { fp_set_tab_previews(enabled, persist) };
    app.state::<Item>().0.set_checked(enabled)
}

pub fn restore(app: &AppHandle) -> tauri::Result<()> {
    apply(app, unsafe { fp_saved_tab_previews() }, false)
}

// Smoke and probe runs keep the user's choice untouched.
pub fn toggle(app: &AppHandle) -> tauri::Result<()> {
    let persist = app.state::<strip::State>().lock().unwrap().persist;
    apply(app, !enabled(), persist)
}

fn enabled() -> bool {
    unsafe { fp_tab_previews() }
}

pub fn capture(id: &str, view: &tauri::Webview) {
    request(id, view, false);
}

pub fn periodic(app: &AppHandle) {
    if !enabled() {
        return;
    }
    for host in app.windows().keys() {
        if let Some(tab) = strip::active_in(app, host) {
            // Only live tabs have a view. Never wake a tab for a preview.
            if let Ok(view) = tab.view() {
                request(tab.label(), &view, true);
            }
        }
    }
}

// Each new renderer gets a unique label, even when the tab survives sleep.
#[no_mangle]
unsafe extern "C" fn fp_preview_current(key: *const c_char, label: *const c_char) -> bool {
    let Ok(id) = CStr::from_ptr(key).to_str() else {
        return false;
    };
    desktop::APP
        .get()
        .and_then(|app| Tab::get(app, id))
        .and_then(|tab| tab.view().ok())
        .is_some_and(|view| view.label().as_bytes() == CStr::from_ptr(label).to_bytes())
}

fn request(id: &str, view: &tauri::Webview, periodic: bool) {
    if strip::is_home(id) || !enabled() {
        return;
    }
    let key = CString::new(id).unwrap();
    let label = CString::new(view.label()).unwrap();
    let _ = view.with_webview(move |web| unsafe {
        fp_capture_preview(key.as_ptr(), label.as_ptr(), web.inner().cast(), periodic);
    });
}

pub fn forget(id: &str) {
    let key = CString::new(id).unwrap();
    unsafe { fp_forget_preview(key.as_ptr()) }
}

// The Tabs menu as main (f24e59a) builds it, then the new item at the end.
// Submenus show their title; muda generates their IDs.
fn expected_tabs_menu(ko: bool) -> Vec<String> {
    let local = |en: &str, ko_text: &str| format!("submenu:{}", if ko { ko_text } else { en });
    let mut order: Vec<String> = [
        "home",
        "back",
        "forward",
        "find",
        "sleep-doc",
        "reopen",
        "pin",
        "memory",
        "new-window",
        "new-tab",
        "copy",
        "titled",
        "paste-link",
        "next-tab",
        "prev-tab",
        "status",
        "budget",
    ]
    .map(String::from)
    .to_vec();
    order.push(local("RAM Warning", "RAM 경고"));
    order.extend(["review", "sleep"].map(String::from));
    order.extend((1..=9).map(|i| format!("tab-{i}")));
    order.push(local("Work Sets", "작업 세트"));
    order.extend(["separator".to_owned(), MENU_ID.to_owned()]);
    order
}

fn describe(item: &MenuItemKind<Wry>) -> String {
    match item {
        MenuItemKind::Submenu(menu) => format!("submenu:{}", menu.text().unwrap_or_default()),
        MenuItemKind::Predefined(_) => "separator".to_owned(),
        other => other.id().as_ref().to_owned(),
    }
}

// Main thread, with persistence off: the menu item drives the native state.
pub fn smoke(app: &AppHandle) -> tauri::Result<()> {
    assert!(!app.state::<strip::State>().lock().unwrap().persist);
    let menu = app.menu().expect("application menu");
    let tabs = menu
        .items()?
        .into_iter()
        .find_map(|item| {
            item.as_submenu()
                .filter(|s| s.get("pin").is_some())
                .cloned()
        })
        .expect("Tabs menu");
    let order: Vec<_> = tabs.items()?.iter().map(describe).collect();
    assert_eq!(
        order,
        expected_tabs_menu(desktop::korean()),
        "Tabs menu order"
    );
    let item = tabs.get(MENU_ID).expect("Tab Previews item");
    let item = item
        .as_check_menuitem()
        .expect("Tab Previews is a check item");
    assert!(enabled() && item.is_checked()?);
    unsafe { fp_preview_seed(c"smoke-preview".as_ptr()) };
    assert!(unsafe { fp_preview_count() } > 0);
    crate::tabs::action(app, MENU_ID)?;
    assert!(!enabled() && !item.is_checked()?);
    assert_eq!(unsafe { fp_preview_count() }, 0);
    crate::tabs::action(app, MENU_ID)?;
    assert!(enabled() && item.is_checked()?);
    eprintln!("Tabs menu keeps the main order with Tab Previews last; toggle clears captures OK");
    Ok(())
}

#[cfg(test)]
mod tests {
    extern "C" {
        fn fp_test_tab_previews() -> i32;
    }

    #[test]
    fn turning_previews_off_clears_and_stops_captures() {
        assert_eq!(unsafe { fp_test_tab_previews() }, 0);
    }

    #[test]
    fn tab_previews_follow_every_existing_tabs_item() {
        for ko in [false, true] {
            let order = super::expected_tabs_menu(ko);
            assert_eq!(order.len(), 32);
            assert_eq!(order[..15].last().unwrap(), "prev-tab");
            assert_eq!(
                order[order.len() - 3..][0],
                if ko {
                    "submenu:작업 세트"
                } else {
                    "submenu:Work Sets"
                }
            );
            assert_eq!(order[order.len() - 2..], ["separator", super::MENU_ID]);
        }
    }
}
