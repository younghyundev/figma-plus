//! All decisions and continuations run on the AppKit thread.
use crate::{
    desktop,
    strip::{self, Caption},
    tabs, AppHandle, Manager, Tab, Url,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    time::{Duration, Instant},
};

extern "C" {
    fn fp_unsaved_warning(kind: i32) -> i32;
    fn fp_install_quit() -> i32;
    fn fp_finish_exit(allow: i32);
    fn fp_reply_quit(allow: i32);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Outcome {
    Clean,
    Unsaved,
    Unknown,
}

type Reply = Box<dyn FnOnce(Outcome) + Send>;

thread_local! {
    static WAITING_QUIT: Cell<Option<Instant>> = const {Cell::new(None)};
    static DEADLINE:Cell<Option<Instant>>=const {Cell::new(None)};
    static WATCH:RefCell<Option<(u64,Reply)>>=const {RefCell::new(None)};
    static SERIAL:Cell<u64>=const {Cell::new(0)};
    static RUNNING:Cell<bool>=const {Cell::new(false)};
    static BATCHES:RefCell<VecDeque<Box<dyn FnOnce()>>>=RefCell::default();
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    static NATIVE_REPLY: Cell<bool> = const { Cell::new(false) };
    static APPROVED: Cell<bool> = const { Cell::new(false) };
}

#[path = "guard.rs"]
mod guard;
pub use guard::{closed, navigate, original, probe};

#[path = "unsaved_smoke.rs"]
pub mod smoke;

fn warn(window: bool) -> bool {
    if let Some(answer) = smoke::answer(window) {
        return answer;
    }
    unsafe { fp_unsaved_warning(window.into()) != 0 }
}

fn ordered(mut ids: Vec<String>, active: &str) -> Vec<String> {
    ids.sort_by_key(|id| id == active);
    ids
}

type Decision = Box<dyn FnOnce(bool) + Send>;
fn batch(job: impl FnOnce() + 'static) {
    if RUNNING.replace(true) {
        BATCHES.with_borrow_mut(|q| q.push_back(Box::new(job)));
    } else {
        job();
    }
}

fn finished() {
    if let Some(next) = BATCHES.with_borrow_mut(VecDeque::pop_front) {
        next();
    } else {
        RUNNING.set(false);
    }
}

// Shutdown has a finite grace period. Share ten seconds across all windows,
// including time spent waiting for a renderer already handling another request.
const BUDGET: Duration = Duration::from_secs(10);

fn expired(now: Instant) -> bool {
    DEADLINE.get().is_some_and(|end| now >= end)
}

fn resolve(token: u64, outcome: Outcome) -> bool {
    let reply = WATCH.with_borrow_mut(|slot| {
        if slot.as_ref()?.0 == token {
            slot.take()
        } else {
            None
        }
    });
    if let Some((_, done)) = reply {
        done(outcome);
        true
    } else {
        false
    }
}

fn check_probe(tab: &Tab, done: Reply) {
    if DEADLINE.get().is_none() {
        return guard::window_probe(tab, done);
    }
    let token = SERIAL.get() + 1;
    SERIAL.set(token);
    WATCH.set(Some((token, done)));
    let current = tab.clone();
    guard::quit_probe(tab, token, move |result| {
        if !resolve(token, result) && current.sleeping() && current.selected() {
            let _ = strip::restore(&current);
        }
    });
}

fn extend_budget(start: Instant, now: Instant) -> Option<Instant> {
    let end = DEADLINE.get()? + now.duration_since(start);
    DEADLINE.set(Some(end));
    Some(end)
}

fn window_warning(app: &AppHandle) -> bool {
    let start = Instant::now();
    let allow = warn(true);
    if let Some(end) = extend_budget(start, Instant::now()) {
        schedule_timeout(app, end);
    }
    allow
}

fn check_next(host: tauri::Window, mut ids: std::vec::IntoIter<String>, done: Decision) {
    let app = host.app_handle();
    let Some(tab) = ids.find_map(|id| {
        Tab::get(app, &id)
            .filter(|t| t.window().label() == host.label() && !t.sleeping() && !t.crashed())
    }) else {
        // A tab may have woken or moved in during the asynchronous checks.
        let changed = strip::order(app, host.label())
            .iter()
            .any(|id| Tab::get(app, id).is_some_and(|t| t.view().is_ok()));
        return done(!changed || window_warning(app));
    };
    if expired(Instant::now()) {
        return done(window_warning(app));
    }
    let id = tab.label().to_owned();
    check_probe(
        &tab,
        Box::new(move |outcome| {
            if !belongs(&host, &id) {
                return check_next(host, ids, done);
            }
            match window_decision(outcome, || window_warning(host.app_handle())) {
                std::ops::ControlFlow::Continue(()) => check_next(host, ids, done),
                std::ops::ControlFlow::Break(allow) => done(allow),
            }
        }),
    );
}

fn window_decision(
    outcome: Outcome,
    confirm: impl FnOnce() -> bool,
) -> std::ops::ControlFlow<bool> {
    if outcome == Outcome::Clean {
        std::ops::ControlFlow::Continue(())
    } else {
        std::ops::ControlFlow::Break(confirm())
    }
}

fn check_window(host: tauri::Window, done: Decision) {
    let app = host.app_handle();
    let active = strip::active_in(app, host.label())
        .map(|t| t.label().to_owned())
        .unwrap_or_default();
    let ids = ordered(strip::order(app, host.label()), &active);
    check_next(host, ids.into_iter(), done);
}

fn restore_active(host: &tauri::Window) {
    if let Some(tab) = strip::active_in(host.app_handle(), host.label()).filter(Tab::sleeping) {
        let _ = strip::restore(&tab);
    }
}

pub fn close_window(host: tauri::Window) {
    batch(move || {
        if host.app_handle().get_window(host.label()).is_none() {
            return finished();
        }
        check_window(
            host.clone(),
            Box::new(move |allow| {
                if allow {
                    strip::remember_window(host.app_handle(), host.label());
                    for id in strip::order(host.app_handle(), host.label()) {
                        if let Some(tab) = Tab::get(host.app_handle(), &id) {
                            if let Ok(view) = tab.view() {
                                closed(&view);
                            }
                        }
                    }
                    if host.destroy().is_ok() {
                        return finished();
                    }
                }
                restore_active(&host);
                finished();
            }),
        );
    });
}

pub fn install() {
    if unsafe { fp_install_quit() } == 0 {
        eprintln!("Could not install AppKit quit guard");
    }
}

#[no_mangle]
extern "C" fn fp_begin_quit() {
    if let Some(app) = desktop::APP.get() {
        quit(app, true)
    } else {
        unsafe { fp_reply_quit(0) }
    }
}

pub fn approved() -> bool {
    APPROVED.get()
}

#[no_mangle]
extern "C" fn fp_quit_approved() -> i32 {
    approved().into()
}

#[no_mangle]
extern "C" fn fp_quit_in_progress() -> i32 {
    QUITTING.get().into()
}

// AppKit has one outstanding termination reply. A second request joins
// the same decision, including when Tauri started the first check.
fn begin_quit(native: bool) -> bool {
    if native {
        NATIVE_REPLY.set(true);
    }
    !QUITTING.replace(true)
}

fn decide_quit(allow: bool, finish_install: impl FnOnce(i32)) -> bool {
    let reply = NATIVE_REPLY.replace(false);
    APPROVED.set(allow);
    if !allow {
        QUITTING.set(false);
    }
    // Native exits finish through WillTerminate or fp_reply_quit.
    if !reply {
        finish_install(allow.into());
    }
    reply
}

fn recover_quit(owns_batch: bool, cancel_install: impl FnOnce(i32)) {
    if APPROVED.get() {
        decide_quit(false, cancel_install);
        if owns_batch {
            finished();
        }
    }
}

pub fn quit(app: &AppHandle, native: bool) {
    if !begin_quit(native) {
        return;
    }
    let end = Instant::now() + BUDGET;
    WAITING_QUIT.set(Some(end));
    schedule_timeout(app, end);
    let app = app.clone();
    batch(move || {
        if WAITING_QUIT.get() == Some(end) {
            WAITING_QUIT.set(None);
            start_quit(&app, end, true);
        } else {
            finished();
        }
    });
}

fn schedule_timeout(app: &AppHandle, end: Instant) {
    let timer = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
        let handle = timer.clone();
        let _ = timer.run_on_main_thread(move || {
            if WAITING_QUIT.get() == Some(end) {
                // A previous close may still be waiting for WebKit. No more
                // probes fit in the budget, so ask about the remaining windows.
                WAITING_QUIT.set(None);
                start_quit(&handle, end, false);
            } else if DEADLINE.get() == Some(end) {
                resolve(SERIAL.get(), Outcome::Unknown);
            }
        });
    });
}

fn start_quit(app: &AppHandle, end: Instant, owns_batch: bool) {
    DEADLINE.set(Some(end));
    tabs::snapshot(app);
    let windows: Vec<_> = app.windows().into_values().collect();
    let active: Vec<_> = windows
        .iter()
        .filter_map(|host| strip::active_in(app, host.label()))
        .filter(|tab| tab.view().is_ok())
        .collect();
    let app = app.clone();
    check_windows(
        windows.into_iter(),
        Box::new(move |allow| {
            DEADLINE.set(None);
            let reply = decide_quit(allow, |value| unsafe { fp_finish_exit(value) });
            if !allow {
                for tab in active
                    .into_iter()
                    .filter(|tab| tab.sleeping() && tab.selected())
                {
                    let _ = strip::restore(&tab);
                }
            }
            if reply {
                unsafe { fp_reply_quit(allow.into()) }
            } else if allow {
                app.exit(0)
            }
            if allow {
                // An accepted exit normally ends the event loop. If it survives,
                // release the batch and discard the staged update.
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(2));
                    let _ = app.run_on_main_thread(move || {
                        recover_quit(owns_batch, |value| unsafe { fp_finish_exit(value) });
                    });
                });
            } else if owns_batch {
                finished();
            }
        }),
    );
}

fn check_windows(mut windows: std::vec::IntoIter<tauri::Window>, done: Decision) {
    let Some(host) = windows.next() else {
        return done(true);
    };
    check_window(
        host,
        Box::new(move |allow| {
            if allow {
                check_windows(windows, done)
            } else {
                done(false)
            }
        }),
    );
}

#[test]
fn active_last_preserves_other_tabs() {
    assert_eq!(
        ordered(vec!["a".into(), "b".into(), "c".into()], "b"),
        ["a", "c", "b"]
    );
}

#[test]
fn first_warning_ends_window_check() {
    for reason in [Outcome::Unknown, Outcome::Unsaved] {
        for allow in [true, false] {
            let mut visited = 0;
            let result = [Outcome::Clean, reason, Outcome::Clean]
                .into_iter()
                .try_for_each(|outcome| {
                    visited += 1;
                    window_decision(outcome, || {
                        assert_eq!(visited, 2);
                        allow
                    })
                });
            assert_eq!(visited, 2);
            assert_eq!(result, std::ops::ControlFlow::Break(allow));
        }
    }
}

struct Closing {
    host: tauri::Window,
    ids: std::vec::IntoIter<String>,
    group: Option<strip::groups::TabGroup>,
    urls: Vec<(Url, Option<usize>)>,
}

pub fn close_tabs(host: tauri::Window, ids: Vec<String>, group: Option<strip::groups::TabGroup>) {
    batch(move || {
        if group.as_ref().is_some_and(|set| {
            !ids.iter().any(|id| {
                Tab::get(host.app_handle(), id)
                    .and_then(|t| strip::groups::membership(&t))
                    .is_some_and(|s| s.id == set.id)
            })
        }) {
            return finished();
        }
        Closing {
            host,
            ids: ids.into_iter(),
            group,
            urls: vec![],
        }
        .next()
    });
}

fn belongs(host: &tauri::Window, id: &str) -> bool {
    valid_owner(
        Tab::get(host.app_handle(), id)
            .map(|t| t.window().label().to_owned())
            .as_deref(),
        host.label(),
    )
}

fn valid_owner(owner: Option<&str>, host: &str) -> bool {
    owner == Some(host)
}

#[test]
fn batches_wait_and_recheck_owner() {
    let order = std::rc::Rc::new(RefCell::new(vec![]));
    for n in 1..=3 {
        let log = order.clone();
        batch(move || log.borrow_mut().push(n));
    }
    assert_eq!(*order.borrow(), [1]);
    finished();
    finished();
    finished();
    assert_eq!(*order.borrow(), [1, 2, 3]);
    assert!(!valid_owner(None, "host"));
    assert!(!valid_owner(Some("moved"), "host"));
}

#[test]
fn warning_time_does_not_consume_probe_budget() {
    let now = Instant::now();
    DEADLINE.set(Some(now + BUDGET));
    extend_budget(now + Duration::from_secs(3), now + Duration::from_secs(23));
    assert!(!expired(now + Duration::from_secs(29)));
    assert!(expired(now + Duration::from_secs(30)));
    DEADLINE.set(None);
}

#[test]
fn quit_budget_is_shared() {
    let now = Instant::now();
    DEADLINE.set(Some(now + BUDGET));
    assert!(!expired(now + Duration::from_secs(9)));
    assert!(expired(now + Duration::from_secs(10)));
    DEADLINE.set(None);
}

impl Closing {
    fn next(mut self) {
        while let Some(id) = self.ids.next() {
            let Some(tab) = Tab::get(self.host.app_handle(), &id) else {
                continue;
            };
            if tab.window().label() != self.host.label() {
                continue;
            }
            if let Some(group) = &self.group {
                if !strip::groups::membership(&tab).is_some_and(|s| s.id == group.id) {
                    continue;
                }
            }
            if tab.sleeping() || tab.crashed() {
                self.remove(&tab);
                continue;
            }
            let current = tab.clone();
            return probe(&tab, move |result| {
                if belongs(&self.host, &id)
                    && (result == Outcome::Clean || warn(false))
                    && belongs(&self.host, &id)
                {
                    self.remove(&current);
                }
                self.next();
            });
        }
        if let Some(group) = self.group {
            strip::groups::finish_delete(&self.host, &group, self.urls)
        }
        finished();
    }

    fn remove(&mut self, tab: &Tab) {
        let item = crate::policy::closed_item(tab);
        if strip::close_inner(tab, self.group.is_none()).is_ok()
            && Tab::get(tab.app_handle(), tab.label()).is_none()
        {
            if let Some(item) = item {
                self.urls.push((item.url, item.color))
            }
        }
    }
}

#[test]
fn install_follows_quit_decision() {
    for allow in [false, true] {
        for native in [false, true] {
            assert!(begin_quit(false));
            if native {
                assert!(!begin_quit(true));
            }
            let mut calls = 0;
            let reply = decide_quit(allow, |value| {
                calls += 1;
                assert_eq!(value, i32::from(allow));
            });
            assert_eq!(reply, native);
            assert_eq!(calls, usize::from(!native));
            assert_eq!(approved(), allow);
            recover_quit(false, |_| {});
            assert_eq!(fp_quit_in_progress(), 0);
        }
    }
}

#[test]
fn refused_exit_releases_batch_and_stage() {
    assert!(begin_quit(true));
    RUNNING.set(true);
    assert!(decide_quit(true, |_| panic!()));
    assert!(approved());
    let mut cancelled = false;
    recover_quit(true, |value| cancelled = value == 0);
    assert!(cancelled && !RUNNING.get() && !approved());
    assert!(begin_quit(false));
    let mut cancellation = None;
    assert!(!decide_quit(false, |value| cancellation = Some(value)));
    assert_eq!(cancellation, Some(0));
    assert_eq!(fp_quit_in_progress(), 0);
}
