use tauri::{webview::PageLoadEvent, Url, WebviewUrl, WebviewWindowBuilder};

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
use tauri::{AppHandle, Manager, WebviewWindow};

fn open(
    app: &AppHandle,
    url: Url,
    parent: Option<WebviewWindow>,
    probe: bool,
    private: bool,
) -> tauri::Result<WebviewWindow> {
    if let Some(existing) = picker::existing(app, &url) {
        tabs::native(&existing)?.makeKeyAndOrderFront(None);
        return Ok(existing);
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let label = format!("tab-{:08}", NEXT.fetch_add(1, Ordering::Relaxed));
    let handle = app.clone();
    let source = label.clone();
    let deferred = url.as_str() == "about:blank";
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::External(url))
        .title("figma-plus")
        .tabbing_identifier("figma-plus")
        .visible(parent.is_none())
        .incognito(private)
        .inner_size(1280., 840.)
        .min_inner_size(720., 480.)
        .on_navigation(|url| allowed(url) || url.as_str() == "about:blank")
        .on_new_window(move |url, _| {
            if session::document(&url).is_some() {
                let app = handle.clone();
                let from = source.clone();
                let _ = handle.run_on_main_thread(move || {
                    if let Some(parent) = app.get_webview_window(&from) {
                        if open(&app, url, Some(parent), probe, private).is_err() {
                            eprintln!("Could not open tab")
                        }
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
        })
        .build()?;
    desktop::install(&w)?;
    if let Some(base) = parent {
        tabs::attach(&base, &w)?;
    }
    if !deferred {
        policy::watch(&w);
    }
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
            if smoke {
                picker::smoke();
                tabs::smoke(&handle)?;
                let home_window = handle
                    .webview_windows()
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
                                if step < 2 {
                                    if step == 0 {
                                        desktop::home(&visible).unwrap()
                                    } else {
                                        desktop::smoke(&visible).unwrap()
                                    }
                                }
                                if step == 1 {
                                    let waiting = app
                                        .webview_windows()
                                        .into_values()
                                        .find(|w| policy::pinned(&app, w.label()))
                                        .unwrap();
                                    waiting.close().unwrap();
                                } else if step == 2 {
                                    assert_eq!(app.webview_windows().len(), 2);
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
                                let mtm = objc2_foundation::MainThreadMarker::new().unwrap();
                                let mut measured = 0;
                                for w in app.webview_windows().into_values() {
                                    let view =
                                        tabs::native(&w).unwrap().tab().accessoryView(mtm).unwrap();
                                    assert!(view.menu().is_some());
                                    let label =
                                        view.downcast_ref::<objc2_app_kit::NSTextField>().unwrap();
                                    if label.stringValue().to_string().ends_with(" MiB") {
                                        measured += 1;
                                    }
                                }
                                assert!(measured >= result.count);
                                eprintln!("RAM labels with readings={measured}");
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
            let first = open(&handle, url, None, probe, false)?;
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
