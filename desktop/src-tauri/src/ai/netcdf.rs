//! Reads NetCDF files through the author's own `ncks` (NCO). Only a command from this window
//! runs it; it is never offered to a model. No shell, an empty environment and directory, its own
//! process group, a time limit and an output limit.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;

use super::process::{Group, Scratch};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
/// The most values in one selection.
const MAX_VALUES: u64 = 100_000;
const NUMERIC: [&str; 10] = [
    "byte", "ubyte", "short", "ushort", "int", "uint", "int64", "uint64", "float", "double",
];

pub(crate) const MISSING: &str = "Install NCO (`brew install nco`) or export the selection to CSV.";
const FAILED: &str = "ncks could not read that file.";
const UNREADABLE: &str = "What ncks printed could not be read.";
const UNSAFE: &str = "That variable or dimension is not in the file, or has an unusual name.";

/// Where to look for `ncks`. Tests point this at a fake program.
#[derive(Debug, Clone)]
pub(crate) struct Ncks {
    pub(super) candidates: Vec<PathBuf>,
    pub(super) timeout: Duration,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Header {
    #[serde(default)]
    dimensions: BTreeMap<String, u64>,
    /// The root group only.
    #[serde(default)]
    variables: BTreeMap<String, Variable>,
}

#[derive(Debug, Deserialize)]
struct Variable {
    #[serde(default)]
    shape: Vec<String>,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    attributes: serde_json::Map<String, Value>,
    #[serde(default)]
    data: Value,
}

impl Variable {
    fn numeric(&self) -> bool {
        NUMERIC.contains(&self.kind.as_str())
    }

    fn units(&self) -> String {
        self.attributes
            .get("units")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    /// The stored numbers that stand for no value.
    fn missing(&self) -> Vec<f64> {
        ["_FillValue", "missing_value"]
            .iter()
            .filter_map(|name| self.attributes.get(*name))
            .flat_map(|value| match value {
                Value::Array(items) => items.iter().filter_map(Value::as_f64).collect(),
                value => value.as_f64().into_iter().collect::<Vec<_>>(),
            })
            .collect()
    }

    /// The value a stored number stands for, or `None` if it is missing. `ncks` prints what is
    /// stored, and `null` for what is not a finite number.
    fn unpack(&self, stored: &Value) -> Option<f64> {
        let stored = stored.as_f64()?;
        if self.missing().contains(&stored) {
            return None;
        }
        let attribute = |name: &str, default: f64| {
            self.attributes
                .get(name)
                .and_then(Value::as_f64)
                .unwrap_or(default)
        };
        Some(stored * attribute("scale_factor", 1.0) + attribute("add_offset", 0.0))
    }
}

/// A numeric variable of the file, for the form.
#[derive(Debug, Serialize)]
pub(crate) struct Described {
    name: String,
    units: String,
    dimensions: Vec<(String, u64)>,
}

/// The coordinate value at each end of a range.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Ends {
    pub(crate) dimension: String,
    pub(crate) from: String,
    pub(crate) to: String,
}

/// `ncks` takes names as patterns, so only plain ones are passed to it.
fn plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Header {
    pub(crate) fn describe(&self) -> Vec<Described> {
        self.variables
            .iter()
            .filter(|(name, v)| plain(name) && v.numeric() && v.shape.iter().all(|d| plain(d)))
            .map(|(name, v)| Described {
                name: name.clone(),
                units: v.units(),
                dimensions: v
                    .shape
                    .iter()
                    .filter_map(|d| Some((d.clone(), *self.dimensions.get(d)?)))
                    .collect(),
            })
            .collect()
    }

    /// The numeric variable `name`, if `ranges` picks a part of every one of its dimensions.
    fn check(&self, name: &str, ranges: &[(String, u64, u64)]) -> Result<&Variable, String> {
        let variable = self
            .variables
            .get(name)
            .filter(|_| plain(name))
            .ok_or(UNSAFE)?;
        if !variable.numeric() {
            return Err("Choose a numeric variable.".into());
        }
        if ranges.len() != variable.shape.len() {
            return Err("Give one range for every dimension of the variable.".into());
        }
        let mut count: u64 = 1;
        for dimension in &variable.shape {
            if !plain(dimension) {
                return Err(UNSAFE.into());
            }
            let size = *self.dimensions.get(dimension).ok_or(UNSAFE)?;
            let (_, from, to) = ranges
                .iter()
                .find(|r| &r.0 == dimension)
                .ok_or("Give one range for every dimension of the variable.")?;
            // NCO wraps around when a range runs backwards.
            if from > to || *to >= size {
                return Err(format!(
                    "Indexes of {dimension} run from 0 to {}.",
                    size.saturating_sub(1)
                ));
            }
            count = count.saturating_mul(to - from + 1);
        }
        if count > MAX_VALUES {
            return Err("Choose at most 100,000 values.".into());
        }
        Ok(variable)
    }
}

/// Every stored item of the nested arrays, in order.
fn flatten<'a>(data: &'a Value, out: &mut Vec<&'a Value>) {
    match data {
        Value::Array(items) => items.iter().for_each(|item| flatten(item, out)),
        item => out.push(item),
    }
}

impl Ncks {
    pub(crate) fn from_env() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let candidates = if cfg!(unix) {
            std::env::var_os("UNDERLEAF_NCKS_BIN")
                .map(PathBuf::from)
                .into_iter()
                .chain(["/opt/homebrew/bin/ncks", "/usr/local/bin/ncks"].map(PathBuf::from))
                .chain(home.map(|h| h.join(".local/bin/ncks")))
                .chain(
                    std::env::var_os("PATH")
                        .iter()
                        .flat_map(std::env::split_paths)
                        .map(|dir| dir.join("ncks")),
                )
                .filter(|p| p.is_absolute())
                .collect()
        } else {
            Vec::new()
        };
        Self {
            candidates,
            timeout: TIMEOUT,
        }
    }

    /// What `ncks` prints about an absolute, existing local file.
    async fn run(&self, arguments: &[String], file: &Path) -> Result<Vec<u8>, String> {
        let binary = self
            .candidates
            .iter()
            .find(|p| p.is_file())
            .ok_or(MISSING)?;
        // A missing or relative name could be taken for a remote one.
        if !file.is_absolute() || !file.is_file() {
            return Err(FAILED.into());
        }
        let dir = Scratch::new().map_err(|_| FAILED)?;
        let mut command = Command::new(binary);
        command
            .env_clear()
            .args(arguments)
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        let mut group = Group::spawn(&mut command, dir).map_err(|_| FAILED)?;
        let mut stdout = group
            .child
            .stdout
            .take()
            .ok_or(FAILED)?
            .take(MAX_OUTPUT + 1);
        let mut output = Vec::new();
        // Dropping the group kills whatever is still running.
        timeout(self.timeout, async {
            stdout.read_to_end(&mut output).await.map_err(|_| FAILED)?;
            if output.len() as u64 > MAX_OUTPUT {
                return Err("The selection is too large. Choose a smaller range.");
            }
            let status = group.child.wait().await.map_err(|_| FAILED)?;
            status.success().then_some(()).ok_or(FAILED)
        })
        .await
        .map_err(|_| "ncks took too long.")??;
        Ok(output)
    }

    /// Dimensions, variables and their attributes, and the text they were read from.
    pub(crate) async fn header(&self, file: &Path) -> Result<(Header, Vec<u8>), String> {
        let output = self.run(&["-m".into(), "--json".into()], file).await?;
        let header = serde_json::from_slice(&output).map_err(|_| UNREADABLE)?;
        Ok((header, output))
    }

    /// The variable's data for `ranges`, and the text it was read from.
    async fn data(
        &self,
        file: &Path,
        name: &str,
        ranges: &[(String, u64, u64)],
    ) -> Result<(Value, Vec<u8>), String> {
        let mut arguments = vec![
            "--json".to_owned(),
            "-C".to_owned(),
            "-v".to_owned(),
            name.to_owned(),
        ];
        for (dimension, from, to) in ranges {
            arguments.push("-d".into());
            // Whole numbers: NCO takes a decimal for a coordinate value.
            arguments.push(format!("{dimension},{from},{to}"));
        }
        let output = self.run(&arguments, file).await?;
        let mut printed: Header = serde_json::from_slice(&output).map_err(|_| UNREADABLE)?;
        let variable = printed.variables.remove(name).ok_or(UNREADABLE)?;
        Ok((variable.data, output))
    }

    /// The selected values, `None` where one is missing, and the text they were read from.
    pub(crate) async fn values(
        &self,
        file: &Path,
        header: &Header,
        name: &str,
        ranges: &[(String, u64, u64)],
    ) -> Result<(Vec<Option<f64>>, Vec<u8>), String> {
        let variable = header.check(name, ranges)?;
        let (data, output) = self.data(file, name, ranges).await?;
        let mut stored = Vec::new();
        flatten(&data, &mut stored);
        let expected: u64 = ranges.iter().map(|(_, from, to)| to - from + 1).product();
        if stored.len() as u64 != expected {
            return Err(UNREADABLE.into());
        }
        let values = stored.iter().map(|v| variable.unpack(v)).collect();
        Ok((values, output))
    }

    /// What the coordinates say at each end of each range, or the index where they say nothing.
    pub(crate) async fn ends(
        &self,
        file: &Path,
        header: &Header,
        ranges: &[(String, u64, u64)],
    ) -> Result<Vec<Ends>, String> {
        let mut out = Vec::new();
        for (dimension, from, to) in ranges {
            let coordinate = header
                .variables
                .get(dimension)
                .filter(|v| plain(dimension) && v.shape == [dimension.clone()]);
            let mut ends = Vec::new();
            for index in [from, to] {
                let mut shown = format!("index {index}");
                if let Some(coordinate) = coordinate {
                    let range = [(dimension.clone(), *index, *index)];
                    let (data, _) = self.data(file, dimension, &range).await?;
                    let mut stored = Vec::new();
                    flatten(&data, &mut stored);
                    let found = stored.first().and_then(|v| match v.as_str() {
                        Some(text) => Some(text.to_owned()),
                        None => coordinate.unpack(v).map(|n| n.to_string()),
                    });
                    if let Some(found) = found {
                        shown = format!("{found} {}", coordinate.units())
                            .trim_end()
                            .to_owned();
                    }
                }
                ends.push(shown);
            }
            out.push(Ends {
                dimension: dimension.clone(),
                to: ends.pop().unwrap_or_default(),
                from: ends.pop().unwrap_or_default(),
            });
        }
        Ok(out)
    }
}
