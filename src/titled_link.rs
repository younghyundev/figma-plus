use crate::{
    desktop,
    strip::{self, Caption},
    tabs, Tab, Url,
};
use std::ffi::{c_char, c_void, CString};

extern "C" {
    fn fp_title_menu(visible: extern "C" fn() -> i32) -> i32;
    fn fp_copy_title(
        web: *mut c_void,
        url: *const c_char,
        title: *const c_char,
        script: *const c_char,
    );
}

fn link(url: Url) -> Option<Url> {
    tabs::share_link(url, false)
}

extern "C" fn visible() -> i32 {
    let Some(app) = desktop::APP.get() else {
        return 0;
    };
    strip::active_in(app, &strip::focused(app))
        .filter(|tab| !strip::is_home(tab.label()))
        .and_then(|tab| tab.url().ok())
        .and_then(link)
        .is_some()
        .into()
}

pub fn install(smoke: bool) {
    let installed = unsafe { fp_title_menu(visible) };
    if smoke {
        assert_eq!(installed, 1);
    }
}

fn script(url: &Url) -> Option<CString> {
    let id = crate::node_link::node(url)?;
    let (a, b) = id.split_once('-')?;
    if [a, b]
        .iter()
        .any(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(
        CString::new(include_str!("titled_link.js").replace("NODE_ID", &format!("{a}:{b}")))
            .unwrap(),
    )
}

pub fn copy(tab: &Tab) {
    if strip::is_home(tab.label()) {
        return;
    }
    let Some(url) = tab.url().ok().and_then(link) else {
        return;
    };
    let lookup = script(&url);
    let address = CString::new(url.as_str()).unwrap();
    let name = CString::new(tab.title().unwrap_or_default().replace('\0', "")).unwrap();
    if let (Some(script), Ok(view)) = (lookup, tab.view()) {
        let url = address.clone();
        let title = name.clone();
        if view
            .with_webview(move |web| unsafe {
                fp_copy_title(
                    web.inner().cast(),
                    url.as_ptr(),
                    title.as_ptr(),
                    script.as_ptr(),
                );
            })
            .is_ok()
        {
            return;
        }
    }
    unsafe {
        fp_copy_title(
            std::ptr::null_mut(),
            address.as_ptr(),
            name.as_ptr(),
            std::ptr::null(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_address_and_node_lookup() {
        let url = Url::parse("https://figma.com/design/A/B?viewport=x&node-id=1%3A2&q=a%20b#part")
            .unwrap();
        let shared = link(url.clone()).unwrap();
        assert_eq!(Some(shared.clone()), tabs::share_link(url, false));
        assert!(!shared.as_str().contains("viewport"));
        assert!(script(&shared).unwrap().to_str().unwrap().contains("1:2"));
        for query in ["", "node-id=1-2'", "node-id=-2"] {
            let mut url = shared.clone();
            url.set_query(Some(query));
            assert!(script(&url).is_none());
        }
    }
}
