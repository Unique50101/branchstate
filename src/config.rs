use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub project: Project,
    #[serde(default)]
    pub resources: BTreeMap<String, Resource>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub name: String,
    pub environment: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    pub adapter: Adapter,
    pub path: PathBuf,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Adapter {
    LocalFiles,
    Sqlite,
    Postgresql,
    Redis,
    Valkey,
}

impl Adapter {
    pub fn service(self) -> bool {
        matches!(self, Self::Postgresql | Self::Redis | Self::Valkey)
    }
}

pub fn id(s: &str) -> Result<()> {
    ensure!(
        !s.is_empty()
            && s.len() <= 64
            && s.as_bytes()[0].is_ascii_alphanumeric()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'),
        "use lowercase letters, digits, hyphens, and underscores (1–64 characters)"
    );
    Ok(())
}

fn secret(n: &str) -> bool {
    let n = n.to_ascii_lowercase();
    n == ".env"
        || n.starts_with(".env.")
        || matches!(
            n.as_str(),
            ".git"
                | ".branchstate"
                | ".ssh"
                | ".aws"
                | ".npmrc"
                | ".netrc"
                | "credentials"
                | "credentials.json"
                | "secrets"
                | "secrets.json"
                | "id_ed25519"
                | "id_rsa"
        )
        || [".pem", ".key", ".p12", ".pfx"]
            .iter()
            .any(|x| n.ends_with(x))
}

pub fn path(p: &Path) -> Result<()> {
    let t = p.to_str().context("path must use UTF-8")?;
    ensure!(!t.is_empty() && t.len() <= 512, "invalid path length");
    for c in p.components() {
        let Component::Normal(n) = c else {
            bail!("absolute and traversal paths are not allowed");
        };
        let n = n.to_str().context("path must use UTF-8")?;
        ensure!(!secret(n), "protected path cannot be captured");
        ensure!(
            !n.chars()
                .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
                && !n.ends_with(['.', ' ']),
            "unsupported portable filename"
        );
        let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
        ensure!(
            !matches!(
                stem.as_str(),
                "CON"
                    | "PRN"
                    | "AUX"
                    | "NUL"
                    | "COM1"
                    | "COM2"
                    | "COM3"
                    | "COM4"
                    | "COM5"
                    | "COM6"
                    | "COM7"
                    | "COM8"
                    | "COM9"
                    | "LPT1"
                    | "LPT2"
                    | "LPT3"
                    | "LPT4"
                    | "LPT5"
                    | "LPT6"
                    | "LPT7"
                    | "LPT8"
                    | "LPT9"
            ),
            "reserved device filename"
        );
    }
    Ok(())
}

pub fn portable(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn metadata(p: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(p).with_context(|| format!("inspect {}", p.display()))?;
    ensure!(
        !m.file_type().is_symlink(),
        "symlink is not allowed: {}",
        p.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "reparse point is not allowed"
        );
    }
    Ok(m)
}

pub fn scoped(root: &Path, rel: &Path) -> Result<PathBuf> {
    path(rel)?;
    let mut p = root.to_path_buf();
    for c in rel.components() {
        p.push(c);
        metadata(&p)?;
    }
    Ok(p)
}

impl Config {
    pub fn parse(f: &Path) -> Result<Self> {
        let m = metadata(f)?;
        ensure!(
            m.is_file() && m.len() <= 256 * 1024,
            "config must be a regular file no larger than 256 KiB"
        );
        // Do not include parser excerpts in user-visible errors; malformed configs may contain secrets.
        let source = fs::read_to_string(f)?;
        let parsed: Self = serde_yaml::from_str(&source).map_err(|_| {
            anyhow::anyhow!(
                "invalid configuration: check schema, value types, and supported adapter fields"
            )
        })?;
        parsed.validate()?;
        Ok(parsed)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported configuration version");
        id(&self.project.name)?;
        ensure!(
            self.project.environment == "development",
            "only explicitly classified development projects are supported"
        );
        ensure!(self.resources.len() <= 64, "too many configured resources");
        for (k, r) in &self.resources {
            id(k)?;
            path(&r.path)?;
            if r.adapter.service() {
                ensure!(
                    portable(&r.path) == format!("services/{k}"),
                    "use the managed logical path services/{k} for native services"
                );
            }
        }
        let all = self
            .resources
            .values()
            .map(|r| portable(&r.path).to_lowercase())
            .collect::<Vec<_>>();
        for (i, a) in all.iter().enumerate() {
            for b in all.iter().skip(i + 1) {
                ensure!(
                    a != b && !a.starts_with(&format!("{b}/")) && !b.starts_with(&format!("{a}/")),
                    "resource paths overlap"
                );
            }
        }
        self.order()?;
        Ok(())
    }
    pub fn order(&self) -> Result<Vec<String>> {
        let mut done = BTreeSet::new();
        let mut order = vec![];
        while done.len() < self.resources.len() {
            let len = done.len();
            for (k, r) in &self.resources {
                if !done.contains(k) && r.depends_on.iter().all(|d| done.contains(d)) {
                    done.insert(k.clone());
                    order.push(k.clone());
                }
            }
            ensure!(
                len != done.len(),
                "resource dependencies contain a cycle or unknown ID"
            );
        }
        Ok(order)
    }
}
