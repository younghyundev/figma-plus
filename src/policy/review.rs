use super::{pinned, scheduled, State};
use crate::{
    memory, session,
    strip::{self, Caption},
    Tab, Url,
};
use std::{
    collections::HashMap,
    ffi::{c_char, CString},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

const MIN_IDLE: Duration = Duration::from_secs(30 * 60);

fn document(w: &Tab) -> Option<Url> {
    if w.sleeping()
        || w.crashed()
        || w.downloading()
        || strip::is_home(w.label())
        || w.selected()
        || pinned(w.app_handle(), w.label())
        || scheduled(w)
    {
        return None;
    }
    let url = w.url().ok()?;
    session::document(&url)?;
    Some(url)
}

// A new address starts a fresh interval. Selection also resets it immediately
// in activate(), including visits shorter than the polling interval.
pub(super) fn observe(app: &AppHandle, now: Instant) {
    let mut next = HashMap::new();
    for w in Tab::all(app) {
        if let Some(url) = document(&w) {
            next.insert(w.label().to_owned(), (url, now));
        }
    }
    let state = app.state::<State>();
    let mut p = state.lock().unwrap();
    for (id, (url, start)) in &mut next {
        if let Some((previous, since)) = p.documents.get(id) {
            if previous == url {
                *start = *since;
            }
        }
    }
    p.documents = next;
}

struct Candidate {
    id: String,
    url: Url,
    since: Instant,
    name: CString,
    bytes: Option<u64>,
    shared: bool,
}

fn current(w: &Tab, now: Instant) -> Option<(Url, Instant)> {
    let url = document(w)?;
    let state = w.app_handle().state::<State>();
    let p = state.lock().unwrap();
    let (previous, since) = p.documents.get(w.label())?;
    (previous == &url && now.saturating_duration_since(*since) >= MIN_IDLE).then_some((url, *since))
}

fn collect(app: &AppHandle) -> Vec<Candidate> {
    let now = Instant::now();
    let mut counts = HashMap::new();
    let tabs: Vec<_> = Tab::all(app)
        .into_iter()
        .filter(|w| !w.sleeping() && !w.crashed())
        .map(|w| {
            let pid = memory::renderer(&w);
            if let Some(key) = pid {
                *counts.entry(key).or_insert(0usize) += 1;
            }
            (w, pid)
        })
        .collect();
    let mut rows = Vec::new();
    for (w, pid) in tabs {
        let Some((url, since)) = current(&w, now) else {
            continue;
        };
        let title = w.title().unwrap_or_default().replace(char::is_control, " ");
        let title = if title.trim().is_empty() {
            url.path()
        } else {
            title.trim()
        };
        rows.push(Candidate {
            id: w.label().to_owned(),
            url: url.clone(),
            since,
            name: CString::new(title).unwrap(),
            bytes: pid.and_then(memory::footprint),
            shared: pid.is_some_and(|key| counts[&key] > 1),
        });
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.bytes));
    rows
}

#[repr(C)]
struct Row {
    title: *const c_char,
    minutes: u64,
    mib: i64,
    shared: u8,
    selected: u8,
}
extern "C" {
    fn fp_review(rows: *mut Row, count: usize, test: i32) -> i32;
}

fn eligible(app: &AppHandle, candidate: &Candidate) -> Option<Tab> {
    let w = Tab::get(app, &candidate.id)?;
    let (url, since) = current(&w, Instant::now())?;
    (url == candidate.url && since == candidate.since && w.can_sleep(&url)).then_some(w)
}

fn review(candidates: Vec<Candidate>, test: i32) -> Option<Vec<Candidate>> {
    let mut rows: Vec<_> = candidates
        .iter()
        .map(|c| Row {
            title: c.name.as_ptr(),
            minutes: c.since.elapsed().as_secs() / 60,
            mib: c.bytes.map_or(-1, |n| (n >> 20) as i64),
            shared: c.shared.into(),
            selected: 0,
        })
        .collect();
    // The modal uses these title pointers synchronously and writes only selection flags.
    if unsafe { fp_review(rows.as_mut_ptr(), rows.len(), test) } != 1 {
        return None;
    }
    Some(
        candidates
            .into_iter()
            .zip(rows)
            .filter_map(|(c, row)| (row.selected == 1).then_some(c))
            .collect(),
    )
}

fn apply(
    app: AppHandle,
    mut selected: std::vec::IntoIter<Candidate>,
    slept: usize,
    done: Box<dyn FnOnce(usize) + Send>,
) {
    for c in selected.by_ref() {
        if let Some(w) = eligible(&app, &c) {
            return w.sleep(&c.url, move |ok| {
                if ok {
                    app.state::<State>().lock().unwrap().documents.remove(&c.id);
                }
                apply(app, selected, slept + usize::from(ok), done)
            });
        }
    }
    done(slept)
}

pub fn show(app: &AppHandle) {
    if let Some(selected) = review(collect(app), 0) {
        let chosen = selected.len();
        let app = app.clone();
        apply(
            app.clone(),
            selected.into_iter(),
            0,
            Box::new(move |slept| {
                memory::refresh(&app);
                if slept < chosen {
                    let message = format!(
                        "{slept} of {chosen} tabs are asleep. Changed or unavailable tabs were skipped."
                    );
                    memory::alert("Deep Sleep", &message, &["OK"]);
                }
            }),
        );
    }
}

pub fn smoke(app: &AppHandle, tab: &Tab, done: impl FnOnce() + Send + 'static) {
    let now = Instant::now();
    observe(app, now);
    assert!(current(tab, now + MIN_IDLE - Duration::from_secs(1)).is_none());
    assert!(current(tab, now + MIN_IDLE).is_some());
    let age = || {
        app.state::<State>().lock().unwrap().documents.clear();
        observe(app, Instant::now() - MIN_IDLE);
        collect(app)
    };
    let mut candidates = age();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].id, tab.label());
    assert!(review(age(), 1).is_none());
    candidates = age();
    assert!(!tab.sleeping());
    super::pin(tab, true);
    assert!(eligible(app, &candidates[0]).is_none());
    super::pin(tab, false);
    assert!(eligible(app, &candidates[0]).is_none());
    candidates = age();
    candidates[0].url.set_fragment(Some("changed"));
    assert!(eligible(app, &candidates[0]).is_none());
    let mut batch = age();
    batch.push(candidates.remove(0));
    batch.swap(0, 1);
    let selected = review(batch, 3).unwrap();
    assert_eq!(selected.len(), 1);
    apply(
        app.clone(),
        selected.into_iter(),
        0,
        Box::new(move |slept| {
            assert_eq!(slept, 1);
            eprintln!("Inactive document review, cancel, revalidation and approved sleep OK");
            done();
        }),
    );
}
