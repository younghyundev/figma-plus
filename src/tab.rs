//! A native tab outlives its WebKit renderer. Keep only IDs in app state:
//! retaining a Webview or Window here would also retain the application.
use crate::{desktop, policy, session, strip, AppHandle, Manager, Url, HOME};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
};
use tauri::{Webview, Window};

pub type Registry = Mutex<HashMap<String, Record>>;
pub struct Record {
    host: String,
    private: bool,
    from_new_file: bool,
    page: Page,
}
enum Page {
    Live(String, Url),
    Crashed(Url),
    Sleeping(Url),
}

#[derive(Clone)]
pub struct Tab {
    id: String,
    host: Window,
}

fn focus_on_wake(background: bool, crashed: bool, selected: bool) -> bool {
    !background && (!crashed || selected)
}

#[test]
fn batch_reload_never_focuses_crashed_tabs() {
    for selected in [true, false] {
        assert!(!focus_on_wake(true, true, selected));
        assert_eq!(focus_on_wake(false, true, selected), selected);
    }
}

impl Page {
    fn retarget(&mut self, target: &Url) -> bool {
        match self {
            Self::Sleeping(url) | Self::Crashed(url)
                if crate::node_link::should_move(url, target) =>
            {
                *url = target.clone();
                true
            }
            _ => false,
        }
    }
}

impl Tab {
    pub fn retarget_unloaded(&self, target: &Url) -> bool {
        self.host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get_mut(&self.id)
            .is_some_and(|r| r.page.retarget(target))
    }

    pub fn new(host: &Window, url: Url, private: bool, home: bool) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = if home {
            format!("home-{}", host.label())
        } else {
            format!("tab-{:08}", NEXT.fetch_add(1, Ordering::Relaxed))
        };
        host.state::<Registry>().lock().unwrap().insert(
            id.clone(),
            Record {
                host: host.label().into(),
                private,
                from_new_file: crate::tabs::is_new_file(&url),
                page: Page::Sleeping(url),
            },
        );
        Self {
            id,
            host: host.clone(),
        }
    }
    pub fn get(app: &AppHandle, id: &str) -> Option<Self> {
        let host = app
            .state::<Registry>()
            .lock()
            .unwrap()
            .get(id)?
            .host
            .clone();
        Some(Self {
            id: id.into(),
            host: app.get_window(&host)?,
        })
    }
    pub fn all(app: &AppHandle) -> Vec<Self> {
        strip::all_tabs(app)
            .iter()
            .filter_map(|id| Self::get(app, id))
            .collect()
    }
    pub fn label(&self) -> &str {
        &self.id
    }
    pub fn app_handle(&self) -> &AppHandle {
        self.host.app_handle()
    }
    pub fn window(&self) -> Window {
        let id = self
            .host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get(&self.id)
            .map(|r| r.host.clone());
        id.filter(|id| id != self.host.label())
            .and_then(|id| self.app_handle().get_window(&id))
            .unwrap_or_else(|| self.host.clone())
    }
    pub fn forget(app: &AppHandle, id: &str) {
        crate::preview::forget(id);
        crate::ram_warning::forget(app, id);
        let record = app.state::<Registry>().lock().unwrap().remove(id);
        if let Some(Record {
            page: Page::Live(label, _),
            ..
        }) = record
        {
            if let Some(view) = app.get_webview(&label) {
                crate::unsaved::closed(&view);
            }
            crate::export::discard(app, &label);
        }
    }
    pub fn private(&self) -> bool {
        self.host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get(&self.id)
            .is_none_or(|r| r.private)
    }
    pub fn new_file_page(&self) -> bool {
        // WebKit can still report about:blank between the click and the first navigation.
        let started_here = self
            .host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get(&self.id)
            .is_some_and(|r| r.from_new_file);
        started_here
            && self.url().map_or(true, |url| {
                url.as_str() == "about:blank" || crate::tabs::is_new_file(&url)
            })
    }
    pub fn terminated(view: &Webview) {
        use strip::Caption;
        let app = view.app_handle();
        let registry = app.state::<Registry>();
        let current = registry
            .lock()
            .unwrap()
            .iter()
            .find_map(|(id, r)| match &r.page {
                Page::Live(label, url) if label == view.label() => Some((id.clone(), url.clone())),
                _ => None,
            });
        let Some((id, fallback)) = current else {
            return;
        };
        let Some(tab) = Self::get(app, &id) else {
            return;
        };
        if crate::preload::hidden(&tab) {
            crate::preload::discard(app, 60);
            return;
        }
        let url = crash_address(crate::unsaved::original(&tab), || view.url().ok(), fallback);
        {
            let mut records = registry.lock().unwrap();
            let Some(record) = records.get_mut(&id) else {
                return;
            };
            if !matches!(&record.page, Page::Live(label, _) if label == view.label()) {
                return;
            }
            record.page = Page::Crashed(url);
        }
        crate::export::discard(app, view.label());
        policy::activate(&tab);
        crate::unsaved::closed(view);
        let _ = view.close();
        desktop::update(&tab, None);
        if tab.selected() {
            let _ = desktop::crash_screen(&tab);
        }
    }
    pub fn downloading(&self) -> bool {
        self.view().is_ok_and(|view| crate::export::busy(&view))
    }
    pub fn crashed(&self) -> bool {
        self.host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get(&self.id)
            .is_some_and(|r| matches!(r.page, Page::Crashed(_)))
    }
    pub fn sleeping(&self) -> bool {
        self.host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get(&self.id)
            .is_some_and(|r| matches!(r.page, Page::Sleeping(_)))
    }
    pub fn view(&self) -> tauri::Result<Webview> {
        let id = {
            let registry = self.host.state::<Registry>();
            let records = registry.lock().unwrap();
            match records.get(&self.id).map(|r| &r.page) {
                Some(Page::Live(id, _)) => id.clone(),
                _ => return Err(tauri::Error::WebviewNotFound),
            }
        };
        self.app_handle()
            .get_webview(&id)
            .ok_or(tauri::Error::WebviewNotFound)
    }
    pub fn url(&self) -> tauri::Result<Url> {
        if let Some(Record {
            page: Page::Sleeping(url) | Page::Crashed(url),
            ..
        }) = self.host.state::<Registry>().lock().unwrap().get(&self.id)
        {
            return Ok(url.clone());
        }
        if let Some(url) = crate::unsaved::original(self) {
            return Ok(url);
        }
        self.view()?.url()
    }
    pub fn original_url(&self) -> tauri::Result<Url> {
        let registry = self.host.state::<Registry>();
        let records = registry.lock().unwrap();
        match records.get(&self.id).map(|r| &r.page) {
            Some(Page::Live(_, url)) => Ok(url.clone()),
            _ => Err(tauri::Error::WebviewNotFound),
        }
    }
    pub fn wake(&self, probe: bool) -> tauri::Result<Webview> {
        self.wake_inner(probe, false)
    }
    pub fn wake_for_reload(&self) -> tauri::Result<Webview> {
        self.wake_inner(false, true)
    }
    fn wake_inner(&self, probe: bool, background: bool) -> tauri::Result<Webview> {
        let registry = self.host.state::<Registry>();
        let target = {
            let records = registry.lock().unwrap();
            let r = records.get(&self.id).ok_or(tauri::Error::WebviewNotFound)?;
            match &r.page {
                Page::Sleeping(url) | Page::Crashed(url) => Some((url.clone(), r.private)),
                Page::Live(..) => None,
            }
        };
        let Some((url, private)) = target else {
            return self.view();
        };
        // Keep the saved address until creation succeeds, so a failure can be retried.
        let crashed = self.crashed();
        let focus = focus_on_wake(
            background,
            crashed,
            crashed && strip::Caption::selected(self),
        );
        let view = crate::create_view(self, url.clone(), probe, private, focus)?;
        registry
            .lock()
            .unwrap()
            .get_mut(&self.id)
            .ok_or(tauri::Error::WebviewNotFound)?
            .page = Page::Live(view.label().into(), url);
        if !crate::preload::hidden(self) {
            desktop::update(self, Some("—"));
        }
        Ok(view)
    }
    pub fn can_sleep(&self, expected: &Url) -> bool {
        use strip::Caption;
        !self.selected()
            && !self.downloading()
            && !policy::pinned(self.app_handle(), self.label())
            && sleep_address(expected).is_some()
            && self.view().is_ok()
            && self.url().is_ok_and(|url| url == *expected)
    }
    pub fn sleep(&self, expected: &Url, done: impl FnOnce(bool) + Send + 'static) {
        self.sleep_result(expected, move |result| {
            done(result == Some(crate::unsaved::Outcome::Clean))
        });
    }
    pub fn sleep_result(
        &self,
        expected: &Url,
        done: impl FnOnce(Option<crate::unsaved::Outcome>) + Send + 'static,
    ) {
        use strip::Caption;
        if !self.can_sleep(expected) {
            return done(None);
        }
        let tab = self.clone();
        crate::unsaved::probe(self, move |result| {
            if Self::get(tab.app_handle(), tab.label()).is_none() || tab.crashed() {
                return done(None);
            }
            if tab.selected() || tab.downloading() || policy::pinned(tab.app_handle(), tab.label())
            {
                if tab.sleeping() {
                    if tab.selected() {
                        let _ = strip::restore(&tab);
                    } else {
                        let _ = tab.wake_for_reload().and_then(|v| v.hide());
                    }
                }
                return done(None);
            }
            done(Some(result));
        });
    }
    pub fn park(&self, label: &str, target: Url) -> tauri::Result<()> {
        let view = self.view()?;
        if view.label() != label || view.url()?.as_str() != "about:blank" {
            return Err(tauri::Error::WebviewNotFound);
        }
        crate::unsaved::closed(&view);
        view.close()?;
        crate::export::discard(self.app_handle(), view.label());
        self.host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get_mut(&self.id)
            .ok_or(tauri::Error::WebviewNotFound)?
            .page = Page::Sleeping(target);
        desktop::update(self, None);
        Ok(())
    }
    pub fn reparent(&self, host: &Window) -> tauri::Result<()> {
        if !self.sleeping() && !self.crashed() {
            self.view()?.reparent(host)?;
        }
        self.host
            .state::<Registry>()
            .lock()
            .unwrap()
            .get_mut(&self.id)
            .ok_or(tauri::Error::WebviewNotFound)?
            .host = host.label().into();
        crate::export::schedule(self.app_handle());
        Ok(())
    }
}

fn crash_address(
    original: Option<Url>,
    current: impl FnOnce() -> Option<Url>,
    fallback: Url,
) -> Url {
    original
        .or_else(|| current().filter(crate::allowed))
        .unwrap_or(fallback)
}

#[test]
fn crash_during_probe_preserves_node() {
    let url = Url::parse("https://www.figma.com/design/A/Name?node-id=1-2").unwrap();
    assert_eq!(
        crash_address(Some(url.clone()), || panic!(), Url::parse(HOME).unwrap()),
        url
    );
}

pub(crate) fn sleep_address(url: &Url) -> Option<Url> {
    if policy::files(url) {
        return Url::parse(HOME).ok();
    }
    session::document(url).map(|_| url.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retarget_only_unloaded_documents() {
        let old = Url::parse("https://figma.com/design/A").unwrap();
        let new = Url::parse("https://figma.com/design/A?node-id=1-2").unwrap();
        let mut page = Page::Sleeping(old.clone());
        assert!(page.retarget(&new));
        assert!(matches!(&page, Page::Sleeping(url) if url == &new));
        assert!(!page.retarget(&old));
        assert!(Page::Crashed(old.clone()).retarget(&new));
        assert!(!Page::Live("view".into(), old).retarget(&new));
    }

    #[test]
    fn preserve_location_in_memory_only() {
        let url = Url::parse("https://www.figma.com/design/Key/Title?node-id=1-2#anchor").unwrap();
        let target = sleep_address(&url).unwrap();
        assert_eq!(target, url);
        assert_eq!(
            session::document(&target).unwrap(),
            "https://www.figma.com/design/Key"
        );
        assert_eq!(
            sleep_address(&Url::parse("https://figma.com/files/team/1").unwrap())
                .unwrap()
                .as_str(),
            HOME
        );
        for s in [
            "https://figma.com/login",
            "https://other.test/design/Key",
            "about:blank",
        ] {
            assert!(sleep_address(&Url::parse(s).unwrap()).is_none());
        }
    }
}
