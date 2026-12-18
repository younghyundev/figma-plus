use crate::{desktop, memory, session, strip, strip::Caption, Tab};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};
use tauri::{
    menu::{CheckMenuItem, Submenu},
    AppHandle, Manager, Wry,
};

const LEVELS: [u8; 5] = [0, 2, 3, 4, 6];
const DEFAULT: u8 = 3;
const FILE: &str = "ram-warning.txt";

struct Choices(Vec<(u8, CheckMenuItem<Wry>)>);

pub fn menu(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    let ko = desktop::korean();
    let sub = Submenu::new(app, if ko { "RAM 경고" } else { "RAM Warning" }, true)?;
    let mut choices = Vec::new();
    for level in LEVELS {
        let title = match level {
            0 if ko => "끄기".into(),
            0 => "Off".into(),
            _ => format!("{level} GiB"),
        };
        let item = CheckMenuItem::with_id(
            app,
            format!("ram-warning-{level}"),
            title,
            true,
            level == DEFAULT,
            None::<&str>,
        )?;
        sub.append(&item)?;
        choices.push((level, item));
    }
    app.manage(Choices(choices));
    Ok(sub)
}

fn set(app: &AppHandle, level: u8) -> tauri::Result<()> {
    for (n, item) in &app.state::<Choices>().0 {
        item.set_checked(*n == level)?;
    }
    app.state::<State>().lock().unwrap().level = level;
    Ok(())
}

pub fn restore(app: &AppHandle, dir: &std::path::Path) -> tauri::Result<()> {
    let level = std::fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .filter(|n| LEVELS.contains(n))
        .unwrap_or(DEFAULT);
    set(app, level)
}

pub fn choose(app: &AppHandle, value: &str) -> tauri::Result<()> {
    if let Some(level) = value.parse().ok().filter(|n| LEVELS.contains(n)) {
        set(app, level)?;
        memory::refresh(app);
        if let Ok(dir) = app.path().app_local_data_dir() {
            if let Err(e) = session::save(&dir.join(FILE), &level.to_string()) {
                eprintln!("Could not save RAM warning: {e}");
            }
        }
    }
    Ok(())
}

pub type State = Mutex<Warnings>;

pub struct Warnings {
    level: u8,
    // Keep all owners so closing the representative doesn't rearm a shared PID.
    owners: HashMap<String, i32>,
    highlighted: HashSet<String>,
}

impl Default for Warnings {
    fn default() -> Self {
        Self {
            level: DEFAULT,
            owners: HashMap::new(),
            highlighted: HashSet::new(),
        }
    }
}

struct Reading<'a> {
    id: &'a str,
    pid: Option<i32>,
    bytes: Option<u64>,
    selected: bool,
}

impl Warnings {
    fn forget(&mut self, id: &str) {
        self.owners.remove(id);
        self.highlighted.remove(id);
    }

    fn evaluate<'a>(&mut self, rows: &[Reading<'a>]) -> Vec<(&'a str, u64)> {
        let previous: HashSet<_> = self.owners.values().copied().collect();
        let mut owners = HashMap::new();
        self.highlighted.clear();
        let mut alerts = Vec::new();
        let mut sent = HashSet::new();
        if self.level != 0 {
            for row in rows {
                // An unavailable sample is not evidence of recovery.
                let (Some(pid), Some(bytes)) = (row.pid, row.bytes) else {
                    if let Some(&old) = self.owners.get(row.id) {
                        if row.pid.is_none_or(|pid| pid == old) {
                            owners.insert(row.id.to_owned(), old);
                        }
                    }
                    continue;
                };
                if bytes < u64::from(self.level) << 30 {
                    continue;
                }
                owners.insert(row.id.to_owned(), pid);
                self.highlighted.insert(row.id.to_owned());
            }
            for row in rows
                .iter()
                .filter(|r| r.selected)
                .chain(rows.iter().filter(|r| !r.selected))
            {
                if let (Some(pid), Some(bytes)) = (row.pid, row.bytes) {
                    if self.highlighted.contains(row.id)
                        && !previous.contains(&pid)
                        && sent.insert(pid)
                    {
                        alerts.push((row.id, bytes));
                    }
                }
            }
        }
        self.owners = owners;
        alerts
    }
}

pub fn forget(app: &AppHandle, id: &str) {
    app.state::<State>().lock().unwrap().forget(id);
}

pub fn highlight(w: &Tab) -> u8 {
    let state = w.app_handle().state::<State>();
    let warnings = state.lock().unwrap();
    if warnings.highlighted.contains(w.label()) {
        warnings.level
    } else {
        0
    }
}

fn eligible(id: &str, sleeping: bool, crashed: bool, parked: bool) -> bool {
    !strip::is_home(id) && !sleeping && !crashed && !parked
}

pub fn evaluate(app: &AppHandle, samples: &[(Tab, Option<i32>, Option<u64>)]) {
    let rows: Vec<_> = samples
        .iter()
        .filter(|(w, _, _)| {
            eligible(
                w.label(),
                w.sleeping(),
                w.crashed(),
                crate::preload::hidden(w),
            ) && w
                .url()
                .ok()
                .and_then(|url| session::document(&url))
                .is_some()
        })
        .map(|(w, pid, bytes)| Reading {
            id: w.label(),
            pid: *pid,
            bytes: *bytes,
            selected: w.selected(),
        })
        .collect();
    let alerts = app.state::<State>().lock().unwrap().evaluate(&rows);
    for (id, bytes) in alerts {
        if let Some(w) = Tab::get(app, id) {
            let (title, alias) = strip::alias::captions(&w);
            crate::notify::ram(id, &alias.unwrap_or(title), bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LIMIT: u64 = 3 << 30;
    fn row(id: &str, bytes: u64, selected: bool) -> Reading<'_> {
        Reading {
            id,
            pid: Some(5),
            bytes: Some(bytes),
            selected,
        }
    }
    #[test]
    fn default_without_restore_matches_menu() {
        let mut w = State::default().into_inner().unwrap();
        assert_eq!(w.level, DEFAULT);
        assert!(w.evaluate(&[row("a", LIMIT - 1, false)]).is_empty());
        assert_eq!(w.evaluate(&[row("a", LIMIT, false)]), [("a", LIMIT)]);
    }

    #[test]
    fn crossing_and_recovery() {
        let mut w = Warnings::default();
        let high = [row("a", LIMIT, false)];
        let low = [row("a", LIMIT - 1, false)];
        assert!(w.evaluate(&low).is_empty());
        assert_eq!(w.evaluate(&high), [("a", LIMIT)]);
        assert!(w
            .evaluate(&[Reading {
                bytes: None,
                ..row("a", 0, false)
            }])
            .is_empty());
        assert!(w.evaluate(&high).is_empty());
        assert!(w.evaluate(&low).is_empty());
        assert!(w.highlighted.is_empty());
        assert_eq!(w.evaluate(&high).len(), 1);
    }
    #[test]
    fn shared_and_closed() {
        let mut w = Warnings::default();
        let rows = [row("a", LIMIT, false), row("b", LIMIT, true)];
        assert_eq!(w.evaluate(&rows), [("b", LIMIT)]);
        assert_eq!(w.highlighted.len(), 2);
        w.forget("b");
        assert!(w.evaluate(&rows[..1]).is_empty());
        w.forget("a");
        assert!(w.owners.is_empty() && w.highlighted.is_empty());
        assert_eq!(
            w.evaluate(&[row("c", LIMIT, false), row("d", LIMIT, false)]),
            [("c", LIMIT)]
        );
    }
    #[test]
    fn changes_and_off() {
        let mut w = Warnings::default();
        let rows = [row("a", LIMIT, false)];
        assert_eq!(w.evaluate(&rows).len(), 1);
        w.level = 4;
        assert!(w.evaluate(&rows).is_empty() && w.highlighted.is_empty());
        w.level = 2;
        assert_eq!(w.evaluate(&rows).len(), 1);
        w.level = 0;
        assert!(w.evaluate(&rows).is_empty() && w.highlighted.is_empty());
    }
    #[test]
    fn exclusions() {
        assert!(!eligible("home-workspace", false, false, false));
        assert!(!eligible("a", true, false, false));
        assert!(!eligible("a", false, true, false));
        assert!(!eligible("a", false, false, true));
        assert!(eligible("a", false, false, false));
    }
}
