use tauri::{webview::PageLoadEvent, webview::WebviewBuilder, Url, WebviewUrl};

const HOME: &str = "https://www.figma.com/files/";

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(url.host_str(), Some("www.figma.com" | "figma.com"))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

mod desktop;
mod memory;
mod picker;
mod policy;
mod session;
mod tabs;
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::{AppHandle, Manager};
mod strip;
type Tab = tauri::Webview;

fn open(app: &AppHandle, url: Url, probe: bool, private: bool) -> tauri::Result<Tab> {
    if let Some(existing) = picker::existing(app, &url) {
        strip::select(&existing)?;
        return Ok(existing);
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let label = format!("tab-{:08}", NEXT.fetch_add(1, Ordering::Relaxed));
    let handle = app.clone();
    let source = label.clone();
    let deferred = url.as_str() == "about:blank";
    let host = app
        .get_window(&strip::focused(app))
        .ok_or(tauri::Error::WindowNotFound)?;
    let builder = WebviewBuilder::new(label, WebviewUrl::External(url))
        .incognito(private)
        .focused(!deferred)
        .on_navigation(|url| allowed(url) || url.as_str() == "about:blank")
        .on_new_window(move |url, _| {
            if session::document(&url).is_some() {
                let app = handle.clone();
                let from = source.clone();
                let _ = handle.run_on_main_thread(move || {
                    if app.get_webview(&from).is_some() && open(&app, url, probe, private).is_err()
                    {
                        eprintln!("Could not open tab")
                    }
                });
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
            if !title.starts_with("canvas-probe-") {
                let name: String = title.chars().filter(|c| !c.is_control()).take(90).collect();
                policy::title(
                    &win,
                    if name.trim().is_empty() {
                        "figma-plus"
                    } else {
                        &name
                    },
                );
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
    let w = host.add_child(
        builder,
        tauri::LogicalPosition::new(0., strip::HEIGHT),
        strip::size(&host)?,
    )?;
    strip::register(&w, deferred)?;
    Ok(w)
}

fn main() {
    let mut probe = false;
    let mut smoke = false;
    let mut explicit = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--probe" => probe = true,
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
    tauri::Builder::default()
        .manage(strip::State::default())
        .manage(tabs::Pending::default())
        .manage(policy::State::default())
        .menu(tabs::menu)
        .on_menu_event(|app, event| {
            if tabs::action(app, event.id().as_ref()).is_err() {
                eprintln!("Tab action failed")
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            strip::create(&handle)?;
            handle.state::<strip::State>().lock().unwrap().persist = !smoke && !probe;
            if smoke {
                picker::smoke();
                tabs::smoke(&handle)?;
                let home_window = handle
                    .webviews()
                    .into_values()
                    .find(|w| !picker::background(w, false) && !policy::pinned(&handle, w.label()))
                    .unwrap();
                std::thread::spawn(move || {
                    for step in 0..3 {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        let app = handle.clone();
                        let visible = home_window.clone();
                        handle
                            .run_on_main_thread(move || {
                                // Check in the same event turn, before an outside click
                                // or Escape can legitimately dismiss the popover.
                                if step == 0 {
                                    desktop::home(&visible).unwrap();
                                    desktop::smoke(&visible).unwrap();
                                }
                                if step == 1 {
                                    let waiting = app
                                        .webviews()
                                        .into_values()
                                        .find(|w| policy::pinned(&app, w.label()))
                                        .unwrap();
                                    strip::close(&waiting).unwrap();
                                } else if step == 2 {
                                    assert_eq!(app.webviews().len(), 2);
                                    assert!(app
                                        .state::<tabs::Pending>()
                                        .lock()
                                        .unwrap()
                                        .is_empty());
                                    assert!(app
                                        .state::<policy::State>()
                                        .lock()
                                        .unwrap()
                                        .has_history());
                                    eprintln!("Closed tab captured");
                                }
                                memory::refresh(&app);
                                let result = memory::sample(&app);
                                desktop::check_strip(&app, result.count);
                                eprintln!(
                                    "WebContent processes={} MiB={}",
                                    result.count,
                                    result.bytes >> 20
                                );
                            })
                            .unwrap();
                    }
                    handle.exit(0);
                });
                return Ok(());
            }
            if !probe {
                let dir = app.path().app_local_data_dir()?;
                app.state::<policy::State>().lock().unwrap().status = dir.join("menu-ram").exists();
                let file = app.path().app_local_data_dir()?.join("budget.txt");
                handle.state::<policy::State>().lock().unwrap().budget =
                    std::fs::read_to_string(file)
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .filter(|v| matches!(v, 2 | 4 | 8))
                        .unwrap_or(0);
            }
            let mut urls = if let Some(url) = explicit {
                vec![(url, false)]
            } else if probe {
                vec![]
            } else {
                let file = app.path().app_local_data_dir()?.join("tabs.txt");
                session::parse(&std::fs::read_to_string(file).unwrap_or_default())
            };
            if urls.is_empty() {
                urls.push((Url::parse(HOME)?, false))
            }
            let (url, pinned) = urls.remove(0);
            let first = open(&handle, url, probe, false)?;
            if pinned {
                policy::pin(&first, true)
            }
            tabs::restore(&handle, &first, urls, false)?;
            if !probe {
                let mut tick = 0;
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    tick = (tick + 1) % 6;
                    let app = handle.clone();
                    if handle
                        .run_on_main_thread(move || {
                            policy::run_scheduled(&app);
                            memory::refresh(&app);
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
            if !probe && !smoke && matches!(event, tauri::RunEvent::ExitRequested { .. }) {
                tabs::snapshot(app)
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
