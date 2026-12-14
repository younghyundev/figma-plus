use tauri::{webview::PageLoadEvent, Url, WebviewUrl, WebviewWindowBuilder};

const HOME: &str = "https://www.figma.com/files/";

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(url.host_str(), Some("www.figma.com" | "figma.com"))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

fn main() {
    let mut probe = false;
    let mut target = HOME.to_owned();
    for arg in std::env::args().skip(1) {
        if arg == "--probe" {
            probe = true;
        } else if !arg.starts_with("-psn_") {
            target = arg;
        }
    }
    let url = match Url::parse(&target) {
        Ok(url) if allowed(&url) => url,
        _ => {
            eprintln!("Expected an HTTPS link on www.figma.com or figma.com");
            std::process::exit(2);
        }
    };
    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("Canvas Preview")
                .inner_size(1280., 840.)
                .min_inner_size(720., 480.)
                .on_navigation(|url| {
                    if allowed(url) {
                        true
                    } else {
                        eprintln!("External navigation blocked");
                        false
                    }
                })
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .on_page_load(move |window, payload| {
                    if probe && payload.event() == PageLoadEvent::Finished && allowed(payload.url()) {
                        eprintln!("Figma page loaded");
                        if window.eval(include_str!("probe.js")).is_err() {
                            eprintln!("Probe failed to start");
                        }
                    }
                })
                .on_document_title_changed(move |_, title| {
                    if probe {
                        if let Some(bits) = title.strip_prefix("canvas-probe-") {
                            if bits.len() == 6 && bits.bytes().all(|b| matches!(b,b'0'|b'1')) {
                                eprintln!("wasm={} webgl2={} webgpu_api={} login={} canvas={} editor_route={}",
                                    &bits[0..1], &bits[1..2], &bits[2..3], &bits[3..4], &bits[4..5], &bits[5..6]);
                            }
                        }
                    }
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start Canvas Preview");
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
