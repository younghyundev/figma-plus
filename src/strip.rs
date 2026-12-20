use crate::{desktop, policy, tabs, AppHandle, Manager, Tab};
use std::{collections::HashMap, sync::Mutex};
use tauri::{window::WindowBuilder, LogicalPosition, LogicalSize, WindowEvent};

#[path = "alias.rs"]
pub mod alias;
#[path = "dock.rs"]
pub mod dock;
#[path = "groups.rs"]
pub mod groups;
pub const HEIGHT: f64 = 38.;
#[derive(Default)]
pub struct Model {
    pub persist: bool,
    focused: String,
    groups: std::collections::BTreeMap<String, Group>,
    colors: HashMap<String, usize>,
    aliases: HashMap<String, String>,
    titles: HashMap<String, String>,
}
#[derive(Default, Clone)]
struct Group {
    pub active: String,
    last_document: String,
    selection: std::collections::HashSet<String>,
    sets: Vec<groups::TabGroup>,
    members: HashMap<String, String>,
    pub order: Vec<String>,
}
pub type State = Mutex<Model>;

pub trait Caption {
    fn title(&self) -> tauri::Result<String>;
    fn set_title(&self, name: &str) -> tauri::Result<()>;
    fn selected(&self) -> bool;
}
impl Caption for Tab {
    fn title(&self) -> tauri::Result<String> {
        Ok(self
            .app_handle()
            .state::<State>()
            .lock()
            .unwrap()
            .titles
            .get(self.label())
            .cloned()
            .unwrap_or_else(|| "figma-plus".into()))
    }
    fn set_title(&self, name: &str) -> tauri::Result<()> {
        self.app_handle()
            .state::<State>()
            .lock()
            .unwrap()
            .titles
            .insert(self.label().to_owned(), name.to_owned());
        if self.selected() {
            self.window().set_title(name)?
        }
        desktop::update(self, None);
        Ok(())
    }
    fn selected(&self) -> bool {
        group(self.app_handle(), self.window().label()).active == self.label()
    }
}

fn group(app: &AppHandle, host: &str) -> Group {
    app.state::<State>()
        .lock()
        .unwrap()
        .groups
        .get(host)
        .cloned()
        .unwrap_or_default()
}
pub fn focused(app: &AppHandle) -> String {
    app.state::<State>().lock().unwrap().focused.clone()
}
pub fn is_home(id: &str) -> bool {
    id.starts_with("home-")
}
pub fn order(app: &AppHandle, host: &str) -> Vec<String> {
    group(app, host)
        .order
        .into_iter()
        .filter(|id| !is_home(id))
        .collect()
}
pub fn numbered(app: &AppHandle, host: &str, index: usize) -> Option<String> {
    group(app, host).visible_documents().nth(index).cloned()
}
pub fn all_tabs(app: &AppHandle) -> Vec<String> {
    ordered_tabs(&app.state::<State>().lock().unwrap())
}

fn ordered_tabs(model: &Model) -> Vec<String> {
    let mut groups: Vec<_> = model.groups.iter().collect();
    groups.sort_by_key(|(id, _)| **id != model.focused);
    groups
        .into_iter()
        .flat_map(|(_, g)| g.order.clone())
        .collect()
}
pub fn reorder(w: &Tab, id: &str, index: usize) {
    let host = w.window();
    if let Some(g) = w
        .app_handle()
        .state::<State>()
        .lock()
        .unwrap()
        .groups
        .get_mut(host.label())
    {
        if g.sets.is_empty() {
            g.reorder(id, index)
        }
    }
}
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    create_host(app, "workspace")?;
    app.state::<State>().lock().unwrap().focused = "workspace".into();
    Ok(())
}
fn create_host(app: &AppHandle, id: &str) -> tauri::Result<tauri::Window> {
    let host = WindowBuilder::new(app, id)
        .visible(id == "workspace")
        .title("figma-plus")
        .inner_size(1280., 840.)
        .min_inner_size(720., 480.)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .build()?;
    desktop::install(&host)?;
    let id = id.to_owned();
    app.state::<State>()
        .lock()
        .unwrap()
        .groups
        .insert(id.clone(), Group::default());
    let app = app.clone();
    host.on_window_event(move |event| match event {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            if let Some(w) = Tab::get(&app, &group(&app, &id).active) {
                let _ = fit(&w);
            }
        }
        WindowEvent::Focused(true) => {
            app.state::<State>().lock().unwrap().focused = id.clone();
            if let Some(tab) = menu_source(&app, &id).filter(Tab::sleeping) {
                desktop::defer_wake(&tab);
            }
        }
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if let Some(host) = app.get_window(&id) {
                crate::unsaved::close_window(host);
            }
        }
        WindowEvent::Destroyed => {
            crate::export::window_closed(&app, &id);
            crate::preload::destroyed(&app, &id);
            forget_host(&app, &id);
            tabs::snapshot(&app);
        }
        _ => (),
    });
    Ok(host)
}
pub fn remember_window(app: &AppHandle, id: &str) {
    if app.windows().len() > 1 {
        for key in group(app, id).order {
            if let Some(w) = Tab::get(app, &key) {
                policy::forget(
                    app,
                    &key,
                    if is_home(&key) {
                        None
                    } else {
                        policy::closed_item(&w)
                    },
                );
            }
        }
        policy::history::save_closed(app);
    } else {
        tabs::snapshot(app);
    }
}
pub(crate) fn forget_host(app: &AppHandle, id: &str) {
    let state = app.state::<State>();
    let removed = state.lock().unwrap().remove_host(id);
    for key in removed {
        Tab::forget(app, &key);
    }
}

impl Model {
    fn remove_host(&mut self, id: &str) -> Vec<String> {
        let removed = self.groups.remove(id).unwrap_or_default().order;
        for key in &removed {
            self.forget_tab(key);
        }
        if self.focused == id {
            self.focused = self.groups.keys().next().cloned().unwrap_or_default();
        }
        removed
    }
}

pub fn active(app: &AppHandle) -> Option<Tab> {
    active_in(app, &focused(app))
}
pub fn active_in(app: &AppHandle, host: &str) -> Option<Tab> {
    let label = group(app, host).active;
    Tab::get(app, &label)
}
pub fn size(host: &tauri::Window) -> tauri::Result<LogicalSize<f64>> {
    let mut size = host.inner_size()?.to_logical::<f64>(host.scale_factor()?);
    size.height = (size.height - HEIGHT).max(1.);
    Ok(size)
}
fn fit(w: &Tab) -> tauri::Result<()> {
    let view = w.view()?;
    view.set_size(size(&w.window())?)?;
    view.set_position(LogicalPosition::new(0., HEIGHT))
}
pub fn register(w: &Tab, deferred: bool) -> tauri::Result<()> {
    let app = w.app_handle();
    app.state::<State>()
        .lock()
        .unwrap()
        .groups
        .entry(w.window().label().into())
        .or_default()
        .register(w.label());
    desktop::update(w, None);
    if deferred {
        Ok(())
    } else {
        select(w)
    }
}
// Only for a newly restored host. Leave focus and the webview registry alone.
pub fn select_placeholder(host: &tauri::Window) -> tauri::Result<()> {
    let app = host.app_handle();
    let first = app
        .state::<State>()
        .lock()
        .unwrap()
        .select_placeholder(host.label());
    if let Some((id, title)) = first {
        if let Some(tab) = Tab::get(app, &id) {
            host.set_title(&title)?;
            groups::sync(host, "");
            desktop::update(&tab, None);
        }
    }
    Ok(())
}

impl Model {
    fn select_placeholder(&mut self, host: &str) -> Option<(String, String)> {
        let id = self.groups.get_mut(host)?.select_first()?;
        let title = self.titles.get(&id)?.clone();
        Some((id, title))
    }
}

pub fn restore(w: &Tab) -> tauri::Result<()> {
    let view = w.wake_for_reload()?;
    fit(w)?;
    desktop::refresh_rate(&view, true);
    view.show()
}

pub fn select(w: &Tab) -> tauri::Result<()> {
    let app = w.app_handle();
    let host = w.window();
    let previous = Tab::get(app, &group(app, host.label()).active);
    let view = if w.crashed() {
        None
    } else {
        let view = w.wake(false)?;
        fit(w)?;
        desktop::refresh_rate(&view, true);
        view.show()?;
        Some(view)
    };
    if let Some(old) = previous.filter(|t| t.label() != w.label() && !t.crashed() && !t.sleeping())
    {
        let old_view = old.view()?;
        crate::preview::capture(old.label(), &old_view);
        old_view.hide()?;
        desktop::refresh_rate(&old_view, false);
    }
    {
        let state = app.state::<State>();
        let mut model = state.lock().unwrap();
        model.focused = host.label().into();
        let group = model.groups.entry(host.label().into()).or_default();
        group.select(w.label());
    }
    if host.is_minimized()? {
        host.unminimize()?;
    }
    if !host.is_focused()? {
        host.set_focus()?;
    }
    policy::activate(w);
    w.window().set_title(&w.title()?)?;
    desktop::update(w, None);
    if !group(app, host.label()).sets.is_empty() {
        groups::sync(&host, "");
    }
    desktop::crash_screen(w)?;
    view.map_or(Ok(()), |v| v.set_focus())
}
pub fn cycle_from(w: &Tab, by: isize) -> tauri::Result<()> {
    let app = w.app_handle();
    let list = group(app, w.window().label()).order;
    if let Some(i) = list.iter().position(|s| s == w.label()) {
        let next = (i as isize + by).rem_euclid(list.len() as isize) as usize;
        if let Some(target) = Tab::get(app, &list[next]) {
            select(&target)?
        }
    }
    Ok(())
}
pub fn close(w: &Tab) -> tauri::Result<()> {
    if is_home(w.label()) {
        return close_inner(w, true);
    }
    crate::unsaved::close_tabs(w.window(), vec![w.label().to_owned()], None);
    Ok(())
}
fn last_tab(order: &[String], id: &str) -> bool {
    matches!(order,[last] if last==id)
}

#[test]
fn stale_close_keeps_other_last_tab() {
    assert!(!last_tab(&["other".into()], "closed"));
    assert!(last_tab(&["other".into()], "other"));
}

pub(crate) fn close_inner(w: &Tab, remember: bool) -> tauri::Result<()> {
    let app = w.app_handle();
    let state = app.state::<State>();
    let host = w.window();
    let group = group(app, host.label());
    if is_home(w.label()) && group.order.len() > 1 {
        let id = group
            .order
            .iter()
            .find(|id| **id == group.last_document)
            .unwrap_or(&group.order[1]);
        if let Some(tab) = Tab::get(app, id) {
            return select(&tab);
        }
        return Ok(());
    }
    if last_tab(&group.order, w.label()) {
        // The tab decision already covers this last document.
        remember_window(app, host.label());
        if let Ok(view) = w.view() {
            crate::unsaved::closed(&view);
        }
        return host.destroy();
    }
    if w.selected() {
        if let Some(next) = group
            .after_removal(w.label())
            .and_then(|k| Tab::get(app, &k))
        {
            select(&next)?;
        } else {
            crate::show_home(&host, w.private())?;
        }
    }
    let closed = if remember {
        policy::closed_item(w)
    } else {
        None
    };
    if !w.sleeping() && !w.crashed() {
        let view = w.view()?;
        crate::unsaved::closed(&view);
        view.close()?;
    }
    Tab::forget(app, w.label());
    policy::forget(app, w.label(), closed);
    let mut model = state.lock().unwrap();
    model
        .groups
        .get_mut(host.label())
        .unwrap()
        .order
        .retain(|id| id != w.label());
    model
        .groups
        .get_mut(host.label())
        .unwrap()
        .forget_member(w.label());
    model.forget_tab(w.label());
    drop(model);
    desktop::remove(&host, w.label());
    groups::sync(&host, "");
    tabs::snapshot(app);
    Ok(())
}

fn cascade_source<'a, T>(windows: &'a HashMap<String, T>, focused: &str) -> Option<&'a T> {
    windows.get(focused).or_else(|| windows.values().next())
}

pub fn offset_host(
    app: &AppHandle,
    source: Option<&tauri::Window>,
) -> tauri::Result<tauri::Window> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    let id = format!(
        "window-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let host = create_host(app, &id)?;
    if let Some(source) = source {
        desktop::cascade(&host, source);
    }
    Ok(host)
}

pub fn new_window(app: &AppHandle, private: bool) -> tauri::Result<Tab> {
    let windows = app.windows();
    let host = offset_host(app, cascade_source(&windows, &focused(app)))?;
    let result = crate::show_home(&host, private).and_then(|home| {
        app.show()?;
        host.show()?;
        desktop::activate();
        host.set_focus()?;
        Ok(home)
    });
    if result.is_err() {
        let _ = host.destroy();
    }
    result
}

fn should_close(id: &str, keep: &str, pinned: bool) -> bool {
    id != keep && !is_home(id) && !pinned
}

fn menu_target(host: &str, owner: &str, hidden: bool, group: &Group, id: &str) -> bool {
    host == owner && !hidden && group.order.iter().any(|key| key == id)
}

pub fn in_menu_window(host: &str, tab: &Tab) -> bool {
    menu_target(
        host,
        tab.window().label(),
        crate::preload::hidden(tab),
        &group(tab.app_handle(), host),
        tab.label(),
    )
}

pub fn menu_source(app: &AppHandle, host: &str) -> Option<Tab> {
    Tab::get(app, &group(app, host).active).filter(|tab| in_menu_window(host, tab))
}

pub fn close_others(keep: &Tab) -> tauri::Result<()> {
    if !in_menu_window(keep.window().label(), keep) {
        return Ok(());
    }
    // Select once so closing the active tab never wakes an intermediate tab.
    select(keep)?;
    let app = keep.app_handle();
    let ids = group(app, keep.window().label())
        .order
        .into_iter()
        .filter(|id| should_close(id, keep.label(), policy::pinned(app, id)))
        .collect();
    crate::unsaved::close_tabs(keep.window(), ids, None);
    Ok(())
}

pub fn transfer(w: &Tab, destination: Option<&str>) -> tauri::Result<()> {
    let app = w.app_handle();
    let source = w.window();
    let old = group(app, source.label());
    if !old.can_transfer(w.label(), destination) {
        return Ok(());
    }
    let dest = if let Some(label) = destination {
        let Some(host) = Tab::get(app, label)
            .filter(|tab| in_menu_window(tab.window().label(), tab))
            .map(|tab| tab.window())
        else {
            return Ok(());
        };
        if host.label() == source.label() {
            return Ok(());
        }
        host
    } else {
        offset_host(app, Some(&source))?
    };
    // Move the live WKWebView, retaining its JS heap, history and document state.
    if let Err(err) = w.reparent(&dest) {
        let _ = w.reparent(&source);
        if destination.is_none() {
            let _ = dest.destroy();
        }
        return Err(err);
    }
    let successor = {
        let state = app.state::<State>();
        let mut model = state.lock().unwrap();
        let previous = model.groups.get_mut(source.label()).unwrap();
        let successor = previous.detach(w.label());
        model
            .groups
            .get_mut(dest.label())
            .unwrap()
            .order
            .push(w.label().into());
        successor
    };
    desktop::remove(&source, w.label());
    groups::sync(&source, "");
    if let Some(next) = successor.and_then(|id| Tab::get(app, &id)) {
        select(&next)?;
    } else if old.active == w.label() && old.order.len() > 1 {
        crate::show_home(&source, w.private())?;
    }
    dest.show()?;
    select(w)?;
    groups::pins(&dest);
    if old.order.len() == 1 {
        source.destroy()?;
    }
    tabs::snapshot(app);
    Ok(())
}
impl Group {
    fn select(&mut self, id: &str) {
        self.reveal(id);
        self.active = id.into();
        if !is_home(id) {
            self.last_document = id.into();
        }
    }

    fn select_first(&mut self) -> Option<String> {
        let first = self.order.first()?.clone();
        self.select(&first);
        Some(first)
    }

    fn visible_documents(&self) -> impl Iterator<Item = &String> {
        self.order
            .iter()
            .filter(|k| !is_home(k) && self.of(k).is_none_or(|s| s.expanded))
    }

    fn after_removal(&self, id: &str) -> Option<String> {
        let index = self.order.iter().position(|key| key == id)?;
        self.order[index + 1..]
            .iter()
            .chain(&self.order[..index])
            .find(|k| !is_home(k) && self.of(k).is_none_or(|s| s.expanded))
            .or_else(|| self.order.iter().find(|k| is_home(k)))
            .cloned()
    }

    fn detach(&mut self, id: &str) -> Option<String> {
        let index = self.order.iter().position(|key| key == id)?;
        let next = if self.active == id {
            self.active.clear();
            self.after_removal(id)
        } else {
            None
        };
        self.order.remove(index);
        self.forget_member(id);
        next
    }

    fn can_transfer(&self, id: &str, destination: Option<&str>) -> bool {
        !is_home(id)
            && (destination.is_some() || self.order.len() >= 2)
            && self.order.iter().any(|key| key == id)
    }

    fn register(&mut self, id: &str) {
        if is_home(id) {
            self.order.insert(0, id.into());
        } else {
            self.order.push(id.into());
        }
    }
    pub fn reorder(&mut self, label: &str, index: usize) {
        if is_home(label) {
            return;
        }
        let index = index.saturating_add(usize::from(
            self.order.first().is_some_and(|id| is_home(id)),
        ));
        if index >= self.order.len() {
            return;
        }
        if let Some(i) = self.order.iter().position(|id| id == label) {
            let id = self.order.remove(i);
            self.order.insert(index, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_selection_tracks_the_first_document_across_home() {
        let mut group = Group::default();
        assert_eq!(group.select_first(), None);
        group.register("a");
        group.register("b");
        assert_eq!(group.select_first().as_deref(), Some("a"));
        assert_eq!(group.active, "a");
        group.select("home-window");
        assert_eq!(group.last_document, "a");
    }

    #[test]
    fn removing_focused_fixture_before_destroyed_restores_workspace() {
        let mut model = Model {
            focused: "window-2".into(),
            ..Default::default()
        };
        model.groups.entry("workspace".into()).or_default();
        let group = model.groups.entry("window-2".into()).or_default();
        group.register("D");
        group.register("C");
        group.register("A");
        group.select("A");
        assert_eq!(model.remove_host("window-2"), ["D", "C", "A"]);
        assert_eq!(model.focused, "workspace");
        assert!(ordered_tabs(&model).is_empty());
        model.groups.get_mut("workspace").unwrap().register("a");
        assert!(model.remove_host("window-2").is_empty());
        assert_eq!(ordered_tabs(&model), ["a"]);
    }

    #[test]
    fn closing_window_leaves_only_surviving_tabs_for_capture() {
        let mut model = Model {
            focused: "closing".into(),
            ..Default::default()
        };
        model
            .groups
            .entry("closing".into())
            .or_default()
            .register("pinned");
        model
            .groups
            .entry("other".into())
            .or_default()
            .register("kept");
        assert_eq!(ordered_tabs(&model), ["pinned", "kept"]);
        model.remove_host("closing");
        assert_eq!(ordered_tabs(&model), ["kept"]);
        model.remove_host("other");
        assert!(ordered_tabs(&model).is_empty());
    }

    #[test]
    fn placeholder_uses_first_tab_title_without_taking_focus() {
        let mut model = Model {
            focused: "workspace".into(),
            ..Default::default()
        };
        let group = model.groups.entry("background".into()).or_default();
        group.register("first");
        group.register("second");
        let mut set = groups::TabGroup::new(0, false);
        set.expanded = false;
        group.members.insert("first".into(), set.id.clone());
        group.sets.push(set);
        for title in ["Tab 1", "★ Tab 1"] {
            model.titles.insert("first".into(), title.into());
            assert_eq!(
                model.select_placeholder("background"),
                Some(("first".into(), title.into()))
            );
            assert_eq!(model.focused, "workspace");
            assert!(model.groups["background"].sets[0].expanded);
        }
    }

    #[test]
    fn focused_window_precedes_other_groups() {
        let mut model = Model {
            focused: "z".into(),
            ..Default::default()
        };
        for (host, tab) in [("a", "one"), ("z", "three"), ("z", "two")] {
            model.groups.entry(host.into()).or_default().register(tab);
        }
        assert_eq!(ordered_tabs(&model), ["three", "two", "one"]);
    }

    #[test]
    fn cascade_uses_a_live_window_when_available() {
        let mut windows = HashMap::new();
        assert_eq!(cascade_source(&windows, "gone"), None);
        windows.insert("first".into(), 1);
        assert_eq!(cascade_source(&windows, "gone"), Some(&1));
        windows.insert("second".into(), 2);
        assert_eq!(cascade_source(&windows, "second"), Some(&2));
    }

    #[test]
    fn two_documents_can_detach_without_home() {
        let mut group = Group::default();
        group.register("first");
        group.register("second");
        assert!(group.can_transfer("first", None));
        assert!(group.can_transfer("second", None));
    }

    #[test]
    fn detaching_selected_tab_selects_the_remaining_document() {
        let mut group = Group::default();
        group.register("a");
        group.register("b");
        group.select("b");
        let next = group.detach("b").unwrap();
        group.select(&next);
        assert_eq!(group.order, ["a"]);
        assert_eq!(group.active, "a");
        assert_eq!(group.last_document, "a");
    }

    #[test]
    fn lone_document_can_join_but_not_detach() {
        let mut group = Group::default();
        group.register("tab");
        assert!(!group.can_transfer("tab", None));
        assert!(group.can_transfer("tab", Some("other")));
        group.register("home-window");
        assert!(group.can_transfer("tab", None));
        assert!(!group.can_transfer("home-window", None));
    }

    #[test]
    fn menu_requires_visible_registered_tab_in_origin_window() {
        let mut group = Group::default();
        group.register("tab");
        assert!(menu_target("a", "a", false, &group, "tab"));
        assert!(!menu_target("a", "b", false, &group, "tab"));
        assert!(!menu_target("a", "a", true, &group, "tab"));
        assert!(!menu_target("a", "a", false, &group, "missing"));
    }

    #[test]
    fn bulk_close_protects_home_pins_and_requested_tab() {
        for keep in ["home-window", "target"] {
            assert!(!should_close("home-window", keep, false));
            assert!(!should_close("pin", keep, true));
            assert_eq!(should_close("target", keep, false), keep != "target");
            assert!(should_close("other", keep, false));
        }
    }
    #[test]
    fn home_stays_before_draggable_documents() {
        let mut g = Group::default();
        g.register("a");
        g.register("home-workspace");
        g.register("b");
        g.reorder("b", 0);
        g.reorder("home-workspace", 1);
        assert_eq!(g.order, ["home-workspace", "b", "a"]);
    }
    #[test]
    fn moving_a_tab_keeps_its_identity() {
        let mut m = Group {
            order: vec!["a".into(), "b".into(), "c".into()],
            active: "b".into(),
            ..Default::default()
        };
        m.reorder("b", 0);
        assert_eq!(m.order, ["b", "a", "c"]);
        m.reorder("b", 2);
        m.reorder("a", 9);
        m.reorder("closed", 0);
        assert_eq!(m.order, ["a", "c", "b"]);
        assert_eq!(m.active, "b");
    }
}
