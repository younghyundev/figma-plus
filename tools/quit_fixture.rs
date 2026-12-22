//! Links the real quit state machine into tools/test_update_quit.m.
//! rustc --edition 2021 --crate-type staticlib -O tools/quit_fixture.rs -o libquit_fixture.a
#![allow(dead_code)]
#[path = "../src/quit_state.rs"]
mod quit_state;

use std::sync::atomic::{AtomicI32, Ordering};

static STARTS: AtomicI32 = AtomicI32::new(0);

/// Mirrors unsaved.rs: the queued native start begins or joins a decision.
/// The AppKit test finishes the decision itself, as start_quit would.
#[no_mangle]
pub extern "C" fn fp_begin_quit() {
    if quit_state::begin(true) {
        STARTS.fetch_add(1, Ordering::SeqCst);
    }
}

#[no_mangle]
pub extern "C" fn fixture_starts() -> i32 {
    STARTS.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn fixture_begin(native: i32) -> i32 {
    quit_state::begin(native != 0).into()
}

/// Returns 1 when the caller would call app.exit(0).
#[no_mangle]
pub extern "C" fn fixture_decide(allow: i32) -> i32 {
    quit_state::decide(allow != 0, &mut quit_state::Native).into()
}

#[no_mangle]
pub extern "C" fn fixture_recover() -> i32 {
    quit_state::recover(&mut quit_state::Native).into()
}
