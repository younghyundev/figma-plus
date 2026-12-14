fn main() {
    println!("cargo:rerun-if-changed=src/native.m");
    cc::Build::new()
        .file("src/native.m")
        .flag("-fobjc-arc")
        .compile("tab_ui");
    tauri_build::build()
}
