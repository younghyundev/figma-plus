use crate::{allowed, memory, picker, session, tabs, Url, HOME};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Mutex,
    time::Instant,
};
use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};

#[derive(Clone)]
pub struct Closed {
    pub id: String,
    pub title: String,
    pub url: Url,
}
pub type State = Mutex<Policy>;
#[derive(Default)]
pub struct Policy {
    pinned: HashSet<String>,
    pub status: bool,
    timers: HashMap<String, (Url, Instant)>,
    pub budget: u64,
    idle: HashMap<String, Instant>,
    pub closed: VecDeque<Closed>,
    pub last_snapshot: String,
}
impl Policy {
    pub fn has_history(&self) -> bool {
        !self.closed.is_empty()
    }
    fn push(&mut self, item: Closed) {
        self.closed.push_front(item);
        self.closed.truncate(12)
    }
}

pub fn pinned(app: &AppHandle, label: &str) -> bool {
    app.state::<State>().lock().unwrap().pinned.contains(label)
}
pub fn pin(w: &WebviewWindow, yes: bool) {
    let app = w.app_handle();
    let state = app.state::<State>();
    let mut p = state.lock().unwrap();
    if yes {
        p.timers.remove(w.label());
        p.pinned.insert(w.label().into());
    } else {
        p.pinned.remove(w.label());
    }
    drop(p);
    let old = w.title().unwrap_or_default();
    title(w, &old)
}
pub fn title(w: &WebviewWindow, name: &str) {
    let pending = w
        .app_handle()
        .state::<tabs::Pending>()
        .lock()
        .unwrap()
        .contains_key(w.label());
    if pending && (name == "about:blank" || name == "figma-plus") {
        return;
    }
    let name = name.trim_start_matches("★ ");
    let text = if pinned(w.app_handle(), w.label()) {
        format!("★ {name}")
    } else {
        name.into()
    };
    let _ = w.set_title(&text);
}
pub fn files(url: &Url) -> bool {
    allowed(url) && (url.path() == "/files" || url.path().starts_with("/files/"))
}
fn reopen_url(w: &WebviewWindow) -> Option<Url> {
    let app = w.app_handle();
    if let Some(url) = app.state::<tabs::Pending>().lock().unwrap().get(w.label()) {
        return Some(url.clone());
    }
    let url = w.url().ok()?;
    if files(&url) {
        return Url::parse(HOME).ok();
    }
    Url::parse(&session::document(&url)?).ok()
}

pub fn watch(w: &WebviewWindow) {
    let app = w.app_handle().clone();
    let id = w.label().to_string();
    w.on_window_event(move |event| {
        let state = app.state::<State>();
        match event {
            WindowEvent::CloseRequested { .. } => {
                if let Some(w) = app.get_webview_window(&id) {
                    if let Some(url) = reopen_url(&w) {
                        let title = w.title().unwrap_or_default();
                        state.lock().unwrap().push(Closed {
                            id: id.clone(),
                            title,
                            url,
                        });
                    }
                }
            }
            WindowEvent::Destroyed => {
                app.state::<tabs::Pending>().lock().unwrap().remove(&id);
                let mut p = state.lock().unwrap();
                p.idle.remove(&id);
                p.pinned.remove(&id);
                p.timers.remove(&id);
            }
            WindowEvent::Focused(true) => {
                state.lock().unwrap().idle.remove(&id);
                state.lock().unwrap().timers.remove(&id);
                if let Some(tab) = app.get_webview_window(&id) {
                    if tabs::native(&tab).is_ok_and(|n| n.isKeyWindow()) {
                        let target = app.state::<tabs::Pending>().lock().unwrap().remove(&id);
                        if let Some(url) = target {
                            if tab.navigate(url.clone()).is_err() {
                                app.state::<tabs::Pending>()
                                    .lock()
                                    .unwrap()
                                    .insert(id.clone(), url);
                            }
                        }
                    }
                }
            }
            _ => (),
        }
    });
}

pub fn action(app: &AppHandle, current: Option<WebviewWindow>, id: &str) -> tauri::Result<()> {
    let state = app.state::<State>();
    let budget = state.lock().unwrap().budget;
    match id {
        "reopen" => {
            let target = state.lock().unwrap().closed.pop_front();
            if let Some(item) = target {
                if let Err(err) = crate::open(app, item.url.clone(), current, false, false) {
                    state.lock().unwrap().push(item);
                    return Err(err);
                }
            } else {
                objc2_app_kit::NSBeep()
            }
        }
        "pin" => {
            if let Some(w) = current {
                pin(&w, !pinned(app, w.label()))
            }
        }
        "memory" => memory::show(app, budget),
        "budget" => {
            let current = if budget == 0 {
                "Off".to_owned()
            } else {
                format!("{budget} GiB")
            };
            let body=format!("Current limit is {current}. Hidden Files tabs sleep after 15 minutes or after 1 minute over budget. Editors and pinned tabs stay loaded. Returning opens Files home and clears filters.");
            let selection = memory::alert(
                "Web content soft limit",
                &body,
                &["Cancel", "Off", "2 GiB", "4 GiB", "8 GiB"],
            );
            if let Some(&limit) = [0, 2, 4, 8].get((selection - 1) as usize) {
                state.lock().unwrap().budget = limit;
                if let Ok(dir) = app.path().app_local_data_dir() {
                    if session::save(&dir.join("budget.txt"), &limit.to_string()).is_err() {
                        memory::alert(
                            "Setting could not be saved",
                            "This selection will only apply until you quit.",
                            &["OK"],
                        );
                    }
                }
            }
        }
        "sleep" => sweep(app, true),
        _ => (),
    }
    Ok(())
}

pub fn toggle_status(app: &AppHandle) {
    let state = app.state::<State>();
    let mut p = state.lock().unwrap();
    p.status = !p.status;
    let enabled = p.status;
    drop(p);
    if enabled {
        memory::refresh(app)
    } else {
        picker::status(None)
    }
    if let Ok(dir) = app.path().app_local_data_dir() {
        let file = dir.join("menu-ram");
        if enabled {
            let _ = session::save(&file, "on");
        } else if file.exists() {
            let _ = std::fs::remove_file(file);
        }
    }
}

pub fn scheduled(w: &WebviewWindow) -> bool {
    w.app_handle()
        .state::<State>()
        .lock()
        .unwrap()
        .timers
        .contains_key(w.label())
}

fn unload(w: &WebviewWindow, expected: &Url) {
    let app = w.app_handle();
    if !picker::background(w, false)
        || pinned(app, w.label())
        || w.url().ok().as_ref() != Some(expected)
    {
        return;
    }
    let Some(saved) = session::document(expected).and_then(|s| Url::parse(&s).ok()) else {
        return;
    };
    let name = w.title().unwrap_or_default();
    if w.navigate(Url::parse("about:blank").unwrap()).is_ok() {
        app.state::<tabs::Pending>()
            .lock()
            .unwrap()
            .insert(w.label().to_owned(), saved);
        let _ = w.set_title(&format!("◌  {name}"));
        picker::decorate(w);
    }
}

// A one-shot timer is armed only after explicit sync confirmation. Never
// infer saving from network idleness or the absence of an error banner.
pub fn sleep_document(w: &WebviewWindow) {
    let app = w.app_handle();
    if app
        .state::<tabs::Pending>()
        .lock()
        .unwrap()
        .contains_key(w.label())
    {
        if let Ok(n) = tabs::native(w) {
            n.makeKeyAndOrderFront(None)
        }
        return;
    }
    if app
        .state::<State>()
        .lock()
        .unwrap()
        .timers
        .remove(w.label())
        .is_some()
    {
        picker::decorate(w);
        return;
    }
    let Ok(url) = w.url() else { return };
    if pinned(app, w.label()) || session::document(&url).is_none() {
        memory::alert(
            "Choose an unpinned document",
            "Files pages have a separate sleep command.",
            &["OK"],
        );
        return;
    }
    let choice = memory::alert(
        "Has this document finished syncing?",
        concat!(
            "Check Figma before continuing. Unsynced changes, selection and zoom may be lost. ",
            "This switches to another tab. Returning to this tab cancels the timer."
        ),
        &["Cancel", "Synced — Sleep Now", "Synced — Sleep in 15 min"],
    );
    if !matches!(choice, 1 | 2) || w.url().ok().as_ref() != Some(&url) || pinned(app, w.label()) {
        return;
    }
    if !picker::background(w, true) {
        memory::alert(
            "Open a second tab first",
            "Keep another tab in the same window to switch to.",
            &["OK"],
        );
        return;
    }
    if choice == 1 {
        unload(w, &url)
    } else {
        app.state::<State>()
            .lock()
            .unwrap()
            .timers
            .insert(w.label().to_owned(), (url, Instant::now()));
        picker::decorate(w);
    }
}

#[derive(Debug, PartialEq)]
enum TimerAction {
    Cancel,
    Wait,
    Sleep,
}

fn timer_action(seconds: u64, background: bool, pinned: bool, unchanged: bool) -> TimerAction {
    if !background || pinned || !unchanged {
        TimerAction::Cancel
    } else if seconds < 900 {
        TimerAction::Wait
    } else {
        TimerAction::Sleep
    }
}

pub fn run_scheduled(app: &AppHandle) {
    let state = app.state::<State>();
    let timers = state.lock().unwrap().timers.clone();
    for (id, (url, start)) in timers {
        let Some(w) = app.get_webview_window(&id) else {
            continue;
        };
        let action = timer_action(
            start.elapsed().as_secs(),
            picker::background(&w, false),
            pinned(app, &id),
            w.url().ok().as_ref() == Some(&url),
        );
        if action == TimerAction::Wait {
            continue;
        }
        let removed = state.lock().unwrap().timers.remove(&id);
        if action == TimerAction::Sleep && removed.is_some() {
            unload(&w, &url)
        }
    }
}

fn eligible(seconds: u64, manual: bool, pressure: bool) -> bool {
    manual || seconds >= if pressure { 60 } else { 900 }
}

pub fn sweep(app: &AppHandle, manual: bool) {
    let state = app.state::<State>();
    let budget = state.lock().unwrap().budget;
    if !manual && budget == 0 {
        state.lock().unwrap().idle.clear();
        return;
    }
    let mut candidates = vec![];
    for w in app.webview_windows().into_values() {
        let id = w.label();
        if pinned(app, id)
            || !tabs::native(&w).is_ok_and(|n| !n.isVisible() && !n.isKeyWindow())
            || !w.url().is_ok_and(|url| files(&url))
        {
            state.lock().unwrap().idle.remove(id);
            continue;
        }
        let seconds = state
            .lock()
            .unwrap()
            .idle
            .entry(id.to_owned())
            .or_insert_with(Instant::now)
            .elapsed()
            .as_secs();
        candidates.push((seconds, w))
    }
    let pressure = !manual
        && candidates.iter().any(|(s, _)| *s >= 60)
        && memory::sample(app).bytes > (budget << 30);
    let mut slept = 0;
    for (seconds, w) in candidates {
        if !eligible(seconds, manual, pressure) || !w.url().is_ok_and(|url| files(&url)) {
            continue;
        }
        if w.navigate(Url::parse("about:blank").unwrap()).is_ok() {
            app.state::<tabs::Pending>()
                .lock()
                .unwrap()
                .insert(w.label().into(), Url::parse(HOME).unwrap());
            let _ = w.set_title("◌  Files");
            slept += 1;
        }
    }
    if manual {
        memory::alert(
            "Sleep inactive Files tabs",
            &format!(
                "{slept} tabs put to sleep. Pinned tabs, visible pages and editors stay open."
            ),
            &["OK"],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheduled_sleep_requires_unchanged_inactive_document() {
        assert_eq!(timer_action(899, true, false, true), TimerAction::Wait);
        assert_eq!(timer_action(900, true, false, true), TimerAction::Sleep);
        for age in [10, 901] {
            assert_eq!(timer_action(age, false, false, true), TimerAction::Cancel);
            assert_eq!(timer_action(age, true, true, true), TimerAction::Cancel);
            assert_eq!(timer_action(age, true, false, false), TimerAction::Cancel);
        }
    }
    #[test]
    fn budget_sleep_is_limited_to_files() {
        for s in [
            "https://www.figma.com/design/key",
            "https://www.figma.com/files-other",
            "https://evil.test/files/",
            "https://www.figma.com/login",
        ] {
            assert!(!files(&Url::parse(s).unwrap()))
        }
        assert!(files(&Url::parse(HOME).unwrap()));
        assert!(!eligible(59, false, true));
        assert!(eligible(60, false, true));
        assert!(!eligible(899, false, false));
        assert!(eligible(900, false, false));
        assert!(eligible(0, true, false));
    }
    #[test]
    fn recent_history_is_bounded_and_lifo() {
        let mut p = Policy::default();
        for i in 0..20 {
            p.push(Closed {
                id: i.to_string(),
                title: format!("File {i}"),
                url: Url::parse(&format!("https://www.figma.com/design/{i}")).unwrap(),
            })
        }
        assert_eq!(p.closed.len(), 12);
        assert_eq!(p.closed.pop_front().unwrap().url.path(), "/design/19")
    }
}
