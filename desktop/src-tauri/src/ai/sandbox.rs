//! Seatbelt around everything that may receive text, except Claude Code, which replaces its own
//! sign-in when it renews it. A tool that cannot be contained is not run at all.

use std::ffi::OsString;
use std::path::Path;

use tokio::process::Command;

use super::process::{self, Error};
use super::providers::Setup;

const PROFILE: &str = include_str!("contained.sb");
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Whether a tool can be contained here.
pub(super) fn require(_setup: &Setup) -> Result<(), Error> {
    #[cfg(test)]
    if _setup.uncontained {
        return Ok(());
    }
    (cfg!(target_os = "macos") && Path::new(SANDBOX_EXEC).is_file())
        .then_some(())
        .ok_or(Error::NeedsMac)
}

/// `binary` inside the profile, with nothing to read or write but `scratch` and what `params`
/// name. There is no plain fallback.
pub(super) fn command(
    setup: &Setup,
    binary: &Path,
    scratch: &Path,
    params: &[(&str, &Path)],
) -> Result<Command, Error> {
    require(setup)?;
    // The fake tools of the tests are shell scripts, which the profile could not run.
    #[cfg(test)]
    if setup.uncontained {
        return Ok(process::command(setup, binary));
    }
    let profile = scratch.join("contained.sb");
    std::fs::write(&profile, PROFILE).map_err(|_| Error::Failed)?;
    let mut command = process::command(setup, Path::new(SANDBOX_EXEC));
    command.env("PATH", process::search_path(binary));
    for (name, path) in [("BIN", binary), ("SCRATCH", scratch)].iter().chain(params) {
        let mut value = OsString::from(format!("{name}="));
        value.push(path);
        command.arg("-D").arg(value);
    }
    command.arg("-f").arg(profile).arg(binary);
    Ok(command)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::ai::process::Scratch;

    /// Runs a system program in the real profile and returns whether it succeeded.
    async fn run(binary: &str, scratch: &Path, params: &[(&str, &Path)], args: &[&Path]) -> bool {
        let mut command = command(&Setup::from_env(), binary.as_ref(), scratch, params).unwrap();
        command.args(args).stdout(std::process::Stdio::null());
        command.status().await.unwrap().success()
    }

    #[tokio::test]
    async fn the_profile_keeps_a_program_inside_its_scratch_folder() {
        let scratch = Scratch::new().unwrap();
        let outside = Scratch::new().unwrap();
        let inside = scratch.path().join("inside");
        let planted = outside.path().join("planted");
        std::fs::write(&inside, "kept").unwrap();
        std::fs::write(&planted, "secret").unwrap();
        let scratch = scratch.path();
        let new = outside.path().join("new");

        assert!(run("/bin/cat", scratch, &[], &[&inside]).await);
        assert!(!run("/bin/cat", scratch, &[], &[&planted]).await);
        assert!(!run("/usr/bin/touch", scratch, &[], &[&new]).await);
        assert!(!new.exists());
        assert!(run("/usr/bin/touch", scratch, &[], &[&scratch.join("new")]).await);
        // `env` runs, but may not start anything else.
        assert!(run("/usr/bin/env", scratch, &[], &[]).await);
        assert!(!run("/usr/bin/env", scratch, &[], &["/bin/echo".as_ref()]).await);

        // Codex's addition is one file, and Antigravity's none of the author's.
        let auth: &[(&str, &Path)] = &[("AUTH", &planted)];
        assert!(run("/bin/cat", scratch, auth, &[&planted]).await);
        assert!(!run("/usr/bin/touch", scratch, auth, &[&planted]).await);
        let keys = scratch.join("keys");
        let keychain: &[(&str, &Path)] = &[("KEYCHAINS", &keys), ("SECPREF", &keys)];
        assert!(!run("/bin/cat", scratch, keychain, &[&planted]).await);
    }
}
