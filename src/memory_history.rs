use crate::{session, Tab, Url};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    time::Duration,
};
use tauri::AppHandle;

const DAY: u64 = 1440;
const LIMIT: usize = 200;
const SLOTS: usize = 144;
pub(crate) type Reading = (Url, String, i32, Option<u64>);
type History = BTreeMap<String, Document>;

thread_local! {
    static HISTORY: RefCell<History> = RefCell::default();
}

#[derive(Default)]
struct Minute {
    sum: u64,
    count: u32,
    peak: u64,
    peak_shared: bool,
    shared: bool,
}

#[derive(Default)]
struct Document {
    last: Duration,
    title: String,
    current: Option<(u64, bool)>,
    minutes: BTreeMap<u64, Minute>,
}

// Darwin's CLOCK_MONOTONIC includes time asleep and ignores wall-clock changes.
fn now() -> Duration {
    clock(|id| {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(unsafe { libc::clock_gettime(id, &mut ts) }, 0);
        Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
    })
}

fn clock(read: impl FnOnce(libc::clockid_t) -> Duration) -> Duration {
    read(libc::CLOCK_MONOTONIC)
}

fn prune(history: &mut History, time: u64) {
    history.retain(|_, doc| {
        while doc
            .minutes
            .first_key_value()
            .is_some_and(|(&t, _)| t + DAY <= time)
        {
            doc.minutes.pop_first();
        }
        !doc.minutes.is_empty()
    });
}

fn update(history: &mut History, stamp: Duration, readings: Vec<Reading>, shared: &HashSet<i32>) {
    let time = stamp.as_secs() / 60;
    prune(history, time);
    for doc in history.values_mut() {
        doc.current = None;
    }
    for (url, title, pid, bytes) in readings {
        let Some(key) = session::identity(&url) else {
            continue;
        };
        let Some(bytes) = bytes else {
            if let Some(doc) = history.get_mut(&key) {
                doc.title = title;
            }
            continue;
        };
        let doc = history.entry(key).or_default();
        doc.title = title;
        let shared = shared.contains(&pid);
        doc.last = stamp;
        doc.current = Some((bytes, shared));
        let bin = doc.minutes.entry(time).or_default();
        bin.sum += bytes;
        bin.count += 1;
        bin.shared |= shared;
        if bytes > bin.peak {
            bin.peak = bytes;
            bin.peak_shared = shared;
        } else if bytes == bin.peak {
            bin.peak_shared |= shared;
        }
    }
    while history.len() > LIMIT {
        let oldest = history
            .iter()
            .min_by_key(|(_, doc)| doc.last)
            .unwrap()
            .0
            .clone();
        history.remove(&oldest);
    }
}

impl Document {
    fn row(&self, key: &str, time: u64) -> Value {
        let mut sum = 0;
        let mut count = 0;
        let mut points = vec![None::<u64>; SLOTS];
        let mut peak = (0, false);
        let mut shared = false;
        for (&t, bin) in &self.minutes {
            sum += bin.sum;
            count += u64::from(bin.count);
            shared |= bin.shared;
            peak = peak.max((bin.peak, bin.peak_shared));
            let slot = ((DAY - 1 - (time - t)) * SLOTS as u64 / DAY) as usize;
            points[slot] = points[slot].max(Some(bin.peak));
        }
        json!({
            "key": key, "title": self.title,
            "current": self.current.map_or(-1, |v| v.0 as i64),
            "currentShared": self.current.is_some_and(|v| v.1),
            "peak": peak.0, "peakShared": peak.1,
            "average": sum/count, "averageShared": shared,
            "points": points
        })
    }
}

extern "C" {
    fn fp_history_korean() -> bool;
    #[cfg(not(test))]
    fn fp_history_open() -> bool;
    fn fp_history_render(data: *const u8, len: usize, show: bool);
    fn fp_history_smoke() -> bool;
    #[cfg(test)]
    fn fp_history_sort_test() -> bool;
}

pub fn buttons() -> [&'static str; 3] {
    [
        "OK",
        "Review Inactive Tabs…",
        if unsafe { fp_history_korean() } {
            "기록 보기…"
        } else {
            "View History…"
        },
    ]
}

// AppKit consumes the buffer synchronously, outside the thread-local borrow.
fn render(time: u64, show: bool) {
    let data = HISTORY.with_borrow(|history| {
        let rows: Vec<_> = history
            .iter()
            .map(|(key, doc)| doc.row(key, time))
            .collect();
        serde_json::to_vec(&rows).unwrap()
    });
    unsafe { fp_history_render(data.as_ptr(), data.len(), show) }
}

pub fn record(readings: Vec<Reading>, shared: &HashSet<i32>) {
    let time = now();
    HISTORY.with_borrow_mut(|h| update(h, time, readings, shared));
    #[cfg(not(test))]
    if unsafe { fp_history_open() } {
        render(time.as_secs() / 60, false);
    }
}

#[no_mangle]
extern "C" fn fp_history_became_visible() {
    let time = now().as_secs() / 60;
    HISTORY.with_borrow_mut(|h| prune(h, time));
    render(time, false);
}

pub fn show(app: &AppHandle) {
    // Tabs can close or sleep while the modal alert is up.
    let live: HashSet<_> = Tab::all(app)
        .into_iter()
        .filter(|w| !w.sleeping() && !w.crashed())
        .filter_map(|w| session::identity(&w.url().ok()?))
        .collect();
    let time = now().as_secs() / 60;
    HISTORY.with_borrow_mut(|h| {
        prune(h, time);
        for (key, doc) in h {
            if !live.contains(key) {
                doc.current = None;
            }
        }
    });
    render(time, true);
}

pub fn smoke(app: &AppHandle) {
    let labels = buttons();
    assert_eq!(&labels[..2], &["OK", "Review Inactive Tabs…"]);
    assert!(matches!(labels[2], "기록 보기…" | "View History…"));
    show(app);
    assert!(unsafe { fp_history_smoke() });
}

#[cfg(test)]
pub(crate) fn assert_shortcut_history() {
    HISTORY.with_borrow(|h| {
        let doc = &h["https://www.figma.com/design/A"];
        let row = doc.row("A", now().as_secs() / 60);
        assert_eq!(row["current"], 20);
        assert_eq!(row["average"], 20);
        assert_eq!(row["peak"], 20);
        assert_eq!(doc.minutes.values().map(|m| m.count).sum::<u32>(), 2);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn update(h: &mut History, minute: u64, readings: Vec<Reading>, shared: &HashSet<i32>) {
        super::update(h, Duration::from_secs(minute * 60), readings, shared);
    }

    #[test]
    fn wall_clock_rollback_preserves_minutes() {
        let mut h = History::new();
        for (elapsed, wall) in [(60, 600), (120, 300)] {
            let stamp = clock(|id| {
                Duration::from_secs(if id == libc::CLOCK_MONOTONIC {
                    elapsed
                } else {
                    wall
                })
            });
            super::update(
                &mut h,
                stamp,
                vec![sample("design/A", elapsed)],
                &HashSet::new(),
            );
        }
        assert_eq!(
            h.values()
                .next()
                .unwrap()
                .minutes
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [1, 2]
        );
    }

    #[test]
    fn evicts_least_recent_measurement_even_in_same_minute() {
        let mut h = History::new();
        for i in (0..=LIMIT).rev() {
            super::update(
                &mut h,
                Duration::from_millis((LIMIT - i) as u64),
                vec![sample(&format!("design/F{i}"), 1)],
                &HashSet::new(),
            );
        }
        assert_eq!(h.len(), LIMIT);
        assert!(!h.contains_key(&format!("https://www.figma.com/design/F{LIMIT}")));
    }

    #[test]
    fn ten_minute_peaks() {
        let mut h = History::new();
        for (t, n) in [(1, 5), (10, 9), (11, 8), (20, 1)] {
            update(&mut h, t, vec![sample("design/A", n)], &HashSet::new());
        }
        let row = h.values().next().unwrap().row("A", 20);
        let points = row["points"].as_array().unwrap();
        assert_eq!(points.len(), 144);
        assert_eq!(&points[141..], &[Value::Null, json!(9), json!(8)]);
    }

    fn sample(path: &str, bytes: u64) -> Reading {
        (
            Url::parse(&format!("https://www.figma.com/{path}")).unwrap(),
            path.into(),
            1,
            Some(bytes),
        )
    }

    #[test]
    fn minute_peak_and_weighted_average() {
        let mut h = History::new();
        for (time, n) in [(1, 10), (1, 20), (2, 60)] {
            update(&mut h, time, vec![sample("design/A", n)], &HashSet::new());
        }
        let doc = h.values().next().unwrap();
        assert_eq!(doc.minutes[&1].count, 2);
        let row = doc.row("A", 2);
        assert_eq!(row["points"][143], 60);
        assert_eq!(row["average"], 30);
        assert_eq!(row["peak"], 60);
    }

    #[test]
    fn expires_minutes_and_empty_documents() {
        let mut h = History::new();
        update(
            &mut h,
            1,
            vec![sample("design/A", 90), sample("board/B", 50)],
            &HashSet::new(),
        );
        update(&mut h, 2, vec![sample("design/A", 20)], &HashSet::new());
        prune(&mut h, DAY);
        assert_eq!(h.len(), 2);
        prune(&mut h, DAY + 1);
        assert_eq!(h.len(), 1);
        assert_eq!(h.values().next().unwrap().row("A", DAY + 1)["peak"], 20);
        prune(&mut h, DAY + 2);
        assert!(h.is_empty());
    }

    #[test]
    fn sleeping_gap_and_reopened_document() {
        let mut h = History::new();
        update(
            &mut h,
            1,
            vec![sample("design/A/Old?node-id=1", 5)],
            &HashSet::new(),
        );
        update(&mut h, 2, vec![], &HashSet::new());
        assert!(h.values().next().unwrap().current.is_none());
        update(&mut h, 21, vec![sample("design/A/New", 7)], &HashSet::new());
        assert_eq!(h.len(), 1);
        let row = h.values().next().unwrap().row("A", 21);
        assert_eq!(row["points"][141], 5);
        assert!(row["points"][142].is_null());
        assert_eq!(row["points"][143], 7);
        assert_eq!(row["title"], "design/A/New");
    }

    #[test]
    fn file_and_design_share_history() {
        let mut h = History::new();
        update(&mut h, 1, vec![sample("file/A", 90)], &HashSet::new());
        update(&mut h, 2, vec![sample("design/A", 30)], &HashSet::new());
        assert_eq!(h.len(), 1);
        let row = h["https://www.figma.com/design/A"].row("A", 2);
        assert_eq!(row["current"], 30);
        assert_eq!(row["peak"], 90);
        assert_eq!(row["average"], 60);
    }

    #[test]
    fn ignores_non_documents() {
        let mut h = History::new();
        update(
            &mut h,
            1,
            vec![sample("files/", 10), sample("desktop_new_tab", 20)],
            &HashSet::new(),
        );
        assert!(h.is_empty());
    }

    #[test]
    fn shared_peak_survives_private_reading() {
        let mut h = History::new();
        update(
            &mut h,
            1,
            vec![sample("design/A", 20), sample("board/B", 20)],
            &HashSet::from([1]),
        );
        assert!(h.values().all(|d| d.current == Some((20, true))));
        update(&mut h, 1, vec![sample("design/A", 10)], &HashSet::new());
        let row = h["https://www.figma.com/design/A"].row("A", 1);
        assert_eq!(row["peakShared"], true);
        assert_eq!(row["averageShared"], true);
        assert_eq!(row["currentShared"], false);
    }

    #[test]
    fn native_sort_order() {
        assert!(unsafe { fp_history_sort_test() });
    }
}
