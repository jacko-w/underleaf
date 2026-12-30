//! Process environment fixes shared by the CLI and the desktop app.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Once;

/// Programs launched from Finder, the Dock or another GUI app (e.g. an MCP client) get a
/// minimal `PATH` that lacks TeX. Recover the user's login-shell `PATH` and add the usual
/// TeX and Homebrew locations so the engines are found. Call it once, early, before any
/// threads are spawned.
pub fn fix_path() {
    static DONE: Once = Once::new();
    DONE.call_once(fix_path_once);
}

fn fix_path_once() {
    let mut paths: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    #[cfg(unix)]
    if let Some(shell_path) = login_shell_path() {
        paths.extend(std::env::split_paths(&shell_path));
    }

    #[cfg(unix)]
    {
        paths.extend(
            [
                "/Library/TeX/texbin",
                "/opt/homebrew/bin",
                "/usr/local/bin",
                "/usr/bin",
                "/bin",
            ]
            .into_iter()
            .map(PathBuf::from),
        );
        // TeX Live installed with install-tl on Linux: /usr/local/texlive/<year>/bin/<arch>
        if let Ok(years) = std::fs::read_dir("/usr/local/texlive") {
            let mut bins: Vec<PathBuf> = years
                .flatten()
                .filter_map(|y| std::fs::read_dir(y.path().join("bin")).ok())
                .flat_map(|arches| arches.flatten().map(|a| a.path()))
                .filter(|p| p.is_dir())
                .collect();
            bins.sort();
            bins.reverse(); // newest year first
            paths.extend(bins);
        }
        if let Some(home) = std::env::var_os("HOME") {
            paths.push(PathBuf::from(&home).join(".cargo/bin"));
            paths.push(PathBuf::from(&home).join("bin"));
        }
    }

    let mut seen = BTreeSet::new();
    paths.retain(|p| seen.insert(p.clone()));
    if let Ok(joined) = std::env::join_paths(paths) {
        std::env::set_var("PATH", joined);
    }
}

#[cfg(unix)]
fn login_shell_path() -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let shell = std::env::var("SHELL").ok()?;
    let mut child = Command::new(shell)
        .args(["-lc", "printf '%s' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Bound startup wait so a slow or hung shell profile falls back cleanly to standard paths.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let mut out = String::new();
                child.stdout.take()?.read_to_string(&mut out).ok()?;
                return out.lines().last().map(str::to_owned);
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(15));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}
