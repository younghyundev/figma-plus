//! Isolated fixtures, run after the reload-all smoke has finished.
use super::*;
use std::collections::VecDeque;
use std::ffi::c_void;

extern "C" {
    fn fp_simulate_unsaved(web: *mut c_void);
}

thread_local! {
    static HOST:RefCell<String> = const { RefCell::new(String::new()) };
    static ANSWERS:RefCell<Option<VecDeque<(bool,bool)>>> = const { RefCell::new(None) };
}

pub(super) fn answer(window: bool) -> Option<bool> {
    ANSWERS.with_borrow_mut(|queue| {
        let (expected, allow) = queue.as_mut()?.pop_front().expect("unexpected warning");
        assert_eq!(window, expected);
        Some(allow)
    })
}

pub fn step(app: &AppHandle, step: usize, done: impl FnOnce() + Send + 'static) {
    if step == 18 {
        let host = strip::offset_host(app, None).unwrap();
        HOST.set(host.label().into());
        for _ in 0..4 {
            crate::build_tab(&host, Url::parse(crate::HOME).unwrap(), false, true, false).unwrap();
        }
        ANSWERS.set(Some([(true, false), (false, false), (false, true)].into()));
        done();
        return;
    }
    let host = HOST.with_borrow(Clone::clone);
    let tabs: Vec<_> = strip::order(app, &host)
        .iter()
        .map(|id| Tab::get(app, id).unwrap())
        .collect();
    assert!(tabs.iter().all(Tab::private));
    let first = &tabs[0];
    match step {
        19 => {
            for (i, tab) in tabs.iter().enumerate() {
                tab.view()
                    .unwrap()
                    .eval(format!(
                        "history.replaceState(null,'','/design/Guard{i}/Name?node-id=1-2')"
                    ))
                    .unwrap();
            }
            tabs[3]
                .view()
                .unwrap()
                .eval("window.onbeforeunload=e=>{e.preventDefault();return 'unsaved'}")
                .unwrap();
            strip::select(&tabs[2]).unwrap();
        }
        20 => {
            return probe(&tabs[3], move |result| {
                eprintln!("beforeunload without interaction: {result:?}");
                assert_ne!(result, Outcome::Unknown);
                done()
            })
        }
        21 => {
            let dirty = tabs[1].clone();
            let clean = first.clone();
            let untouched = tabs[2].clone();
            let original = clean.url().unwrap();
            assert_eq!(original.path(), "/design/Guard0/Name");
            dirty
                .view()
                .unwrap()
                .with_webview(|web| unsafe { fp_simulate_unsaved(web.inner().cast()) })
                .unwrap();
            let url = dirty.url().unwrap();
            dirty.clone().sleep(&url.clone(), move |slept| {
                assert!(!slept && dirty.view().is_ok());
                assert!(super::original(&dirty).is_none());
                check_window(
                    clean.window(),
                    Box::new(move |allow| {
                        assert!(!allow && clean.sleeping() && untouched.view().is_ok());
                        assert_eq!(clean.url().unwrap(), original);
                        assert_eq!(dirty.url().unwrap(), url);
                        assert!(super::original(&dirty).is_none());
                        strip::close(&dirty).unwrap();
                        done();
                    }),
                )
            });
            return;
        }
        22 => {
            assert!(tabs[1].view().is_ok() && first.sleeping());
            strip::close(&tabs[1]).unwrap();
            strip::close(&tabs[2]).unwrap();
        }
        23 => {
            assert_eq!(tabs.len(), 2);
            assert!(ANSWERS.take().unwrap().is_empty());
            first.window().destroy().unwrap();
            eprintln!("Unsaved tab warnings, sleep refusal and window cancellation OK");
        }
        _ => unreachable!(),
    }
    done()
}

pub fn smoke_sleep(
    app: &AppHandle,
    tab: &Tab,
    visible: &Tab,
    done: impl FnOnce() + Send + 'static,
) -> tauri::Result<()> {
    let url = tab.url()?;
    assert_eq!(url.path(), "/design/SleepFixture/Name");
    let order = strip::order(app, tab.window().label());
    let view = tab.view()?.label().to_owned();
    assert!(!visible.can_sleep(&visible.url()?));
    crate::policy::pin(tab, true);
    assert!(!tab.can_sleep(&url));
    crate::policy::pin(tab, false);
    assert!(!tab.can_sleep(&Url::parse(crate::HOME).unwrap()));
    let name = tab.title()?;
    crate::memory::refresh(app);
    crate::memory_history::smoke(app);
    let old_pid = crate::memory::renderer(tab);
    let current = tab.clone();
    crate::policy::review::smoke(app, tab, move || {
        let tab = &current;
        let app = tab.app_handle();
        if let Some(pid) = old_pid {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(2));
                eprintln!(
                    "Previous renderer still measurable after deep sleep: {}",
                    crate::memory::usage(pid).is_some()
                );
            });
        }
        assert_eq!(order, strip::order(app, tab.window().label()));
        assert_eq!(name, tab.title().unwrap());
        assert_eq!(tab.url().unwrap(), url);
        assert_eq!(
            crate::picker::existing(app, &url).unwrap().label(),
            tab.label()
        );
        assert!(app.get_webview(&view).is_none());
        assert!(tab.view().is_err());
        assert_eq!(app.webviews().len(), 1);
        eprintln!("Deep sleep released the view, preserving the link, order and title");
        crate::memory::refresh(app);
        desktop::check_strip(app, crate::memory::sample(app).count);
        done();
    });
    Ok(())
}
