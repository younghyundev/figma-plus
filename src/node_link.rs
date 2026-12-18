use crate::{allowed, session, strip, strip::Caption, Tab, Url};
use std::ffi::{c_char, c_void, CString};

extern "C" {
    pub(crate) fn fp_node_special(
        web: *mut c_void,
        url: *const c_char,
        script: *const c_char,
    ) -> i32;
    fn fp_node_smoke(web: *mut c_void, expected: *const c_char) -> i32;
}

pub(crate) fn node(url: &Url) -> Option<String> {
    url.query_pairs()
        .find(|(key, value)| key == "node-id" && !value.trim().is_empty())
        .map(|(_, value)| value.trim().replace(':', "-"))
}

pub fn should_move(current: &Url, target: &Url) -> bool {
    allowed(target)
        && session::identity(target).is_some_and(|id| session::identity(current) == Some(id))
        && node(target).is_some_and(|id| node(current).as_ref() != Some(&id))
}

// session::document requires a single leading slash and a known editor path.
fn relative(url: &Url) -> &str {
    url.as_str()
        .strip_prefix(&url.origin().ascii_serialization())
        .unwrap()
}

pub(crate) fn script(url: &Url) -> String {
    let link = serde_json::to_string(relative(url)).unwrap();
    format!(
        r#"history.pushState(null, "", {link}); window.dispatchEvent(new PopStateEvent("popstate", {{state:null}}));"#
    )
}

pub fn select(tab: &Tab, target: &Url) -> tauri::Result<()> {
    if tab.retarget_unloaded(target) {
        if tab.crashed() {
            tab.wake(false)?;
        }
        return strip::select(tab);
    }
    strip::select(tab)?;
    if tab.url().is_ok_and(|url| should_move(&url, target)) {
        crate::unsaved::navigate(tab, Some(target.clone()));
    }
    Ok(())
}

pub fn smoke(tab: &Tab, origin: &Tab) -> tauri::Result<()> {
    let app = tab.app_handle();
    let count = Tab::all(app).len();
    let view = tab.view()?;
    view.with_webview(|web| unsafe {
        assert_eq!(fp_node_smoke(web.inner().cast(), std::ptr::null()), 1);
    })?;
    for (internal, query) in [(false, "?node-id=3-4"), (true, "?node-id=5-6"), (false, "")] {
        strip::select(origin)?;
        let url = Url::parse(&format!(
            "https://www.figma.com/design/SleepFixture/Name{query}"
        ))
        .unwrap();
        if internal {
            crate::open_document(origin, url.clone(), false, true);
        } else {
            crate::open_in(app, origin.window().label(), url.clone(), false, true)?;
        }
        assert!(tab.selected());
        assert_eq!(Tab::all(app).len(), count);
        assert_eq!(tab.view()?.label(), view.label());
        // A pending request must never block another webview.
        origin.view()?.with_webview(|web| unsafe {
            assert_eq!(fp_node_smoke(web.inner().cast(), c"".as_ptr()), 1);
        })?;
        let expected = if query.is_empty() {
            String::new()
        } else {
            url.to_string()
        };
        view.with_webview(move |web| unsafe {
            let expected = CString::new(expected).unwrap();
            assert_eq!(fp_node_smoke(web.inner().cast(), expected.as_ptr()), 1);
        })?;
    }
    strip::select(origin)?;
    eprintln!("Existing tab node requests and beforeunload decisions OK");
    Ok(())
}

pub fn smoke_sleeping(tab: &Tab) -> tauri::Result<()> {
    let url = Url::parse("https://www.figma.com/design/SleepFixture/Name?node-id=7-8").unwrap();
    assert!(tab.retarget_unloaded(&url));
    assert!(tab.sleeping() && tab.view().is_err());
    assert_eq!(tab.url()?, url);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" {
        fn fp_node_check_cancel(scenario: i32) -> i32;
    }

    #[test]
    fn stop_without_callback_releases_guard() {
        assert_eq!(unsafe { fp_node_check_cancel(0) }, 1);
    }

    #[test]
    fn denial_then_failure_is_unsaved() {
        assert_eq!(unsafe { fp_node_check_cancel(1) }, 1);
    }

    #[test]
    fn denial_releases_guard_immediately() {
        assert_eq!(unsafe { fp_node_check_cancel(2) }, 1);
    }

    #[test]
    fn window_destroy_releases_guard() {
        assert_eq!(unsafe { fp_node_check_cancel(3) }, 1);
    }

    #[test]
    fn blank_after_denial() {
        assert_eq!(unsafe { fp_node_check_cancel(4) }, 1);
    }

    #[test]
    fn approved_reload_ignores_initial_timer_and_continues_after_timeout() {
        assert_eq!(unsafe { fp_node_check_cancel(5) }, 1);
    }

    #[test]
    fn reload_without_prompt_continues_after_timeout() {
        assert_eq!(unsafe { fp_node_check_cancel(7) }, 1);
    }

    #[test]
    fn node_link_continues_after_timeout() {
        assert_eq!(unsafe { fp_node_check_cancel(8) }, 1);
    }

    #[test]
    fn blank_after_timeout_cleanup() {
        assert_eq!(unsafe { fp_node_check_cancel(6) }, 1);
    }

    #[test]
    fn request_lifetime() {
        extern "C" {
            fn fp_node_check_lifetime() -> i32;
        }
        assert_eq!(unsafe { fp_node_check_lifetime() }, 1);
    }

    #[test]
    fn only_new_nodes_in_same_document() {
        let current = Url::parse("https://www.figma.com/design/A?node-id=1-2").unwrap();
        for path in [
            "design/A",
            "design/A?node-id=",
            "file/A?node-id=1:2",
            "design/A?node-id=1%3A2",
            "design/A?node-id=1-2&foo=1",
            "design/B?node-id=3-4",
            "proto/A?node-id=3-4",
        ] {
            assert!(
                !should_move(
                    &current,
                    &Url::parse(&format!("https://figma.com/{path}")).unwrap()
                ),
                "{path}"
            );
        }
        let new = Url::parse("https://figma.com/file/A?node-id=3-4").unwrap();
        assert!(should_move(&current, &new));
        assert!(should_move(
            &Url::parse("https://figma.com/design/A").unwrap(),
            &new
        ));
        for url in [
            "https://example.org/design/A?node-id=4-5",
            "http://figma.com/design/A?node-id=4-5",
            "https://evil@figma.com/design/A?node-id=4-5",
        ] {
            assert!(!should_move(&current, &Url::parse(url).unwrap()));
        }
    }

    #[test]
    fn first_nonblank_node_is_trimmed() {
        for (query, expected) in [
            ("node-id=%20", None),
            ("node-id=+", None),
            ("node-id=&node-id=1-2", Some("1-2")),
            ("node-id=+&node-id=%201%3A2+&node-id=3-4", Some("1-2")),
        ] {
            let url = Url::parse(&format!("https://figma.com/design/A?{query}")).unwrap();
            assert_eq!(node(&url).as_deref(), expected, "{query}");
        }
    }

    #[test]
    fn scripts_keep_the_current_origin() {
        for host in ["figma.com", "www.figma.com"] {
            let url = Url::parse(&format!("https://{host}/design/A?node-id=1-2#part")).unwrap();
            assert!(script(&url)
                .starts_with(r#"history.pushState(null, "", "/design/A?node-id=1-2#part");"#));
        }
    }

    #[test]
    fn link_is_one_javascript_string() {
        let url = Url::parse(r#"https://figma.com/design/A?node-id=1-2#\");alert(1)//"#).unwrap();
        let literal = serde_json::to_string(relative(&url)).unwrap();
        let experiment = script(&url);
        assert!(experiment.contains(&literal) && experiment.contains("popstate"));
        assert!(!experiment.contains("location.assign"));
    }
}
