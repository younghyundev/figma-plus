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
        let value = if let Some(pid) = renderer(&w) {
            let shared = seen.contains_key(&pid);
            match seen.entry(pid).or_insert_with(|| footprint(pid)) {
                Some(n) => format!("{} MiB{}", *n >> 20, if shared { " (shared)" } else { "" }),
                None => "Unavailable".to_owned(),
            }
        } else {
            "Unavailable".to_owned()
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
    fn reads_own_footprint() {
        assert!(super::footprint(std::process::id() as i32).unwrap() > 0);
    }
}
