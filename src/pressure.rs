use crate::{desktop, policy, session, strip, strip::Caption, AppHandle, Tab};
use std::{
    ffi::{c_char, c_ulong, CStr},
    sync::Mutex,
};

extern "C" {
    // native.m: the system memory pressure source, shared with preload.
    fn fp_pressure_episodes(episodes: *mut c_ulong) -> i32;
}

// What decides whether a tab can be named in the notice.
#[derive(Clone, Copy, Default)]
struct Facts {
    home: bool,
    sleeping: bool,
    crashed: bool,
    hidden: bool,
    document: bool,
    pinned: bool,
    scheduled: bool,
}

impl Facts {
    fn of(tab: &Tab) -> Self {
        Self {
            home: strip::is_home(tab.label()),
            sleeping: tab.sleeping(),
            crashed: tab.crashed(),
            hidden: crate::preload::hidden(tab),
            document: tab
                .url()
                .ok()
                .and_then(|url| session::document(&url))
                .is_some(),
            pinned: policy::pinned(tab.app_handle(), tab.label()),
            scheduled: policy::scheduled(tab),
        }
    }

    // As for RAM warnings, a live document that is not Home. It must also be
    // unpinned and without a sleep timer, so Sleep opens the sync question
    // of policy::sleep_document instead of a refusal.
    fn eligible(self) -> bool {
        !self.home
            && !self.sleeping
            && !self.crashed
            && !self.hidden
            && self.document
            && !self.pinned
            && !self.scheduled
    }
}

#[derive(Clone)]
struct Row<'a> {
    id: &'a str,
    bytes: Option<u64>,
    eligible: bool,
    selected: bool,
}

impl<'a> Row<'a> {
    fn new(id: &'a str, facts: Facts, bytes: Option<u64>, selected: bool) -> Self {
        Self {
            id,
            bytes,
            eligible: facts.eligible(),
            selected,
        }
    }
}

// The heaviest eligible tab; heavier tabs that are not eligible are skipped.
// A shared WebContent process reads the same for each of its tabs; the
// selected one, then the first, wins.
fn heaviest<'a>(rows: &[Row<'a>]) -> Option<(&'a str, u64)> {
    rows.iter()
        .rev()
        .filter(|row| row.eligible)
        .filter_map(|row| Some((row, row.bytes?)))
        .max_by_key(|(row, bytes)| (*bytes, row.selected))
        .map(|(row, bytes)| (row.id, bytes))
}

// Same name rule as RAM warnings: the alias if set, otherwise the title.
fn name(title: String, alias: Option<String>) -> String {
    alias.unwrap_or(title)
}

#[derive(Default)]
struct Watch {
    // The last episode a notice went out for. Episodes count from 1.
    notified: u64,
    // The heaviest eligible tab of the latest reading.
    heaviest: Option<(String, u64)>,
}

impl Watch {
    // One notice per episode, only while it lasts. An episode that started
    // and ended between two readings is skipped: Sleep would no longer
    // relieve anything. A later episode has a higher number and notifies.
    // Without a target, or when it changed since the reading, nothing is sent
    // and the next reading in the same episode tries again.
    fn take(
        &mut self,
        pressure: Option<(bool, u64)>,
        eligible: impl FnOnce(&str) -> bool,
    ) -> Option<(String, u64)> {
        let (true, episode) = pressure? else {
            return None;
        };
        if episode <= self.notified {
            return None;
        }
        let target = self.heaviest.clone().filter(|(id, _)| eligible(id))?;
        self.notified = episode;
        Some(target)
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch {
    notified: 0,
    heaviest: None,
});

// None when the monitor could not be created: never a reason to notify,
// although preload treats the same failure as pressure.
// c_ulong is u64 on both macOS architectures.
fn reading(state: i32, episodes: u64) -> Option<(bool, u64)> {
    (state >= 0).then_some((state != 0, episodes))
}

fn pressure() -> Option<(bool, u64)> {
    let mut episodes: c_ulong = 0;
    let state = unsafe { fp_pressure_episodes(&mut episodes) };
    reading(state, episodes)
}

// memory::refresh, on the main thread every five seconds, with the readings
// the tab strip shows.
pub fn observe(app: &AppHandle, samples: &[(Tab, Option<i32>, Option<u64>)]) {
    let rows: Vec<_> = samples
        .iter()
        .map(|(tab, _, bytes)| Row::new(tab.label(), Facts::of(tab), *bytes, tab.selected()))
        .collect();
    let target = {
        let mut watch = WATCH.lock().unwrap();
        watch.heaviest = heaviest(&rows).map(|(id, bytes)| (id.to_owned(), bytes));
        watch.take(pressure(), |id| {
            Tab::get(app, id).is_some_and(|tab| Facts::of(&tab).eligible())
        })
    };
    let Some((id, bytes)) = target else { return };
    if let Some(tab) = Tab::get(app, &id) {
        let (title, alias) = strip::alias::captions(&tab);
        crate::notify::pressure(&id, &name(title, alias), bytes);
    }
}

// Right before sending: the target is still an eligible tab and the episode
// the notice belongs to is still going on.
fn still(pressure: Option<(bool, u64)>, notified: u64, eligible: bool) -> bool {
    eligible && notified > 0 && pressure == Some((true, notified))
}

// notify.m, on the main thread, with the tab label it was given.
#[no_mangle]
unsafe extern "C" fn fp_pressure_still(key: *const c_char) -> bool {
    let Some(app) = desktop::APP.get() else {
        return false;
    };
    let Ok(id) = CStr::from_ptr(key).to_str() else {
        return false;
    };
    let eligible = Tab::get(app, id).is_some_and(|tab| Facts::of(&tab).eligible());
    still(pressure(), WATCH.lock().unwrap().notified, eligible)
}

#[cfg(test)]
mod tests {
    use super::*;
    const GIB: u64 = 1 << 30;

    extern "C" {
        fn fp_test_pressure_episodes() -> i32;
    }

    fn document() -> Facts {
        Facts {
            document: true,
            ..Facts::default()
        }
    }

    fn watch(heaviest: Option<(&str, u64)>) -> Watch {
        Watch {
            heaviest: heaviest.map(|(id, bytes)| (id.to_owned(), bytes)),
            ..Watch::default()
        }
    }

    #[test]
    fn native_monitor_counts_each_episode_by_event() {
        assert_eq!(unsafe { fp_test_pressure_episodes() }, 0);
    }

    #[test]
    fn one_notice_per_episode_while_it_lasts() {
        let mut w = watch(Some(("a", 3 * GIB)));
        let a = Some(("a".into(), 3 * GIB));
        assert_eq!(w.take(Some((false, 0)), |_| true), None);
        assert_eq!(w.take(Some((true, 1)), |_| true), a);
        // Warning to critical and back stays episode 1.
        assert_eq!(w.take(Some((true, 1)), |_| true), None);
        assert_eq!(w.take(Some((false, 1)), |_| true), None);
        // Released and back between two readings: episode 2 notifies.
        assert_eq!(w.take(Some((true, 2)), |_| true), a);
        // Episode 3 started and ended between readings: nothing to relieve.
        assert_eq!(w.take(Some((false, 3)), |_| true), None);
        assert_eq!(w.take(Some((true, 4)), |_| true), a);
    }

    #[test]
    fn unknown_monitor_never_notifies() {
        assert_eq!(reading(-1, 0), None);
        assert_eq!(reading(0, 2), Some((false, 2)));
        assert_eq!(reading(1, 3), Some((true, 3)));
        let mut w = watch(Some(("a", 3 * GIB)));
        assert_eq!(w.take(reading(-1, 0), |_| true), None);
        assert_eq!(w.notified, 0);
    }

    #[test]
    fn waits_for_an_eligible_target_in_the_same_episode() {
        let mut w = watch(None);
        assert_eq!(w.take(Some((true, 1)), |_| true), None);
        w.heaviest = Some(("a".into(), GIB));
        // The tab slept, closed or was pinned after the reading.
        assert_eq!(w.take(Some((true, 1)), |_| false), None);
        assert_eq!(
            w.take(Some((true, 1)), |id| id == "a"),
            Some(("a".into(), GIB))
        );
        assert_eq!(w.take(Some((true, 1)), |_| true), None);
    }

    #[test]
    fn only_unpinned_live_documents_outside_home_are_named() {
        assert!(document().eligible());
        assert!(!Facts::default().eligible());
        for facts in [
            Facts {
                home: true,
                ..document()
            },
            Facts {
                sleeping: true,
                ..document()
            },
            Facts {
                crashed: true,
                ..document()
            },
            Facts {
                hidden: true,
                ..document()
            },
            Facts {
                pinned: true,
                ..document()
            },
            Facts {
                scheduled: true,
                ..document()
            },
        ] {
            assert!(!facts.eligible());
        }
    }

    #[test]
    fn heaviest_eligible_tab_wins_over_heavier_others() {
        assert_eq!(heaviest(&[]), None);
        assert_eq!(heaviest(&[Row::new("a", document(), None, true)]), None);
        let rows = [
            Row::new(
                "home-workspace",
                Facts {
                    home: true,
                    ..document()
                },
                Some(9 * GIB),
                true,
            ),
            Row::new("files", Facts::default(), Some(8 * GIB), false),
            Row::new(
                "pinned",
                Facts {
                    pinned: true,
                    ..document()
                },
                Some(7 * GIB),
                false,
            ),
            Row::new("small", document(), Some(GIB), false),
            Row::new("unread", document(), None, true),
            Row::new("large", document(), Some(2 * GIB), false),
        ];
        assert_eq!(heaviest(&rows), Some(("large", 2 * GIB)));
        assert_eq!(heaviest(&rows[..3]), None);
    }

    #[test]
    fn shared_process_prefers_the_selected_then_first_tab() {
        let rows = [
            Row::new("a", document(), Some(GIB), false),
            Row::new("b", document(), Some(GIB), true),
            Row::new("c", document(), Some(GIB), false),
        ];
        assert_eq!(heaviest(&rows), Some(("b", GIB)));
        assert_eq!(
            heaviest(&[rows[0].clone(), rows[2].clone()]),
            Some(("a", GIB))
        );
    }

    #[test]
    fn sends_only_while_the_tab_and_its_episode_last() {
        assert!(still(Some((true, 2)), 2, true));
        // Closed, slept or pinned meanwhile.
        assert!(!still(Some((true, 2)), 2, false));
        // Pressure ended, or a new episode will get its own notice.
        assert!(!still(Some((false, 2)), 2, true));
        assert!(!still(Some((true, 3)), 2, true));
        assert!(!still(None, 2, true));
        assert!(!still(Some((true, 0)), 0, true));
    }

    #[test]
    fn alias_replaces_the_title() {
        assert_eq!(name("Doc – Figma".into(), Some("Mine".into())), "Mine");
        assert_eq!(name("Doc – Figma".into(), None), "Doc – Figma");
    }
}
