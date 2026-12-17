// One unregistered, unfocused chooser per application. All lifecycle changes
// run on the main thread. Keep only IDs here so closing a window releases it.
use crate::{policy, strip, tabs, AppHandle, Manager, Tab, Url};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Pool {
    slot: Option<(String, String)>, // window, tab
    started: Option<Instant>,
    retry: Option<Instant>,
}
pub type State = Mutex<Pool>;

extern "C" {
    fn fp_memory_pressure() -> i32;
}

pub fn hidden(w: &Tab) -> bool {
    w.app_handle()
        .state::<State>()
        .lock()
        .unwrap()
        .slot
        .as_ref()
        .is_some_and(|(_, id)| id == w.label())
}

pub fn parked(app: &AppHandle) -> Option<Tab> {
    let (_, id) = app.state::<State>().lock().unwrap().slot.clone()?;
    Tab::get(app, &id)
}

pub fn destroyed(app: &AppHandle, host: &str) {
    let state = app.state::<State>();
    let mut p = state.lock().unwrap();
    if p.slot.as_ref().is_some_and(|(owner, _)| owner == host) {
        let (_, id) = p.slot.take().unwrap();
        drop(p);
        Tab::forget(app, &id);
    }
}

pub fn discard(app: &AppHandle, delay: u64) {
    if let Some(w) = parked(app) {
        if let Ok(view) = w.view() {
            if view.close().is_err() {
                return;
            }
        }
        Tab::forget(app, w.label());
    }
    let state = app.state::<State>();
    let mut p = state.lock().unwrap();
    p.slot = None;
    p.retry = Some(Instant::now() + Duration::from_secs(delay));
}

fn room(used: u64, budget: u64, loaded: bool) -> bool {
    // Reserve space for a renderer before starting a new load.
    let reserve = if loaded { 0 } else { 192 << 20 };
    budget == 0 || used.saturating_add(reserve) < (budget << 30)
}

pub fn tick(app: &AppHandle, used: u64) {
    let budget = app.state::<policy::State>().lock().unwrap().budget;
    maintain(app, strip::active(app), used, budget, unsafe {
        fp_memory_pressure() != 0
    });
}

// During a provisional navigation WebKit can briefly report about:blank.
// Give slow loads a grace period, but never promote a stalled blank view.
fn usable(page: &Tab) -> bool {
    let Ok(url) = page.url() else { return false };
    if url.as_str() == "about:blank" {
        return page
            .app_handle()
            .state::<State>()
            .lock()
            .unwrap()
            .started
            .is_some_and(|t| t.elapsed() < Duration::from_secs(15));
    }
    tabs::is_new_file(&url)
}

fn maintain(app: &AppHandle, source: Option<Tab>, used: u64, budget: u64, pressure: bool) {
    let cached = parked(app);
    if pressure || !room(used, budget, cached.is_some()) {
        discard(app, 60);
        return;
    }
    if let Some(page) = cached {
        // A login redirect or error page should never become the next chooser.
        if !usable(&page) {
            discard(app, 60);
        }
        return;
    }
    if app
        .state::<State>()
        .lock()
        .unwrap()
        .retry
        .is_some_and(|t| Instant::now() < t)
    {
        return;
    }
    let Some(source) = source else {
        return;
    };
    let host = source.window();
    if host.is_minimized().unwrap_or(true) || Tab::all(app).iter().any(Tab::new_file_page) {
        return;
    }
    park(&source);
}

pub fn smoke_park(source: &Tab) {
    let app = source.app_handle();
    assert!(source.private() && parked(app).is_none());
    park(source);
    assert!(parked(app).is_some());
}

fn park(source: &Tab) {
    let app = source.app_handle();
    let host = source.window();
    let w = Tab::new(
        &host,
        Url::parse(tabs::NEW_FILE).unwrap(),
        source.private(),
        false,
    );
    {
        let state = app.state::<State>();
        let mut pool = state.lock().unwrap();
        pool.slot = Some((host.label().to_owned(), w.label().to_owned()));
        pool.started = Some(Instant::now());
    }
    if w.wake(false).and_then(|v| v.hide()).is_err() {
        discard(app, 60);
    }
}

pub fn take(source: &Tab) -> Option<Tab> {
    let app = source.app_handle();
    let page = parked(app)?;
    if page.private() != source.private() || !usable(&page) {
        discard(app, 60);
        return None;
    }
    let host = source.window();
    if page.window().label() != host.label() && page.reparent(&host).is_err() {
        discard(app, 60);
        return None;
    }
    app.state::<State>().lock().unwrap().slot = None;
    Some(page)
}

// Run only in the signed-out, nonpersistent smoke session. Use history to
// model the chooser and subsequent editor without creating a Figma file.
pub fn smoke(app: &AppHandle, step: usize) -> tauri::Result<()> {
    let active = strip::active_in(app, "workspace").unwrap();
    let check_pool = |pressure| maintain(app, strip::active_in(app, "workspace"), 0, 0, pressure);
    assert!(active.private());
    match step {
        4 => {
            let _pressure = unsafe { fp_memory_pressure() };
            let order = strip::order(app, "workspace");
            check_pool(false);
            let page = parked(app).unwrap();
            assert!(page.private());
            check_pool(false);
            assert_eq!(parked(app).unwrap().label(), page.label());
            assert_eq!(order, strip::order(app, "workspace"));
            assert_eq!(
                strip::active_in(app, "workspace").unwrap().label(),
                active.label()
            );
        }
        5 => {
            let page = parked(app).unwrap();
            assert!(!strip::all_tabs(app).iter().any(|s| s == page.label()));
            let pid = crate::memory::renderer(&page).expect("preloaded WebContent");
            let bytes = crate::memory::usage(pid).unwrap().ri_phys_footprint;
            assert!(crate::memory::sample(app).bytes >= bytes);
            eprintln!("Hidden chooser process {} MiB", bytes >> 20);
            page.view()?
                .eval("history.replaceState(null,'','/desktop_new_tab')")?;
        }
        6 => {
            let page = parked(app).unwrap();
            assert!(tabs::is_new_file(&page.url()?));
            let view = page.view()?.label().to_owned();
            let start = Instant::now();
            tabs::action_in(app, "new-tab", "workspace")?;
            eprintln!("Preloaded chooser selected in {:?}", start.elapsed());
            assert_eq!(
                strip::active_in(app, "workspace").unwrap().view()?.label(),
                view
            );
            check_pool(false);
            assert!(parked(app).is_none());
            page.view()?
                .eval("history.replaceState(null,'','/design/Fixture/New')")?;
        }
        7 => {
            assert_eq!(active.url()?.path(), "/design/Fixture/New");
            let count = app.webviews().len();
            check_pool(false);
            assert_eq!(app.webviews().len(), count + 1);
            check_pool(true);
            assert!(parked(app).is_none());
            assert_eq!(app.webviews().len(), count);
            assert_eq!(
                strip::active_in(app, "workspace").unwrap().label(),
                active.label()
            );
            check_pool(false);
            assert!(parked(app).is_none());
            eprintln!("Preload reuse, refill, memory pressure and cooldown OK");
        }
        _ => (),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_reserve_before_loading() {
        assert!(room(8 << 30, 0, false));
        assert!(room(1 << 30, 2, false));
        assert!(!room(1900 << 20, 2, false));
        assert!(room(1900 << 20, 2, true));
        assert!(!room(2 << 30, 2, true));
    }
}
