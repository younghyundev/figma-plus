pub mod history;
pub mod review;
use crate::strip::{self, Caption};
use crate::Tab;
use crate::{allowed, memory, picker, session, Url, HOME};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Mutex,
    time::Instant,
};
use tauri::{AppHandle, Manager};

#[derive(Clone)]
pub struct Closed {
    pub id: String,
    pub title: String,
    pub url: Url,
    pub group: Option<strip::groups::TabGroup>,
    pub color: Option<usize>,
    pub rest: Option<Vec<(Url, Option<usize>)>>,
}
pub type State = Mutex<Policy>;
#[derive(Default)]
pub struct Policy {
    pub(crate) pinned: HashSet<String>,
    pub status: bool,
    timers: HashMap<String, (Url, Instant)>,
    pub budget: u64,
    documents: HashMap<String, (Url, Instant)>,
    idle: HashMap<String, Instant>,
    pub closed: VecDeque<Closed>,
    last_closed: String,
    pub last_snapshot: String,
}
impl Policy {
    pub fn has_history(&self) -> bool {
        !self.closed.is_empty()
    }
    fn push(&mut self, item: Closed) {
        self.closed.push_front(item);
        self.closed.truncate(history::LIMIT)
    }
}

pub fn pinned(app: &AppHandle, label: &str) -> bool {
    app.state::<State>().lock().unwrap().pinned.contains(label)
}
pub fn pin(w: &Tab, yes: bool) {
    if strip::is_home(w.label()) {
        return;
    }
    let app = w.app_handle();
    let state = app.state::<State>();
    let mut p = state.lock().unwrap();
    p.documents.remove(w.label());
    if yes {
        p.timers.remove(w.label());
        p.pinned.insert(w.label().into());
    } else {
        p.pinned.remove(w.label());
    }
    drop(p);
    strip::groups::pins(&w.window());
    let old = w.title().unwrap_or_default();
    title(w, &old)
}
pub fn title(w: &Tab, name: &str) {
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
fn reopen_url(url: Url, private: bool) -> Option<Url> {
    if private {
        return None;
    }
    if files(&url) {
        return Url::parse(HOME).ok();
    }
    Url::parse(&session::document(&url)?).ok()
}

pub fn closed_item(w: &Tab) -> Option<Closed> {
    Some(Closed {
        id: w.label().to_owned(),
        title: w.title().unwrap_or_default(),
        color: strip::groups::tab_color(w),
        group: strip::groups::membership(w),
        rest: None,
        url: reopen_url(w.url().ok()?, w.private())?,
    })
}
pub fn forget(app: &AppHandle, id: &str, item: Option<Closed>) {
    let state = app.state::<State>();
    let mut p = state.lock().unwrap();
    if let Some(item) = item {
        p.push(item)
    }
    p.documents.remove(id);
    p.idle.remove(id);
    p.pinned.remove(id);
    p.timers.remove(id);
}
pub fn activate(w: &Tab) {
    let app = w.app_handle();
    let state = app.state::<State>();
    {
        let mut p = state.lock().unwrap();
        p.documents.remove(w.label());
        p.idle.remove(w.label());
        p.timers.remove(w.label());
    }
}

pub fn action(app: &AppHandle, current: Option<Tab>, id: &str, host: &str) -> tauri::Result<()> {
    let state = app.state::<State>();
    let budget = state.lock().unwrap().budget;
    match id {
        "reopen" => {
            let target = state.lock().unwrap().closed.pop_front();
            if let Some(item) = target {
                if let Err(err) = strip::groups::reopen(app, &item, host) {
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
        memory::refresh(app);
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

pub fn scheduled(w: &Tab) -> bool {
    w.app_handle()
        .state::<State>()
        .lock()
        .unwrap()
        .timers
        .contains_key(w.label())
}

fn unload(w: &Tab, expected: &Url, manual: bool) {
    if session::document(expected).is_none() {
        return;
    }
    w.sleep_result(expected, move |result| {
        if !matches!(
            result,
            Some(crate::unsaved::Outcome::Unknown | crate::unsaved::Outcome::Unsaved)
        ) {
            return;
        }
        if !manual {
            eprintln!("Skipped scheduled sleep: could not confirm sync");
            return;
        }
        if crate::desktop::korean() {
            memory::alert(
                "아직 동기화되지 않은 변경 사항이 있어 잠재우지 않았습니다",
                "",
                &["확인"],
            );
        } else {
            memory::alert(
                "The tab stayed open because some changes haven’t synced yet.",
                "",
                &["OK"],
            );
        }
    });
}

// A one-shot timer is armed only after explicit sync confirmation. Never
// infer saving from network idleness or the absence of an error banner.
pub fn sleep_document(w: &Tab) {
    let app = w.app_handle();
    if w.crashed() {
        return;
    }
    if w.sleeping() {
        let _ = strip::select(w);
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
            "Deep sleep closes the webview and reloads the link on return. Unsynced edits, undo history and zoom may be lost. ",
            "This switches to another tab. Returning to this tab cancels the timer."
        ),
        &["Cancel", "Synced — Deep Sleep Now", "Synced — Sleep in 15 min"],
    );
    if w.crashed()
        || !matches!(choice, 1 | 2)
        || w.url().ok().as_ref() != Some(&url)
        || pinned(app, w.label())
    {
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
        unload(w, &url, true)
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
        let Some(w) = Tab::get(app, &id) else {
            continue;
        };
        if w.downloading() {
            continue;
        }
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
        if removed.is_some() {
            picker::decorate(&w);
        }
        if action == TimerAction::Sleep && removed.is_some() {
            unload(&w, &url, false)
        }
    }
}

fn eligible(seconds: u64, manual: bool, pressure: bool) -> bool {
    manual || seconds >= if pressure { 60 } else { 900 }
}

#[derive(Default)]
struct Sweep {
    running: bool,
    manual_waiting: bool,
}
impl Sweep {
    fn begin(&mut self, manual: bool) -> bool {
        if self.running {
            self.manual_waiting |= manual;
            return false;
        }
        self.running = true;
        true
    }
    fn finish(&mut self) -> bool {
        self.running = false;
        std::mem::take(&mut self.manual_waiting)
    }
}

thread_local! {static SWEEP:std::cell::RefCell<Sweep>=std::cell::RefCell::default();}

#[test]
fn overlapping_sweeps_wait_only_for_manual() {
    let mut state = Sweep::default();
    assert!(state.begin(true));
    assert!(!state.begin(false));
    assert!(!state.finish());
    assert!(state.begin(false));
    assert!(!state.begin(true));
    assert!(state.finish());
    assert!(state.begin(true));
}

pub fn sweep(app: &AppHandle, manual: bool) {
    if !SWEEP.with_borrow_mut(|s| s.begin(manual)) {
        return;
    }
    if !manual {
        review::observe(app, Instant::now());
    }
    let state = app.state::<State>();
    let budget = state.lock().unwrap().budget;
    if !manual && budget == 0 {
        state.lock().unwrap().idle.clear();
        finish_sweep(app);
        return;
    }
    let mut candidates = vec![];
    for w in Tab::all(app) {
        let id = w.label();
        if w.sleeping()
            || w.crashed()
            || w.downloading()
            || (!manual && strip::is_home(id))
            || pinned(app, id)
            || w.selected()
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
    let tabs = candidates
        .into_iter()
        .filter(|(seconds, _)| eligible(*seconds, manual, pressure))
        .map(|(_, w)| w)
        .collect::<Vec<_>>();
    sweep_next(app.clone(), tabs.into_iter(), manual, 0);
}

fn finish_sweep(app: &AppHandle) {
    if SWEEP.with_borrow_mut(Sweep::finish) {
        sweep(app, true);
    }
}

fn sweep_next(app: AppHandle, mut tabs: std::vec::IntoIter<Tab>, manual: bool, slept: usize) {
    for w in tabs.by_ref() {
        if let Ok(url) = w.url() {
            if files(&url) && w.can_sleep(&url) {
                return w.sleep(&url, move |ok| {
                    sweep_next(app, tabs, manual, slept + usize::from(ok))
                });
            }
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
    finish_sweep(&app);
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
                color: Some(i % 8),
                group: None,
                rest: None,
                url: Url::parse(&format!("https://www.figma.com/design/{i}")).unwrap(),
            })
        }
        assert_eq!(p.closed.len(), 12);
        let reopened = p.closed.pop_front().unwrap();
        assert_eq!(reopened.color, Some(3));
        assert_eq!(reopened.url.path(), "/design/19")
    }
}
