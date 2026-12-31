use super::*;

use std::os::unix::fs::symlink;

/// A project, an analysis folder beside it and app data, all synthetic.
struct Sandbox {
    root: PathBuf,
    guard: Guard,
    project: PathBuf,
    folder: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn write(path: &Path, content: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn sandbox(name: &str) -> Sandbox {
    let root = std::env::temp_dir().join(format!("underleaf-scope-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let project = root.join("work/paper");
    write(&project.join("main.tex"), b"HIDDEN manuscript");
    let folder = root.join("work/analysis");
    write(&folder.join("src/bias.py"), b"one\ntwo\nthree\n");
    let data = root.join("data/app");
    std::fs::create_dir_all(&data).unwrap();
    Sandbox {
        guard: Guard::new(&project, &data),
        root,
        project,
        folder,
    }
}

impl Sandbox {
    fn read(&self, path: &str) -> Result<Excerpt, Refused> {
        read(&self.guard, &self.folder, path, 1, 400)
    }
}

#[test]
fn reads_allowed_files_and_nothing_reached_another_way() {
    let s = sandbox("read");
    let found = read(&s.guard, &s.folder, "src/bias.py", 2, 9).unwrap();
    assert_eq!((found.from, found.to, found.total), (2, 3, 3));
    assert_eq!(found.lines, ["two", "three"]);

    for name in [
        ".env",
        ".env.local",
        ".hidden/notes.txt",
        "credentials.json",
        "my_secret.txt",
        "API-TOKEN.yaml",
        "chapter.tex",
        "refs.bib",
        "paper.pdf",
        "manuscript.md",
        "build/out.txt",
        "plain",
    ] {
        write(&s.folder.join(name), b"text");
        assert_eq!(s.read(name), Err(Refused::Unavailable), "{name}");
    }
    // Links, to a file or a folder, inside or out.
    symlink(s.project.join("main.tex"), s.folder.join("link.txt")).unwrap();
    symlink(s.folder.join("src/bias.py"), s.folder.join("inside.py")).unwrap();
    symlink(&s.project, s.folder.join("linked")).unwrap();
    write(&s.project.join("notes.txt"), b"HIDDEN note");
    // A second name for a manuscript file.
    std::fs::hard_link(s.project.join("main.tex"), s.folder.join("hard.txt")).unwrap();
    write(&s.folder.join("binary.txt"), b"a\0b");
    write(&s.folder.join("latin.txt"), &[0xff, 0xfe]);
    write(
        &s.folder.join("big.txt"),
        &vec![b'a'; MAX_FILE as usize + 1],
    );
    for name in [
        "link.txt",
        "inside.py",
        "linked/notes.txt",
        "hard.txt",
        "binary.txt",
        "latin.txt",
        "big.txt",
        "../paper/main.tex",
        "src/../../paper/notes.txt",
        "src/./bias.py",
        "src//bias.py",
        "SRC/bias.py",
        "src/BIAS.py",
        "src",
        "",
        "missing.py",
    ] {
        assert_eq!(s.read(name), Err(Refused::Unavailable), "{name}");
    }
    let absolute = s.folder.join("src/bias.py");
    assert_eq!(
        s.read(absolute.to_str().unwrap()),
        Err(Refused::Unavailable)
    );
    let listed: Vec<String> = list(&s.guard, &s.folder)
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(listed, ["binary.txt", "latin.txt", "src/bias.py"]);

    write(&s.folder.join("long.txt"), "x\n".repeat(900).as_bytes());
    let long = read(&s.guard, &s.folder, "long.txt", 100, 900).unwrap();
    assert_eq!((long.to, long.lines.len()), (499, MAX_LINES));
    assert_eq!(
        read(&s.guard, &s.folder, "long.txt", 0, 9),
        Err(Refused::Unavailable)
    );
}

#[test]
fn refuses_a_file_that_holds_a_key_wherever_the_excerpt_starts() {
    let s = sandbox("keys");
    for (name, text) in [
        ("a.py", "key = 'sk-test-0000000000000000'"),
        ("b.txt", "AKIAABCDEFGHIJKLMNOP"),
        ("c.sh", "export T=ghp_0123456789abcdefghij"),
        (
            "d.txt",
            "-----BEGIN RSA PRIVATE KEY-----\nfake\nfake\n-----END",
        ),
    ] {
        write(&s.folder.join(name), format!("{text}\nlast\n").as_bytes());
        let found = read(&s.guard, &s.folder, name, 2, 2);
        assert_eq!(found, Err(Refused::Secret), "{name}");
    }
    write(
        &s.folder.join("fine.py"),
        b"risk-assessment-of-the-model = 1",
    );
    assert!(s.read("fine.py").is_ok());
}

#[test]
fn notebooks_give_their_cells_without_outputs() {
    let s = sandbox("notebook");
    write(
        &s.folder.join("n.ipynb"),
        br#"{"cells":[{"cell_type":"code","source":["a = 1\n","b = 2"],"outputs":[{"text":"OUTPUT"}]},{"cell_type":"markdown","source":"Note"}]}"#,
    );
    let text = s.read("n.ipynb").unwrap().lines.join("\n");
    assert_eq!(
        text,
        "# In cell 1 (code)\na = 1\nb = 2\n# In cell 2 (markdown)\nNote"
    );
}

#[test]
fn folders_must_stay_clear_of_the_project_home_and_app_data() {
    let s = sandbox("folders");
    std::fs::create_dir_all(s.project.join("code")).unwrap();
    std::fs::create_dir_all(s.root.join("work/.hidden")).unwrap();
    symlink(&s.project, s.root.join("work/alias")).unwrap();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    for refused in [
        s.project.clone(),
        s.project.join("code"),
        s.root.join("work"),
        s.root.clone(),
        s.root.join("work/alias"),
        s.root.join("data/app"),
        s.root.join("data"),
        s.root.join("work/.hidden"),
        home.parent().unwrap().to_path_buf(),
        home,
        "/".into(),
        s.root.join("missing"),
    ] {
        assert!(s.guard.check(&refused).is_err(), "{}", refused.display());
    }
    assert_eq!(s.guard.check(&s.folder).unwrap(), s.folder);
    // Another spelling of the project, where letter case is ignored.
    let upper = s.root.join("work/PAPER");
    if upper.exists() {
        assert!(s.guard.check(&upper).is_err());
    }

    // A folder that later becomes a link is no longer what was approved.
    let moved = s.root.join("work/moved");
    std::fs::rename(&s.folder, &moved).unwrap();
    symlink(&moved, &s.folder).unwrap();
    assert!(!s.guard.usable(&s.folder));
    assert_eq!(s.read("src/bias.py"), Err(Refused::Unavailable));
    assert!(list(&s.guard, &s.folder).is_empty());
}

#[test]
fn stores_three_folders_with_lasting_ids() {
    let s = sandbox("stored");
    let history = s.root.join("history");
    std::fs::create_dir_all(&history).unwrap();
    for name in ["a", "b", "c", "d"] {
        std::fs::create_dir_all(s.root.join("work").join(name)).unwrap();
    }
    let add = |name: &str| approve(&history, &s.guard, &s.root.join("work").join(name));
    for name in ["a", "b", "b", "c"] {
        add(name).unwrap();
    }
    assert!(add("d").is_err());
    assert!(add("paper").is_err());
    remove(&history, "f1").unwrap();
    let ids = || -> Vec<String> { approved(&history).into_iter().map(|f| f.id).collect() };
    assert_eq!(ids(), ["f2", "f3"]);
    add("d").unwrap();
    assert_eq!(ids(), ["f2", "f3", "f1"]);
    std::fs::write(history.join(FOLDERS_FILE), b"damaged").unwrap();
    assert!(approved(&history).is_empty());
}

#[test]
fn reads_the_commit_without_running_git() {
    let s = sandbox("revision");
    let unavailable = "commit unavailable, uncommitted changes not checked";
    assert_eq!(revision(&s.folder), unavailable);
    let commit = "0123456789abcdef0123456789abcdef01234567";
    write(&s.folder.join(".git/HEAD"), b"ref: refs/heads/main\n");
    write(
        &s.folder.join(".git/packed-refs"),
        format!("# pack\n{commit} refs/heads/main\n").as_bytes(),
    );
    let expected = "commit 0123456789ab, uncommitted changes not checked";
    assert_eq!(revision(&s.folder), expected);
    write(
        &s.folder.join(".git/refs/heads/main"),
        format!("{}\n", "f".repeat(40)).as_bytes(),
    );
    assert!(revision(&s.folder).starts_with("commit ffffffffffff,"));
    write(
        &s.folder.join(".git/HEAD"),
        b"ref: refs/../../paper/main.tex\n",
    );
    assert_eq!(revision(&s.folder), unavailable);
}
