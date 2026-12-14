fn main() {
    println!("cargo:rerun-if-changed=src/native.m");
    println!("cargo:rerun-if-changed=src/desktop.m");
    println!("cargo:rerun-if-changed=src/strip.h");
    println!("cargo:rerun-if-changed=src/strip.m");
    cc::Build::new()
        .file("src/native.m")
        .file("src/desktop.m")
        .file("src/strip.m")
        .flag("-fobjc-arc")
        .compile("tab_ui");
    tauri_build::build()
}
