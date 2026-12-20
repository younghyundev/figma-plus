mod store;
use crate::{
    desktop, picker, policy, session,
    strip::{self, Caption},
    tabs, AppHandle, Manager, Tab, Url, HOME,
};
use std::{
    collections::{HashMap, HashSet},
    ffi::{c_char, CStr, CString},
    io,
    path::{Path, PathBuf},
};
use store::{clean, Sets};
use tauri::{
    menu::{MenuItem, PredefinedMenuItem, Submenu},
    Wry,
};

struct File(PathBuf);
struct Menu(Submenu<Wry>);

fn local(en: &'static str, ko: &'static str) -> &'static str {
    if desktop::korean() {
        ko
    } else {
        en
    }
}

fn dialog(title: &str, button: Option<&str>, initial: Option<&str>) -> Option<String> {
    extern "C" {
        fn fp_workset_dialog(
            title: *const c_char,
            button: *const c_char,
            initial: *const c_char,
        ) -> *mut c_char;
    }
    let title = CString::new(title).ok()?;
    let button = button.map(|s| CString::new(s).unwrap());
    let initial = initial.map(|s| CString::new(s).unwrap());
    let ptr = |s: &Option<CString>| s.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
    // AppKit runs on the menu thread and returns a strdup copy on acceptance.
    unsafe {
        let result = fp_workset_dialog(title.as_ptr(), ptr(&button), ptr(&initial));
        if result.is_null() {
            return None;
        }
        let text = CStr::from_ptr(result).to_string_lossy().into_owned();
        libc::free(result.cast());
        Some(clean(&text))
    }
}

fn alert(message: &str) {
    dialog(message, None, None);
}

pub fn menu(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    let menu = Submenu::new(app, local("Work Sets", "작업 세트"), true)?;
    app.manage(Menu(menu.clone()));
    populate(app, &Sets::default())?;
    Ok(menu)
}

fn populate(app: &AppHandle, sets: &Sets) -> tauri::Result<()> {
    let menu = &app.state::<Menu>().0;
    for item in menu.items()? {
        menu.remove(&item)?;
    }
    let add = |parent: &Submenu<Wry>, id: &str, title: &str, enabled: bool| {
        parent.append(&MenuItem::with_id(
            app,
            format!("worksets/{id}"),
            title,
            enabled,
            None::<&str>,
        )?)
    };
    add(menu, "save", local("Save Windows…", "지금 창 저장…"), true)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    if sets.names().next().is_none() {
        return add(
            menu,
            "empty",
            local("No Saved Work Sets", "저장된 작업 세트 없음"),
            false,
        );
    }
    let rename = Submenu::new(app, local("Rename", "이름 바꾸기"), true)?;
    let delete = Submenu::new(app, local("Delete", "삭제"), true)?;
    for name in sets.names() {
        for (parent, op) in [(menu, "open"), (&rename, "rename"), (&delete, "delete")] {
            add(
                parent,
                &format!("{op}/{name}"),
                &name.replace('&', "&&"),
                true,
            )?;
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&rename)?;
    menu.append(&delete)
}

pub fn init(app: &AppHandle, dir: &Path) -> tauri::Result<()> {
    let path = dir.join("worksets.json");
    let sets = Sets::read(&path);
    app.manage(File(path));
    match sets {
        Ok(sets) => populate(app, &sets)?,
        Err(_) => alert(local(
            "Could not read work sets.",
            "작업 세트 파일을 읽을 수 없습니다.",
        )),
    }
    Ok(())
}

pub fn rows(app: &AppHandle) -> Vec<(String, String)> {
    let Some(file) = app.try_state::<File>() else {
        return vec![];
    };
    Sets::read(&file.0)
        .unwrap_or_default()
        .names()
        .map(|name| (name.into(), format!("worksets/open/{name}")))
        .collect()
}

fn included(private: bool, hidden: bool) -> bool {
    !private && !hidden
}

fn ready_tabs<T>(
    tabs: impl Iterator<Item = tauri::Result<(Url, T)>>,
) -> tauri::Result<Vec<(Url, T)>> {
    let mut ready = Vec::new();
    for tab in tabs {
        let (url, tab) = tab?;
        if url.as_str() == "about:blank" {
            continue;
        }
        ready.push((url, tab));
    }
    Ok(ready)
}

fn capture_tabs<T>(
    saved: &mut session::Window,
    ready: Vec<(Url, T)>,
    new_file_page: impl Fn(&T) -> bool,
    append: impl Fn(&mut session::Window, T, Url),
) {
    for (url, tab) in ready {
        if !new_file_page(&tab) {
            append(saved, tab, url);
        }
    }
    if saved.tabs.is_empty() {
        saved.tabs.push((Url::parse(HOME).unwrap(), false));
    }
}

fn capture(app: &AppHandle) -> tauri::Result<Option<String>> {
    let all = Tab::all(app);
    let mut windows = Vec::new();
    for window in all.chunk_by(|a, b| a.window().label() == b.window().label()) {
        let regular = window
            .iter()
            .filter(|t| included(t.private(), crate::preload::hidden(t)))
            .map(|t| t.url().map(|url| (url, t)));
        let ready = ready_tabs(regular)?;
        let Some((_, first)) = ready.first() else {
            continue;
        };
        let mut saved = session::Window {
            frame: Some(tabs::frame(&first.window())?),
            ..Default::default()
        };
        capture_tabs(
            &mut saved,
            ready,
            |t| t.new_file_page(),
            |saved, t, url| {
                if !strip::is_home(t.label()) || t.selected() {
                    tabs::append_tab(app, saved, t, url);
                }
            },
        );
        windows.push(saved);
    }
    Ok((!windows.is_empty()).then(|| session::encode(&windows)))
}

fn filter<T>(
    windows: Vec<session::Window>,
    mut existing: impl FnMut(&Url) -> Option<T>,
) -> (Vec<session::Window>, Option<T>) {
    let mut first = None;
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for mut saved in windows {
        let mut next = session::Window {
            frame: saved.frame,
            ..Default::default()
        };
        for (i, (url, pin)) in saved.tabs.into_iter().enumerate() {
            if session::identity(&url).is_some_and(|key| !seen.insert(key)) {
                continue;
            }
            if let Some(tab) = existing(&url) {
                first.get_or_insert(tab);
                continue;
            }
            let index = next.tabs.len();
            if let Some(group) = saved.groups.remove(&i) {
                next.groups.insert(index, group);
            }
            if let Some(color) = saved.colors.remove(&i) {
                next.colors.insert(index, color);
            }
            next.tabs.push((url, pin));
        }
        if !next.tabs.is_empty() {
            result.push(next);
        }
    }
    (result, first)
}

fn open_window(
    app: &AppHandle,
    source: Option<&tauri::Window>,
    saved: session::Window,
    front: bool,
    opened: &mut Vec<(tauri::Window, Vec<String>)>,
) -> tauri::Result<tauri::Window> {
    let target = tabs::restore_target(saved.frame);
    let host = strip::offset_host(app, source.filter(|_| target.is_none()))?;
    opened.push((host.clone(), Vec::new()));
    let ids = &mut opened.last_mut().unwrap().1;
    if let Some(frame) = target {
        tabs::set_frame(&host, frame)?;
    }
    // Smoke runs with persistence disabled. Keep its WebKit store ephemeral.
    let private = !app.state::<strip::State>().lock().unwrap().persist;
    let mut selected = None;
    for (i, (url, pinned)) in saved.tabs.into_iter().enumerate() {
        let home = i == 0
            && url.as_str() == HOME
            && !pinned
            && !saved.colors.contains_key(&i)
            && !saved.groups.contains_key(&i);
        let tab = Tab::new(&host, url, private, home);
        ids.push(tab.label().to_owned());
        strip::register(&tab, true)?;
        if home {
            tab.set_title("Home")?;
        } else {
            tab.set_title(&format!("Tab {}", i + 1))?;
        }
        if pinned {
            policy::pin(&tab, true);
        }
        if selected.is_none() && saved.groups.get(&i).is_none_or(|g| g.expanded) {
            selected = Some(tab);
        }
    }
    strip::groups::restore(&host, saved.groups, saved.colors);
    // If every remaining group is collapsed, select Home without expanding one.
    let selected = if let Some(tab) = selected {
        tab
    } else {
        let home = Tab::new(&host, Url::parse(HOME).unwrap(), private, true);
        ids.push(home.label().to_owned());
        strip::register(&home, true)?;
        home.set_title("Home")?;
        home
    };
    if let Some(above) = source.filter(|_| !front) {
        strip::groups::defer_selection(&selected)?;
        tabs::order_below(above, &host, target)
    } else {
        host.show()?;
        strip::select(&selected)?;
        tabs::apply_frame(&host, target)
    }?;
    Ok(host)
}

fn with_rollback<H, E>(
    run: impl FnOnce(&mut Vec<(H, Vec<String>)>) -> Result<(), E>,
    mut cleanup: impl FnMut(H, Vec<String>),
) -> Result<(), E> {
    let mut opened = Vec::new();
    let result = run(&mut opened);
    if result.is_err() {
        for (host, ids) in opened.into_iter().rev() {
            cleanup(host, ids);
        }
    }
    result
}

fn restore(app: &AppHandle, windows: Vec<session::Window>) -> tauri::Result<()> {
    let mut index = HashMap::new();
    for tab in Tab::all(app) {
        if !tab.private() && !strip::is_home(tab.label()) {
            if let Some(key) = picker::address(&tab).and_then(|url| session::identity(&url)) {
                index.entry(key).or_insert(tab);
            }
        }
    }
    let (windows, existing) = filter(windows, |url| index.remove(&session::identity(url)?));
    with_rollback(
        |opened| {
            let mut source = app.get_window(&strip::focused(app));
            for (i, saved) in windows.into_iter().enumerate() {
                source = Some(open_window(app, source.as_ref(), saved, i == 0, opened)?);
            }
            if let Some(tab) = existing {
                strip::select(&tab)?;
            }
            Ok(())
        },
        |host, ids| {
            for id in ids {
                policy::forget(app, &id, None);
            }
            let _ = host.destroy();
            strip::forget_host(app, host.label());
        },
    )
}

pub fn load(app: &AppHandle, name: &str) -> tauri::Result<()> {
    let Some(file) = app.try_state::<File>() else {
        return Ok(());
    };
    match Sets::read(&file.0).and_then(|sets| sets.windows(name)) {
        Ok(windows) => {
            if restore(app, windows).is_err() {
                alert(local(
                    "Could not open this work set.",
                    "작업 세트를 열지 못했습니다.",
                ));
            }
            Ok(())
        }
        Err(_) => {
            alert(local(
                "Could not read this work set.",
                "작업 세트를 읽을 수 없습니다.",
            ));
            Ok(())
        }
    }
}

pub fn action(app: &AppHandle, command: &str) -> tauri::Result<()> {
    if let Some(name) = command.strip_prefix("open/") {
        return load(app, name);
    }
    let Some(file) = app.try_state::<File>() else {
        return Ok(());
    };
    match change(app, &file.0, command) {
        Ok(Some(sets)) => populate(app, &sets)?,
        Ok(None) => (),
        Err(_) => alert(local(
            "Could not update work sets.",
            "작업 세트를 변경할 수 없습니다.",
        )),
    }
    Ok(())
}

fn change(app: &AppHandle, path: &Path, command: &str) -> io::Result<Option<Sets>> {
    let mut sets = Sets::read(path)?;
    let (op, old) = command.split_once('/').unwrap_or((command, ""));
    if op == "delete" {
        if dialog(
            &if desktop::korean() {
                format!("‘{old}’ 작업 세트를 삭제할까요?")
            } else {
                format!("Delete work set “{old}”?")
            },
            Some(local("Delete", "삭제")),
            None,
        )
        .is_none()
        {
            return Ok(None);
        }
        sets.delete(old)?;
    } else {
        let (title, button, initial) = match op {
            "save" => {
                let prefix = local("Work Set", "작업 세트");
                let n = (1..)
                    .find(|i| !sets.contains(&format!("{prefix} {i}")))
                    .unwrap();
                (
                    local("Save Windows", "지금 창 저장"),
                    local("Save", "저장"),
                    format!("{prefix} {n}"),
                )
            }
            "rename" => (
                local("Rename Work Set", "작업 세트 이름 바꾸기"),
                local("Rename", "이름 바꾸기"),
                old.to_owned(),
            ),
            _ => return Ok(None),
        };
        let Some(name) = dialog(title, Some(button), Some(&initial)) else {
            return Ok(None);
        };
        if name.is_empty() {
            alert(local(
                "Enter a work set name.",
                "작업 세트 이름을 입력하세요.",
            ));
            return Ok(None);
        }
        if op == "rename" {
            if name == old {
                return Ok(None);
            }
            if sets.contains(&name) {
                alert(local(
                    "That name is already in use.",
                    "이미 쓰고 있는 이름입니다.",
                ));
                return Ok(None);
            }
            sets.rename(old, name)?;
        } else {
            let overwrite = sets.contains(&name);
            if overwrite {
                if dialog(
                    &if desktop::korean() {
                        format!("‘{name}’ 작업 세트를 덮어쓸까요?")
                    } else {
                        format!("Replace work set “{name}”?")
                    },
                    Some(local("Replace", "덮어쓰기")),
                    None,
                )
                .is_none()
                {
                    return Ok(None);
                }
            } else if sets.full() {
                alert(local(
                    "You can save up to 20 work sets.",
                    "작업 세트는 20개까지 저장할 수 있습니다.",
                ));
                return Ok(None);
            }
            let Some(data) = capture(app).map_err(io::Error::other)? else {
                alert(local(
                    "No regular windows could be saved.",
                    "저장할 수 있는 일반 창이 없습니다.",
                ));
                return Ok(None);
            };
            sets.save(name, data, overwrite)?;
        }
    }
    sets.write(path)?;
    Ok(Some(sets))
}

pub fn smoke(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::MenuItemKind::{MenuItem, Predefined, Submenu};
    let dir = std::env::temp_dir().join(format!("fp-worksets-{}-{}", std::process::id(), unsafe {
        libc::arc4random()
    }));
    std::fs::create_dir(&dir)?;
    init(app, &dir)?;
    let menu = &app.state::<Menu>().0;
    assert!(
        matches!(menu.items()?.as_slice(),[MenuItem(_),Predefined(_),MenuItem(empty)] if !empty.is_enabled()?)
    );
    let source = app.get_window("workspace").unwrap();
    let host = strip::offset_host(app, Some(&source))?;
    let tab = Tab::new(
        &host,
        Url::parse("https://www.figma.com/design/Smoke").unwrap(),
        false,
        false,
    );
    strip::register(&tab, true)?;
    tab.set_title("Smoke")?;
    let mut sets = Sets::default();
    sets.save("Smoke".into(), capture(app)?.unwrap(), false)?;
    sets.write(&app.state::<File>().0)?;
    populate(app, &sets)?;
    assert!(
        matches!(menu.items()?.as_slice(),[MenuItem(_),Predefined(_),MenuItem(item),Predefined(_),Submenu(rename),Submenu(delete)] if item.text()?=="Smoke" && rename.items()?.len()==1 && delete.items()?.len()==1)
    );
    assert_eq!(rows(app).len(), 1);
    host.destroy()?;
    strip::forget_host(app, host.label());
    action(app, "open/Smoke")?;
    let restored = strip::active(app).unwrap();
    assert!(restored.private() && restored.view().is_ok());
    assert!(capture(app)?.is_none());
    source.set_focus()?;
    restored.view()?.close()?;
    policy::forget(app, restored.label(), None);
    let host = restored.window();
    host.destroy()?;
    strip::forget_host(app, host.label());
    populate(app, &Sets::default())?;
    std::fs::remove_file(dir.join("worksets.json"))?;
    std::fs::remove_dir(dir)?;
    eprintln!("Work set menu and restore OK");
    Ok(())
}

#[cfg(test)]
mod tests;
