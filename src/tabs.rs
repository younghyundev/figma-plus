use crate::strip::{self, Caption};
use crate::{allowed, open, policy, session, Tab, Url, HOME};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSScreen};
use objc2_foundation::{MainThreadMarker, NSRect};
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

pub fn figma_link(url: Url) -> Option<Url> {
    session::document(&url)?;
    let shared = share_link(url, false)?;
    // Figma replaces the scheme and up to two slashes with its web origin.
    let mut link = Url::parse(&format!("figma:/{}", shared.path())).ok()?;
    link.set_query(shared.query());
    link.set_fragment(shared.fragment());
    Some(link)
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
                    let label = strip::numbered(app, i);
                    if let Some(t) = label.and_then(|id| Tab::get(app, &id)) {
                        strip::select(&t)?
                    }
                }
            }
        }
    }
    Ok(())
}

fn frame(host: &tauri::Window) -> tauri::Result<session::Frame> {
    let scale = host.scale_factor()?;
    let pos = host.outer_position()?.to_logical::<i32>(scale);
    let size = host.inner_size()?.to_logical::<i32>(scale);
    Ok(session::Frame {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    })
}

fn reachable_frame(
    saved: Option<session::Frame>,
    screens: impl IntoIterator<Item = session::Frame>,
) -> Option<session::Frame> {
    saved.filter(|f| screens.into_iter().any(|screen| f.visible_on(screen)))
}

// AppKit lists the primary screen first. Flip each top edge into tao's
// top-left coordinate system, keeping all distances in logical points.
fn screen_frames(rects: &[NSRect]) -> impl Iterator<Item = session::Frame> + '_ {
    let primary_height = rects.first().map_or(0.0, |rect| rect.size.height);
    rects.iter().map(move |rect| session::Frame {
        x: rect.origin.x.round() as i32,
        y: (primary_height - rect.origin.y - rect.size.height).round() as i32,
        width: rect.size.width.round() as i32,
        height: rect.size.height.round() as i32,
    })
}

fn restore_target(saved: Option<session::Frame>) -> Option<session::Frame> {
    let saved = saved?;
    // tao's active display list can be empty even when AppKit has screens.
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    let rects: Vec<_> = screens.iter().map(|screen| screen.frame()).collect();
    reachable_frame(Some(saved), screen_frames(&rects))
}

fn set_frame(host: &tauri::Window, f: session::Frame) -> tauri::Result<()> {
    host.set_size(tauri::LogicalSize::new(f.width, f.height))?;
    host.set_position(tauri::LogicalPosition::new(f.x, f.y))
}

pub fn apply_frame(host: &tauri::Window, saved: Option<session::Frame>) -> tauri::Result<()> {
    if let Some(f) = restore_target(saved) {
        set_frame(host, f)?;
    }
    Ok(())
}

fn placeholders(
    host: &tauri::Window,
    urls: Vec<(Url, bool)>,
    start: usize,
    private: bool,
) -> tauri::Result<()> {
    for (i, (url, pinned)) in urls.into_iter().enumerate() {
        let w = Tab::new(host, url, private, false);
        strip::register(&w, true)?;
        w.set_title(&format!("Tab {}", i + start))?;
        if pinned {
            policy::pin(&w, true)
        }
    }
    Ok(())
}

fn background(
    source: &tauri::Window,
    saved: session::Window,
    private: bool,
) -> tauri::Result<tauri::Window> {
    let target = restore_target(saved.frame);
    let host = strip::offset_host(source.app_handle(), target.is_none().then_some(source))?;
    if let Some(f) = target {
        set_frame(&host, f)?;
    }
    placeholders(&host, saved.tabs, 1, private)?;
    strip::groups::restore(&host, saved.groups);
    strip::select_placeholder(&host)?;
    // Borrow both live windows synchronously on the main thread without making host key.
    unsafe {
        use objc2_app_kit::{NSWindow, NSWindowOrderingMode};
        let above = &*source.ns_window()?.cast::<NSWindow>();
        let below = &*host.ns_window()?.cast::<NSWindow>();
        below.orderWindow_relativeTo(NSWindowOrderingMode::Below, above.windowNumber());
    }
    // Keep the first display at the saved size, then correct any placement
    // change made while ordering the window without bringing it to the front.
    if let Some(f) = target {
        if frame(&host)? != f {
            set_frame(&host, f)?;
        }
    }
    Ok(host)
}

pub fn restore(
    first: &Tab,
    urls: Vec<(Url, bool)>,
    others: Vec<session::Window>,
    private: bool,
) -> tauri::Result<()> {
    let host = first.window();
    placeholders(&host, urls, 2, private)?;
    strip::select(first)?;
    let mut above = host;
    for saved in others {
        above = background(&above, saved, private)?;
    }
    Ok(())
}

// Input is already in focused-window-first strip order. Rank only for admission.
fn choose<T>(items: Vec<T>, priority: impl Fn(&T) -> (bool, bool)) -> Vec<T> {
    let mut ranked: Vec<_> = items.into_iter().enumerate().collect();
    ranked.sort_by_cached_key(|(_, item)| {
        let (active, pinned) = priority(item);
        (!active, !pinned)
    });
    ranked.truncate(session::LIMIT);
    ranked.sort_by_key(|(index, _)| *index);
    ranked.into_iter().map(|(_, item)| item).collect()
}

fn capture_home<T>(tabs: &[T], frame: impl FnOnce(&T) -> Option<session::Frame>) -> Option<String> {
    // Strip order puts the focused host first, even when its chooser is selected.
    Some(session::encode(&[session::Window {
        groups: Default::default(),
        frame: Some(frame(tabs.first()?)?),
        tabs: vec![(Url::parse(HOME).unwrap(), false)],
    }]))
}

pub(crate) fn capture(app: &AppHandle, private: bool) -> Option<String> {
    let mut visible = Tab::all(app);
    visible.retain(|w| w.private() == private && !crate::preload::hidden(w));
    let mut tabs: Vec<_> = visible.iter().filter(|w| !w.new_file_page()).collect();
    let focused = strip::focused(app);
    let active = |w: &Tab| w.selected() && w.window().label() == focused;
    let documents = tabs.iter().filter(|w| !strip::is_home(w.label())).count();
    if documents == 0 {
        return capture_home(&visible, |w| frame(&w.window()).ok());
    }
    let room_for_home = documents < session::LIMIT;
    tabs.retain(|w| !strip::is_home(w.label()) || (room_for_home && active(w)));
    let tabs = choose(tabs, |w| (active(w), policy::pinned(app, w.label())));
    let mut windows = Vec::new();
    for group in tabs.chunk_by(|a, b| a.window().label() == b.window().label()) {
        let mut saved = session::Window {
            groups: Default::default(),
            frame: Some(frame(&group[0].window()).ok()?),
            tabs: vec![],
        };
        for w in group {
            let url = w.url().ok()?;
            if url.as_str() == "about:blank" {
                return None;
            }
            if let Some(s) = strip::groups::membership(w) {
                saved.groups.insert(saved.tabs.len(), s);
            }
            saved.tabs.push((url, policy::pinned(app, w.label())));
        }
        windows.push(saved);
    }
    Some(session::encode(&windows))
}

pub fn snapshot(app: &AppHandle) {
    if !app.state::<strip::State>().lock().unwrap().persist {
        return;
    }
    policy::history::save_closed(app);
    let Some(data) = capture(app, false) else {
        return;
    };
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

// Use temporary private hosts so the rest of smoke starts with an empty workspace.
fn smoke_windows(app: &AppHandle) -> tauri::Result<()> {
    let source = app.get_window("workspace").unwrap();
    assert!(Tab::all(app).is_empty());
    let views = app.webviews().len();
    let mut saved = Vec::new();
    for keys in [["B", "A"], ["D", "C"]] {
        let host = strip::offset_host(app, Some(&source))?;
        host.set_size(tauri::LogicalSize::new(760 + 40 * saved.len() as i32, 520))?;
        let urls = keys.map(|key| {
            (
                Url::parse(&format!("https://www.figma.com/design/{key}")).unwrap(),
                false,
            )
        });
        placeholders(&host, urls.into(), 1, true)?;
        saved.push(host);
    }
    assert!(capture(app, false).is_none());
    let text = capture(app, true).unwrap();
    let windows = session::parse(&text);
    assert_eq!(windows.len(), 2);
    for (window, host) in windows.iter().zip(&saved) {
        assert_eq!(window.frame, Some(frame(host)?));
    }
    assert_eq!(
        windows
            .iter()
            .flat_map(|w| w.tabs.iter().map(|(url, _)| url.path()))
            .collect::<Vec<_>>(),
        ["/design/B", "/design/A", "/design/D", "/design/C"]
    );
    // Finish cleanup in this event turn, before Destroyed and Focused arrive.
    for (index, host) in saved.into_iter().enumerate() {
        host.destroy()?;
        strip::forget_host(app, host.label());
        assert_eq!(
            capture(app, true),
            (index == 0).then(|| session::encode(&windows[1..]))
        );
    }
    let mut restored = Vec::new();
    for window in windows {
        restored.push(background(
            restored.last().unwrap_or(&source),
            window,
            true,
        )?);
    }
    assert_eq!(capture(app, true).as_deref(), Some(text.as_str()));
    assert_eq!(app.webviews().len(), views);
    for tab in Tab::all(app) {
        assert!(tab.sleeping() && tab.view().is_err());
    }
    use crate::desktop::smoke_command;
    let [from, to] = &restored[..] else {
        unreachable!()
    };
    let first = strip::menu_source(app, from.label()).unwrap();
    let target = strip::menu_source(app, to.label()).unwrap();
    assert_eq!(first.url()?.path(), "/design/B");
    assert_eq!(target.url()?.path(), "/design/D");
    assert!(first.selected() && target.selected());
    assert_eq!(from.title()?, "Tab 1");
    assert_eq!(to.title()?, "Tab 1");
    smoke_command(from, &format!("pin/{}", first.label()));
    assert!(policy::pinned(app, first.label()));
    assert_eq!(from.title()?, "★ Tab 1");
    assert_eq!(app.webviews().len(), views);
    let moved = Tab::all(app)
        .into_iter()
        .find(|t| t.url().unwrap().path() == "/design/A")
        .unwrap();
    smoke_command(from, &format!("wake-selected/{}", moved.label()));
    assert!(first.sleeping() && moved.sleeping());
    smoke_command(from, &format!("join/{}/{}", moved.label(), target.label()));
    assert_eq!(moved.window().label(), to.label());
    assert!(moved.selected() && moved.view().is_ok());
    // Deliver the pending focus command after the incoming tab took selection.
    smoke_command(to, &format!("wake-selected/{}", target.label()));
    assert!(target.sleeping() && first.sleeping() && moved.selected());
    assert_eq!(app.webviews().len(), views + 1);
    source.set_focus()?;
    moved.view()?.close()?;
    for tab in Tab::all(app) {
        policy::forget(app, tab.label(), None);
    }
    for host in restored {
        host.destroy()?;
        strip::forget_host(app, host.label());
    }
    assert_eq!(strip::focused(app), source.label());
    assert!(strip::all_tabs(app).is_empty());
    eprintln!("Private window frames, tab order and lazy restore OK");
    Ok(())
}

pub fn smoke(app: &AppHandle) -> tauri::Result<()> {
    smoke_windows(app)?;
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
    strip::groups::smoke(&a, &b)?;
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
        vec![],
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
    fn home_session_keeps_frame_without_documents() {
        let frame = session::Frame {
            x: -32,
            y: 40,
            width: 960,
            height: 600,
        };
        let other = session::Frame { x: 400, ..frame };
        let tabs = [(HOME, frame), (NEW_FILE, frame), (HOME, other)];
        assert_eq!(
            capture_home(&tabs, |tab| Some(tab.1)),
            Some(format!("# window -32 40 960 600\n{HOME}"))
        );
        assert_eq!(
            capture_home(&tabs[1..2], |tab| Some(tab.1)),
            Some(format!("# window -32 40 960 600\n{HOME}"))
        );
        assert_eq!(capture_home(&tabs[..0], |tab| Some(tab.1)), None);
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        use objc2_foundation::{NSPoint, NSSize};
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    #[test]
    fn restores_windows_on_primary_portrait_and_upper_screens() {
        use session::Frame;
        let screens = [
            rect(0., 0., 1728., 1117.),
            rect(1811., -215., 1440., 2560.),
            rect(-109., 1117., 1920., 1080.),
        ];
        assert_eq!(
            screen_frames(&screens).collect::<Vec<_>>(),
            [
                Frame {
                    x: 0,
                    y: 0,
                    width: 1728,
                    height: 1117
                },
                Frame {
                    x: 1811,
                    y: -1228,
                    width: 1440,
                    height: 2560
                },
                Frame {
                    x: -109,
                    y: -1080,
                    width: 1920,
                    height: 1080
                },
            ]
        );
        let restore = |x, y, width| {
            let saved = Frame {
                x,
                y,
                width,
                height: 520,
            };
            reachable_frame(Some(saved), screen_frames(&screens))
        };
        for width in [760, 800] {
            assert_eq!(
                restore(253, 127, width),
                Some(Frame {
                    x: 253,
                    y: 127,
                    width,
                    height: 520
                })
            );
        }
        assert!(restore(1900, -1228, 760).is_some());
        assert!(restore(-109, -1080, 760).is_some());
        assert!(restore(1900, -1229, 760).is_none());
        assert!(restore(253, -1081, 760).is_none());
        assert!(restore(3251, 127, 760).is_none());
    }

    #[test]
    fn requires_visible_top_edge_on_single_or_left_screen() {
        let primary = rect(0., 0., 1440., 900.);
        let left = rect(-1280., 100., 1280., 1024.);
        let visible = |screens: &[NSRect], x, y| {
            let saved = session::Frame {
                x,
                y,
                width: 760,
                height: 520,
            };
            reachable_frame(Some(saved), screen_frames(screens)).is_some()
        };
        assert!(!visible(&[], 0, 0));
        assert!(visible(&[primary], 1280, 800));
        assert!(!visible(&[primary], 1281, 800));
        assert!(!visible(&[primary], 1280, 801));
        assert!(!visible(&[primary], 0, -1));
        assert!(!visible(&[primary], -1280, -224));
        assert!(visible(&[primary, left], -1280, -224));
        assert!(!visible(&[primary, left], -1280, -225));
    }

    #[test]
    fn overlapping_windows_keep_independent_restore_targets() {
        use session::Frame;
        let screen = Frame {
            x: 0,
            y: 0,
            width: 1728,
            height: 1117,
        };
        let first = Frame {
            x: 253,
            y: 127,
            width: 760,
            height: 520,
        };
        let second = Frame {
            width: 800,
            ..first
        };
        let outside = Frame {
            x: screen.width,
            ..first
        };
        let saved = [Some(first), Some(second), Some(outside), None];
        assert_eq!(
            saved.map(|f| reachable_frame(f, [screen])),
            [Some(first), Some(second), None, None]
        );
    }

    #[test]
    fn global_limit_keeps_foreground_selection_and_pins_in_strip_order() {
        let items: Vec<_> = (0..6)
            .map(|i| ("front", i))
            .chain((0..6).map(|i| ("back", i)))
            .collect();
        let kept = choose(items, |&(host, i)| {
            (host == "front" && i == 5, host == "back" && i > 1)
        });
        assert_eq!(
            kept,
            [
                ("front", 0),
                ("front", 1),
                ("front", 2),
                ("front", 5),
                ("back", 2),
                ("back", 3),
                ("back", 4),
                ("back", 5)
            ]
        );
        assert_eq!(
            choose((0..10).collect(), |&i| (i == 9, i < 9)),
            [0, 1, 2, 3, 4, 5, 6, 9]
        );
    }

    #[test]
    fn figma_app_links_only_forward_documents() {
        for kind in ["design", "file", "board", "slides", "proto"] {
            let url = Url::parse(&format!("https://figma.com/{kind}/Key/Name?viewport=x&node-id=2%3A3&view%70ort=y&q=a%20b#here")).unwrap();
            assert_eq!(
                figma_link(url).unwrap().as_str(),
                format!("figma://{kind}/Key/Name?node-id=2%3A3&q=a%20b#here")
            );
        }
        for denied in [
            HOME,
            "https://evil.test/design/A",
            "https://figma.com/design/a%2Fb",
            "https://figma.com/login",
        ] {
            assert!(figma_link(Url::parse(denied).unwrap()).is_none());
        }
    }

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
