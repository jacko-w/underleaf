//! A synthetic project and a mock olcli. Test builds never search for an installed olcli.

use crate::backups::History;
use crate::{AppState, OpenProject};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Once, RwLock};
use texcraft_core::project::Project;

// Overleaf's copy of a project is its sibling `remote` folder. Calls are logged beside the
// project, or beside the mock for commands that run outside one. Markers: `offline` fails
// everything, `fail-write` names a file whose write fails, `hang` stalls writes.
const OLCLI: &str = r#"#!/bin/sh
if [ -f .olcli.json ]; then base=..; else base=$(dirname "$0"); fi
echo "$*" >> "$base/olcli.log"
[ -e "$base/offline" ] && exit 1
case "$1" in
  diff)
    n=0
    for path in $( { find . -type f ! -path '*/.*'; cd ../remote && find . -type f; } | sed 's|^\./||' | sort -u ); do
      if [ ! -f "../remote/$path" ]; then kind=A
      elif [ ! -f "$path" ]; then kind=D
      elif ! cmp -s "$path" "../remote/$path"; then kind=M
      else continue; fi
      echo "$kind  $path"
      n=$((n+1))
    done
    if [ $n -eq 0 ]; then printf 'No differences — local files match "Sample"\n  remote fetched now\n'
    else printf '\n%s file(s) differ from "Sample": test\n' $n; fi ;;
  download) cat "../remote/$5" ;;
  edit)
    shift
    dry=0
    while [ "$1" != "--" ]; do
      case "$1" in
        --dry-run) dry=1 ;;
        --from) from=$2; shift ;;
        --base|--expected-version) shift ;;
      esac
      shift
    done
    path=$2
    if [ -f "../remote/$path" ]; then version=7; create=false; else version=null; create=true; fi
    if [ $dry -eq 1 ]; then
      if $create || ! cmp -s "$from" "../remote/$path"; then changed=true; else changed=false; fi
      printf '{"projectId":"%s","path":"%s","version":%s,"changed":%s,"willCreate":%s}\n' "$3" "$path" $version $changed $create
    else
      while [ -e "$base/hang" ]; do sleep 0.02; done
      [ "$(cat "$base/fail-write" 2>/dev/null)" = "$path" ] && exit 1
      cp "$from" "../remote/$path"
    fi ;;
  *) exit 1 ;;
esac
"#;

/// Installs the mock once and returns its folder.
pub(crate) fn mock() -> PathBuf {
    static INSTALL: Once = Once::new();
    let dir = std::env::temp_dir().join(format!("underleaf-olcli-{}", std::process::id()));
    INSTALL.call_once(|| {
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let script = dir.join("olcli");
        fs::write(&script, OLCLI).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::env::set_var("UNDERLEAF_OLCLI_BIN", &dir);
    });
    dir
}

pub(crate) struct Paper {
    temp: PathBuf,
    pub(crate) root: PathBuf,
    pub(crate) remote: PathBuf,
    /// App data: pause records and history live here.
    pub(crate) data: PathBuf,
}

impl Paper {
    /// A linked project with one unsent edit to `main.tex`.
    pub(crate) fn new(tag: &str, id: &str) -> Self {
        mock();
        let temp = std::env::temp_dir().join(format!(
            "underleaf-pause-{tag}-{}-{}",
            std::process::id(),
            crate::backups::now()
        ));
        fs::create_dir_all(temp.join("data")).unwrap();
        fs::create_dir(temp.join("remote")).unwrap();
        let temp = temp.canonicalize().unwrap();
        let paper = Self {
            root: temp.join("paper"),
            remote: temp.join("remote"),
            data: temp.join("data"),
            temp,
        };
        fs::create_dir(&paper.root).unwrap();
        paper.link(id);
        paper.file("main.tex", Some("base\n"), Some("base\n"), Some("edit\n"));
        paper
    }

    /// Writes one file's common version, Overleaf copy and local copy.
    pub(crate) fn file(
        &self,
        name: &str,
        base: Option<&str>,
        remote: Option<&str>,
        local: Option<&str>,
    ) {
        let base_dir = self.root.join(".olcli-base");
        fs::create_dir_all(&base_dir).unwrap();
        for (path, content) in [
            (base_dir.join(name), base),
            (self.remote.join(name), remote),
            (self.root.join(name), local),
        ] {
            if let Some(content) = content {
                fs::write(path, content).unwrap();
            }
        }
    }

    pub(crate) fn link(&self, id: &str) {
        link(&self.root, id);
    }

    /// Another linked folder beside the project.
    pub(crate) fn folder(&self, name: &str, id: &str) -> PathBuf {
        let root = self.temp.join(name);
        fs::create_dir(&root).unwrap();
        link(&root, id);
        root
    }

    pub(crate) fn history(&self) -> History {
        History::at(&self.data.join("underleaf"), &self.root).unwrap()
    }

    /// What a sync command takes from the open project.
    pub(crate) fn opened(&self) -> (Project, History) {
        (Project::open(&self.root).unwrap(), self.history())
    }

    pub(crate) fn state(&self) -> AppState {
        AppState {
            open: RwLock::new(Some(OpenProject {
                project: Project::open(&self.root).unwrap(),
                _watcher: None,
            })),
            ..Default::default()
        }
    }

    pub(crate) fn mark(&self, name: &str, content: &str) {
        fs::write(self.temp.join(name), content).unwrap();
    }

    pub(crate) fn unmark(&self, name: &str) {
        fs::remove_file(self.temp.join(name)).unwrap();
    }

    /// Every olcli call made from this project.
    pub(crate) fn log(&self) -> Vec<String> {
        fs::read_to_string(self.temp.join("olcli.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Calls that would change Overleaf.
    pub(crate) fn writes(&self) -> usize {
        self.log()
            .iter()
            .filter(|line| line.starts_with("edit ") && !line.contains("--dry-run"))
            .count()
    }

    pub(crate) fn overleaf(&self, name: &str) -> String {
        fs::read_to_string(self.remote.join(name)).unwrap()
    }

    pub(crate) fn remove(self) {
        fs::remove_dir_all(self.temp).unwrap();
    }
}

fn link(root: &Path, id: &str) {
    let metadata = serde_json::json!({
        "projectId": id,
        "projectName": "Sample",
        "lastPull": "2026-01-01",
        "remoteManifest": ["main.tex", "other.tex", "plot.png"],
    });
    fs::write(root.join(".olcli.json"), metadata.to_string()).unwrap();
}
