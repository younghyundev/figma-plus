fn main() {
    println!("cargo:rerun-if-changed=src/native.m");
    println!("cargo:rerun-if-changed=src/desktop.m");
    cc::Build::new()
        .file("src/native.m")
        .file("src/desktop.m")
        .flag("-fobjc-arc")
        .compile("tab_ui");
    tauri_build::build()
}
