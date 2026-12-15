use crate::{desktop, policy, tabs, AppHandle, Manager, Tab};
use std::{collections::HashMap, sync::Mutex};
use tauri::{window::WindowBuilder, LogicalPosition, LogicalSize, WindowEvent};

pub const HEIGHT: f64 = 38.;
#[derive(Default)]
pub struct Model {
    pub persist: bool,
    focused: String,
    groups: std::collections::BTreeMap<String, Group>,
    titles: HashMap<String, String>,
}
#[derive(Default, Clone)]
struct Group {
    pub active: String,
    last_document: String,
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
pub fn order(app: &AppHandle) -> Vec<String> {
    group(app, &focused(app))
        .order
        .into_iter()
        .filter(|id| !is_home(id))
        .collect()
}
pub fn all_tabs(app: &AppHandle) -> Vec<String> {
    let state = app.state::<State>();
    let model = state.lock().unwrap();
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
        g.reorder(id, index)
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
        WindowEvent::Focused(true) => app.state::<State>().lock().unwrap().focused = id.clone(),
        WindowEvent::CloseRequested { .. } => {
            tabs::snapshot(&app);
            if app.windows().len() > 1 {
                for key in group(&app, &id).order {
                    if let Some(w) = Tab::get(&app, &key) {
                        policy::forget(
                            &app,
                            &key,
                            if is_home(&key) {
                                None
                            } else {
                                policy::closed_item(&w)
                            },
                        );
                    }
                }
            }
        }
        WindowEvent::Destroyed => {
            crate::export::window_closed(&app, &id);
            crate::preload::destroyed(&app, &id);
            let state = app.state::<State>();
            let mut model = state.lock().unwrap();
            if let Some(g) = model.groups.remove(&id) {
                for key in g.order {
                    model.titles.remove(&key);
                    Tab::forget(&app, &key);
                }
            }
            if model.focused == id {
                model.focused = model.groups.keys().next().cloned().unwrap_or_default();
            }
        }
        _ => (),
    });
    Ok(host)
}
pub fn active(app: &AppHandle) -> Option<Tab> {
    let label = group(app, &focused(app)).active;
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
pub fn select(w: &Tab) -> tauri::Result<()> {
    let app = w.app_handle();
    let host = w.window();
    let previous = Tab::get(app, &group(app, host.label()).active);
    let view = if w.crashed() {
        None
    } else {
        let view = w.wake(false)?;
        fit(w)?;
        view.show()?;
        Some(view)
    };
    if let Some(old) = previous.filter(|t| t.label() != w.label() && !t.crashed()) {
        old.view()?.hide()?;
    }
    {
        let state = app.state::<State>();
        let mut model = state.lock().unwrap();
        model.focused = host.label().into();
        let group = model.groups.entry(host.label().into()).or_default();
        group.active = w.label().into();
        if !is_home(w.label()) {
            group.last_document = group.active.clone();
        }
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
    desktop::crash_screen(w)?;
    view.map_or(Ok(()), |v| v.set_focus())
}
pub fn cycle(app: &AppHandle, by: isize) -> tauri::Result<()> {
    let Some(w) = active(app) else { return Ok(()) };
    cycle_from(&w, by)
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
    if group.order.len() == 1 {
        return w.window().close();
    }
    if w.selected() {
        cycle_from(w, 1)?
    }
    let closed = policy::closed_item(w);
    if !w.sleeping() && !w.crashed() {
        w.view()?.close()?;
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
    model.titles.remove(w.label());
    drop(model);
    desktop::remove(&host, w.label());
    tabs::snapshot(app);
    Ok(())
}

pub fn transfer(w: &Tab, destination: Option<&str>) -> tauri::Result<()> {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    let app = w.app_handle();
    let source = w.window();
    let old = group(app, source.label());
    if is_home(w.label())
        || !old.order.iter().any(|id| id == w.label())
        || (destination.is_none() && old.order.len() < 2)
    {
        return Ok(());
    }
    let dest = if let Some(label) = destination {
        let Some(host) = Tab::get(app, label).map(|tab| tab.window()) else {
            return Ok(());
        };
        if host.label() == source.label() {
            return Ok(());
        }
        host
    } else {
        let id = format!(
            "window-{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let host = create_host(app, &id)?;
        if let Ok(mut pos) = source.outer_position() {
            pos.x += 48;
            pos.y += 48;
            let _ = host.set_position(pos);
        }
        host
    };
    // Move the live WKWebView, retaining its JS heap, history and document state.
    if let Err(err) = w.reparent(&dest) {
        let _ = w.reparent(&source);
        if destination.is_none() {
            let _ = dest.destroy();
        }
        return Err(err);
    }
    {
        let state = app.state::<State>();
        let mut model = state.lock().unwrap();
        let previous = model.groups.get_mut(source.label()).unwrap();
        previous.order.retain(|id| id != w.label());
        if previous.active == w.label() {
            previous.active.clear();
        }
        model
            .groups
            .get_mut(dest.label())
            .unwrap()
            .order
            .push(w.label().into());
    }
    desktop::remove(&source, w.label());
    if old.active == w.label() && old.order.len() > 1 {
        let i = old.order.iter().position(|id| id == w.label()).unwrap();
        if let Some(next) = Tab::get(app, &old.order[(i + 1) % old.order.len()]) {
            select(&next)?;
        }
    }
    dest.show()?;
    select(w)?;
    if old.order.len() == 1 {
        source.destroy()?;
    }
    tabs::snapshot(app);
    Ok(())
}
impl Group {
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
