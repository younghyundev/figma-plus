use std::{
    ffi::{c_char, CStr},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

// Files that regular use of any earlier version leaves in the app's data
// folder. tabs.txt is the session, saved within seconds of opening a tab;
// the others are saved settings and history. Smoke and probe runs write none.
const TRACES: [&str; 7] = [
    "tabs.txt",
    "closed.txt",
    "worksets.json",
    "ram-warning.txt",
    "budget.txt",
    "menu-ram",
    "figma-notifications",
];

static USED_BEFORE: AtomicBool = AtomicBool::new(false);

fn used_before(dir: &Path) -> bool {
    TRACES.iter().any(|name| dir.join(name).exists())
}

// Called at launch before anything can save a session.
pub fn record_traces(dir: &Path) {
    USED_BEFORE.store(used_before(dir), Ordering::Relaxed);
}

#[no_mangle]
extern "C" fn fp_whats_new_used_before() -> bool {
    USED_BEFORE.load(Ordering::Relaxed)
}

// The notes appear once, on the first launch after an upgrade. Versions
// before What's New never remembered a version, so without one, traces of
// earlier use mean an upgrade; no traces mean a first install.
fn due(last: Option<&str>, current: &str, notes: bool, used: bool) -> bool {
    let Some(current) = crate::release_version::version(current) else {
        return false;
    };
    notes
        && match last {
            None => used,
            Some(last) => crate::release_version::version(last).is_some_and(|last| current > last),
        }
}

// Foundation passes NUL-terminated UTF-8 strings; `last` is NULL when unset.
#[no_mangle]
unsafe extern "C" fn fp_whats_new_due(
    last: *const c_char,
    current: *const c_char,
    notes: bool,
    used: bool,
) -> bool {
    let text = |p: *const c_char| {
        if p.is_null() {
            None
        } else {
            CStr::from_ptr(p).to_str().ok()
        }
    };
    text(current).is_some_and(|current| due(text(last), current, notes, used))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    extern "C" {
        fn fp_test_whats_new_markdown() -> i32;
    }

    #[test]
    fn first_launch_after_upgrade_only() {
        for used in [false, true] {
            // Same version, upgrade, missing notes.
            assert!(!due(Some("0.26.0"), "0.26.0", true, used));
            assert!(due(Some("0.25.0"), "0.26.0", true, used));
            assert!(!due(Some("0.25.0"), "0.26.0", false, used));
            // Numeric order, downgrades and unreadable values.
            assert!(due(Some("0.9.9"), "0.10.0", true, used));
            assert!(due(Some("0.26.0"), "1.0.0", true, used));
            assert!(!due(Some("0.27.0"), "0.26.0", true, used));
            for bad in ["", "0.25", "0.25.0-beta", "junk"] {
                assert!(!due(Some(bad), "0.26.0", true, used), "{bad}");
                assert!(!due(Some("0.25.0"), bad, true, used), "{bad}");
            }
        }
    }

    #[test]
    fn no_remembered_version_needs_traces_of_earlier_use() {
        // A first install, and an upgrade from a version that never
        // remembered one.
        assert!(!due(None, "0.26.0", true, false));
        assert!(due(None, "0.26.0", true, true));
        assert!(!due(None, "0.26.0", false, true));
        assert!(!due(None, "junk", true, true));
    }

    #[test]
    fn traces_are_files_earlier_versions_save() {
        let dir = std::env::temp_dir().join(format!("fp-whats-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in TRACES {
            let _ = std::fs::remove_file(dir.join(name));
        }
        std::fs::write(dir.join("unrelated.txt"), "").unwrap();
        assert!(!used_before(&dir));
        assert!(!used_before(&dir.join("missing")));
        for name in TRACES {
            std::fs::write(dir.join(name), "").unwrap();
            assert!(used_before(&dir), "{name}");
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bridge_accepts_unset_last_version() {
        let current = CString::new("0.26.0").unwrap();
        let last = CString::new("0.25.0").unwrap();
        unsafe {
            assert!(!fp_whats_new_due(
                std::ptr::null(),
                current.as_ptr(),
                true,
                false
            ));
            assert!(fp_whats_new_due(
                std::ptr::null(),
                current.as_ptr(),
                true,
                true
            ));
            assert!(fp_whats_new_due(
                last.as_ptr(),
                current.as_ptr(),
                true,
                false
            ));
            assert!(!fp_whats_new_due(
                last.as_ptr(),
                current.as_ptr(),
                false,
                true
            ));
            assert!(!fp_whats_new_due(
                last.as_ptr(),
                std::ptr::null(),
                true,
                true
            ));
        }
    }

    #[test]
    fn notes_render_without_markdown_syntax() {
        assert_eq!(unsafe { fp_test_whats_new_markdown() }, 0);
    }
}
