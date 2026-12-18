// WKDownload reports the original URL but no path or download ID on macOS.
mod archive;
mod dialog;
mod files;
mod queue;
mod smoke;
mod webp;

pub(crate) use dialog::{schedule, window_closed};
pub(crate) use files::cleanup;
pub(crate) use queue::Downloads;
pub(crate) use smoke::Smoke;

use crate::{allowed, preload, AppHandle, Manager, Tab, Url};
use dialog::{failed, lost};
use files::{publish, suggested, Temp};
use queue::{Choice, Job};
use smoke::log_finished;
use std::path::PathBuf;
use tauri::{webview::DownloadEvent, Webview};

fn scheme(url: &Url) -> bool {
    matches!(url.scheme(), "blob" | "data" | "https")
}

pub fn busy(view: &Webview) -> bool {
    view.state::<Downloads>()
        .0
        .lock()
        .unwrap()
        .jobs
        .iter()
        .any(|j| j.key.0 == view.label())
}

pub fn discard(app: &AppHandle, label: &str) {
    let state = app.state::<Downloads>();
    let mut queue = state.0.lock().unwrap();
    let Some(job) = queue.jobs.iter().find(|j| j.key.0 == label) else {
        return;
    };
    let tab = job.tab.clone();
    if app.state::<Smoke>().0.is_some() {
        for job in queue
            .jobs
            .iter()
            .filter(|j| j.key.0 == label && !j.finished)
        {
            eprintln!("{} transfer aborted: cleaning up webview {label}", job.name);
        }
    }
    let discarded = queue.discard(label);
    drop(queue);
    if discarded {
        lost(app, &tab, true);
    } else {
        schedule(app);
    }
}

fn save(job: &Job) -> Result<Option<archive::Notice>, i32> {
    match &job.choice {
        Choice::Save(target) => publish(&job.temp.0, target).map(|_| None).map_err(|_| 0),
        Choice::WebP(target) if archive::extension(&job.name).is_some() => {
            archive::save(&job.temp, target)
        }
        Choice::WebP(target) => webp::save(&job.temp, target, &job.name).map(|_| None),
        _ => unreachable!("only completed save requests reach the worker"),
    }
}

fn settle(app: &AppHandle) {
    let ready = app.state::<Downloads>().0.lock().unwrap().ready();
    for job in ready {
        if matches!(job.choice, Choice::Cancel) {
            continue;
        }
        let worker = app.clone();
        let tab = job.tab.clone();
        let result = std::thread::Builder::new().spawn(move || {
            let result = save(&job);
            if let Ok(Some(notice)) = result {
                dialog::zip_saved(&worker, &job.tab, notice);
            } else if let Err(reason) = result {
                if worker.state::<Smoke>().0.is_some() {
                    eprintln!("Export failed for {} (reason {reason})", job.name);
                }
                dialog::alert(&worker, &job.tab, reason);
            }
        });
        if let Err(err) = result {
            eprintln!("Could not start export worker thread: {err}");
            failed(app, &tab, false);
        }
    }
}

pub fn handle(id: &str, view: &Webview, event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => requested(id, view, url, destination),
        DownloadEvent::Finished { url, success, .. } => {
            finished(id, view, url, success);
            true
        }
        _ => false,
    }
}

fn requested(id: &str, view: &Webview, url: Url, destination: &mut PathBuf) -> bool {
    let app = view.app_handle();
    let smoke = app.state::<Smoke>();
    let reject = |reason: &str| {
        if smoke.0.is_some() {
            eprintln!("Download rejected for {}: {reason}", destination.display());
        }
        false
    };
    let Some(tab) = Tab::get(app, id) else {
        return reject("tab not found");
    };

    if !scheme(&url) {
        return reject("URL scheme not allowed");
    }
    if preload::hidden(&tab) {
        return reject("hidden tab");
    }
    if !tab.view().is_ok_and(|v| v.label() == view.label()) {
        return reject("webview does not match the tab's current webview");
    }
    if !view.url().is_ok_and(|u| allowed(&u)) {
        return reject("current page URL unavailable or not allowed");
    }
    let dir = match view.path().download_dir() {
        Ok(dir) => dir,
        Err(err) => return reject(&format!("could not locate Downloads folder: {err}")),
    };
    let name = suggested(destination, &dir, &url);
    let choice = match smoke.choice(&tab, &url, &name) {
        Ok(choice) => choice,
        Err(reason) => return reject(&reason),
    };
    let temp = match Temp::new() {
        Ok(temp) => temp,
        Err(err) => {
            if smoke.0.is_some() {
                eprintln!("Could not prepare temporary file for {name}: {err}");
            }
            failed(app, id, false);
            return false;
        }
    };
    *destination = temp.0.clone();
    app.state::<Downloads>().0.lock().unwrap().start(Job {
        key: (view.label().into(), url),
        tab: id.into(),
        private: tab.private(),
        retry: None,
        temp,
        name,
        choice,
        finished: false,
    });

    schedule(app);
    true
}

fn finished(id: &str, view: &Webview, url: Url, success: bool) {
    let app = view.app_handle();
    let state = app.state::<Downloads>();
    let key = (view.label().into(), url);
    let mut queue = state.0.lock().unwrap();
    if app.state::<Smoke>().0.is_some() {
        log_finished(&queue, &key, success);
    }
    let ok = queue.finish(&key, success);
    drop(queue);
    if !ok {
        lost(app, id, false);
    }
    settle(app);
}

#[cfg(test)]
fn job(label: &str, choice: Choice) -> Job {
    Job {
        key: (
            label.into(),
            Url::parse("blob:https://figma.com/id").unwrap(),
        ),
        tab: "tab".into(),
        private: false,
        retry: None,
        temp: Temp::new().unwrap(),
        name: "icon.png".into(),
        choice,
        finished: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_schemes() {
        for u in [
            "blob:https://figma.com/id",
            "https://example.org/",
            "data:,ok",
        ] {
            assert!(scheme(&Url::parse(u).unwrap()));
        }
        for u in [
            "http://figma.com/",
            "file:///tmp/data",
            "javascript:void(0)",
        ] {
            assert!(!scheme(&Url::parse(u).unwrap()));
        }
    }
}
