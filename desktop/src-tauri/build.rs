fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/glass.m");
        cc::Build::new()
            .file("src/glass.m")
            .flag("-fobjc-arc")
            .compile("underleaf_glass");
    }
    tauri_build::build()
}
