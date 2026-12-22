use crate::{desktop, release_version::version, strip, strip::Caption, Tab, Url};
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::{c_char, c_void, CStr, CString},
};

extern "C" {
    fn fp_configure_controls(isolated: i32);
    fn fp_install_controls(version: *const c_char);
    fn fp_attach_view(web: *mut c_void);
    fn fp_track_reload(web: *mut c_void, crashed: i32, original: *const c_char);
    fn fp_smoke_controls(web: *mut c_void) -> i32;
    fn fp_smoke_reload() -> i32;
}

pub fn configure(isolated: bool) {
    unsafe { fp_configure_controls(isolated.into()) }
}
pub fn install() {
    unsafe { fp_install_controls(concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()) }
}
pub fn attach(view: &tauri::Webview) -> tauri::Result<()> {
    view.with_webview(|web| unsafe { fp_attach_view(web.inner().cast()) })
}

const STOPS: [i32; 18] = [
    25, 33, 50, 66, 80, 90, 100, 110, 120, 130, 140, 150, 175, 200, 250, 300, 400, 500,
];

// Zero restores a stored preference. Menu reset passes 100.
#[no_mangle]
extern "C" fn fp_scale(value: i32, delta: i32) -> i32 {
    let Ok(index) = STOPS.binary_search(&value) else {
        return 100;
    };
    STOPS[index
        .saturating_add_signed(delta as isize)
        .min(STOPS.len() - 1)]
}

fn release_url(value: &str) -> bool {
    [
        "https://github.com/younghyundev/figma-plus/releases/",
        "https://github.com/younghyundev/figma-webview/releases/",
    ]
    .into_iter()
    .any(|prefix| {
        value.starts_with(prefix) && Url::parse(value).is_ok_and(|u| u.as_str().starts_with(prefix))
    })
}

// Foundation supplies non-null UTF-8 strings without embedded NULs.
#[no_mangle]
unsafe extern "C" fn fp_compare_release(
    current: *const c_char,
    latest: *const c_char,
    link: *const c_char,
) -> i32 {
    let parse = |p| CStr::from_ptr(p).to_str().ok().and_then(version);
    match (parse(current), parse(latest)) {
        (Some(a), Some(b)) if CStr::from_ptr(link).to_str().is_ok_and(release_url) => {
            i32::from(b > a)
        }
        _ => -1,
    }
}

fn targets<T>(items: impl Iterator<Item = (T, bool, bool)>) -> VecDeque<T> {
    let mut items: Vec<_> = items.filter(|(_, sleeping, _)| !sleeping).collect();
    items.sort_by_key(|(_, _, selected)| !selected);
    items.into_iter().map(|(id, _, _)| id).collect()
}

thread_local! {
    static QUEUE: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
}

// Snapshot before removing caches. Re-resolve IDs as slots become available.
#[no_mangle]
extern "C" fn fp_plan_reload() -> i32 {
    if let Some(app) = desktop::APP.get() {
        crate::preload::discard(app, 60);
        let tabs = Tab::all(app);
        QUEUE.replace(targets(
            tabs.iter()
                .map(|t| (t.label().to_owned(), t.sleeping(), t.selected())),
        ));
        return i32::from(tabs.iter().any(|tab| !tab.sleeping() && !tab.private()));
    }
    0
}

fn reload(tab: &Tab) -> tauri::Result<()> {
    let crashed = tab.crashed();
    let view = if crashed {
        let view = tab.wake_for_reload()?;
        if tab.selected() {
            desktop::crash_screen(tab)?;
            desktop::refresh_rate(&view, true);
            view.show()?;
        } else {
            view.hide()?;
        }
        view
    } else {
        tab.view()?
    };
    let original =
        CString::new(tab.original_url()?.as_str()).expect("serialized URL contains no NUL");
    view.with_webview(move |web| unsafe {
        fp_track_reload(web.inner().cast(), crashed.into(), original.as_ptr())
    })
}

#[no_mangle]
extern "C" fn fp_next_reload() -> i32 {
    let Some(app) = desktop::APP.get() else {
        return 0;
    };
    while let Some(id) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        if let Some(tab) = Tab::get(app, &id).filter(|t| !t.sleeping()) {
            if reload(&tab).is_ok() {
                return 1;
            }
        }
    }
    0
}

fn controls_failure(code: i32) -> String {
    let reason = match code {
        1 => "preferences not isolated",
        2 => "reload Escape target",
        3 => "reload action has a shortcut",
        4 => "reload default button",
        5 => "reload Cancel Return binding",
        11 => "update OK Escape target",
        12 => "update OK default button",
        13 => "update OK Return binding",
        14 => "update Later Escape target",
        15 => "update download default button",
        16 => "update download Return binding",
        17 => "update Later Escape binding",
        18 => "update checks not offline",
        19 => "app menu too short",
        20 => "update item missing or misplaced",
        21 => "update separator missing",
        22 => "update item has a shortcut",
        23 => "no tab strips",
        24 => "update button hidden",
        25 => "update tooltip missing",
        26 => "update button frame empty",
        27 => "install dialog default or Escape binding",
        28 => "update feed parsing, signature stripping or tag check",
        30 => "View menu missing",
        31 => "View menu too short",
        32 => "scale separator missing",
        33 => "unexpected separator after scale separator",
        34 => "scale submenu misplaced",
        35 => "scale item count",
        36 => "percentage item enabled",
        40..=48 => {
            let item = ["reset", "larger", "smaller"][((code - 40) % 3) as usize];
            let field = ["title", "modifiers", "key"][((code - 40) / 3) as usize];
            return format!("scale {item} {field}");
        }
        50 => "webview detached",
        51 => "webview missing from scale registry",
        52 => "unexpected scale shortcut for x",
        53 => "webview refused first responder",
        54 => "active webview window is not key",
        55 => "notification menu, default state or hidden webview",
        56 => "built-in update public key",
        57 => "update signature round trip",
        60 => "What's New is not the last Help item",
        61 => "What's New title or shortcut",
        62 => "What's New not after Troubleshooting and a separator",
        63 => "Troubleshooting moved from its place on main",
        64 => "What's New enabled state does not match the notes",
        65 => "What's New scheduled or shown in an isolated run",
        66 => "What's New window title or lifetime",
        67 => "What's New buttons",
        68 => "What's New notes view or its width",
        69 => "What's New Return or Escape keys",
        100..=179 | 200..=239 => {
            let step = ((code % 100) / 10) as usize;
            let key = if code >= 200 {
                ["menu =", "menu -", "menu =", "menu 0"][step]
            } else {
                ["=", "-", "+", "0", "pad +", "pad -", "pad +", "pad 0"][step]
            };
            let field = match code % 10 {
                0 => "event unhandled",
                1 => "scale",
                2 => "saved scale",
                3 => "percentage label",
                4 => "webview pageZoom",
                _ => "unknown check",
            };
            return format!("{key}: {field}");
        }
        _ => "unknown controls failure",
    };
    reason.to_owned()
}

pub fn smoke(
    app: &crate::AppHandle,
    step: usize,
    host: &str,
    done: impl FnOnce() + Send + 'static,
) {
    let active = strip::active_in(app, host).unwrap();
    if step == 14 {
        let sleeper = Tab::new(
            &active.window(),
            Url::parse(crate::HOME).unwrap(),
            true,
            false,
        );
        strip::register(&sleeper, true).unwrap();
        sleeper.wake(false).unwrap().hide().unwrap();
        return done();
    }
    let last = strip::order(app, host).pop().unwrap();
    let sleeper = Tab::get(app, &last).unwrap();
    if step == 15 {
        // Signed-out fixtures can redirect away from Files.
        sleeper
            .view()
            .unwrap()
            .eval("history.replaceState(null,'','/design/ReloadSleepFixture/Name')")
            .unwrap();
        return done();
    }
    if step == 16 {
        let app = app.clone();
        sleeper.sleep(&sleeper.url().unwrap(), move |ok| {
            assert!(ok);
            assert!(Tab::all(&app).iter().filter(|t| t.view().is_ok()).count() > 2);
            crate::preload::smoke_park(&active);
            active
                .view()
                .unwrap()
                .with_webview(|web| unsafe {
                    let code = fp_smoke_controls(web.inner().cast());
                    assert_eq!(code, 0, "Controls #{code}: {}", controls_failure(code));
                })
                .unwrap();
            assert!(crate::preload::parked(&app).is_none());
            done();
        });
    } else {
        assert!(sleeper.sleeping() && sleeper.view().is_err());
        assert_eq!(unsafe { fp_smoke_reload() }, 1);
        eprintln!("Scale, update controls and limited reload OK");
        done();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern "C" {
        fn fp_test_scale_shortcuts() -> i32;
        fn fp_test_reload_slots() -> i32;
        fn fp_test_reload_target() -> i32;
        fn fp_validate_json(bytes: *const u8, len: usize, key: *const u8, key_len: usize) -> i32;
    }

    fn validate(json: &str, key: Option<&[u8]>) -> i32 {
        let (ptr, len) = key.map_or((std::ptr::null(), 0), |k| (k.as_ptr(), k.len()));
        unsafe { fp_validate_json(json.as_ptr(), json.len(), ptr, len) }
    }

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    // A throwaway key pair made with openssl for this test only; the private
    // key was discarded. The signature covers version 1.10.0, "a" * 64, the
    // DMG URL and the tag page (figma-plus-update-v2).
    const TEST_KEY: &str = "04b7fd21a16569f1d46bf511a6970345f40855a6a369675b4c35e3eeca22a95b262cb021b1df6a5e615de4455008f68eb9f7429151537a5a0b62727fe791be620b";
    const TEST_SIGNATURE: &str = "MEYCIQDafyX3H9zXR912wU+w0ohfYl3EPyhLJBPgq6gmyVGnfwIhALnVittj38lW+yUgWanHjOO+lKOhcZCp3PkNph6WsNGQ";

    #[test]
    fn scale_shortcuts_prefer_base_keys_across_layouts() {
        assert_eq!(unsafe { fp_test_scale_shortcuts() }, 1);
    }

    #[test]
    fn reload_slots_are_reused_without_stopping_slow_tabs() {
        assert_eq!(unsafe { fp_test_reload_slots() }, 1);
    }

    #[test]
    fn missing_history_and_blank_pages_need_original_url() {
        assert_eq!(unsafe { fp_test_reload_target() }, 1);
    }

    #[test]
    fn numeric_versions() {
        assert!(version("0.10.0") > version("0.9.99"));
        assert_eq!(version("1.02.3"), Some([1, 2, 3]));
        for bad in [
            "",
            "1.0",
            "1..0",
            "1.2.3.4",
            "1.+1.0",
            "1.0.0-beta",
            "0.0.0\n",
        ] {
            assert_eq!(version(bad), None);
        }
    }

    #[test]
    fn restrict_release_links() {
        for repo in ["figma-webview", "figma-plus"] {
            let path = format!("younghyundev/{repo}/releases");
            assert!(release_url(&format!("https://github.com/{path}/tag/v1")));
            for link in [
                format!("http://github.com/{path}/"),
                format!("https://github.com@evil.test/{path}/"),
                format!("https://github.com/{path}/%2e%2e/issues"),
                format!("https://github.com/{path}.evil/"),
            ] {
                assert!(!release_url(&link), "{link}");
            }
        }
    }

    #[test]
    fn response_requires_valid_strings_and_newer_version() {
        let check = |s: &str| validate(s, None);
        let json = r#"{"version":"1.10.0","url":"https://github.com/younghyundev/figma-plus/releases/tag/v1.10.0"}"#;
        assert_eq!(check(json), 1);
        for hash in ["bad", &"a".repeat(64)] {
            let feed = json.replace('}', &format!(r#","sha256":"{hash}"}}"#));
            assert_eq!(check(&feed), 1);
        }
        for older in ["1.9.9", "1.9.8"] {
            assert_eq!(check(&json.replace("1.10.0", older)), 0);
        }
        for bad in ["{", "[]", "{}", r#"{"version":3,"url":false}"#] {
            assert_eq!(check(bad), -1);
        }
        for bad in [
            json.replace("github.com", "evil.test"),
            json.replace("1.10.0", "x"),
            json.replace("1.10.0", r"1.10.0\u0000x"),
        ] {
            assert_eq!(check(&bad), -1);
        }
    }

    #[test]
    fn only_signed_exact_release_asset_enables_download() {
        let dmg = "https://github.com/younghyundev/figma-plus/releases/download/v1.10.0/figma-plus-1.10.0-universal.dmg";
        let key = hex(TEST_KEY);
        let hash = "a".repeat(64);
        let feed = |version: &str, url: &str, hash: &str, signature: &str| {
            format!(
                r#"{{"version":"{version}","url":"https://github.com/younghyundev/figma-plus/releases/tag/v{version}","sha256":"{hash}","dmg":"{url}","signature":"{signature}"}}"#
            )
        };
        let signed = feed("1.10.0", dmg, &hash, TEST_SIGNATURE);
        assert_eq!(validate(&signed, Some(&key)), 2);
        // The built-in keys do not trust the test key.
        assert_eq!(validate(&signed, None), 1);
        let other = hex(&TEST_KEY.replacen("04b7", "04b8", 1));
        assert_eq!(validate(&signed, Some(&other)), 1);
        let flipped = TEST_SIGNATURE.replace("MEYCIQDa", "MEYCIQDb");
        for bad in [
            feed("1.10.0", dmg, &hash, ""),
            feed("1.10.0", dmg, &hash, &flipped),
            feed("1.10.0", dmg, &hash, &format!("{TEST_SIGNATURE}\\n")),
            feed("1.10.0", dmg, &"b".repeat(64), TEST_SIGNATURE),
            feed("1.10.0", dmg, &hash.to_uppercase(), TEST_SIGNATURE),
            feed(
                "1.10.1",
                &dmg.replace("1.10.0", "1.10.1"),
                &hash,
                TEST_SIGNATURE,
            ),
            signed.replace(r#","signature":"#, r#","signatures":"#),
        ] {
            assert_eq!(validate(&bad, Some(&key)), 1, "{bad}");
        }
        // The release page must be the version's tag page, signed or not.
        for page in [
            "/tag/v1.10.0-fake",
            "/tag/v1.10.1",
            "/download/v1.10.0/evil.dmg",
        ] {
            let bad = signed.replace("/tag/v1.10.0", page);
            assert_eq!(validate(&bad, Some(&key)), -1, "{bad}");
            let bad = feed("1.10.0", dmg, &hash, "").replace("/tag/v1.10.0", page);
            assert_eq!(validate(&bad, None), -1, "{bad}");
        }
        for url in [
            dmg.replace("https:", "http:"),
            dmg.replace("github.com", "github.com@evil.test"),
            dmg.replace("/figma-plus/", "/figma-webview/"),
            dmg.replace("/v1.10.0/", "/v1.10.1/"),
            dmg.replace("-1.10.0-", "-1.10.1-"),
            format!("{dmg}?x"),
            format!("{dmg}#x"),
            format!(r"{dmg}\u0000"),
        ] {
            assert_eq!(
                validate(&feed("1.10.0", &url, &hash, TEST_SIGNATURE), Some(&key)),
                1,
                "{url}"
            );
        }
    }

    #[test]
    fn scale_restore_and_bounds() {
        for value in STOPS {
            assert_eq!(fp_scale(value, 0), value);
        }
        for value in [0, -1, 101, 501] {
            assert_eq!(fp_scale(value, 0), 100);
        }
        for pair in STOPS.windows(2) {
            assert_eq!(fp_scale(pair[0], 1), pair[1]);
            assert_eq!(fp_scale(pair[1], -1), pair[0]);
        }
        assert_eq!(fp_scale(500, 1), 500);
        assert_eq!(fp_scale(25, -1), 25);
    }

    #[test]
    fn reload_visible_first_without_placeholders() {
        assert_eq!(
            targets(
                [
                    ("doc", false, false),
                    ("restore", true, true),
                    ("home", false, true),
                    ("sleep", true, false),
                    ("crash", false, true),
                    ("chooser", false, false)
                ]
                .into_iter()
            ),
            ["home", "crash", "doc", "chooser"]
        );
    }
}
