use super::files::Temp;
use crate::Url;
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

pub(super) type Key = (String, Url);
#[derive(Default)]
struct Batch {
    remaining: usize,
    failed: bool,
}
pub(super) enum Choice {
    Waiting,
    Showing(u64),
    Cancel,
    Save(PathBuf),
    WebP(PathBuf),
}
pub(super) struct Job {
    pub(super) key: Key,
    pub(super) tab: String,
    pub(super) private: bool,
    pub(super) retry: Option<(PathBuf, bool)>,
    pub(super) temp: Temp,
    pub(super) name: String,
    pub(super) choice: Choice,
    pub(super) finished: bool,
}

#[derive(Default)]
pub(crate) struct Downloads(pub(super) Mutex<Queue>);
#[derive(Default)]
pub(super) struct Queue {
    batches: HashMap<Key, Batch>,
    pub(super) jobs: Vec<Job>,
    sheets: HashMap<Option<String>, u64>,
    ticket: u64,
}

pub(super) struct Sheet {
    pub(super) host: Option<String>,
    pub(super) ticket: u64,
    pub(super) tab: String,
    pub(super) name: String,
    pub(super) private: bool,
    pub(super) retry: Option<(PathBuf, bool)>,
}

impl Queue {
    pub(super) fn start(&mut self, job: Job) {
        self.batches.entry(job.key.clone()).or_default().remaining += 1;
        self.jobs.push(job);
    }

    // A Finished event has no path. Release a whole overlapping group together.
    pub(super) fn finish(&mut self, key: &Key, success: bool) -> bool {
        let Some(batch) = self.batches.get_mut(key) else {
            return true;
        };
        batch.failed |= !success;
        batch.remaining -= 1;
        if batch.remaining != 0 {
            return true;
        }
        let failed = batch.failed;
        self.batches.remove(key);
        if failed {
            return !self.remove_pending(|job| &job.key == key);
        }
        for job in &mut self.jobs {
            if &job.key == key {
                job.finished = true;
            }
        }
        true
    }

    // Return true only when a result the user still wanted was lost.
    fn remove_pending(&mut self, matches: impl Fn(&Job) -> bool) -> bool {
        let mut lost = false;
        self.jobs.retain(|job| {
            if job.finished || !matches(job) {
                return true;
            }
            lost |= !matches!(job.choice, Choice::Cancel);
            false
        });
        lost
    }

    pub(super) fn discard(&mut self, label: &str) -> bool {
        self.batches.retain(|(view, _), _| view != label);
        self.remove_pending(|job| job.key.0 == label)
    }

    pub(super) fn ready(&mut self) -> Vec<Job> {
        self.jobs
            .extract_if(.., |j| {
                j.finished && matches!(j.choice, Choice::Cancel | Choice::Save(_) | Choice::WebP(_))
            })
            .collect()
    }

    pub(super) fn next(&mut self, resolve: impl Fn(&str) -> Option<String>) -> Option<Sheet> {
        for job in &mut self.jobs {
            if !matches!(job.choice, Choice::Waiting) {
                continue;
            }
            let host = resolve(&job.tab);
            if self.sheets.contains_key(&host) {
                continue;
            }
            self.ticket += 1;
            self.sheets.insert(host.clone(), self.ticket);
            job.choice = Choice::Showing(self.ticket);
            return Some(Sheet {
                host,
                ticket: self.ticket,
                tab: job.tab.clone(),
                name: job.name.clone(),
                private: job.private,
                retry: job.retry.clone(),
            });
        }
        None
    }

    fn showing(&mut self, ticket: u64) -> Option<&mut Job> {
        self.jobs
            .iter_mut()
            .find(|j| matches!(j.choice, Choice::Showing(id) if id == ticket))
    }

    pub(super) fn release(&mut self, sheet: &Sheet) -> Option<&mut Job> {
        if self.sheets.get(&sheet.host) != Some(&sheet.ticket) {
            return None;
        }
        self.sheets.remove(&sheet.host);
        self.showing(sheet.ticket)
    }

    pub(super) fn orphaned(&mut self) -> Vec<u64> {
        self.sheets
            .extract_if(|_, ticket| {
                !self
                    .jobs
                    .iter()
                    .any(|j| matches!(j.choice, Choice::Showing(id) if id == *ticket))
            })
            .map(|(_, ticket)| ticket)
            .collect()
    }

    pub(super) fn close(&mut self, host: &str) -> Option<u64> {
        let ticket = self.sheets.remove(&Some(host.into()))?;
        if let Some(job) = self.showing(ticket) {
            job.choice = Choice::Waiting;
        }
        Some(ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        files::{publish, temporary},
        job, Smoke,
    };
    use super::*;
    use std::fs;

    #[test]
    fn blobs_finish_in_reverse_order() {
        let smoke = Smoke::new(true).unwrap();
        let path = smoke.0.as_ref().unwrap();
        let mut q = Queue::default();
        let mut keys = Vec::new();
        let zip = super::super::smoke::fixture_zip();
        for (name, bytes) in [
            ("convert.zip", zip.as_slice()),
            ("fixture.txt", b"figma-plus".as_slice()),
            ("fixture-2.txt", b"figma-plus-2"),
            ("original.png", include_bytes!("fixture.png")),
            ("original.jpg", include_bytes!("fixture.jpg")),
            ("convert-png.png", include_bytes!("fixture.png")),
            ("convert-jpg.jpg", include_bytes!("fixture.jpg")),
        ] {
            let mut item = job("a", Smoke::fixture_choice(path, name).unwrap());
            item.name = name.into();
            item.key.1 = Url::parse(&format!("blob:https://figma.com/{name}")).unwrap();
            fs::write(&item.temp.0, bytes).unwrap();
            keys.push(item.key.clone());
            q.start(item);
        }
        for key in keys.into_iter().rev() {
            assert!(q.finish(&key, true));
            let ready = q.ready();
            assert_eq!(ready.len(), 1);
            assert_eq!(ready[0].key, key);
            super::super::save(&ready[0]).unwrap();
        }
        smoke.check();
    }

    #[test]
    fn both_orders_and_cancel() {
        let mut q = Queue::default();
        let target = temporary(&std::env::temp_dir()).unwrap();
        for first in [true, false] {
            let j = job("a", Choice::Waiting);
            let key = j.key.clone();
            fs::write(&j.temp.0, "new").unwrap();
            fs::write(&target, "old").unwrap();
            q.start(j);
            if first {
                assert!(q.finish(&key, true));
            }
            assert!(q.ready().is_empty());
            q.jobs[0].choice = Choice::Save(target.clone());
            if !first {
                assert!(q.ready().is_empty());
                assert!(q.finish(&key, true));
            }
            let ready = q.ready();
            assert_eq!(ready.len(), 1);
            publish(&ready[0].temp.0, &target).unwrap();
            assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        }
        let j = job("a", Choice::Cancel);
        let key = j.key.clone();
        let path = j.temp.0.clone();
        fs::write(&path, "data").unwrap();
        q.start(j);
        assert!(q.ready().is_empty());
        q.finish(&key, true);
        drop(q.ready());
        assert!(!path.exists());
        fs::remove_file(target).unwrap();
    }

    #[test]
    fn overlapping_downloads() {
        for success in [false, true] {
            let mut q = Queue::default();
            let a = job("a", Choice::Cancel);
            let key = a.key.clone();
            let path = a.temp.0.clone();
            fs::write(&path, "partial").unwrap();
            q.start(a);
            q.start(job("a", Choice::Save(path.clone())));
            assert_ne!(q.jobs[0].temp.0, q.jobs[1].temp.0);
            assert!(q.finish(&key, success));
            assert!(q.ready().is_empty());
            assert_eq!(q.finish(&key, true), success);
            assert_eq!(q.ready().len(), if success { 2 } else { 0 });
            assert!(!path.exists());
        }
    }

    #[test]
    fn discard_only_departing_view() {
        let mut q = Queue::default();
        let a = job("a", Choice::Waiting);
        let key = a.key.clone();
        q.start(a);
        q.start(job("a", Choice::Waiting));
        q.start(job("b", Choice::Waiting));
        let token = q.jobs[0].temp.0.clone();
        let sheet = q.next(|_| Some("window".into())).unwrap();
        assert!(q.next(|_| Some("window".into())).is_none());
        fs::write(&token, "partial").unwrap();
        assert!(q.discard("a"));
        assert!(!q.discard("a"));
        assert!(!token.parent().unwrap().exists());
        assert!(q.finish(&key, false));
        assert_eq!(q.jobs.len(), 1);
        assert_ne!(q.jobs[0].temp.0, token);
        assert_eq!(q.orphaned(), vec![sheet.ticket]);
        assert!(q.release(&sheet).is_none());
        assert!(q.next(|_| Some("window".into())).is_some());
        assert_eq!(q.jobs[0].key.0, "b");
    }

    #[test]
    fn discard_keeps_finished_sheets_and_files() {
        let mut q = Queue::default();
        let first = job("a", Choice::Waiting);
        let key = first.key.clone();
        let path = first.temp.0.clone();
        fs::write(&path, "done").unwrap();
        q.start(first);
        q.start(job("a", Choice::Waiting));
        let sheet = q.next(|_| Some("old".into())).unwrap();
        assert!(q.finish(&key, true));
        assert!(q.finish(&key, true));
        assert!(!q.discard("a"));
        q.start(job("a", Choice::Waiting));
        assert!(q.discard("a"));
        assert_eq!(q.jobs.len(), 2);
        assert!(q.orphaned().is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "done");
        q.release(&sheet).unwrap().choice = Choice::Save(path);
        assert_eq!(q.ready().len(), 1);
        assert!(q.next(|_| None).is_some());
    }

    #[test]
    fn cancelled_transfers_are_silent() {
        for discard in [true, false] {
            let mut q = Queue::default();
            let j = job("a", Choice::Cancel);
            let key = j.key.clone();
            let path = j.temp.0.clone();
            fs::write(&path, "partial").unwrap();
            q.start(j);
            if discard {
                assert!(!q.discard("a"));
            } else {
                assert!(q.finish(&key, false));
            }
            assert!(q.jobs.is_empty());
            assert!(!path.exists());
        }
    }

    #[test]
    fn moving_tab_uses_new_window_and_ignores_stale_reply() {
        let mut q = Queue::default();
        q.start(job("a", Choice::Waiting));
        let mut moved = job("b", Choice::Waiting);
        moved.tab = "moved".into();
        q.start(moved);
        let old = q.next(|_| Some("old".into())).unwrap();
        assert!(q.next(|_| Some("old".into())).is_none());
        let new = q
            .next(|tab| {
                assert_eq!(tab, "moved");
                Some("new".into())
            })
            .unwrap();
        assert_eq!(new.host.as_deref(), Some("new"));
        assert_eq!(q.close("old"), Some(old.ticket));
        assert!(q.next(|_| Some("new".into())).is_none());
        let replacement = q.next(|_| Some("old".into())).unwrap();
        assert!(q.release(&old).is_none());
        assert!(q.release(&replacement).is_some());
        assert!(q.release(&new).is_some());
    }
}
