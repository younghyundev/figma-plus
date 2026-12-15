use super::{
    files::{directory, restore_extension},
    queue::{Choice, Sheet},
    settle, Downloads, Smoke,
};
use crate::{session, strip, AppHandle, Manager, Tab};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::{Path, PathBuf},
};

extern "C" {
    fn fp_later(context: *mut c_void, run: extern "C" fn(*mut c_void));
    fn fp_cancel_save(ticket: u64);
    fn fp_save(
        ticket: u64,
        window: *mut c_void,
        directory: *const c_char,
        name: *const c_char,
        context: *mut c_void,
        reply: extern "C" fn(*mut c_void, *const c_char),
    );
    fn fp_export_failed(window: *mut c_void, interrupted: i32);
}

// Unlike run_on_main_thread, dispatch_async never runs inline on the delegate stack.
fn later<F: FnOnce() + Send + 'static>(f: F) {
    extern "C" fn run<F: FnOnce()>(raw: *mut c_void) {
        // dispatch_async returns ownership of this box once on the main queue.
        let f = unsafe { Box::from_raw(raw.cast::<F>()) };
        f();
    }
    unsafe { fp_later(Box::into_raw(Box::new(f)).cast(), run::<F>) }
}

fn host(app: &AppHandle, tab: &str) -> Option<tauri::Window> {
    Tab::get(app, tab)
        .map(|t| t.window())
        .or_else(|| app.get_window(&strip::focused(app)))
        .or_else(|| app.windows().into_values().next())
}

pub(super) fn failed(app: &AppHandle, tab: &str, interrupted: bool) {
    if app.state::<Smoke>().0.is_some() {
        return;
    }
    let app = app.clone();
    let tab = tab.to_owned();
    later(move || {
        let raw = host(&app, &tab)
            .and_then(|w| w.ns_window().ok())
            .unwrap_or_default();
        // AppKit borrows the window on the main queue. Null requests an app-modal alert.
        unsafe { fp_export_failed(raw, interrupted.into()) }
    });
}

fn cancel(ticket: u64) {
    // The main queue owns the panel. Its reply may already have run.
    later(move || unsafe { fp_cancel_save(ticket) });
}

pub(crate) fn window_closed(app: &AppHandle, label: &str) {
    let ticket = app.state::<Downloads>().0.lock().unwrap().close(label);
    if let Some(ticket) = ticket {
        cancel(ticket);
    }
    schedule(app);
}

pub(super) fn lost(app: &AppHandle, tab: &str, interrupted: bool) {
    let state = app.state::<Downloads>();
    let mut q = state.0.lock().unwrap();
    for ticket in q.orphaned() {
        cancel(ticket);
    }
    drop(q);
    failed(app, tab, interrupted);
    schedule(app);
}

struct Dialog {
    app: AppHandle,
    sheet: Sheet,
    settings: Option<PathBuf>,
}

impl Dialog {
    fn show(self) {
        let sheet = &self.sheet;
        let folder = sheet
            .retry
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| self.settings.as_deref().and_then(directory))
            .or_else(|| self.app.path().download_dir().ok());
        let name = sheet
            .retry
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .unwrap_or(&sheet.name);
        let window = sheet
            .host
            .as_ref()
            .and_then(|h| self.app.get_window(h))
            .and_then(|w| w.ns_window().ok())
            .unwrap_or_default();
        let dir = folder.and_then(|p| CString::new(p.as_os_str().as_encoded_bytes()).ok());
        if let (Some(dir), Ok(title)) = (dir, CString::new(name)) {
            // AppKit copies both strings now and returns this box once on the main thread.
            unsafe {
                fp_save(
                    sheet.ticket,
                    window,
                    dir.as_ptr(),
                    title.as_ptr(),
                    Box::into_raw(Box::new(self)).cast(),
                    reply,
                )
            }
        } else {
            failed(&self.app, &sheet.tab, false);
            self.answer(None);
        }
    }

    fn answer(self, selected: Option<PathBuf>) {
        let state = self.app.state::<Downloads>();
        let mut q = state.0.lock().unwrap();
        let Some(job) = q.release(&self.sheet) else {
            return;
        };
        job.choice = if let Some(path) = selected {
            let target = restore_extension(path.clone(), Path::new(&self.sheet.name));
            if target != path && target.symlink_metadata().is_ok() {
                job.retry = Some(target);
                Choice::Waiting
            } else {
                if let (Some(settings), Some(dir)) =
                    (&self.settings, target.parent().and_then(Path::to_str))
                {
                    let _ = session::save(settings, dir);
                }
                Choice::Save(target)
            }
        } else {
            Choice::Cancel
        };
        drop(q);
        settle(&self.app);
        schedule(&self.app);
    }
}

extern "C" fn reply(raw: *mut c_void, path: *const c_char) {
    // Main queue only, once per box. A non-null path is borrowed until return.
    let dialog = unsafe { Box::from_raw(raw.cast::<Dialog>()) };
    let selected = (!path.is_null())
        .then(|| PathBuf::from(unsafe { CStr::from_ptr(path) }.to_string_lossy().as_ref()));
    dialog.answer(selected);
}

pub(crate) fn schedule(app: &AppHandle) {
    let app = app.clone();
    later(move || {
        let state = app.state::<Downloads>();
        loop {
            let next = state
                .0
                .lock()
                .unwrap()
                .next(|tab| host(&app, tab).map(|w| w.label().into()));
            let Some(sheet) = next else { break };
            let persist = app.state::<strip::State>().lock().unwrap().persist;
            let settings = persist
                .then(|| {
                    app.path()
                        .app_local_data_dir()
                        .ok()
                        .map(|p| p.join("export-folder.txt"))
                })
                .flatten();
            Dialog {
                app: app.clone(),
                sheet,
                settings,
            }
            .show();
        }
    });
}
