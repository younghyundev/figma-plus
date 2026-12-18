use super::*;
// Use temporary private hosts so the rest of smoke starts with an empty workspace.
pub(super) fn smoke_windows(app: &AppHandle) -> tauri::Result<()> {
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
    strip::dock::smoke();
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
