use crate::{desktop, strip, AppHandle, Manager, Tab};
use std::ffi::{c_char, c_void, CStr, CString};

extern "C" {
    fn fp_capture_preview(
        key: *const c_char,
        label: *const c_char,
        web: *mut c_void,
        periodic: bool,
    );
    fn fp_forget_preview(key: *const c_char);
}

pub fn capture(id: &str, view: &tauri::Webview) {
    request(id, view, false);
}

pub fn periodic(app: &AppHandle) {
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
    if strip::is_home(id) {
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
