//! Window-local groups. Strip order is authoritative, including hidden members.
use super::*;
#[path = "group_drag.rs"]
mod drag;
#[path = "group_move.rs"]
mod movement;
#[path = "selection.rs"]
mod selection;
use std::ffi::{c_char, c_void, CString};

pub const COLORS: [&str; 8] = [
    "red",
    "persimmon",
    "yellow",
    "green",
    "blue",
    "purple",
    "pink",
    "grey",
];

#[derive(Clone, Debug, PartialEq)]
pub struct TabGroup {
    pub id: String,
    pub name: String,
    pub color: usize,
    pub expanded: bool,
}
fn fresh_id() -> String {
    let mut bytes = [0u8; 16];
    // macOS fills the entire buffer.
    unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
    format!("{:032x}", u128::from_ne_bytes(bytes))
}
impl TabGroup {
    pub fn new(n: usize, ko: bool) -> Self {
        let prefix = if ko { "그룹" } else { "Group" };
        Self {
            id: fresh_id(),
            name: format!("{prefix} {}", n + 1),
            color: n % 8,
            expanded: true,
        }
    }
}
impl Group {
    fn arrange_pins(&mut self, pinned: &std::collections::HashSet<String>) {
        self.selection.retain(|k| !pinned.contains(k));
        self.members.retain(|k, _| !pinned.contains(k));
        self.prune();
        self.order
            .sort_by_key(|k| (!is_home(k), !pinned.contains(k)));
    }
    fn info(&self, id: &str) -> Option<&TabGroup> {
        self.sets.iter().find(|s| s.id == id)
    }
    pub(super) fn of(&self, key: &str) -> Option<&TabGroup> {
        self.info(self.members.get(key)?)
    }
    fn prune(&mut self) {
        self.sets
            .retain(|s| self.members.values().any(|v| v == &s.id));
    }
    pub(super) fn forget_member(&mut self, key: &str) {
        self.selection.remove(key);
        self.members.remove(key);
        self.prune();
    }
    pub(super) fn reveal(&mut self, key: &str) {
        if let Some(s) = self
            .sets
            .iter_mut()
            .find(|s| self.members.get(key) == Some(&s.id))
        {
            s.expanded = true;
        }
    }
    fn bounds(&self, id: &str) -> Option<(usize, usize)> {
        let mut indices = self
            .order
            .iter()
            .enumerate()
            .filter(|(_, k)| self.members.get(*k).is_some_and(|v| v == id))
            .map(|(i, _)| i);
        let first = indices.next()?;
        Some((first, indices.next_back().unwrap_or(first)))
    }
    fn place(&mut self, key: &str, slot: usize, target: Option<String>) {
        let Some(i) = self.order.iter().position(|k| k == key) else {
            return;
        };
        let item = self.order.remove(i);
        self.order.insert(slot - usize::from(i < slot), item);
        if let Some(id) = target {
            self.members.insert(key.into(), id);
            self.reveal(key);
        } else {
            self.members.remove(key);
        }
        self.prune();
    }
    fn leave(&mut self, key: &str) {
        if let Some((a, b)) = self.members.get(key).and_then(|id| self.bounds(id)) {
            self.place(key, if self.order[a] == key { a } else { b + 1 }, None);
        }
    }
    fn append(&mut self, key: &str, id: &str) {
        if let Some((_, end)) = self.bounds(id) {
            self.place(key, end + 1, Some(id.into()));
        }
    }
    fn create_set(&mut self, key: &str, mut set: TabGroup) -> String {
        if self.info(&set.id).is_some() {
            set.id = fresh_id();
        }
        self.leave(key);
        self.members.insert(key.into(), set.id.clone());
        let id = set.id.clone();
        self.sets.push(set);
        id
    }
    fn dissolve(&mut self, id: &str) {
        self.members.retain(|_, v| v != id);
        self.prune();
    }
    fn successor(&self, id: &str) -> Option<String> {
        let (a, b) = self.bounds(id)?;
        self.order[b + 1..]
            .iter()
            .chain(self.order[..a].iter().rev())
            .find(|k| !is_home(k) && self.of(k).is_none_or(|s| s.expanded))
            .cloned()
    }
    fn new_set(&mut self, key: &str, ko: bool) -> String {
        self.leave(key);
        self.create_set(key, TabGroup::new(self.sets.len(), ko))
    }
}

fn edit<R>(host: &tauri::Window, change: impl FnOnce(&mut Group) -> R) -> R {
    let state = host.state::<State>();
    let mut m = state.lock().unwrap();
    change(m.groups.get_mut(host.label()).unwrap())
}

impl Group {
    fn color_targets<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a String> {
        self.order
            .iter()
            .filter(move |k| !is_home(k) && (k.as_str() == key || self.selection.contains(*k)))
    }
}

impl Model {
    fn set_color(&mut self, key: &str, color: Option<usize>) {
        if let Some(c) = color {
            self.colors.insert(key.into(), c);
        } else {
            self.colors.remove(key);
        }
    }
}

pub fn tab_color(tab: &Tab) -> Option<usize> {
    tab.app_handle()
        .state::<State>()
        .lock()
        .unwrap()
        .colors
        .get(tab.label())
        .copied()
}

pub fn membership(tab: &Tab) -> Option<TabGroup> {
    group(tab.app_handle(), tab.window().label())
        .of(tab.label())
        .cloned()
}
extern "C" {
    fn fp_check_group(raw: *mut c_void, last_close: *mut *const c_char) -> i32;
    fn fp_groups(raw: *mut c_void, data: *const c_char, edit: *const c_char);
}
pub fn sync(host: &tauri::Window, focus: &str) {
    render(host, focus, &group(host.app_handle(), host.label()));
}
fn render(host: &tauri::Window, focus: &str, g: &Group) {
    let Ok(raw) = host.ns_window() else { return };
    // Flags: bit 0 expands the group, bit 1 marks a selected member.
    // Labels and ids are generated ASCII. The name is the final field.
    let mut data = String::new();
    let state = host.state::<State>();
    let model = state.lock().unwrap();
    for key in g.order.iter().filter(|k| !is_home(k)) {
        data.push_str(key);
        if let Some(color) = model.colors.get(key) {
            data.push_str(&format!(":{}", color + 1));
        }
        if let Some(s) = g.of(key) {
            data.push_str(&format!(
                " {} {} {} {}",
                s.id,
                s.color,
                u8::from(s.expanded) + 2 * u8::from(g.selection.contains(key)),
                s.name.replace(['\n', '\r', '\0'], " ")
            ));
        }
        data.push('\n');
    }
    drop(model);
    let data = CString::new(data).unwrap();
    let focus = CString::new(focus).unwrap();
    unsafe { fp_groups(raw, data.as_ptr(), focus.as_ptr()) }
}
pub fn pins(host: &tauri::Window) {
    let current = group(host.app_handle(), host.label());
    if current.sets.is_empty() && current.selection.is_empty() {
        if host
            .state::<State>()
            .lock()
            .unwrap()
            .colors
            .keys()
            .any(|k| current.order.contains(k))
        {
            sync(host, "");
        }
        return;
    }
    let state = host.state::<policy::State>();
    let pinned = state.lock().unwrap().pinned.clone();
    edit(host, |g| {
        if g.sets.is_empty() {
            g.selection.retain(|k| !pinned.contains(k));
        } else {
            g.arrange_pins(&pinned);
        }
    });
    sync(host, "");
}
pub fn inherit(origin: &Tab, new: &Tab) {
    if !origin
        .url()
        .is_ok_and(|u| crate::session::document(&u).is_some())
    {
        return;
    }
    let host = origin.window();
    edit(&host, |g| {
        if let Some(id) = g.members.get(origin.label()).cloned() {
            let pos = g.order.iter().position(|k| k == origin.label()).unwrap();
            g.place(new.label(), pos + 1, Some(id));
        }
    });
    sync(&host, "");
}
// Select a visible placeholder without waking its webview or taking focus.
pub fn defer_selection(tab: &Tab) -> tauri::Result<()> {
    let host = tab.window();
    edit(&host, |group| group.select(tab.label()));
    host.set_title(&tab.title()?)?;
    sync(&host, "");
    desktop::update(tab, None);
    Ok(())
}

pub fn restore(
    host: &tauri::Window,
    sets: std::collections::BTreeMap<usize, TabGroup>,
    colors: std::collections::BTreeMap<usize, usize>,
) {
    let order = group(host.app_handle(), host.label()).order;
    host.state::<State>().lock().unwrap().colors.extend(
        colors
            .into_iter()
            .filter_map(|(i, c)| Some((order.get(i)?.clone(), c))),
    );
    edit(host, |g| {
        for (i, s) in sets {
            let Some(key) = g.order.get(i).cloned() else {
                continue;
            };
            if g.info(&s.id).is_none() {
                g.sets.push(s.clone());
            }
            g.members.insert(key, s.id);
        }
    });
    pins(host);
}

fn switch_away(w: &Tab, g: &Group, id: &str) -> tauri::Result<()> {
    if let Some(next) = g.successor(id).and_then(|k| Tab::get(w.app_handle(), &k)) {
        select(&next)?;
    } else {
        crate::show_home(&w.window(), w.private())?;
    }
    Ok(())
}
pub fn command(w: &Tab, cmd: &str) -> tauri::Result<()> {
    let host = w.window();
    let app = w.app_handle();
    let mut parts = cmd.splitn(3, '/');
    let (Some(op), Some(key)) = (parts.next(), parts.next()) else {
        return Ok(());
    };
    let arg = parts.next().unwrap_or_default();
    let mut g = group(app, host.label());
    let mut focus = String::new();
    if matches!(op, "shift" | "clear" | "context") {
        let pins = app.state::<policy::State>().lock().unwrap().pinned.clone();
        edit(&host, |g| g.click(op, key, &pins));
        if !g.sets.is_empty() {
            sync(&host, "");
        }
        return Ok(());
    }
    if op == "transfer" {
        return movement::transfer_group(w, key, (!arg.is_empty()).then_some(arg));
    }
    if matches!(
        op,
        "tab-color" | "new" | "add" | "remove" | "drop" | "preview"
    ) {
        if is_home(key) || !Tab::get(app, key).is_some_and(|t| in_menu_window(host.label(), &t)) {
            return Ok(());
        }
        let pin = policy::pinned(app, key);
        if op == "tab-color" {
            let Some(index) = arg.parse::<usize>().ok().filter(|&n| n <= COLORS.len()) else {
                return Ok(());
            };
            let keys: Vec<_> = g
                .color_targets(key)
                .filter(|k| Tab::get(app, k).is_some_and(|t| in_menu_window(host.label(), &t)))
                .collect();
            let state = app.state::<State>();
            let mut model = state.lock().unwrap();
            for k in keys {
                model.set_color(k, index.checked_sub(1));
            }
        } else if matches!(op, "drop" | "preview") {
            let pinned = app.state::<policy::State>().lock().unwrap().pinned.clone();
            if op == "preview" {
                g.drag(key, arg, &pinned);
                render(&host, "", &g);
                return Ok(());
            }
            edit(&host, |g| g.drag(key, arg, &pinned));
        } else if !pin {
            match op {
                "new" => {
                    let ko = desktop::korean();
                    focus = edit(&host, |g| g.group_selection(key, None, ko));
                }
                "add" => {
                    edit(&host, |g| g.group_selection(key, Some(arg), false));
                }
                "remove" => edit(&host, |g| g.leave(key)),
                _ => (),
            }
        }
    } else if let Some(s) = g.info(key) {
        if (op == "delete" || (op == "toggle" && s.expanded))
            && g.members.get(&g.active) == Some(&s.id)
        {
            switch_away(w, &g, key)?;
        }
        if op == "delete" {
            let (a, b) = g.bounds(key).unwrap();
            crate::unsaved::close_tabs(host, g.order[a..=b].to_vec(), Some(s.clone()));
            return Ok(());
        } else if op == "move" {
            let pins = app.state::<policy::State>().lock().unwrap().pinned.clone();
            edit(&host, |g| g.move_group(key, arg, &pins));
        } else if op == "ungroup" {
            edit(&host, |g| g.dissolve(key));
        } else {
            edit(&host, |g| {
                let Some(s) = g.sets.iter_mut().find(|s| s.id == key) else {
                    return;
                };
                match op {
                    "toggle" => s.expanded = !s.expanded,
                    "name" if !arg.trim().is_empty() && !arg.chars().any(char::is_control) => {
                        s.name = arg.into()
                    }
                    "color" => {
                        if let Some(c) = arg.parse().ok().filter(|c: &usize| *c < COLORS.len()) {
                            s.color = c
                        }
                    }
                    _ => (),
                }
            });
        }
    } else if op == "name" {
        // A disappearing header can commit while applyGroups removes it.
        // Avoid re-entering that update for a group that no longer exists.
        return Ok(());
    }
    if op == "new" {
        pins(&host);
    }
    sync(&host, &focus);
    tabs::snapshot(app);
    Ok(())
}

pub fn finish_delete(host: &tauri::Window, set: &TabGroup, urls: Vec<(crate::Url, Option<usize>)>) {
    if group(host.app_handle(), host.label())
        .info(&set.id)
        .is_some()
    {
        edit(host, |g| g.dissolve(&set.id));
        sync(host, "");
    }
    policy::history::record(host.app_handle(), set, urls);
    tabs::snapshot(host.app_handle());
}

pub fn reopen(app: &AppHandle, item: &policy::Closed, host: &str) -> tauri::Result<()> {
    let Some(rest) = &item.rest else {
        if let Some(existing) = crate::picker::existing(app, &item.url) {
            return crate::node_link::select(&existing, &item.url);
        }
        let owner = item.group.as_ref().and_then(|set| {
            let state = app.state::<State>();
            let model = state.lock().unwrap();
            model
                .groups
                .iter()
                .find(|(_, g)| g.info(&set.id).is_some())
                .map(|(host, _)| (host.clone(), &set.id))
        });
        if let Some((host, id)) = owner {
            if let Some(host) = app.get_window(&host) {
                let tab = crate::build_tab(&host, item.url.clone(), false, false, false)?;
                app.state::<State>()
                    .lock()
                    .unwrap()
                    .set_color(tab.label(), item.color);
                edit(&host, |g| g.append(tab.label(), id));
                sync(&host, "");
                return Ok(());
            }
        }
        let tab = crate::open_in(app, host, item.url.clone(), false, false)?;
        if item.color.is_some() {
            app.state::<State>()
                .lock()
                .unwrap()
                .set_color(tab.label(), item.color);
            sync(&tab.window(), "");
        }
        return Ok(());
    };
    let host = app.get_window(host).ok_or(tauri::Error::WindowNotFound)?;
    let set = item
        .group
        .clone()
        .unwrap_or_else(|| TabGroup::new(group(app, host.label()).sets.len(), desktop::korean()));
    let mut tabs = Vec::new();
    let mut existing = None;
    for (url, color) in
        std::iter::once((&item.url, item.color)).chain(rest.iter().map(|(u, c)| (u, *c)))
    {
        if let Some(open) = crate::picker::existing(app, url) {
            existing.get_or_insert((open, url));
            continue;
        }
        let tab = Tab::new(&host, url.clone(), false, false);
        register(&tab, true)?;
        tab.set_title(&format!("Tab {}", tabs.len() + 1))?;
        app.state::<State>()
            .lock()
            .unwrap()
            .set_color(tab.label(), color);
        tabs.push(tab);
    }
    if tabs.is_empty() {
        if let Some((open, url)) = existing {
            crate::node_link::select(&open, url)?;
        }
        return Ok(());
    }
    let expanded = set.expanded;
    edit(&host, |g| {
        let id = g.create_set(tabs[0].label(), set);
        for t in &tabs[1..] {
            g.members.insert(t.label().into(), id.clone());
        }
    });
    pins(&host);
    if expanded {
        select(&tabs[0])?;
    }
    Ok(())
}

pub fn smoke(a: &Tab, b: &Tab) -> tauri::Result<()> {
    let host = a.window();
    let app = a.app_handle();
    let run = |cmd: String| desktop::smoke_command(&host, &format!("group/{cmd}"));
    host.set_focus()?;
    run(format!("new/{}", a.label()));
    let id = membership(a).unwrap().id;
    // AppKit drives the editor synchronously on the main thread.
    let mut last_close = c"none".as_ptr();
    let code = unsafe { fp_check_group(host.ns_window()?, &mut last_close) };
    // The header records only static, null-terminated literals.
    let last_close = unsafe { std::ffi::CStr::from_ptr(last_close) }.to_string_lossy();
    let reason = match code {
        0 => "",
        1 => "missing strip",
        2 => "missing group header",
        3 => "missing first group cell",
        4 => "group cell unexpectedly selected",
        5 => "header rejects first mouse",
        6 => "collapse requested active tab reveal",
        7 => "first click did not collapse",
        8 => "collapsed cell still visible",
        9 => "collapsed cell still hovering",
        10 => "second click did not expand",
        11 => "expanded cell still hidden",
        12 => "preview changed drag geometry",
        13 => "drop did not restore normal layout",
        14 => "regular tab could not cross pin",
        15 => "pin could not cross regular tab",
        20 | 30 => "missing editor panel",
        21 | 31 => "panel cannot become key",
        23 | 33 => "panel is not key",
        24 | 34 => "missing field editor",
        25 | 35 => "field editor is not first responder",
        26 | 36 => "wrong initial name",
        27 | 37 => "name not fully selected",
        28 => "Escape left panel open",
        29 => "Escape changed name",
        38 => "Enter left panel open",
        39 => "Enter did not preserve exact name",
        40 => "blur did not commit name",
        41 => "selection did not commit and close editor",
        43 => "accessibility show menu did not open editor",
        42 => "other key window did not commit and close editor",
        _ => "unknown check",
    };
    let phase = match code {
        20..=29 | 40 => "auto-open",
        30..=39 => "right-click",
        _ => "strip",
    };
    assert_eq!(
        code, 0,
        "group smoke #{code} ({phase}): {reason}, last close: {last_close}"
    );
    assert_eq!(membership(a).unwrap().name, "  A/B  ");
    run(format!("color/{id}/6"));
    run(format!("add/{}/{id}", b.label()));
    assert_eq!(membership(a), membership(b));
    run(format!("remove/{}", b.label()));
    assert!(membership(b).is_none());
    select(a)?;
    run(format!("toggle/{id}"));
    assert!(b.selected() && !membership(a).unwrap().expanded);
    cycle_from(b, -1)?;
    assert!(a.selected() && membership(a).unwrap().expanded);
    run(format!("ungroup/{id}"));
    assert!(membership(a).is_none());
    select(b)?;

    // Sleeping fixtures exercise persistent history without loading a document.
    let mut keys = Vec::new();
    for key in ["SmokeGroupA", "SmokeGroupB"] {
        let url = crate::Url::parse(&format!("https://www.figma.com/design/{key}")).unwrap();
        let t = Tab::new(&host, url, false, false);
        register(&t, true)?;
        t.set_title(key)?;
        keys.push(t);
    }
    run(format!("new/{}", keys[0].label()));
    let id = membership(&keys[0]).unwrap().id;
    run(format!("add/{}/{id}", keys[1].label()));
    run(format!("name/{id}/  A/B  "));
    run(format!("color/{id}/6"));
    run(format!("tab-color/{}/2", keys[0].label()));
    run(format!("tab-color/{}/5", keys[1].label()));
    run(format!("toggle/{id}"));
    let before = tabs::capture(app, false).unwrap();
    let saved = crate::session::parse(&before);
    assert_eq!(saved[0].groups.len(), 2);
    assert_eq!(saved[0].colors[&0], 1);
    assert_eq!(saved[0].colors[&1], 4);
    let s = &saved[0].groups[&0];
    assert_eq!(s.name, "  A/B  ");
    assert_eq!(s.color, 6);
    assert!(!s.expanded);
    run(format!("delete/{id}"));
    assert_eq!(app.state::<policy::State>().lock().unwrap().closed.len(), 1);
    tabs::action_in(app, "reopen", host.label())?;
    assert_eq!(tabs::capture(app, false).unwrap(), before);
    let first = crate::picker::existing(
        app,
        &crate::Url::parse("https://www.figma.com/design/SmokeGroupA").unwrap(),
    )
    .unwrap();
    let set = membership(&first).unwrap();
    run(format!("delete/{}", set.id));
    let open = Tab::new(
        &host,
        crate::Url::parse("https://www.figma.com/design/SmokeGroupA").unwrap(),
        false,
        false,
    );
    register(&open, true)?;
    open.set_title("Existing")?;
    tabs::action_in(app, "reopen", host.label())?;
    assert!(membership(&open).is_none());
    assert_eq!(order(app, host.label()).len(), 4);
    let blank = Tab::new(
        &host,
        crate::Url::parse("about:blank").unwrap(),
        false,
        false,
    );
    register(&blank, true)?;
    blank.set_title("Blank")?;
    run(format!("new/{}", blank.label()));
    run(format!("delete/{}", membership(&blank).unwrap().id));
    assert!(app
        .state::<policy::State>()
        .lock()
        .unwrap()
        .closed
        .is_empty());
    for t in Tab::all(app).into_iter().filter(|t| !t.private()) {
        close_inner(&t, false)?;
    }
    assert_eq!(order(app, host.label()), [a.label(), b.label()]);
    movement::smoke(a, b)?;
    eprintln!("Tab groups OK");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Group, String) {
        let mut g = Group::default();
        for k in ["home-w", "left", "a", "right", "b", "c"] {
            g.register(k);
        }
        let id = g.create_set("a", TabGroup::new(0, true));
        g.append("b", &id);
        g.append("c", &id);
        (g, id)
    }
    #[test]
    fn tab_colors_follow_selection_and_window_moves() {
        let mut model = Model::default();
        let (mut g, id) = fixture();
        g.select("a");
        let pins = ["left".to_owned()].into();
        g.click("shift", "b", &pins);
        g.click("context", "a", &pins);
        for key in g.color_targets("a") {
            model.set_color(key, Some(4));
        }
        assert_eq!(model.colors.len(), 2);
        g.click("context", "right", &pins);
        for key in g.color_targets("right") {
            model.set_color(key, Some(2));
        }
        assert_eq!(model.colors["right"], 2);
        assert_eq!(model.colors["a"], 4);
        g.click("shift", "b", &pins);
        g.click("context", "left", &pins);
        assert_eq!(g.color_targets("left").collect::<Vec<_>>(), ["left"]);
        g.leave("b");
        assert_eq!(model.colors["b"], 4);
        g.append("b", &id);
        assert_eq!(model.colors["b"], 4);
        g.detach("b");
        model.groups.insert("source".into(), g);
        model
            .groups
            .entry("destination".into())
            .or_default()
            .register("b");
        model.remove_host("source");
        assert_eq!(model.colors, HashMap::from([("b".into(), 4)]));
        model.set_color("b", None);
        assert!(model.colors.is_empty());
    }

    #[test]
    fn contiguous_removal_and_pinning() {
        let (mut g, id) = fixture();
        assert_eq!(g.order, ["home-w", "left", "a", "b", "c", "right"]);
        g.leave("b");
        assert_eq!(g.order, ["home-w", "left", "a", "c", "b", "right"]);
        g.leave("a");
        assert_eq!(g.bounds(&id), Some((3, 3)));
        g.arrange_pins(&["c".to_owned()].into());
        assert_eq!(g.order[1], "c");
        assert!(g.sets.is_empty() && g.members.is_empty());
    }
    #[test]
    fn next_visible_and_automatic_expansion() {
        let (mut g, id) = fixture();
        assert_eq!(g.successor(&id).unwrap(), "right");
        g.create_set("right", TabGroup::new(1, false));
        g.sets[1].expanded = false;
        assert_eq!(g.successor(&id).unwrap(), "left");
        g.create_set("left", TabGroup::new(2, false));
        g.sets[2].expanded = false;
        assert!(g.successor(&id).is_none());
        g.select("right");
        assert!(g.sets[1].expanded);
        g.dissolve(&id);
        assert_eq!(g.sets.len(), 2);
        assert!(g.of("right").is_some());
    }
    #[test]
    fn names_colors_and_id_collision() {
        let (mut g, id) = fixture();
        assert_eq!(g.info(&id).unwrap().name, "그룹 1");
        assert_eq!(id.len(), 32);
        let other = g.create_set("right", g.sets[0].clone());
        assert_ne!(id, other);
        for n in 0..17 {
            let s = TabGroup::new(n, false);
            assert_eq!(s.name, format!("Group {}", n + 1));
            assert_eq!(s.color, n % 8);
        }
    }
    #[test]
    fn replacement_number_and_visible_successors() {
        let (mut g, _) = fixture();
        g.new_set("right", false);
        g.new_set("right", false);
        assert_eq!(g.sets[1].name, "Group 2");
        assert_eq!(g.sets[1].color, 1);
        g.sets[0].expanded = false;
        assert_eq!(
            g.visible_documents().cloned().collect::<Vec<_>>(),
            ["left", "right"]
        );
        g.select("left");
        assert_eq!(g.after_removal("left").unwrap(), "right");
        assert_eq!(g.detach("left").unwrap(), "right");
        g.select("right");
        assert_eq!(g.detach("right").unwrap(), "home-w");
    }
}
