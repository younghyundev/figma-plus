use crate::strip::Caption;
use crate::Tab;
use objc2::{msg_send, runtime::AnyObject, sel};
use objc2_app_kit::NSAlert;
use objc2_foundation::{MainThreadMarker, NSString};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicI32, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Manager};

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
pub(crate) fn renderer(w: &Tab) -> Option<i32> {
    let pid = Arc::new(AtomicI32::new(0));
    let output = pid.clone();
    w.view()
        .ok()?
        .with_webview(move |view| {
            // WKWebView is live for this main-thread callback. The private selector
            // returns pid_t and may disappear on another WebKit build.
            unsafe {
                let web = &*view.inner().cast::<AnyObject>();
                let available: bool =
                    msg_send![web, respondsToSelector:sel!(_webProcessIdentifier)];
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

pub(crate) fn footprint(pid: i32) -> Option<u64> {
    usage(pid).map(|info| info.ri_phys_footprint)
}
pub(crate) fn usage(pid: i32) -> Option<libc::rusage_info_v2> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::uninit();
    // RUSAGE_INFO_V2 fills exactly rusage_info_v2 on success.
    unsafe {
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) != 0 {
            return None;
        }
        Some(info.assume_init())
    }
}

fn ram_text(bytes: Option<u64>) -> String {
    match bytes {
        Some(n) => format!("{} MiB", n >> 20),
        None => "—".into(),
    }
}

fn update_label(w: &Tab, bytes: Option<u64>) {
    crate::desktop::update(w, Some(&ram_text(bytes)));
}

fn reading(w: &Tab, seen: &mut HashMap<i32, Option<u64>>) -> (Option<u64>, bool) {
    let Some(pid) = renderer(w) else {
        return (None, false);
    };
    let shared = seen.contains_key(&pid);
    (*seen.entry(pid).or_insert_with(|| footprint(pid)), shared)
}

pub fn refresh(app: &AppHandle) -> u64 {
    let mut seen = HashMap::new();
    for w in Tab::all(app) {
        if w.sleeping() || w.crashed() {
            continue;
        }
        let (bytes, _) = reading(&w, &mut seen);
        update_label(&w, bytes);
    }
    if let Some(page) = crate::preload::parked(app) {
        reading(&page, &mut seen);
    }
    if app.state::<crate::policy::State>().lock().unwrap().status {
        let total = seen.values().flatten().copied().reduce(|a, b| a + b);
        crate::picker::status(Some(&ram_text(total)));
    }
    seen.values().flatten().sum()
}

pub struct Sample {
    pub bytes: u64,
    pub count: usize,
    rows: Vec<String>,
}

pub fn sample(app: &AppHandle) -> Sample {
    let mut windows: Vec<_> = Tab::all(app);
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
        if w.crashed() {
            rows.push(format!("⚠  ·  {name}"));
            continue;
        }
        if w.sleeping() {
            rows.push(format!("Deep sleep  ·  {name}"));
            continue;
        }
        let (bytes, shared) = reading(&w, &mut seen);
        update_label(&w, bytes);
        let value = match bytes {
            Some(_) if shared => format!("{} (shared)", ram_text(bytes)),
            Some(_) => ram_text(bytes),
            None => "Unavailable".to_owned(),
        };
        rows.push(format!("{value}  ·  {name}"));
    }
    if let Some(page) = crate::preload::parked(app) {
        let (bytes, shared) = reading(&page, &mut seen);
        let suffix = if shared { " (shared)" } else { "" };
        rows.push(format!(
            "{}{}  ·  New file (preloaded)",
            ram_text(bytes),
            suffix
        ));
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
    let body = format!(
        "{} processes · Soft limit: {limit}\n\n{}\n\nShared processes count once. Excludes GPU, networking and unavailable readings.",
        sample.count, sample.rows.join("\n")
    );
    if alert(&heading, &body, &["OK", "Review Inactive Tabs…"]) == 1 {
        crate::policy::review::show(app);
    }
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
