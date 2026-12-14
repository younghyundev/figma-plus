use crate::{allowed, open, policy, session, show_home, strip, AppHandle, Manager, Url, HOME};

/// Only accept document and file-browser destinations from other applications.
pub fn destination(input: &str) -> Option<Url> {
    let input = input.trim();
    if input.len() > 16384 || input.chars().any(char::is_control) {
        return None;
    }
    let parsed = Url::parse(input).ok()?;
    let url = match parsed.scheme() {
        "https" => parsed,
        "figma" => {
            // The desktop protocol uses figma://design/KEY as well as fully
            // qualified links. Keep the key, query and fragment case intact.
            let raw = parsed.as_str().strip_prefix("figma:")?;
            let tail = raw.strip_prefix("//").unwrap_or(raw);
            let path = tail.strip_prefix('/').unwrap_or(tail);
            let first = path.split(['/', '?', '#']).next()?;
            if matches!(first, "www.figma.com" | "figma.com") {
                Url::parse(&format!("https://{path}")).ok()?
            } else if matches!(
                first,
                "file" | "design" | "board" | "slides" | "proto" | "files"
            ) {
                Url::parse(&format!("https://www.figma.com/{path}")).ok()?
            } else {
                return None;
            }
        }
        "figma-plus" if parsed.has_host() && parsed.port().is_none() => {
            let tail = parsed.as_str().strip_prefix("figma-plus://")?;
            Url::parse(&format!("https://{tail}")).ok()?
        }
        _ => return None,
    };
    (allowed(&url) && (policy::files(&url) || session::document(&url).is_some())).then_some(url)
}

pub fn receive(app: &AppHandle, input: &str) -> bool {
    let Some(url) = destination(input) else {
        return false;
    };
    let Some(host) = app.get_window(&strip::focused(app)) else {
        return false;
    };
    let result = if url.as_str() == HOME {
        show_home(&host, false)
    } else {
        open(app, url, false, false)
    };
    if let Ok(tab) = result {
        let _ = app.show();
        let _ = tab.window().set_focus();
        true
    } else {
        false
    }
}

// Called only for Launch Services events. Never hand an arbitrary URL from
// the clipboard or a WebView to another app.
pub fn incoming(app: &AppHandle, url: &Url) -> bool {
    if url.scheme() == "figma" && destination(url.as_str()).is_none() {
        return crate::desktop::forward_to_figma(url);
    }
    receive(app, url.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_locations_without_rewriting_query_or_fragment() {
        for path in [
            "design/Key/Name?node-id=1%3A2&t=abc#part",
            "board/K",
            "slides/K",
            "proto/K",
            "file/K",
            "files/team/1",
            "files/",
        ] {
            let expected = format!("https://www.figma.com/{path}");
            for scheme in ["https", "figma-plus", "figma"] {
                assert_eq!(
                    destination(&format!("{scheme}://www.figma.com/{path}"))
                        .unwrap()
                        .as_str(),
                    expected
                );
            }
        }
    }

    #[test]
    fn desktop_links_keep_selection_and_use_the_existing_document_identity() {
        for prefix in ["figma://", "figma:///", "figma:/", "figma:"] {
            for kind in ["design", "file", "proto", "board", "slides", "files"] {
                let path = format!("{kind}/AbC_-7/Title?node-id=1%3A2&mode=dev#part");
                let link = destination(&format!("{prefix}{path}")).unwrap();
                assert_eq!(link.as_str(), format!("https://www.figma.com/{path}"));
                if kind == "file" {
                    assert_eq!(
                        session::identity(&link).unwrap(),
                        "https://www.figma.com/design/AbC_-7"
                    );
                }
            }
        }
    }

    #[test]
    fn rejects_non_document_and_ambiguous_links() {
        for input in [
            "figma://figma.com.evil.test/design/K",
            "figma://user@www.figma.com/design/K",
            "figma://www.figma.com:443/design/K",
            "figma://design/K%2Fother",
            "figma://design/",
            "figma://login/callback?state=example",
            "figma://community/file/123",
            "figma-plus://figma.com.evil.test/design/K",
            "figma-plus://evil@figma.com/design/K",
            "figma-plus://figma.com:8443/design/K",
            "figma-plus://figma.com/oauth",
            "figma-plus://figma.com/design/",
            "figma-plus:///design/K",
            "http://figma.com/design/K",
            "https://figma.com/logout",
            "file:///tmp/a",
            "https://figma.com/files/\nhttps://figma.com/files/",
            "figma-plus://figma.com/design/K%2Fbad",
        ] {
            assert!(destination(input).is_none(), "{input}");
        }
    }
}
