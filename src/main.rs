use tauri::{webview::PageLoadEvent, Url, WebviewUrl, WebviewWindowBuilder};

const HOME: &str = "https://www.figma.com/files/";

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(url.host_str(), Some("www.figma.com" | "figma.com"))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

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
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let label = format!("tab-{:08}", NEXT.fetch_add(1, Ordering::Relaxed));
    let handle = app.clone();
    let source = label.clone();
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::External(url))
        .title("Canvas Preview")
        .tabbing_identifier("CanvasPreview")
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
                let _ = win.set_title(if name.trim().is_empty() {
                    "Canvas Preview"
                } else {
                    &name
                });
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
    if let Some(base) = parent {
        tabs::attach(&base, &w)?;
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
        .menu(tabs::menu)
        .on_menu_event(|app, event| {
            if tabs::action(app, event.id().as_ref()).is_err() {
                eprintln!("Tab action failed")
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            if smoke {
                tabs::smoke(&handle)?;
                handle.exit(0);
                return Ok(());
            }
            let mut urls = if let Some(url) = explicit {
                vec![url]
            } else if probe {
                vec![]
            } else {
                let file = app.path().app_local_data_dir()?.join("tabs.txt");
                session::parse(&std::fs::read_to_string(file).unwrap_or_default())
            };
            if urls.is_empty() {
                urls.push(Url::parse(HOME)?)
            }
            let first = open(&handle, urls.remove(0), None, probe, false)?;
            tabs::restore(&handle, &first, urls, false)?;
            if !probe {
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let app = handle.clone();
                    if handle
                        .run_on_main_thread(move || tabs::snapshot(&app))
                        .is_err()
                    {
                        break;
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start Canvas Preview")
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
