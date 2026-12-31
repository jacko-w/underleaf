//! The browser olcli should open for sign-in. It only works with Chromium browsers.
use std::path::{Path, PathBuf};

/// The default browser if olcli can use it, then Helium when olcli would find nothing.
pub(crate) fn for_sign_in() -> Option<PathBuf> {
    default_browser()
        .filter(|app| is_chromium(app))
        .or_else(helium)
}

fn default_browser() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn underleaf_default_browser(path: *mut std::ffi::c_char, size: usize) -> bool;
    }
    let mut path = [0u8; libc::PATH_MAX as usize];
    // SAFETY: the buffer outlives the call, which writes at most `size` bytes with a final NUL.
    if !unsafe { underleaf_default_browser(path.as_mut_ptr().cast(), path.len()) } {
        return None;
    }
    let path = std::ffi::CStr::from_bytes_until_nul(&path).ok()?;
    Some(std::ffi::OsStr::from_bytes(path.to_bytes()).into())
}

/// Chromium browsers ship their engine as "<Name> Framework.framework".
fn is_chromium(app: &Path) -> bool {
    std::fs::read_dir(app.join("Contents/Frameworks")).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with(" Framework.framework")
        })
    })
}

/// olcli finds these by itself, but not Helium.
fn helium() -> Option<PathBuf> {
    let installed = |app: &str| PathBuf::from(format!("/Applications/{app}.app")).is_dir();
    let known = [
        "Google Chrome",
        "Chromium",
        "Microsoft Edge",
        "Brave Browser",
    ];
    (installed("Helium") && !known.into_iter().any(installed))
        .then(|| "/Applications/Helium.app".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_chromium_browsers_are_used() {
        let root = std::env::temp_dir().join(format!("underleaf-browser-{}", std::process::id()));
        let app = |name: &str, framework: &str| {
            let app = root.join(name);
            std::fs::create_dir_all(app.join("Contents/Frameworks").join(framework)).unwrap();
            app
        };
        assert!(is_chromium(&app("A.app", "Chromium Framework.framework")));
        assert!(!is_chromium(&app("B.app", "ChannelPrefs.framework")));
        assert!(!is_chromium(&root.join("Missing.app")));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_default_browser_is_an_app() {
        // A bare CI machine may have none.
        if let Some(app) = default_browser() {
            assert!(app.is_dir(), "{app:?}");
        }
    }
}
