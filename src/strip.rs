use crate::{desktop, policy, tabs, AppHandle, Manager, Tab};
use std::{collections::HashMap, sync::Mutex};
use tauri::{window::WindowBuilder, LogicalPosition, LogicalSize, WindowEvent};

pub const HEIGHT: f64 = 38.;
#[derive(Default)]
pub struct Model {
    pub active: String,
    pub persist: bool,
    pub order: Vec<String>,
    pub titles: HashMap<String, String>,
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
        self.app_handle().state::<State>().lock().unwrap().active == self.label()
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let host = WindowBuilder::new(app, "workspace")
        .title("figma-plus")
        .inner_size(1280., 840.)
        .min_inner_size(720., 480.)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .build()?;
    desktop::install(&host)?;
    let app = app.clone();
    host.on_window_event(move |event| match event {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            if let Some(w) = active(&app) {
                let _ = fit(&w);
            }
        }
        WindowEvent::CloseRequested { .. } => tabs::snapshot(&app),
        _ => (),
    });
    Ok(())
}
pub fn active(app: &AppHandle) -> Option<Tab> {
    let label = app.state::<State>().lock().unwrap().active.clone();
    app.get_webview(&label)
}
pub fn size(host: &tauri::Window) -> tauri::Result<LogicalSize<f64>> {
    let mut size = host.inner_size()?.to_logical::<f64>(host.scale_factor()?);
    size.height = (size.height - HEIGHT).max(1.);
    Ok(size)
}
fn fit(w: &Tab) -> tauri::Result<()> {
    w.set_size(size(&w.window())?)?;
    w.set_position(LogicalPosition::new(0., HEIGHT))
}
pub fn register(w: &Tab, deferred: bool) -> tauri::Result<()> {
    let app = w.app_handle();
    app.state::<State>()
        .lock()
        .unwrap()
        .order
        .push(w.label().into());
    desktop::update(w, None);
    if deferred {
        w.hide()
    } else {
        select(w)
    }
}
pub fn select(w: &Tab) -> tauri::Result<()> {
    let app = w.app_handle();
    let previous = active(app);
    fit(w)?;
    w.show()?;
    if let Some(old) = previous.filter(|t| t.label() != w.label()) {
        old.hide()?;
    }
    app.state::<State>().lock().unwrap().active = w.label().to_owned();
    policy::activate(w);
    w.window().set_title(&w.title()?)?;
    desktop::update(w, None);
    w.set_focus()
}
pub fn cycle(app: &AppHandle, by: isize) -> tauri::Result<()> {
    let Some(w) = active(app) else { return Ok(()) };
    let list = app.state::<State>().lock().unwrap().order.clone();
    if let Some(i) = list.iter().position(|s| s == w.label()) {
        let next = (i as isize + by).rem_euclid(list.len() as isize) as usize;
        if let Some(target) = app.get_webview(&list[next]) {
            select(&target)?
        }
    }
    Ok(())
}
pub fn close(w: &Tab) -> tauri::Result<()> {
    let app = w.app_handle();
    let state = app.state::<State>();
    let order = state.lock().unwrap().order.clone();
    if order.len() == 1 {
        return w.window().close();
    }
    if w.selected() {
        cycle(app, 1)?
    }
    let closed = policy::closed_item(w);
    w.close()?;
    policy::forget(app, w.label(), closed);
    let mut model = state.lock().unwrap();
    model.order.retain(|id| id != w.label());
    model.titles.remove(w.label());
    drop(model);
    desktop::remove(app, w.label());
    tabs::snapshot(app);
    Ok(())
}

impl Model {
    pub fn reorder(&mut self, label: &str, index: usize) {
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
    fn moving_a_tab_keeps_its_identity() {
        let mut m = Model {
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
