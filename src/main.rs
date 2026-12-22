use tauri::{webview::PageLoadEvent, webview::WebviewBuilder, Url, WebviewUrl};

const HOME: &str = "https://www.figma.com/files/";

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(url.host_str(), Some("www.figma.com" | "figma.com"))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

mod bench;
mod controls;
mod desktop;
mod export;
mod links;
mod memory;
mod memory_history;
mod node_link;
mod notify;
mod picker;
mod policy;
mod preload;
mod pressure;
mod preview;
mod ram_warning;
mod release_version;
mod session;
mod tabs;
mod titled_link;
mod unsaved;
mod whats_new;
mod worksets;
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::{AppHandle, Manager};
mod strip;
mod tab;
use tab::Tab;

fn open(app: &AppHandle, url: Url, probe: bool, private: bool) -> tauri::Result<Tab> {
    open_in(app, &strip::focused(app), url, probe, private)
}

fn open_in(
    app: &AppHandle,
    host: &str,
    url: Url,
    probe: bool,
    private: bool,
) -> tauri::Result<Tab> {
    if let Some(existing) = picker::existing(app, &url) {
        node_link::select(&existing, &url)?;
        return Ok(existing);
    }
    let host = app.get_window(host).ok_or(tauri::Error::WindowNotFound)?;
    build_tab(&host, url, probe, private, false)
}

fn show_home(host: &tauri::Window, private: bool) -> tauri::Result<Tab> {
    let label = format!("home-{}", host.label());
    if let Some(tab) = Tab::get(host.app_handle(), &label) {
        strip::select(&tab)?;
        return Ok(tab);
    }
    build_tab(host, Url::parse(HOME).unwrap(), false, private, true)
}

fn build_tab(
    host: &tauri::Window,
    url: Url,
    probe: bool,
    private: bool,
    home: bool,
) -> tauri::Result<Tab> {
    let tab = Tab::new(host, url, private, home);
    if let Err(e) = tab.wake(probe) {
        Tab::forget(host.app_handle(), tab.label());
        return Err(e);
    }
    strip::register(&tab, false)?;
    Ok(tab)
}

fn open_document(origin: &Tab, url: Url, probe: bool, private: bool) {
    if let Some(existing) = picker::existing(origin.app_handle(), &url) {
        let _ = node_link::select(&existing, &url);
    } else {
        match build_tab(&origin.window(), url, probe, private, false) {
            Ok(tab) => strip::groups::inherit(origin, &tab),
            Err(_) => eprintln!("Could not open tab"),
        }
    }
}

fn create_view(
    tab: &Tab,
    url: Url,
    probe: bool,
    private: bool,
    focus: bool,
) -> tauri::Result<tauri::Webview> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let label = format!("view-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let host = tab.window();
    let handle = tab.app_handle().clone();
    let parked = preload::hidden(tab);
    let home = strip::is_home(tab.label());
    let source = tab.label().to_owned();
    let title_target = source.clone();
    let source_view = label.clone();
    let request_document = move |url: Url| {
        let app = handle.clone();
        let from = source.clone();
        let sender = source_view.clone();
        let _ = handle.run_on_main_thread(move || {
            let Some(origin) =
                Tab::get(&app, &from).filter(|t| t.view().is_ok_and(|v| v.label() == sender))
            else {
                return;
            };
            if preload::hidden(&origin) {
                return;
            }
            open_document(&origin, url, probe, private);
        });
    };
    let navigate = request_document.clone();
    let owner = tab.label().to_owned();
    let builder = WebviewBuilder::new(label, WebviewUrl::External(url))
        // Set Figma's per-tab opt-out before its desktop handoff check, including
        // after restoring a sleeping WebView. Leave account preferences untouched.
        .initialization_script(r#"
            if (location.origin === "https://www.figma.com" || location.origin === "https://figma.com") {
                try { sessionStorage.setItem("skipDesktopRedirect", "1"); } catch {}
            }
        "#)
        .incognito(private)
        .disable_drag_drop_handler()
        .on_download(move |view, event| export::handle(&owner, &view, event))
        .focused(!parked && focus)
        .on_navigation(move |url| {
            if home && session::document(url).is_some() {
                navigate(url.clone());
                return false;
            }
            allowed(url) || url.as_str() == "about:blank"
        })
        .on_new_window(move |url, _| {
            if session::document(&url).is_some() {
                request_document(url);
            }
            tauri::webview::NewWindowResponse::Deny
        })
        .on_page_load(move |window, payload| {
            if probe && payload.event() == PageLoadEvent::Finished && allowed(payload.url()) {
                eprintln!("Figma page loaded");
                if window.eval(include_str!("probe.js")).is_err() {
                    eprintln!("Probe failed to start");
                }
            }
        })
        .on_document_title_changed(move |win, title| {
            // A title notification queued by a released view must not recreate its cell.
            let Some(tab) = Tab::get(win.app_handle(), &title_target) else { return };
            if preload::hidden(&tab) || !tab.view().is_ok_and(|v| v.label() == win.label()) {
                return;
            }
            if !title.starts_with("canvas-probe-") {
                let name: String = title.chars().filter(|c| !c.is_control()).take(90).collect();
                // A transient empty WebKit title must not replace a known tab name.
                if !name.trim().is_empty() {
                    policy::title(&tab, &name);
                }
            }
            if probe {
                if let Some(bits) = title.strip_prefix("canvas-probe-") {
                    if bits.len() == 6 && bits.bytes().all(|b| matches!(b, b'0' | b'1')) {
                        eprintln!(
                            "wasm={} webgl2={} webgpu_api={} login={} canvas={} editor_route={}",
                            &bits[0..1],
                            &bits[1..2],
                            &bits[2..3],
                            &bits[3..4],
                            &bits[4..5],
                            &bits[5..6]
                        );
                    }
                }
            }
        });
    let view = host.add_child(
        builder,
        tauri::LogicalPosition::new(
            0.,
            if parked {
                -strip::size(&host)?.height
            } else {
                strip::HEIGHT
            },
        ),
        strip::size(&host)?,
    )?;
    controls::attach(&view)?;
    Ok(view)
}

fn main() {
    let mut probe = false;
    let mut smoke = false;
    let mut bench = false;
    let mut explicit = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--probe" => probe = true,
            "--bench-tabs" => bench = true,
            "--smoke-test" => smoke = true,
            s if s.starts_with("-psn_") => (),
            _ => match Url::parse(&arg) {
                Ok(url) if allowed(&url) => explicit = Some(url),
                _ => {
                    eprintln!("Expected a Figma HTTPS link");
                    std::process::exit(2)
                }
            },
        }
    }
    // Launch Services can deliver URLs before Tauri creates the first window.
    let mut incoming = Vec::new();
    let mut ready = false;
    tauri::Builder::default()
        .manage(strip::State::default())
        .on_web_content_process_terminate(Tab::terminated)
        .manage(tab::Registry::default())
        .manage(ram_warning::State::default())
        .manage(policy::State::default())
        .manage(preload::State::default())
        .menu(tabs::menu)
        .on_menu_event(|app, event| {
            if tabs::action(app, event.id().as_ref()).is_err() {
                eprintln!("Tab action failed")
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            app.manage(export::Downloads::default());
            app.manage(export::Smoke::new(smoke)?);
            if !smoke && !probe && !bench { export::cleanup(); }
            controls::configure(smoke || probe || bench);
            strip::create(&handle)?;
            if bench {
                bench::start(handle);
                return Ok(());
            }
            handle.state::<strip::State>().lock().unwrap().persist = !smoke && !probe;
            if smoke {
                picker::smoke();
                std::thread::spawn(move || {
                    let (ready, started) = std::sync::mpsc::channel();
                    let app = handle.clone();
                    handle.run_on_main_thread(move || {
                        tabs::smoke(&app).unwrap();
                        let home_window = Tab::all(&app)
                            .into_iter()
                            .find(|w| !picker::background(w, false) && !policy::pinned(&app, w.label()))
                            .unwrap();
                        let background = Tab::all(&app)
                            .into_iter()
                            .find(|t| picker::background(t, false) && !t.sleeping())
                            .unwrap();
                        ready.send((home_window, background)).unwrap();
                    }).unwrap();
                    let Ok((home_window, background)) = started.recv() else { return };
                    let (check, result) = std::sync::mpsc::channel();
                    let mut smoke_test = desktop::CrashSmoke::default();
                    for step in -4i32..24 {
                        let (done, next) = std::sync::mpsc::channel();
                        let check = check.clone();
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        let app = handle.clone();
                        let visible = home_window.clone();
                        let inactive = background.clone();
                        handle
                            .run_on_main_thread(move || {
                                if step < 0 {
                                    if step == -3 {
                                        strip::select(&inactive).unwrap();
                                        desktop::check_rate(&inactive, true, false);
                                        desktop::check_rate(&visible, false, false);
                                    } else {
                                        if step == -2 { strip::select(&visible).unwrap(); }
                                        desktop::check_rate(&visible, true, step == -1);
                                        desktop::check_rate(&inactive, false, false);
                                    }
                                    done.send(smoke_test).unwrap();
                                    return;
                                }
                                let step = step as usize;
                                if step >= 18 {
                                    unsaved::smoke::step(&app,step,move ||done.send(smoke_test).unwrap());
                                    return;
                                }
                                if step > 4 {
                                    if step <= 7 { preload::smoke(&app,step).unwrap(); }
                                    if step <= 14 { smoke_test.step(&app, step).unwrap(); }
                                    if (14..=17).contains(&step) {
                                        let host = smoke_test.host.clone();
                                        controls::smoke(&app,step,&host,move ||done.send(smoke_test).unwrap());
                                        return;
                                    }
                                    done.send(smoke_test).unwrap();
                                    return;
                                }
                                // Check in the same event turn, before an outside click
                                // or Escape can legitimately dismiss the popover.
                                if step == 0 {
                                    desktop::overview(&visible).unwrap();
                                    desktop::smoke(&visible).unwrap();
                                    desktop::check_rate(&visible,true,true);
                                    // Give the private, signed-out fixture a document route.
                                    // replaceState makes no server request.
                                    inactive.view().unwrap().eval("history.replaceState(null,'','/design/SleepFixture/Name?node-id=1-2')").unwrap();
                                }
                                if step == 1 {
                                    let waiting = Tab::all(&app)
                                        .into_iter()
                                        .find(|w| policy::pinned(&app, w.label()))
                                        .unwrap();
                                    strip::close(&waiting).unwrap();
                                    node_link::smoke(&inactive, &visible).unwrap();
                                    unsaved::smoke::smoke_sleep(&app, &inactive, &visible,move ||done.send(smoke_test).unwrap()).unwrap();
                                    return;
                                } else if step == 2 {
                                    assert_eq!(app.webviews().len(), 1);
                                    assert!(inactive.sleeping());
                                    node_link::smoke_sleeping(&inactive).unwrap();
                                    let before = strip::order(&app,"workspace");
                                    tabs::action_in(&app, "tab-2","workspace").unwrap();
                                    assert!(strip::Caption::selected(&inactive));
                                    assert_eq!(inactive.original_url().unwrap().query(), Some("node-id=7-8"));
                                    desktop::check_rate(&inactive,true,false);
                                    desktop::check_rate(&visible,false,false);
                                    assert_eq!(before, strip::order(&app,"workspace"));
                                    assert_eq!(app.webviews().len(), 2);
                                    strip::select(&visible).unwrap();
                                    eprintln!("Deep sleep and keyboard wake OK");
                                    assert!(!Tab::all(&app).iter().any(Tab::sleeping));
                                    assert!(!app
                                        .state::<policy::State>()
                                        .lock()
                                        .unwrap()
                                        .has_history());
                                    eprintln!("Private tabs excluded from history");
                                    let host = visible.window();
                                    let home = show_home(&host, true).unwrap();
                                    assert!(strip::is_home(home.label()));
                                    assert_eq!(strip::order(&app,"workspace").len(), 2);
                                    assert!(strip::Caption::selected(&home));
                                    strip::close(&home).unwrap();
                                    assert!(strip::Caption::selected(&visible));
                                    let again = show_home(&host, true).unwrap();
                                    assert_eq!(again.label(), home.label());
                                    assert_eq!(app.webviews().len(), 3);
                                    eprintln!("Fixed Home, document return and Home reuse OK");
                                } else if step == 3 {
                                    let again = strip::active_in(&app,"workspace").unwrap();
                                    assert!(strip::is_home(again.label()));
                                    assert!(again.url().is_ok_and(|url| allowed(&url)));
                                    again
                                        .view()
                                        .unwrap()
                                        .navigate(
                                            Url::parse("https://www.figma.com/design/TestKey")
                                                .unwrap(),
                                        )
                                        .unwrap();
                                } else if step == 4 {
                                    assert_eq!(app.webviews().len(), 4);
                                    let current = strip::active_in(&app,"workspace").unwrap();
                                    assert!(!strip::is_home(current.label()));
                                    assert_ne!(current.label(), visible.label());
                                    current
                                        .view()
                                        .unwrap()
                                        .eval_with_callback(
                                            "sessionStorage.getItem('skipDesktopRedirect') === '1'",
                                            move |value| {
                                                let _ = check.send(value);
                                            },
                                        )
                                        .unwrap();
                                    let home = show_home(&visible.window(), true).unwrap();
                                    assert!(session::document(&home.url().unwrap()).is_none());
                                    strip::select(&visible).unwrap();
                                    eprintln!("Home document link opened in a separate tab OK");
                                }
                                memory::refresh(&app);
                                let result = memory::sample(&app);
                                desktop::check_strip(&app, result.count);
                                eprintln!(
                                    "WebContent processes={} MiB={}",
                                    result.count,
                                    result.bytes >> 20
                                );
                                if step==4 { preload::smoke(&app,step).unwrap(); }
                                done.send(smoke_test).unwrap();
                            })
                            .unwrap();
                        // A failed main-thread assertion already reports the cause.
                        let Ok(updated) = next.recv() else {
                            return;
                        };
                        smoke_test = updated;
                    }
                    let ok = result
                        .recv_timeout(std::time::Duration::from_secs(5))
                        .as_deref()
                        == Ok("true");
                    eprintln!("Document tab skips desktop redirect: {ok}");
                    handle.exit(if ok { 0 } else { 1 });
                });
                return Ok(());
            }
            if !probe {
                let dir = app.path().app_local_data_dir()?;
                // Before this launch can save a session of its own.
                whats_new::record_traces(&dir);
                ram_warning::restore(&handle, &dir)?;
                preview::restore(&handle)?;
                worksets::init(&handle, &dir)?;
                policy::history::restore(
                    &app.state::<policy::State>(),
                    &dir.join("closed.txt"),
                    desktop::korean(),
                );
                app.state::<policy::State>().lock().unwrap().status = dir.join("menu-ram").exists();
                let file = app.path().app_local_data_dir()?.join("budget.txt");
                handle.state::<policy::State>().lock().unwrap().budget =
                    std::fs::read_to_string(file)
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .filter(|v| matches!(v, 2 | 4 | 8))
                        .unwrap_or(0);
            }
            let windows = if let Some(url) = explicit {
                vec![session::Window { colors: Default::default(), groups: Default::default(), frame: None, tabs: vec![(url, false)] }]
            } else if probe {
                vec![]
            } else {
                let file = app.path().app_local_data_dir()?.join("tabs.txt");
                session::parse(&std::fs::read_to_string(file).unwrap_or_default())
            };
            let mut windows = windows.into_iter();
            let saved = windows.next().unwrap_or_default();
            tabs::apply_frame(&handle.get_window("workspace").unwrap(), saved.frame)?;
            let mut urls = saved.tabs;
            if urls.is_empty() {
                urls.push((Url::parse(HOME)?, false))
            }
            let (url, pinned) = urls.remove(0);
            let first = if !probe && !pinned && !saved.colors.contains_key(&0) && !saved.groups.contains_key(&0) && url.as_str() == HOME {
                show_home(&handle.get_window("workspace").unwrap(), false)?
            } else {
                open(&handle, url, probe, false)?
            };
            if pinned {
                policy::pin(&first, true)
            }
            tabs::restore(&first, urls, windows.collect(), false)?;
            strip::groups::restore(&first.window(), saved.groups, saved.colors);
            if strip::groups::membership(&first).is_some_and(|s| !s.expanded) {
                strip::select(&first)?;
            }
            if !probe {
                let mut tick = 0;
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    tick = (tick + 1) % 6;
                    let app = handle.clone();
                    if handle
                        .run_on_main_thread(move || {
                            policy::run_scheduled(&app);
                            let used=memory::refresh(&app);
                            preload::tick(&app,used);
                            if tick % 2 == 0 {
                                preview::periodic(&app);
                            }
                            if tick == 0 || tick == 3 {
                                tabs::snapshot(&app);
                            }
                            if tick == 0 {
                                policy::sweep(&app, false)
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start figma-plus")
        .run(move |app, event| {
            if smoke && matches!(event,tauri::RunEvent::Ready) {
                assert!(desktop::install_link_menu());
                eprintln!("Figma handler menu installed without changing defaults");
            }
            if matches!(event, tauri::RunEvent::Ready) && !bench {
                if !smoke && !probe && !desktop::install_link_menu() { eprintln!("Could not install Figma links menu"); }
                if !smoke && !probe { notify::init(app); }
                controls::install();
                titled_link::install(smoke);
            }
            if probe || smoke || bench {
                return;
            }
            match event {
                tauri::RunEvent::Ready => {
                    ready = true;
                    unsaved::install();
                desktop::install_service();
                }
                tauri::RunEvent::Opened { urls } => incoming.extend(urls),
                // Closing the last window exits without a check. RunEvent::Exit
                // then installs an approved update or cleans up a preparation.
                tauri::RunEvent::ExitRequested { api, code, .. } => {
                    if !unsaved::approved() && !app.windows().is_empty() {
                        api.prevent_exit();
                        unsaved::request_exit(app,code);
                    } else {
                        unsaved::exit_requested(code);
                    }
                },
                tauri::RunEvent::Exit => return unsaved::exited(),
                _ => return,
            }
            if ready {
                for url in incoming.drain(..) {
                    if !links::incoming(app, &url) {
                        objc2_app_kit::NSBeep();
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_home_and_file_links() {
        for link in [HOME, "https://figma.com/design/example?node-id=1-2"] {
            assert!(allowed(&Url::parse(link).unwrap()));
        }
    }

    #[test]
    fn rejects_external_or_ambiguous_origins() {
        for link in [
            "http://www.figma.com",
            "https://www.figma.com.example.com",
            "https://www.figma.com@evil.test",
            "https://user@figma.com",
            "https://figma.com:8443",
            "file:///tmp/test",
            "javascript:alert(1)",
        ] {
            assert!(!allowed(&Url::parse(link).unwrap()));
        }
    }
}
