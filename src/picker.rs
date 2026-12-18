use crate::strip::{self, Caption};
use crate::Manager;
use crate::{policy, session, AppHandle, Tab, Url};
use std::ffi::{c_char, CString};
extern "C" {
    fn fp_find(titles: *const *const c_char, count: usize, test: i32) -> isize;
    fn fp_status(text: *const c_char);
}
pub fn background(w: &Tab, switch: bool) -> bool {
    if switch && w.selected() {
        let _ = strip::cycle_from(w, 1);
    }
    !w.selected()
}
pub fn address(w: &Tab) -> Option<Url> {
    w.url().ok()
}

pub fn symbol(w: &Tab) -> &'static str {
    if policy::scheduled(w) {
        return "◷";
    }
    let Some(url) = address(w) else { return "" };
    match url.path_segments().and_then(|mut x| x.next()) {
        Some("design" | "file") => "◆",
        Some("board") => "✳",
        Some("slides") => "▤",
        Some("proto") => "▶",
        _ => "",
    }
}

pub fn decorate(w: &Tab) {
    crate::desktop::update(w, None);
}
pub fn status(text: Option<&str>) {
    let text = text.map(|s| CString::new(s).unwrap());
    unsafe { fp_status(text.as_ref().map_or(std::ptr::null(), |s| s.as_ptr())) }
}

fn pick(names: &[String], test: bool) -> Option<usize> {
    let strings: Vec<_> = names
        .iter()
        .map(|n| CString::new(n.replace('\0', "")).unwrap())
        .collect();
    let pointers: Vec<_> = strings.iter().map(|s| s.as_ptr()).collect();
    let index = unsafe { fp_find(pointers.as_ptr(), pointers.len(), test.into()) } as usize;
    (index < names.len()).then_some(index)
}

pub(crate) fn search_row(model: &strip::Model, id: &str, icon: &str) -> String {
    format!("{}  {}", icon, model.display_title(id))
}

pub fn find(app: &AppHandle) -> tauri::Result<()> {
    let mut windows: Vec<_> = Tab::all(app);
    windows.sort_by_key(|w| (!policy::pinned(app, w.label()), w.label().to_owned()));
    let names: Vec<_> = windows
        .iter()
        .map(|w| {
            let icon = symbol(w);
            search_row(
                &app.state::<strip::State>().lock().unwrap(),
                w.label(),
                icon,
            )
        })
        .collect();
    if let Some(i) = pick(&names, false) {
        if let Some(w) = Tab::get(app, windows[i].label()) {
            strip::select(&w)?;
        }
    }
    Ok(())
}

pub fn existing(app: &AppHandle, url: &Url) -> Option<Tab> {
    existing_where(app, url, Search::All)
}

pub enum Search {
    All,
    Regular,
}

impl Search {
    fn includes(&self, private: bool) -> bool {
        matches!(self, Self::All) || !private
    }
}

pub fn existing_where(app: &AppHandle, url: &Url, scope: Search) -> Option<Tab> {
    let key = session::identity(url)?;
    Tab::all(app)
        .into_iter()
        // WKWebView can report the provisional destination while Home is
        // deciding whether to allow a navigation. Home is never an editor.
        .filter(|w| !strip::is_home(w.label()))
        .filter(|w| scope.includes(w.private()))
        .find(|w| address(w).and_then(|u| session::identity(&u)).as_ref() == Some(&key))
}

pub fn smoke() {
    assert_eq!(
        pick(&["Files".into(), "한글 문서".into(), "Design".into()], true),
        Some(1)
    );
    status(Some("128 MiB"));
    status(None);
    eprintln!("Native Korean tab search OK");
}

#[test]
fn notification_search_skips_private_matches() {
    let matches = [true, false];
    let first = |scope: Search| matches.iter().position(|&private| scope.includes(private));
    assert_eq!(first(Search::Regular), Some(1));
    assert_eq!(first(Search::All), Some(0));
    assert!(!Search::Regular.includes(true));
}
