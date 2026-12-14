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
            for scheme in ["https", "figma-plus"] {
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
    fn rejects_non_document_and_ambiguous_links() {
        for input in [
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
