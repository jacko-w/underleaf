use super::*;

use std::io::Write;
use std::process::Stdio;
use std::time::Duration;

/// A stand-in for `ncks`: records how it was run and prints what the test wrote.
const FAKE_NCKS: &str = r#"#!/bin/sh
R='@RECORD@'
/usr/bin/env >"$R/ncks-env"
PATH=/usr/bin:/bin
for argument; do printf '%s ' "$argument" >>"$R/ncks-args"; done
printf '\n' >>"$R/ncks-args"
ls -A | wc -l >"$R/ncks-cwd"
[ -f "$R/sleep" ] && sleep 30
if [ -f "$R/flood" ]; then head -c 5000000 /dev/zero | tr '\0' ' '; exit 0; fi
if [ "$1" = "-m" ]; then cat "$R/header"; else cat "$R/data-$4"; fi
"#;

const HEADER: &str = r#"{
  "dimensions": { "time": 4, "lat": 2 },
  "variables": {
    "time": { "shape": ["time"], "type": "double", "attributes": { "units": "days since 2000-01-01" } },
    "t": { "shape": ["time", "lat"], "type": "short", "attributes": {
      "units": "K", "_FillValue": -999, "missing_value": -998, "scale_factor": 0.5, "add_offset": 270 } },
    "label": { "shape": ["lat"], "type": "char" }
  },
  "groups": { "g": { "variables": { "inner": { "type": "int" } } } }
}"#;

/// A synthetic project with its own history and an approved results folder.
pub(in crate::ai) struct Paper {
    pub(in crate::ai) root: PathBuf,
    pub(in crate::ai) sources: Sources,
    pub(in crate::ai) folder: PathBuf,
}

impl Drop for Paper {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Paper {
    pub(in crate::ai) fn new(main: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("underleaf-results-{}-{next}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["project/figures", "history", "data", "code/out"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("project/main.tex"), main).unwrap();
        let project = Project::open(root.join("project")).unwrap();
        let history = root.join("history");
        let guard = Guard::new(project.root(), &root.join("data"));
        let folder = root.join("code");
        scope::approve(&history, &guard, &folder).unwrap();

        let script = FAKE_NCKS.replace("@RECORD@", root.to_str().unwrap());
        let ncks = root.join("ncks");
        // Written by another process: a file this one holds open for writing may not be run.
        let mut writer = std::process::Command::new("/bin/sh")
            .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
            .arg(&ncks)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = writer.stdin.take().unwrap();
        stdin.write_all(script.as_bytes()).unwrap();
        drop(stdin);
        assert!(writer.wait().unwrap().success());
        std::fs::write(root.join("header"), HEADER).unwrap();

        Self {
            sources: Sources {
                project,
                history,
                guard,
                ncks: Ncks {
                    candidates: vec![ncks],
                    timeout: Duration::from_secs(20),
                },
            },
            folder,
            root,
        }
    }

    /// Writes a project file.
    pub(in crate::ai) fn write(&self, path: &str, text: &str) {
        std::fs::write(self.root.join("project").join(path), text).unwrap();
    }

    pub(in crate::ai) fn record(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join(name)).unwrap_or_default()
    }

    /// Makes the fake `ncks` print `data` for a variable.
    fn data(&self, variable: &str, data: &str) {
        let printed =
            format!(r#"{{"variables":{{"{variable}":{{"type":"short","data":{data}}}}}}}"#);
        std::fs::write(self.root.join(format!("data-{variable}")), printed).unwrap();
    }
}

pub(in crate::ai) fn link(path: &str, select: Select) -> ResultLink {
    ResultLink {
        id: String::new(),
        name: "Sample result".into(),
        figure: None,
        image: None,
        folder: None,
        path: path.into(),
        select,
        units: "K".into(),
        scale: 1.0,
        run: "run 1".into(),
        source_hash: String::new(),
        image_hash: None,
    }
}

pub(in crate::ai) fn cell(column: &str, region: &str) -> Select {
    Select::Table {
        filters: vec![("region".into(), region.into())],
        column: column.into(),
        statistic: Statistic::Value,
    }
}

fn whole(column: &str, statistic: Statistic) -> Select {
    Select::Table {
        filters: Vec::new(),
        column: column.into(),
        statistic,
    }
}

fn netcdf(statistic: Statistic, times: (u64, u64)) -> Select {
    Select::NetCdf {
        variable: "t".into(),
        ranges: vec![("time".into(), times.0, times.1), ("lat".into(), 0, 1)],
        statistic,
    }
}

async fn value(paper: &Paper, link: &ResultLink) -> Result<f64, String> {
    paper.sources.read(link).await.map(|r| r.value)
}

#[tokio::test]
async fn reads_quoted_tables_and_refuses_unclear_ones() {
    let paper = Paper::new("x");
    paper.write(
        "r.csv",
        "\u{feff}region,\"note, \"\"quoted\"\"\",v\r\n\"north\",\"two\nlines\",1.5\r\nsouth,b, 2.5 \r\n\r\n",
    );
    let north = link("r.csv", cell("v", "north"));
    assert_eq!(value(&paper, &north).await, Ok(1.5));
    let mean = link("r.csv", whole("v", Statistic::Mean));
    let reading = paper.sources.read(&mean).await.unwrap();
    assert_eq!((reading.value, reading.rows), (2.0, 2));
    assert_eq!(calculation(&mean, &reading), "mean of 2 rows");
    for (statistic, expected) in [(Statistic::Min, 1.5), (Statistic::Max, 2.5)] {
        let found = value(&paper, &link("r.csv", whole("v", statistic))).await;
        assert_eq!(found, Ok(expected));
    }
    let mut scaled = mean.clone();
    scaled.scale = 100.0;
    let reading = paper.sources.read(&scaled).await.unwrap();
    assert_eq!(reading.value, 200.0);
    assert_eq!(calculation(&scaled, &reading), "mean of 2 rows × 100");

    paper.write("t.tsv", "region\tv\nnorth\t4\n");
    assert_eq!(
        value(&paper, &link("t.tsv", cell("v", "north"))).await,
        Ok(4.0)
    );
    paper.write("j.json", r#"{"a":{"b":[0,-7.5]},"c":"8"}"#);
    let pointer = |p: &str| link("j.json", Select::Json { pointer: p.into() });
    assert_eq!(value(&paper, &pointer("/a/b/1")).await, Ok(-7.5));
    assert!(value(&paper, &pointer("/c")).await.is_err());

    for (text, column, region, says) in [
        ("region,v,v\nnorth,1,2\n", "v", "north", "same name"),
        ("region,v\nnorth\n", "v", "north", "Row 2"),
        ("region,v\n\nnorth,1\n", "v", "north", "Row 2"),
        ("region,v\nsouth,1\n", "v", "north", "0 were selected"),
        (
            "region,v\nnorth,1\nnorth,2\n",
            "v",
            "north",
            "2 were selected",
        ),
        (
            "region,v\nnorth,n/a\n",
            "v",
            "north",
            "blank or not a number",
        ),
        ("region,v\nnorth,\n", "v", "north", "blank or not a number"),
        (
            "region,v\nnorth,NaN\n",
            "v",
            "north",
            "blank or not a number",
        ),
        ("region,v\nnorth,\"1\n", "v", "north", "quote"),
        ("region,v\nnorth,\"1\"2\n", "v", "north", "quote"),
        ("region,v\nnorth,1\n", "w", "north", "no column called w"),
    ] {
        paper.write("bad.csv", text);
        let error = value(&paper, &link("bad.csv", cell(column, region)))
            .await
            .unwrap_err();
        assert!(error.contains(says), "{text:?}: {error}");
    }
}

#[tokio::test]
async fn reads_only_the_named_file_and_only_where_allowed() {
    let paper = Paper::new("x");
    let table = "region,v\nnorth,1\n";
    for name in ["r.csv", "secret.csv", ".hidden.csv", "r.xlsx"] {
        paper.write(name, table);
    }
    std::fs::write(paper.folder.join("out/r.csv"), table).unwrap();
    std::fs::write(paper.root.join("outside.csv"), table).unwrap();
    std::os::unix::fs::symlink(
        paper.root.join("outside.csv"),
        paper.root.join("project/away.csv"),
    )
    .unwrap();
    std::os::unix::fs::symlink("secret.csv", paper.root.join("project/alias.csv")).unwrap();
    let cell = cell("v", "north");

    for path in [
        "secret.csv",
        ".hidden.csv",
        "r.xlsx",
        "main.tex",
        "away.csv",
        "alias.csv",
        "../outside.csv",
        "missing.csv",
    ] {
        assert!(
            value(&paper, &link(path, cell.clone())).await.is_err(),
            "{path}"
        );
    }
    let mut approved = link("out/r.csv", cell.clone());
    approved.folder = Some(paper.folder.to_str().unwrap().into());
    assert_eq!(value(&paper, &approved).await, Ok(1.0));
    let mut unapproved = approved.clone();
    unapproved.folder = Some(paper.root.join("data").to_str().unwrap().into());
    assert_eq!(value(&paper, &unapproved).await, Err(NOT_AVAILABLE.into()));

    assert_eq!(files(&paper.sources, None).unwrap(), ["r.csv"]);
    let folder = approved.folder.as_deref();
    assert_eq!(files(&paper.sources, folder).unwrap(), ["out/r.csv"]);

    paper.write("key.csv", "region,v\nnorth,1\nsk-abcdefghijklmnopqrst,2\n");
    let error = value(&paper, &link("key.csv", cell.clone())).await;
    assert!(error.unwrap_err().contains("secret"));
    let big = format!("region,v\nnorth,1\n{}", "south,2\n".repeat(3_000_000));
    paper.write("big.csv", &big);
    assert_eq!(
        value(&paper, &link("big.csv", cell)).await,
        Err(NOT_AVAILABLE.into())
    );
}

#[tokio::test]
async fn saves_links_and_tells_when_a_figure_is_behind() {
    let paper = Paper::new("x");
    paper.write("r.csv", "region,v\nnorth,1\n");
    paper.write("figures/a.png", "one");
    let mut new = link("r.csv", cell("v", "north"));
    new.figure = Some("fig:a".into());
    new.image = Some("figures/a.png".into());
    assert_eq!(save(&paper.sources, new.clone()).await.unwrap().value, 1.0);
    save(&paper.sources, new).await.unwrap();
    let saved = load(&paper.sources.history).unwrap();
    assert_eq!(
        saved.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
        ["r1", "r2"]
    );

    let stale = || async { views(&paper.sources).await.unwrap()[0].stale };
    assert!(!stale().await);
    paper.write("figures/a.png", "two");
    assert!(!stale().await, "only the figure changed");
    paper.write("figures/a.png", "one");
    paper.write("r.csv", "region,v\nnorth,2\n");
    assert!(stale().await);
    paper.write("figures/a.png", "redrawn");
    assert!(!stale().await);
    paper.write("figures/a.png", "one");
    figure_current(&paper.sources, "r1").await.unwrap();
    assert!(!stale().await);

    let mut bad = link("r.csv", cell("v", "north"));
    bad.scale = 0.0;
    assert!(save(&paper.sources, bad).await.is_err());
    // A damaged file is never written over.
    std::fs::write(paper.sources.history.join(LINKS_FILE), "{").unwrap();
    assert!(views(&paper.sources).await.is_err());
    assert!(save(&paper.sources, link("r.csv", cell("v", "north")))
        .await
        .is_err());
    assert_eq!(
        std::fs::read_to_string(paper.sources.history.join(LINKS_FILE)).unwrap(),
        "{"
    );
}

#[tokio::test]
async fn netcdf_is_read_with_exact_arguments_and_unpacked() {
    let paper = Paper::new("x");
    paper.write("d.nc", "synthetic");
    paper.data("t", "[[1, 2], [-999, -998], [null, 3]]");
    let mean = link("d.nc", netcdf(Statistic::Mean, (1, 3)));
    let reading = paper.sources.read(&mean).await.unwrap();
    // 270.5, 271 and 271.5; three missing.
    assert_eq!(reading.value, 271.0);
    assert_eq!((reading.rows, reading.missing), (3, 3));
    assert_eq!(
        calculation(&mean, &reading),
        "unweighted mean of 3 values, 3 missing"
    );
    let file = paper.sources.project.root().join("d.nc");
    let file = file.to_str().unwrap();
    assert_eq!(
        paper.record("ncks-args"),
        format!("-m --json {file} \n--json -C -v t -d time,1,3 -d lat,0,1 {file} \n")
    );
    // Only what the shell itself sets.
    for line in paper.record("ncks-env").lines() {
        let name = line.split('=').next().unwrap();
        assert!(["PWD", "SHLVL", "_", "OLDPWD"].contains(&name), "{name}");
    }
    assert_eq!(paper.record("ncks-cwd").trim(), "0");

    paper.data("t", "[[1, -999], [-999, -998], [null, null]]");
    let single = link("d.nc", netcdf(Statistic::Value, (1, 3)));
    assert_eq!(value(&paper, &single).await, Ok(270.5));
    paper.data("t", "[[-999, -998]]");
    for statistic in [Statistic::Value, Statistic::Mean, Statistic::Max] {
        let error = value(&paper, &link("d.nc", netcdf(statistic, (0, 0)))).await;
        assert!(error.is_err(), "nothing but missing values");
    }
    paper.data("t", "[1]");
    let short = link("d.nc", netcdf(Statistic::Mean, (0, 0)));
    assert!(value(&paper, &short).await.is_err(), "too few values");
}

#[tokio::test]
async fn netcdf_refuses_bad_selections_and_slow_or_endless_output() {
    let paper = Paper::new("x");
    paper.write("d.nc", "synthetic");
    paper.data("t", "[[1, 2]]");
    let select = |variable: &str, ranges: &[(&str, u64, u64)]| {
        link(
            "d.nc",
            Select::NetCdf {
                variable: variable.into(),
                ranges: ranges.iter().map(|r| (r.0.into(), r.1, r.2)).collect(),
                statistic: Statistic::Mean,
            },
        )
    };
    for (bad, says) in [
        (
            select("t", &[("time", 0, 4), ("lat", 0, 1)]),
            "run from 0 to 3",
        ),
        (
            select("t", &[("time", 2, 1), ("lat", 0, 1)]),
            "run from 0 to 3",
        ),
        (select("t", &[("time", 0, 0)]), "every dimension"),
        (
            select("t", &[("time", 0, 0), ("lon", 0, 0)]),
            "every dimension",
        ),
        (
            select("t.*", &[("time", 0, 0), ("lat", 0, 0)]),
            "unusual name",
        ),
        (select("inner", &[]), "unusual name"),
        (select("label", &[("lat", 0, 0)]), "numeric"),
    ] {
        let error = value(&paper, &bad).await.unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    assert!(
        !paper.record("ncks-args").contains("-v"),
        "nothing was read"
    );

    let good = link("d.nc", netcdf(Statistic::Mean, (0, 0)));
    std::fs::write(paper.root.join("flood"), "").unwrap();
    assert!(value(&paper, &good)
        .await
        .unwrap_err()
        .contains("too large"));
    std::fs::remove_file(paper.root.join("flood")).unwrap();
    std::fs::write(paper.root.join("sleep"), "").unwrap();
    let mut slow = paper.sources.clone();
    slow.ncks.timeout = Duration::from_millis(300);
    assert_eq!(slow.read(&good).await.unwrap_err(), "ncks took too long.");
    slow.ncks.candidates = vec![paper.root.join("absent")];
    assert_eq!(
        slow.read(&good).await.unwrap_err(),
        "Install NCO (`brew install nco`) or export the selection to CSV."
    );
}

#[tokio::test]
async fn the_form_sees_variables_and_what_each_range_covers() {
    let paper = Paper::new("x");
    paper.write("d.nc", "synthetic");
    paper.data("t", "[[1, 2]]");
    paper.data("time", "[31]");
    let Columns::NetCdf { variables } = columns(&paper.sources, None, "d.nc").await.unwrap() else {
        panic!("not NetCDF");
    };
    let variables = serde_json::to_value(variables).unwrap();
    assert_eq!(
        variables[0],
        json!({ "name": "t", "units": "K", "dimensions": [["time", 4], ["lat", 2]] })
    );
    let trial = trial(
        &paper.sources,
        &link("d.nc", netcdf(Statistic::Mean, (0, 0))),
    )
    .await
    .unwrap();
    assert_eq!(
        trial.coordinates,
        [
            Ends {
                dimension: "time".into(),
                from: "31 days since 2000-01-01".into(),
                to: "31 days since 2000-01-01".into(),
            },
            // No coordinate variable for this one.
            Ends {
                dimension: "lat".into(),
                from: "index 0".into(),
                to: "index 1".into(),
            },
        ]
    );
}
