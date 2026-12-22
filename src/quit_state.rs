//! Quit decision state shared by AppKit (`unsaved.m`) and Tauri (`unsaved.rs`).
//! Everything runs on the main thread. `tools/quit_fixture.rs` links this
//! file into the standalone AppKit quit test.
//!
//! A decision never replaces the app. `fp_commit_exit` does that once the
//! process is really ending, so a refused or surviving exit leaves it intact.
use std::cell::Cell;

extern "C" {
    fn fp_reply_quit(allow: i32);
    fn fp_cancel_install();
}

thread_local! {
    // A decision is running, or an approved exit has not happened yet.
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    // AppKit returned NSTerminateLater and waits for exactly one reply.
    static NATIVE_REPLY: Cell<bool> = const { Cell::new(false) };
    static APPROVED: Cell<bool> = const { Cell::new(false) };
}

/// Side effects of a decision, replaced by a recorder in tests.
pub trait Effects {
    /// Answers AppKit's pending terminate request. A refusal also discards
    /// the staged update.
    fn reply(&mut self, allow: bool);
    /// Discards a preparing or staged update.
    fn cancel(&mut self);
}

pub struct Native;

impl Effects for Native {
    fn reply(&mut self, allow: bool) {
        unsafe { fp_reply_quit(allow.into()) }
    }
    fn cancel(&mut self) {
        unsafe { fp_cancel_install() }
    }
}

pub fn approved() -> bool {
    APPROVED.get()
}

#[no_mangle]
pub extern "C" fn fp_quit_approved() -> i32 {
    approved().into()
}

#[no_mangle]
pub extern "C" fn fp_quit_in_progress() -> i32 {
    QUITTING.get().into()
}

/// Called synchronously from `applicationShouldTerminate:`. Returns 1 when
/// the exit is already approved (NSTerminateNow). Otherwise it records the
/// outstanding reply before AppKit gets NSTerminateLater, so a decision that
/// finishes before the queued `fp_begin_quit` still answers AppKit.
#[no_mangle]
pub extern "C" fn fp_request_quit() -> i32 {
    if APPROVED.get() {
        return 1;
    }
    NATIVE_REPLY.set(true);
    0
}

/// Returns true when the caller should start a decision. A request joins a
/// running decision, and a native start does nothing once its request was
/// answered.
pub fn begin(native: bool) -> bool {
    if native && !NATIVE_REPLY.get() {
        return false;
    }
    !QUITTING.replace(true)
}

/// Records a decision and answers AppKit if it waits. Returns true when the
/// caller must end the event loop itself.
pub fn decide(allow: bool, fx: &mut impl Effects) -> bool {
    let native = NATIVE_REPLY.replace(false);
    APPROVED.set(allow);
    if !allow {
        QUITTING.set(false);
    }
    if native {
        fx.reply(allow);
    } else if !allow {
        fx.cancel();
    }
    allow && !native
}

/// An approved exit did not end the process. Undo the approval, answer any
/// outstanding AppKit request and discard the staged update. Returns true
/// when there was an approval to undo.
pub fn recover(fx: &mut impl Effects) -> bool {
    if !APPROVED.replace(false) {
        return false;
    }
    QUITTING.set(false);
    if NATIVE_REPLY.replace(false) {
        fx.reply(false);
    } else {
        fx.cancel();
    }
    true
}

#[cfg(test)]
#[derive(Default, Debug, PartialEq)]
pub struct Recorder {
    pub replies: Vec<bool>,
    pub cancels: usize,
}

#[cfg(test)]
impl Effects for Recorder {
    fn reply(&mut self, allow: bool) {
        self.replies.push(allow);
    }
    fn cancel(&mut self) {
        self.cancels += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle() -> bool {
        !QUITTING.get() && !NATIVE_REPLY.get() && !APPROVED.get()
    }

    #[test]
    fn native_quit_replies_once() {
        for allow in [false, true] {
            let mut fx = Recorder::default();
            assert_eq!(fp_request_quit(), 0);
            assert!(begin(true));
            assert!(!decide(allow, &mut fx));
            assert_eq!(fx.replies, [allow]);
            assert_eq!(fx.cancels, 0);
            assert_eq!(approved(), allow);
            assert_eq!(fp_quit_in_progress(), i32::from(allow));
            if allow {
                // AppKit asks again while exiting.
                assert_eq!(fp_request_quit(), 1);
                assert!(recover(&mut fx));
                assert_eq!(fx.cancels, 1);
            }
            assert!(idle());
        }
    }

    #[test]
    fn decision_finishing_before_native_start_still_replies() {
        for allow in [false, true] {
            let mut fx = Recorder::default();
            // Tauri's ExitRequested started a check, then Cmd-Q arrived and
            // its fp_begin_quit is still queued when the check finishes.
            assert!(begin(false));
            assert_eq!(fp_request_quit(), 0);
            assert!(!decide(allow, &mut fx));
            assert_eq!(fx.replies, [allow]);
            assert_eq!(fx.cancels, 0);
            // The queued start finds its request answered.
            assert!(!begin(true));
            assert_eq!(fp_quit_in_progress(), i32::from(allow));
            recover(&mut fx);
            assert!(idle());
        }
    }

    #[test]
    fn native_request_joins_running_check() {
        let mut fx = Recorder::default();
        assert!(begin(false));
        assert_eq!(fp_request_quit(), 0);
        assert!(!begin(true));
        assert!(!begin(false));
        assert!(!decide(false, &mut fx));
        assert_eq!(fx.replies, [false]);
        assert!(idle());
    }

    #[test]
    fn surviving_exit_is_undone_without_install() {
        let mut fx = Recorder::default();
        assert!(begin(false));
        assert!(decide(true, &mut fx));
        assert_eq!(fx, Recorder::default());
        assert!(approved() && fp_quit_in_progress() == 1);
        assert!(!begin(false));
        assert!(recover(&mut fx));
        assert_eq!(fx.cancels, 1);
        assert!(fx.replies.is_empty() && idle());
        assert!(!recover(&mut fx));
        assert_eq!(fx.cancels, 1);
    }

    #[test]
    fn refused_tauri_exit_cancels_install() {
        let mut fx = Recorder::default();
        assert!(begin(false));
        assert!(!decide(false, &mut fx));
        assert_eq!(fx.cancels, 1);
        assert!(fx.replies.is_empty() && idle());
    }

    #[test]
    fn recovery_answers_outstanding_request() {
        let mut fx = Recorder::default();
        QUITTING.set(true);
        APPROVED.set(true);
        NATIVE_REPLY.set(true);
        assert!(recover(&mut fx));
        assert_eq!(fx.replies, [false]);
        assert_eq!(fx.cancels, 0);
        assert!(idle());
    }
}
