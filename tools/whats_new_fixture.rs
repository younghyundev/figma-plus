//! Links the real What's New decision into tools/test_whats_new.m.
//! rustc --edition 2021 --crate-type staticlib -O tools/whats_new_fixture.rs -o libwhats_new_fixture.a
#![allow(dead_code)]
#[path = "../src/release_version.rs"]
mod release_version;
#[path = "../src/whats_new.rs"]
mod whats_new;
