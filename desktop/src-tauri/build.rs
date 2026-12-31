fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/glass.m");
        println!("cargo:rerun-if-changed=src/browser.m");
        println!("cargo:rustc-link-lib=framework=CoreServices");
        let mut build = cc::Build::new();
        build
            .file("src/glass.m")
            .file("src/browser.m")
            .flag("-fobjc-arc");
        build.compile("underleaf_glass");

        // Rust links with -nodefaultlibs. Clang's @available check needs its runtime.
        let runtime = build
            .get_compiler()
            .to_command()
            .arg("-print-file-name=libclang_rt.osx.a")
            .output()
            .expect("locate the macOS Clang runtime");
        let path = String::from_utf8(runtime.stdout).unwrap();
        println!("cargo:rustc-link-arg={}", path.trim());
    }
    tauri_build::build()
}
