use crate::strip::{self, Caption};
use crate::{allowed, open, policy, session, Tab, Url, HOME};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use tauri::{
    menu::{Menu, MenuItem, Submenu},
    AppHandle, Manager,
};

pub fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::default(app)?;
    let tabs = Submenu::new(app, "Tabs", true)?;
    for (id, text, key) in [
        ("home", "Home", "Cmd+Shift+H"),
        ("back", "Back", "Cmd+["),
        ("forward", "Forward", "Cmd+]"),
        ("find", "Find Tab…", "Cmd+Shift+A"),
        ("sleep-doc", "Sleep Document Tab…", "Cmd+Option+S"),
        ("reopen", "Reopen Closed Tab", "Cmd+Shift+T"),
        ("pin", "Pin or Unpin Tab", "Cmd+Shift+P"),
        ("memory", "Tab Memory", "Cmd+Shift+M"),
        ("new-tab", "New Tab", "Cmd+T"),
        ("paste-link", "Open Copied Figma Link", "Cmd+Shift+O"),
        ("next-tab", "Next Tab", "Ctrl+Tab"),
        ("prev-tab", "Previous Tab", "Ctrl+Shift+Tab"),
    ] {
        tabs.append(&MenuItem::with_id(app, id, text, true, Some(key))?)?;
    }
    for (id, title) in [
        ("status", "Toggle Menu Bar RAM"),
        ("budget", "Memory Limit…"),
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

pub fn action(app: &AppHandle, id: &str) -> tauri::Result<()> {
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
    if matches!(id, "new-tab" | "paste-link") {
        let url = if id == "new-tab" {
            Url::parse(HOME).unwrap()
        } else {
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
            link
        };
        open(app, url, false, false)?;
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
                    if let Some(t) = label.and_then(|id| app.get_webview(&id)) {
                        strip::select(&t)?
                    }
                }
            }
        }
    }
    Ok(())
}

pub type Pending = std::sync::Mutex<std::collections::HashMap<String, Url>>;

// Keep background documents unloaded until their native tab is selected.
pub fn restore(
    app: &AppHandle,
    first: &Tab,
    urls: Vec<(Url, bool)>,
    private: bool,
) -> tauri::Result<()> {
    for (i, (url, pinned)) in urls.into_iter().enumerate() {
        let w = open(app, Url::parse("about:blank").unwrap(), false, private)?;
        w.set_title(&format!("◌  Tab {}", i + 2))?;
        app.state::<Pending>()
            .lock()
            .unwrap()
            .insert(w.label().to_owned(), url);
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
    let mut windows: Vec<_> = app.webviews().into_values().collect();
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
        if let Some(saved) = app.state::<Pending>().lock().unwrap().get(w.label()) {
            lines.push(format!("{prefix}{saved}"));
            continue;
        }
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
    assert_eq!(
        app.get_webview(b.label()).unwrap().window().label(),
        b.window().label()
    );
    strip::transfer(&b, Some(a.label()))?;
    assert_eq!(a.window().label(), b.window().label());
    assert_eq!(strip::order(app), [a.label(), b.label()]);
    assert!(!a.selected() && b.selected());
    eprintln!("Live tab detach and rejoin OK");
    strip::select(&a)?;
    assert!(crate::picker::background(&a, true));
    assert!(!crate::picker::background(&b, false));
    strip::select(&a)?;
    assert_eq!(app.webviews().len(), 2);
    restore(app, &a, vec![(Url::parse(HOME).unwrap(), true)], true)?;
    assert_eq!(app.webviews().len(), 3);
    assert_eq!(app.state::<Pending>().lock().unwrap().len(), 1);
    assert_eq!(
        app.webviews()
            .values()
            .filter(|w| policy::pinned(app, w.label()))
            .count(),
        1
    );
    let sleeping = app
        .webviews()
        .into_values()
        .find(|w| policy::pinned(app, w.label()))
        .unwrap();
    app.state::<Pending>().lock().unwrap().insert(
        sleeping.label().to_owned(),
        Url::parse("https://www.figma.com/design/TestKey").unwrap(),
    );
    let duplicate = crate::picker::existing(
        app,
        &Url::parse("https://www.figma.com/file/TestKey/name?node-id=1-1").unwrap(),
    )
    .unwrap();
    assert_eq!(duplicate.label(), sleeping.label());
    app.state::<Pending>()
        .lock()
        .unwrap()
        .insert(sleeping.label().to_owned(), Url::parse(HOME).unwrap());
    eprintln!("Native tab group, duplicate lookup, pin and deferred restore OK");
    Ok(())
}
