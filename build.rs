fn main() {
    println!("cargo:rustc-link-lib=framework=Security");
    println!("cargo:rerun-if-changed=src/node_link.m");
    println!("cargo:rerun-if-changed=src/handler.m");
    println!("cargo:rerun-if-changed=src/native.m");
    println!("cargo:rerun-if-changed=src/desktop.m");
    println!("cargo:rerun-if-changed=src/strip.h");
    println!("cargo:rerun-if-changed=src/strip.m");
    println!("cargo:rerun-if-changed=src/refresh.m");
    println!("cargo:rerun-if-changed=src/groups.m");

    println!("cargo:rerun-if-changed=src/alerts.h");
    println!("cargo:rerun-if-changed=src/controls.m");
    println!("cargo:rerun-if-changed=src/update.m");
    cc::Build::new()
        .file("src/node_link.m")
        .file("src/controls.m")
        .file("src/update.m")
        .file("src/groups.m")
        .file("src/refresh.m")
        .file("src/native.m")
        .file("src/handler.m")
        .file("src/desktop.m")
        .file("src/strip.m")
        .flag("-fobjc-arc")
        .compile("tab_ui");
    tauri_build::build()
}
