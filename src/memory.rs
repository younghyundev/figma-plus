use objc2::{msg_send, runtime::AnyObject, sel};
use objc2_app_kit::{NSAlert, NSColor, NSFont, NSTextField};
use objc2_foundation::{MainThreadMarker, NSString};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicI32, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Manager, WebviewWindow};

pub fn alert(title: &str, body: &str, buttons: &[&str]) -> isize {
    let alert = NSAlert::new(MainThreadMarker::new().expect("AppKit main thread"));
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(body));
    for label in buttons {
        alert.addButtonWithTitle(&NSString::from_str(label));
    }
    alert.runModal() - 1000
}

// Best effort on macOS. Never infer ownership from PID proximity.
fn renderer(w: &WebviewWindow) -> Option<i32> {
    let pid = Arc::new(AtomicI32::new(0));
    let output = pid.clone();
    w.with_webview(move |view| {
        // WKWebView is live for this main-thread callback. The private selector
        // returns pid_t and may disappear on another WebKit build.
        unsafe {
            let web = &*view.inner().cast::<AnyObject>();
            let available: bool = msg_send![web, respondsToSelector:sel!(_webProcessIdentifier)];
            if available {
                let value: i32 = msg_send![web, _webProcessIdentifier];
                output.store(value, Ordering::Relaxed);
            }
        }
    })
    .ok()?;
    let value = pid.load(Ordering::Relaxed);
    (value > 0).then_some(value)
}

fn footprint(pid: i32) -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::uninit();
    // RUSAGE_INFO_V2 fills exactly rusage_info_v2 on success.
    unsafe {
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) != 0 {
            return None;
        }
        Some(info.assume_init().ri_phys_footprint)
    }
}

fn ram_text(bytes: Option<u64>) -> String {
    match bytes {
        Some(n) => format!("{} MiB", n >> 20),
        None => "—".into(),
    }
}

// Keep the RAM label separate from the page title, including pin and sleep markers.
fn update_label(w: &WebviewWindow, bytes: Option<u64>) {
    let Ok(native) = crate::tabs::native(w) else {
        return;
    };
    let mtm = MainThreadMarker::new().expect("AppKit main thread");
    let tab = native.tab();
    let value = NSString::from_str(&ram_text(bytes));
    if let Some(view) = tab.accessoryView(mtm) {
        if let Some(label) = view.downcast_ref::<NSTextField>() {
            if label.stringValue() != value {
                label.setStringValue(&value);
            }
        }
        return;
    }
    let label = NSTextField::labelWithString(&value, mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label.sizeToFit();
    tab.setAccessoryView(Some(&label));
}

fn reading(w: &WebviewWindow, seen: &mut HashMap<i32, Option<u64>>) -> (Option<u64>, bool) {
    let Some(pid) = renderer(w) else {
        return (None, false);
    };
    let shared = seen.contains_key(&pid);
    (*seen.entry(pid).or_insert_with(|| footprint(pid)), shared)
}

pub fn refresh(app: &AppHandle) {
    let mut seen = HashMap::new();
    for w in app.webview_windows().into_values() {
        let (bytes, _) = reading(&w, &mut seen);
        update_label(&w, bytes);
        crate::picker::decorate(&w);
    }
    if app.state::<crate::policy::State>().lock().unwrap().status {
        let total = seen.values().flatten().copied().reduce(|a, b| a + b);
        crate::picker::status(Some(&ram_text(total)));
    }
}

pub struct Sample {
    pub bytes: u64,
    pub count: usize,
    rows: Vec<String>,
}

pub fn sample(app: &AppHandle) -> Sample {
    let mut windows: Vec<_> = app.webview_windows().into_values().collect();
    windows.sort_by_key(|w| w.label().to_string());
    let mut seen = HashMap::new();
    let mut rows = vec![];
    for w in windows {
        let name = w
            .title()
            .unwrap_or_default()
            .chars()
            .take(35)
            .collect::<String>();
        let sleeping = app
            .state::<crate::tabs::Pending>()
            .lock()
            .unwrap()
            .contains_key(w.label());
        let (bytes, shared) = reading(&w, &mut seen);
        update_label(&w, bytes);
        let value = match bytes {
            Some(_) if shared => format!("{} (shared)", ram_text(bytes)),
            Some(_) => ram_text(bytes),
            None => "Unavailable".to_owned(),
        };
        let status = if sleeping { "Sleeping · " } else { "" };
        rows.push(format!("{status}{value}  ·  {name}"));
    }
    Sample {
        bytes: seen.values().flatten().sum(),
        count: seen.values().flatten().count(),
        rows,
    }
}

pub fn show(app: &AppHandle, budget: u64) {
    let sample = sample(app);
    let limit = if budget == 0 {
        "Off".into()
    } else {
        format!("{budget} GiB")
    };
    let heading = if sample.count == 0 {
        "Web content · Unavailable".to_owned()
    } else {
        format!("Web content · {} MiB", sample.bytes >> 20)
    };
    alert(&heading,
        &format!("{} processes · Soft limit: {limit}\n\n{}\n\nShared processes count once. Excludes GPU, networking and unavailable readings.",sample.count,sample.rows.join("\n")), &["OK"]);
}

#[cfg(test)]
mod tests {
    #[test]
    fn tab_ram_uses_the_same_units_as_the_panel() {
        assert_eq!(super::ram_text(Some(320 << 20)), "320 MiB");
        assert_eq!(super::ram_text(Some(2 << 30)), "2048 MiB");
        assert_eq!(super::ram_text(None), "—");
    }
    #[test]
    fn reads_own_footprint() {
        assert!(super::footprint(std::process::id() as i32).unwrap() > 0);
    }
}
