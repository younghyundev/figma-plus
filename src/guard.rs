//! Serialize protected requests on the AppKit thread. Never hold a queue borrow
//! across a WebKit call or a continuation (either can re-enter the app).
use super::{Caption, Outcome, Reply, Tab, Url};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ffi::{c_char, c_void, CString},
};

extern "C" {
    fn fp_request(
        web: *mut c_void,
        target: *const c_char,
        context: *mut c_void,
        reply: extern "C" fn(*mut c_void, i32),
    );
    fn fp_guard_closed(web: *mut c_void);
}

pub fn closed(view: &tauri::Webview) {
    let _ = view.with_webview(|web| unsafe { fp_guard_closed(web.inner().cast()) });
}

enum Request {
    Probe(Reply),
    Window(Reply),
    Quit(u64, Reply),
    Navigate(Option<Url>),
}

#[derive(Default)]
struct Queue {
    original: Option<Url>,
    listeners: Vec<Reply>,
    waiting: VecDeque<Request>,
    expired: bool,
}

impl Queue {
    fn take_listeners(&mut self, expired: bool) -> Vec<Reply> {
        self.expired = expired;
        if !expired {
            self.original = None;
        }
        let mut listeners = std::mem::take(&mut self.listeners);
        if expired {
            let mut pending = VecDeque::new();
            for request in self.waiting.drain(..) {
                match request {
                    Request::Window(done) | Request::Quit(_, done) => listeners.push(done),
                    other => pending.push_back(other),
                }
            }
            self.waiting = pending;
        }
        listeners
    }

    fn enqueue(&mut self, request: Request) {
        match request {
            Request::Probe(done) | Request::Window(done) | Request::Quit(_, done)
                if self.original.is_some() && !self.expired && self.waiting.is_empty() =>
            {
                self.listeners.push(done)
            }
            other => self.waiting.push_back(other),
        }
    }
}

thread_local! {
    static QUEUES:RefCell<HashMap<String,Queue>> = RefCell::default();
}

pub fn original(tab: &Tab) -> Option<Url> {
    QUEUES.with_borrow(|map| map.get(tab.label())?.original.clone())
}

pub fn navigate(tab: &Tab, target: Option<Url>) {
    submit(tab, Request::Navigate(target))
}

pub fn probe(tab: &Tab, done: impl FnOnce(Outcome) + Send + 'static) {
    submit(tab, Request::Probe(Box::new(done)))
}

pub(super) fn window_probe(tab: &Tab, done: Reply) {
    submit(tab, Request::Window(done))
}

pub(super) fn quit_probe(tab: &Tab, token: u64, done: impl FnOnce(Outcome) + Send + 'static) {
    submit(tab, Request::Quit(token, Box::new(done)))
}

fn submit(tab: &Tab, request: Request) {
    if QUEUES.with_borrow(|map| map.get(tab.label()).is_some_and(|q| q.expired)) {
        match request {
            Request::Window(done) | Request::Quit(_, done) => return done(Outcome::Unknown),
            _ => {}
        }
    }
    let first = QUEUES.with_borrow_mut(|map| {
        if let Some(q) = map.get_mut(tab.label()) {
            q.enqueue(request);
            None
        } else {
            map.insert(tab.label().into(), Queue::default());
            Some(request)
        }
    });
    if let Some(first) = first {
        start(tab, first);
    }
}

fn advance(tab: &Tab) {
    let next = QUEUES.with_borrow_mut(|map| {
        let q = map.get_mut(tab.label())?;
        q.original = None;
        q.expired = false;
        let next = q.waiting.pop_front();
        if next.is_none() {
            map.remove(tab.label());
        }
        next
    });
    if let Some(next) = next {
        start(tab, next);
    }
}

struct Context {
    tab: Tab,
    label: String,
    original: Option<Url>,
}

fn notify(tab: &Tab, result: Outcome, expired: bool) {
    let listeners = QUEUES.with_borrow_mut(|map| {
        let q = map.get_mut(tab.label()).unwrap();
        q.take_listeners(expired)
    });
    for reply in listeners {
        reply(result);
    }
}

// TimedOut keeps the guard. Retired releases the queue immediately, but
// the navigation owns the context until exactly one LateBlank or Released.
extern "C" fn completed(raw: *mut c_void, value: i32) {
    let ptr = raw.cast::<Context>();
    if value == 3 || value == 4 {
        let tab = unsafe { (*ptr).tab.clone() };
        if value == 3 {
            return notify(&tab, Outcome::Unknown, true);
        }
        notify(&tab, Outcome::Unsaved, false);
        return advance(&tab);
    }
    let Context {
        tab,
        label,
        original,
    } = *unsafe { Box::from_raw(ptr) };
    if value == 6 {
        return;
    }
    let retired = value == 5;
    if let Some(url) = original {
        let late = retired || QUEUES.with_borrow(|map| map[tab.label()].expired);
        let result = probe_result(value, url, |target| {
            if tab.downloading() {
                // Keep the exporting renderer alive even if blank already committed.
                if let Some(view) = tab.view().ok().filter(|v| v.label() == label) {
                    let _ = view.navigate(target);
                }
                return false;
            }
            tab.park(&label, target).is_ok()
        });
        if late && result == Outcome::Clean && tab.selected() {
            let _ = crate::strip::restore(&tab);
        }
        if !retired {
            notify(&tab, result, false);
        }
    }
    if !retired {
        advance(&tab);
    }
}

fn probe_result(value: i32, url: Url, park: impl FnOnce(Url) -> bool) -> Outcome {
    match value {
        v if matches!(v, 1 | 5) && park(crate::tab::sleep_address(&url).unwrap_or(url)) => {
            Outcome::Clean
        }
        2 => Outcome::Unsaved,
        _ => Outcome::Unknown,
    }
}

#[test]
fn late_commit_still_parks_original_document() {
    let url = Url::parse("https://www.figma.com/design/A/Name?node-id=1-2").unwrap();
    let mut parked = None;
    assert_eq!(
        probe_result(5, url.clone(), |target| {
            parked = Some(target);
            true
        }),
        Outcome::Clean
    );
    assert_eq!(parked, Some(url));
}

fn start(tab: &Tab, request: Request) {
    let mut target = None;
    let mut script = None;
    match request {
        Request::Quit(token, _)
            if !super::WATCH.with_borrow(|slot| slot.as_ref().is_some_and(|v| v.0 == token)) =>
        {
            return advance(tab)
        }
        Request::Probe(done) | Request::Window(done) | Request::Quit(_, done) => {
            if tab.sleeping() || tab.crashed() {
                done(Outcome::Clean);
                return advance(tab);
            }
            let Some(url) = tab
                .url()
                .ok()
                .filter(crate::allowed)
                .or_else(|| tab.original_url().ok())
            else {
                done(Outcome::Unknown);
                return advance(tab);
            };
            QUEUES.with_borrow_mut(|map| {
                let q = map.get_mut(tab.label()).unwrap();
                q.original = Some(url);
                q.listeners.push(done);
            });
        }
        Request::Navigate(node) => {
            if tab.sleeping() {
                if let Some(url) = node.as_ref() {
                    tab.retarget_unloaded(url);
                }
                if tab.selected() {
                    let _ = crate::strip::restore(tab);
                } else {
                    let _ = tab.wake_for_reload().and_then(|v| v.hide());
                }
                return advance(tab);
            }
            if let Some(url) = node {
                if !tab
                    .url()
                    .is_ok_and(|current| crate::node_link::should_move(&current, &url))
                {
                    return advance(tab);
                }
                script = Some(CString::new(crate::node_link::script(&url)).unwrap());
                target = Some(CString::new(url.as_str()).unwrap());
            } else {
                target = Some(CString::default());
            }
        }
    }
    let Ok(view) = tab.view() else {
        notify(tab, Outcome::Unknown, false);
        return advance(tab);
    };
    let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(Box::new(Context {
        tab: tab.clone(),
        label: view.label().into(),
        original: original(tab),
    }))));
    let inner = slot.clone();
    let _ = view.with_webview(move |web| unsafe {
        let raw = web.inner().cast();
        let address = target.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
        if script
            .is_some_and(|js| crate::node_link::fp_node_special(raw, address, js.as_ptr()) != 0)
        {
            return;
        }
        if let Some(ctx) = inner.lock().unwrap().take() {
            fp_request(raw, address, Box::into_raw(ctx).cast(), completed);
        }
    });
    let missed = slot.lock().unwrap().take();
    if let Some(ctx) = missed {
        completed(Box::into_raw(ctx).cast(), 0);
    }
}

#[test]
fn second_probe_waits_for_same_result() {
    let mut q = Queue {
        original: Some(Url::parse(crate::HOME).unwrap()),
        ..Queue::default()
    };
    let (tx, rx) = std::sync::mpsc::channel();
    for _ in 0..2 {
        let tx = tx.clone();
        q.enqueue(Request::Probe(Box::new(move |out| tx.send(out).unwrap())));
    }
    assert!(rx.try_recv().is_err());
    for done in q.listeners {
        done(Outcome::Unsaved);
    }
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [Outcome::Unsaved; 2]);
}

#[test]
fn denial_releases_original_and_queued_close() {
    let mut q = Queue {
        original: Some(Url::parse(crate::HOME).unwrap()),
        ..Queue::default()
    };
    q.enqueue(Request::Probe(Box::new(|_| {})));
    assert_eq!(q.take_listeners(false).len(), 1);
    assert!(q.original.is_none() && !q.expired);
    q.enqueue(Request::Probe(Box::new(|_| {})));
    assert!(matches!(q.waiting.pop_front(), Some(Request::Probe(_))));
}

#[test]
fn timeout_releases_waiting_window_and_quit() {
    let mut q = Queue::default();
    q.enqueue(Request::Navigate(None));
    q.enqueue(Request::Window(Box::new(|_| {})));
    q.enqueue(Request::Quit(1, Box::new(|_| {})));
    assert_eq!(q.take_listeners(true).len(), 2);
    assert_eq!(q.waiting.len(), 1);
}
