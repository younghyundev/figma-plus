use crate::strip::{self, Caption};
use crate::{allowed, open, policy, session, Tab, Url, HOME};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use tauri::{
    menu::{Menu, MenuItem, Submenu},
    AppHandle, Manager,
};

const COMMANDS: &[(&str, &str, Option<&str>)] = &[
    ("home", "Home", Some("Cmd+O")),
    ("back", "Back", None),
    ("forward", "Forward", None),
    ("find", "Find Tab…", Some("Cmd+Shift+A")),
    ("sleep-doc", "Deep Sleep Document…", None),
    ("reopen", "Reopen Closed Tab", Some("Cmd+Shift+T")),
    ("pin", "Pin or Unpin Tab", Some("Cmd+Shift+P")),
    ("memory", "Tab Memory", Some("Cmd+Shift+M")),
    ("new-window", "New Window", Some("Cmd+Shift+N")),
    ("new-tab", "New Tab", Some("Cmd+T")),
    ("paste-link", "Open Copied Figma Link", Some("Cmd+Shift+O")),
    ("next-tab", "Next Tab", Some("Ctrl+Tab")),
    ("prev-tab", "Previous Tab", Some("Ctrl+Shift+Tab")),
];

pub fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::default(app)?;
    let tabs = Submenu::new(app, "Tabs", true)?;
    for &(id, text, key) in COMMANDS {
        tabs.append(&MenuItem::with_id(app, id, text, true, key)?)?;
    }
    for (id, title) in [
        ("status", "Toggle Menu Bar RAM"),
        ("budget", "Memory Limit…"),
        ("review", "Review Inactive Tabs…"),
        ("sleep", "Sleep Inactive Files Tabs"),
    ] {
        tabs.append(&MenuItem::with_id(app, id, title, true, None::<&str>)?)?;
    }
    for i in 1..=9 {
        tabs.append(&MenuItem::with_id(
            app,
            format!("tab-{i}"),
            format!("Select Tab {i}"),
            true,
            Some(format!("Cmd+{i}")),
        )?)?;
    }
    menu.insert(&tabs, 3)?;
    Ok(menu)
}

pub(crate) const NEW_FILE: &str = "https://www.figma.com/desktop_new_tab";

pub fn is_new_file(url: &Url) -> bool {
    allowed(url) && url.path().trim_end_matches('/') == "/desktop_new_tab"
}

// Keep the chooser local to its window. Once it navigates into an editor it
// is an ordinary document tab and must never be reused for the next click.
pub fn new_file(source: &Tab) -> tauri::Result<()> {
    let host = source.window();
    let private = source.private();
    if let Some(existing) = Tab::all(source.app_handle())
        .into_iter()
        .find(|w| w.window().label() == host.label() && w.private() == private && w.new_file_page())
    {
        return strip::select(&existing);
    }
    let page = if let Some(ready) = crate::preload::take(source) {
        strip::register(&ready, false)?;
        ready
    } else {
        crate::build_tab(&host, Url::parse(NEW_FILE).unwrap(), false, private, false)?
    };
    page.set_title("New file")
}

pub fn share_link(mut url: Url, browser: bool) -> Option<Url> {
    let path = url.path();
    if !allowed(&url) || is_new_file(&url) || path == "/new" || path.starts_with("/new/") {
        return None;
    }
    // query_pairs skips empty fields. Use it only to match decoded keys.
    let mut pairs = url.query_pairs();
    let mut fields: Vec<_> = url
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|field| {
            field.is_empty()
                || pairs.next().is_none_or(|(key, _)| {
                    key != "viewport" && !(browser && key == "skip_desktop_redirect")
                })
        })
        .collect();
    if fields == [""] {
        fields.clear();
    }
    if browser {
        fields.push("skip_desktop_redirect=1");
    }
    let query = fields.join("&");
    url.set_query((!query.is_empty()).then_some(&query));
    Some(url)
}

pub fn action(app: &AppHandle, id: &str) -> tauri::Result<()> {
    if id == "new-window" {
        return strip::new_window(app, false).map(drop);
    }
    if id == "review" {
        policy::review::show(app);
        return Ok(());
    }
    if id == "find" {
        return crate::picker::find(app);
    }
    let current = strip::active(app);
    if matches!(id, "home" | "back" | "forward") {
        if let Some(w) = current {
            match id {
                "home" => crate::desktop::home(&w)?,
                _ => crate::desktop::history(&w, id == "forward")?,
            }
        }
        return Ok(());
    }
    if id == "sleep-doc" {
        if let Some(w) = current {
            policy::sleep_document(&w)
        }
        return Ok(());
    }
    if id == "status" {
        policy::toggle_status(app);
        return Ok(());
    }
    if matches!(id, "reopen" | "pin" | "memory" | "budget" | "sleep") {
        return policy::action(app, current, id);
    }
    if id == "new-tab" {
        if let Some(w) = current {
            new_file(&w)?;
        }
    } else if id == "paste-link" {
        // Read plain text only on the user's explicit menu action.
        let text =
            NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString });
        let Some(link) = text
            .and_then(|s| Url::parse(s.to_string().trim()).ok())
            .filter(allowed)
        else {
            objc2_app_kit::NSBeep();
            return Ok(());
        };
        open(app, link, false, false)?;
    } else if let Some(w) = current {
        match id {
            "next-tab" => strip::cycle(app, 1)?,
            "prev-tab" => strip::cycle(app, -1)?,
            "close-tab" => strip::close(&w)?,
            _ => {
                if let Some(i) = id
                    .strip_prefix("tab-")
                    .and_then(|s| s.parse::<usize>().ok())
                    .and_then(|n| n.checked_sub(1))
                {
                    let label = strip::order(app).get(i).cloned();
                    if let Some(t) = label.and_then(|id| Tab::get(app, &id)) {
                        strip::select(&t)?
                    }
                }
            }
        }
    }
    Ok(())
}

// Keep background documents unloaded until their native tab is selected.
pub fn restore(first: &Tab, urls: Vec<(Url, bool)>, private: bool) -> tauri::Result<()> {
    for (i, (url, pinned)) in urls.into_iter().enumerate() {
        let w = Tab::new(&first.window(), url, private, false);
        strip::register(&w, true)?;
        w.set_title(&format!("Tab {}", i + 2))?;
        if pinned {
            policy::pin(&w, true)
        }
    }
    strip::select(first)?;
    Ok(())
}

pub fn snapshot(app: &AppHandle) {
    if !app.state::<strip::State>().lock().unwrap().persist {
        return;
    }
    let mut windows: Vec<_> = Tab::all(app);
    windows.retain(|w| !w.new_file_page());
    if windows.is_empty() {
        return;
    }
    // Home is recreated on demand. Keep only the foreground Home on restart.
    let focused = strip::focused(app);
    let room_for_home = windows
        .iter()
        .filter(|w| !strip::is_home(w.label()))
        .count()
        < session::LIMIT;
    windows.retain(|w| {
        !strip::is_home(w.label())
            || (room_for_home && w.selected() && w.window().label() == focused)
    });
    let order = strip::all_tabs(app);
    windows.sort_by_key(|w| {
        (
            !(w.selected() && w.window().label() == focused),
            !policy::pinned(app, w.label()),
            order
                .iter()
                .position(|x| x == w.label())
                .unwrap_or(usize::MAX),
        )
    });
    let mut lines = vec![];
    for w in windows.iter().take(session::LIMIT) {
        let prefix = if policy::pinned(app, w.label()) {
            "* "
        } else {
            ""
        };
        let Ok(url) = w.url() else { return };
        if url.as_str() == "about:blank" {
            return;
        }
        lines.push(
            prefix.to_string() + &session::document(&url).unwrap_or_else(|| HOME.to_string()),
        );
    }
    let data = lines.join("\n");
    let state = app.state::<policy::State>();
    if state.lock().unwrap().last_snapshot == data {
        return;
    }
    if let Ok(dir) = app.path().app_local_data_dir() {
        if session::save(&dir.join("tabs.txt"), &data).is_err() {
            eprintln!("Could not save tabs")
        } else {
            state.lock().unwrap().last_snapshot = data;
        }
    }
}

pub fn smoke(app: &AppHandle) -> tauri::Result<()> {
    let a = open(app, Url::parse(HOME).unwrap(), false, true)?;
    let b = open(app, Url::parse(HOME).unwrap(), false, true)?;
    assert_eq!(app.webviews().len(), 2);
    strip::transfer(&b, None)?;
    assert_ne!(a.window().label(), b.window().label());
    assert!(a.selected() && b.selected());
    assert_eq!(strip::order(app), [b.label()]);
    assert_eq!(b.view()?.window().label(), b.window().label());
    strip::transfer(&b, Some(a.label()))?;
    assert_eq!(a.window().label(), b.window().label());
    assert_eq!(strip::order(app), [a.label(), b.label()]);
    assert!(!a.selected() && b.selected());
    eprintln!("Live tab detach and rejoin OK");
    new_file(&b)?;
    let chooser = strip::active(app).unwrap();
    assert!(chooser.private() && chooser.new_file_page());
    assert_ne!(chooser.label(), b.label());
    action(app, "new-tab")?;
    assert_eq!(strip::active(app).unwrap().label(), chooser.label());
    assert_eq!(app.webviews().len(), 3);
    strip::close(&chooser)?;
    eprintln!("New file button and shortcut reuse the same private chooser OK");
    strip::select(&a)?;
    assert!(crate::picker::background(&a, true));
    assert!(!crate::picker::background(&b, false));
    strip::select(&a)?;
    assert_eq!(app.webviews().len(), 2);
    restore(
        &a,
        vec![(
            Url::parse("https://www.figma.com/design/TestKey").unwrap(),
            true,
        )],
        true,
    )?;
    assert_eq!(app.webviews().len(), 2);
    assert_eq!(Tab::all(app).len(), 3);
    let sleeping = Tab::all(app)
        .into_iter()
        .find(|t| policy::pinned(app, t.label()))
        .unwrap();
    assert!(sleeping.sleeping() && sleeping.view().is_err());
    let duplicate = crate::picker::existing(
        app,
        &Url::parse("https://www.figma.com/file/TestKey/name?node-id=1-1").unwrap(),
    )
    .unwrap();
    assert_eq!(duplicate.label(), sleeping.label());
    eprintln!("Native tab group, duplicate lookup, pin and deferred restore OK");
    Ok(())
}

pub fn smoke_sleep(app: &AppHandle, tab: &Tab, visible: &Tab) -> tauri::Result<()> {
    let url = tab.url()?;
    assert_eq!(url.path(), "/design/SleepFixture/Name");
    let order = strip::order(app);
    let view = tab.view()?.label().to_owned();
    assert!(!visible.sleep(&visible.url()?)?);
    policy::pin(tab, true);
    assert!(!tab.sleep(&url)?);
    policy::pin(tab, false);
    assert!(!tab.sleep(&Url::parse(HOME).unwrap())?);
    let name = tab.title()?;
    let old_pid = crate::memory::renderer(tab);
    policy::review::smoke(app, tab);
    if let Some(pid) = old_pid {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            eprintln!(
                "Previous renderer still measurable after deep sleep: {}",
                crate::memory::usage(pid).is_some()
            );
        });
    }
    assert_eq!(order, strip::order(app));
    assert_eq!(name, tab.title()?);
    assert_eq!(tab.url()?, url);
    assert_eq!(
        crate::picker::existing(app, &url).unwrap().label(),
        tab.label()
    );
    assert!(app.get_webview(&view).is_none());
    assert!(tab.view().is_err());
    assert_eq!(app.webviews().len(), 1);
    eprintln!("Deep sleep released the view, preserving the link, order and title");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_shortcuts_are_free() {
        let key = |id: &str| COMMANDS.iter().find(|row| row.0 == id).unwrap().2;
        assert_eq!(key("home"), Some("Cmd+O"));
        assert_eq!(key("new-window"), Some("Cmd+Shift+N"));
        for id in ["back", "forward", "sleep-doc"] {
            assert_eq!(key(id), None);
        }
        for (_, _, key) in COMMANDS {
            assert!(!matches!(
                key,
                Some("Cmd+[" | "Cmd+]" | "Cmd+Shift+H" | "Cmd+Option+S" | "Cmd+L")
            ));
        }
    }

    #[test]
    fn shared_links_keep_raw_query_fields_in_order() {
        let url = Url::parse(
            "https://figma.com/design/A/B?foo&viewport=x&node-id=1:2&view%70ort=y&q=design%20system&skip%5Fdesktop_redirect=0&viewport#here",
        )
        .unwrap();
        assert_eq!(
            share_link(url.clone(), false).unwrap().as_str(),
            "https://figma.com/design/A/B?foo&node-id=1:2&q=design%20system&skip%5Fdesktop_redirect=0#here"
        );
        assert_eq!(
            share_link(url, true).unwrap().as_str(),
            "https://figma.com/design/A/B?foo&node-id=1:2&q=design%20system&skip_desktop_redirect=1#here"
        );
        let only_viewport = Url::parse("https://figma.com/design/A?view%70ort=x#here").unwrap();
        assert_eq!(
            share_link(only_viewport, false).unwrap().as_str(),
            "https://figma.com/design/A#here"
        );
    }

    #[test]
    fn shared_links_preserve_selection_and_skip_browser_redirect() {
        let url =
            Url::parse("https://figma.com/design/A?viewport=x&node-id=2&viewport=y#here").unwrap();
        assert_eq!(
            share_link(url.clone(), false).unwrap().as_str(),
            "https://figma.com/design/A?node-id=2#here"
        );
        let external = share_link(url, true).unwrap();
        assert_eq!(
            external.as_str(),
            "https://figma.com/design/A?node-id=2&skip_desktop_redirect=1#here"
        );
        assert_eq!(share_link(external.clone(), true).unwrap(), external);
        for denied in [
            NEW_FILE,
            "https://figma.com/new/design",
            "https://other.org/files/",
        ] {
            for browser in [false, true] {
                assert!(share_link(Url::parse(denied).unwrap(), browser).is_none());
            }
        }
    }

    #[test]
    fn new_file_is_distinct_from_home_and_editors() {
        for address in [NEW_FILE, "https://www.figma.com/desktop_new_tab?team_id=12"] {
            assert!(is_new_file(&Url::parse(address).unwrap()));
        }
        for address in [
            HOME,
            "https://www.figma.com/design/desktop_new_tab",
            "https://example.org/desktop_new_tab",
            "https://www.figma.com/desktop_new_tab/other",
        ] {
            assert!(!is_new_file(&Url::parse(address).unwrap()));
        }
    }
}
