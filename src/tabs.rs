use crate::{allowed, open, policy, session, Url, HOME};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSWindow, NSWindowOrderingMode};
use tauri::{
    menu::{Menu, MenuItem, Submenu},
    AppHandle, Manager, WebviewWindow,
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

// Called only from the AppKit main thread. The Tauri window owns this NSWindow.
pub fn native(window: &WebviewWindow) -> tauri::Result<&NSWindow> {
    Ok(unsafe { &*window.ns_window()?.cast::<NSWindow>() })
}
pub fn attach(parent: &WebviewWindow, new: &WebviewWindow) -> tauri::Result<()> {
    let base = native(parent)?;
    let child = native(new)?;
    base.addTabbedWindow_ordered(child, NSWindowOrderingMode::Above);
    child.makeKeyAndOrderFront(None);
    Ok(())
}
fn focused(app: &AppHandle) -> Option<WebviewWindow> {
    app.webview_windows()
        .into_values()
        .find(|w| w.is_focused().unwrap_or(false))
}
pub fn action(app: &AppHandle, id: &str) -> tauri::Result<()> {
    if id == "find" {
        return crate::picker::find(app);
    }
    let current = focused(app);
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
        open(app, url, current, false, false)?;
    } else if let Some(w) = current {
        let window = native(&w)?;
        match id {
            "next-tab" => window.selectNextTab(None),
            "prev-tab" => window.selectPreviousTab(None),
            _ => {
                if let Some(i) = id
                    .strip_prefix("tab-")
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    if let Some(list) = window.tabbedWindows() {
                        if (1..=list.count()).contains(&i) {
                            list.objectAtIndex(i - 1).makeKeyAndOrderFront(None)
                        }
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
    first: &WebviewWindow,
    urls: Vec<(Url, bool)>,
    private: bool,
) -> tauri::Result<()> {
    let mut sleeping = Vec::new();
    for (i, (url, pinned)) in urls.into_iter().enumerate().rev() {
        let w = open(
            app,
            Url::parse("about:blank").unwrap(),
            Some(first.clone()),
            false,
            private,
        )?;
        w.set_title(&format!("◌  Tab {}", i + 2))?;
        app.state::<Pending>()
            .lock()
            .unwrap()
            .insert(w.label().to_owned(), url);
        if pinned {
            policy::pin(&w, true)
        }
        sleeping.push(w);
    }
    native(first)?.makeKeyAndOrderFront(None);
    for w in sleeping {
        policy::watch(&w);
    }
    Ok(())
}

pub fn snapshot(app: &AppHandle) {
    let mut windows: Vec<_> = app.webview_windows().into_values().collect();
    if windows.is_empty() {
        return;
    }
    windows.sort_by_key(|w| {
        (
            !w.is_focused().unwrap_or(false),
            !policy::pinned(app, w.label()),
            w.label().to_owned(),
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
    let a = open(app, Url::parse(HOME).unwrap(), None, false, true)?;
    let b = open(app, Url::parse(HOME).unwrap(), Some(a.clone()), false, true)?;
    assert_eq!(native(&a)?.tabbedWindows().unwrap().count(), 2);
    native(&a)?.makeKeyAndOrderFront(None);
    assert!(crate::picker::background(&a, true));
    assert!(!crate::picker::background(&b, false));
    native(&a)?.makeKeyAndOrderFront(None);
    assert_eq!(native(&b)?.tabbedWindows().unwrap().count(), 2);
    restore(app, &a, vec![(Url::parse(HOME).unwrap(), true)], true)?;
    assert_eq!(native(&a)?.tabbedWindows().unwrap().count(), 3);
    assert_eq!(app.state::<Pending>().lock().unwrap().len(), 1);
    assert_eq!(
        app.webview_windows()
            .values()
            .filter(|w| policy::pinned(app, w.label()))
            .count(),
        1
    );
    let sleeping = app
        .webview_windows()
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
