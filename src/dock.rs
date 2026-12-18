//! Snapshot the strip on the main thread. Only stable commands survive menu tracking.
use super::*;
use std::ffi::{c_char, c_void, CStr, CString};

#[derive(Default, Debug)]
struct Row {
    title: String,
    command: Option<String>,
    color: Option<usize>,
    separator: bool,
    checked: bool,
    indent: bool,
    children: Vec<Row>,
}

fn short(title: &str) -> String {
    if title.len() <= 60 {
        return title.into();
    }
    // Foundation reads the borrowed UTF-8 bytes synchronously.
    let end = unsafe { fp_dock_prefix(title.as_ptr(), title.len()) };
    if end < title.len() {
        format!("{}…", &title[..end])
    } else {
        title.into()
    }
}

// Rejoining a group in another window can skip select(), leaving focused unchanged.
fn reopened_host<'a>(model: &'a Model, item: &policy::Closed, existing: bool) -> &'a str {
    if existing {
        return &model.focused;
    }
    if let Some(set) = &item.group {
        for (label, group) in &model.groups {
            if group.sets.iter().any(|g| g.id == set.id) {
                return label;
            }
        }
    }
    &model.focused
}

pub fn focus_reopened(app: &AppHandle, item: &policy::Closed, existing: bool) -> tauri::Result<()> {
    let label = reopened_host(&app.state::<State>().lock().unwrap(), item, existing).to_owned();
    let host = app.get_window(&label).ok_or(tauri::Error::WindowNotFound)?;
    if host.is_minimized()? {
        host.unminimize()?;
    }
    host.show()?;
    host.set_focus()
}

fn rows(model: &Model, order: &[&str], recent: &[policy::Closed], ko: bool) -> Vec<Row> {
    let mut windows: Vec<_> = model
        .groups
        .iter()
        .filter(|(_, g)| !g.order.is_empty())
        .collect();
    windows.sort_by_key(|(host, _)| order.iter().position(|id| id == host).unwrap_or(usize::MAX));
    let multiple = windows.len() > 1;
    let mut result = Vec::new();
    for (_, g) in windows {
        let mut tabs = Vec::new();
        let mut previous = None;
        for id in &g.order {
            // Members are contiguous even when their group is collapsed.
            let set = g.of(id);
            if let Some(group) = set.filter(|s| Some(s.id.as_str()) != previous) {
                tabs.push(Row {
                    title: short(&group.name),
                    color: Some(group.color),
                    ..Row::default()
                });
            }
            previous = set.map(|s| s.id.as_str());
            let display;
            let title = if is_home(id) {
                if ko {
                    "홈"
                } else {
                    "Home"
                }
            } else {
                display = model.display_title(id);
                &display
            };
            tabs.push(Row {
                title: short(title),
                command: Some(format!("switch/{id}")),
                color: model.colors.get(id).copied(),
                checked: id == &g.active,
                indent: set.is_some(),
                ..Row::default()
            });
        }
        if multiple {
            let title = tabs
                .iter()
                .find(|r| r.checked)
                .or_else(|| tabs.iter().find(|r| r.command.is_some()))
                .unwrap()
                .title
                .clone();
            result.push(Row {
                title,
                children: tabs,
                ..Row::default()
            });
        } else {
            result = tabs;
        }
    }
    if let Some(first) = result.first_mut() {
        first.separator = true;
    }
    if !recent.is_empty() {
        // History on disk lacks group metadata. Match TabGroup::new on reopen.
        let next = model
            .groups
            .get(&model.focused)
            .map_or(0, |g| g.sets.len() % groups::COLORS.len());
        let children = recent
            .iter()
            .map(|item| Row {
                title: short(&item.title),
                command: Some(format!("recent/{}", item.id)),
                color: item
                    .rest
                    .as_ref()
                    .map(|_| item.group.as_ref().map_or(next, |g| g.color)),
                ..Row::default()
            })
            .collect();
        result.push(Row {
            separator: true,
            title: if ko {
                "최근 닫은 항목"
            } else {
                "Recently Closed"
            }
            .into(),
            children,
            ..Row::default()
        });
    }
    result
}

extern "C" {
    fn fp_dock_prefix(bytes: *const u8, length: usize) -> usize;
    fn fp_dock_row(
        menu: *mut c_void,
        title: *const c_char,
        command: *const c_char,
        swatch: usize,
        checked: i32,
        indent: i32,
        submenu: i32,
        separator: i32,
    ) -> *mut c_void;
    fn fp_check_dock() -> i32;
}

fn render(menu: *mut c_void, rows: &[Row]) {
    for row in rows {
        let title = CString::new(row.title.replace('\0', "")).unwrap();
        let command = row.command.as_deref().map(|s| CString::new(s).unwrap());
        // AppKit copies strings synchronously and the parent retains its submenu.
        let child = unsafe {
            fp_dock_row(
                menu,
                title.as_ptr(),
                command.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                row.color.map_or(0, |n| n + 1),
                row.checked.into(),
                row.indent.into(),
                (!row.children.is_empty()).into(),
                row.separator.into(),
            )
        };
        if !child.is_null() {
            render(child, &row.children);
        }
    }
}

#[no_mangle]
extern "C" fn fp_populate_dock(menu: *mut c_void, hosts: *const c_char) {
    let Some(app) = desktop::APP.get() else {
        return;
    };
    // The delegate lends newline-separated, generated ASCII window labels.
    let labels = unsafe { CStr::from_ptr(hosts) }.to_string_lossy();
    let order = labels.lines().collect::<Vec<_>>();
    let ko = desktop::korean();
    let recent = desktop::recent(app);
    let snapshot = rows(&app.state::<State>().lock().unwrap(), &order, &recent, ko);
    render(menu, &snapshot);
}

pub fn smoke() {
    // Called with two restored private windows on the main thread.
    assert_ne!(unsafe { fp_check_dock() }, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_title_keeps_composed_characters() {
        for letter in ["e\u{301}", "\u{1112}\u{1161}\u{11ab}", "👨‍👩‍👧‍👦", "🇰🇷"]
        {
            let prefix = format!("{}{letter}", "x".repeat(58));
            assert_eq!(short(&format!("{prefix}ab")), format!("{prefix}…"));
            assert_eq!(short(&format!("{prefix}a")), format!("{prefix}a"));
        }
    }

    fn fixture() -> Model {
        let mut m = Model::default();
        let mut g = Group {
            active: "a".into(),
            order: ["home-x", "pin", "a", "b"].map(String::from).into(),
            ..Group::default()
        };
        g.sets.push(groups::TabGroup {
            id: "group".into(),
            name: "Design".into(),
            color: 4,
            expanded: false,
        });
        for key in ["a", "b"] {
            g.members.insert(key.into(), "group".into());
        }
        m.groups.insert("x".into(), g);
        m.titles.insert("pin".into(), "★ Pin".into());
        m.colors.insert("pin".into(), 0);
        m.titles.insert("a".into(), "문".repeat(61));
        m.titles.insert("b".into(), "B".into());
        m
    }

    #[test]
    fn aliases_are_local_to_open_rows() {
        let mut m = fixture();
        m.set_alias("pin", "local");
        let recent = policy::Closed {
            id: "pin".into(),
            title: m.titles["pin"].clone(),
            url: crate::Url::parse(crate::HOME).unwrap(),
            group: None,
            color: None,
            rest: None,
        };
        let menu = rows(&m, &[], &[recent], false);
        assert_eq!(menu[1].title, "★ local");
        assert_eq!(menu.last().unwrap().children[0].title, "★ Pin");
    }

    #[test]
    fn one_window_includes_collapsed_members_without_recent_menu() {
        let menu = rows(&fixture(), &[], &[], true);
        let [home, pin, header, a, b] = &menu[..] else {
            panic!("{menu:?}")
        };
        assert_eq!(home.title, "홈");
        assert!(home.separator && !home.indent);
        assert_eq!(pin.title, "★ Pin");
        assert_eq!(pin.color, Some(0));
        assert_eq!(header.title, "Design");
        assert!(header.command.is_none() && header.children.is_empty() && !header.indent);
        assert_eq!(header.color, Some(4));
        assert!(a.indent && b.indent && a.checked && !b.checked);
        assert_eq!(a.command.as_deref(), Some("switch/a"));
        assert_eq!(a.title, format!("{}…", "문".repeat(59)));
        assert_eq!(short(&"x".repeat(60)), "x".repeat(60));
        assert!(menu[1..].iter().all(|r| !r.separator));
    }

    #[test]
    fn windows_follow_front_to_back_order_and_check_each_selection() {
        let mut m = fixture();
        m.groups.insert(
            "z".into(),
            Group {
                active: "home-z".into(),
                order: vec!["home-z".into()],
                ..Group::default()
            },
        );
        let menu = rows(&m, &["z", "x"], &[], false);
        assert_eq!(menu.len(), 2);
        assert!(menu[0].separator && !menu[1].separator);
        assert_eq!(menu[0].title, "Home");
        for window in menu {
            assert!(window.children.iter().all(|r| !r.separator));
            let selected = window
                .children
                .iter()
                .filter(|r| r.checked)
                .collect::<Vec<_>>();
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0].title, window.title);
        }
    }

    #[test]
    fn recent_is_a_separate_nonempty_section_even_without_windows() {
        let m = fixture();
        let mut recent = [policy::Closed {
            id: "g".into(),
            title: "Design (2)".into(),
            url: crate::Url::parse(crate::HOME).unwrap(),
            group: Some(m.groups["x"].sets[0].clone()),
            color: Some(1),
            rest: Some(vec![]),
        }];
        assert_eq!(reopened_host(&m, &recent[0], false), "x");
        assert!(rows(&Model::default(), &[], &[], false).is_empty());
        for model in [&m, &Model::default()] {
            let menu = rows(model, &[], &recent, false);
            let last = menu.last().unwrap();
            assert!(last.separator);
            assert_eq!(last.title, "Recently Closed");
            assert_eq!(
                menu.iter().filter(|r| r.separator).count(),
                1 + usize::from(menu.len() > 1)
            );
            let child = &last.children[0];
            assert_eq!(child.title, recent[0].title);
            assert_eq!(child.command.as_deref(), Some("recent/g"));
            assert_eq!(child.color, Some(4));
            assert!(!child.separator);
        }
        recent[0].title = "🇰🇷".repeat(61);
        let menu = rows(&m, &[], &recent, false);
        assert_eq!(
            menu.last().unwrap().children[0].title,
            format!("{}…", "🇰🇷".repeat(59))
        );
    }
}
