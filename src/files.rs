//! File formats and path boundaries shared by the CLI, jobs and read-only tools.
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

#[derive(Debug)]
pub struct Blocked(pub String);

impl fmt::Display for Blocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Blocked {}

pub fn problem(error: anyhow::Error) -> Value {
    let status = if error.is::<Blocked>() {
        "blocked"
    } else {
        "error"
    };
    json!({"status": status, "reason": format!("{error:#}")})
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    toml::from_str(&text).with_context(|| path.display().to_string())
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let data = fs::read(path).with_context(|| path.display().to_string())?;
    serde_json::from_slice(&data).with_context(|| path.display().to_string())
}

pub fn write(path: &Path, data: &impl Serialize) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(data)?;
    bytes.push(b'\n');
    atomic_write(path, &bytes)
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().context("expected a file path")?)?;
    file.write_all(data)?;
    file.persist(path)
        .with_context(|| path.display().to_string())?;
    Ok(())
}

pub fn digest(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| path.display().to_string())?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn slug(id: &str) -> Result<&str> {
    ensure!(
        (1..=48).contains(&id.len())
            && id.as_bytes()[0].is_ascii_lowercase()
            && id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-'),
        "invalid ID {id:?} (use a lowercase letter followed by lowercase letters, digits, _ or -)"
    );
    Ok(id)
}

pub fn stem(path: &Path) -> Result<&str> {
    path.file_stem()
        .and_then(|s| s.to_str())
        .context("expected a UTF-8 file name")
}

pub fn text(path: &Path) -> Result<&str> {
    path.to_str().context("expected a UTF-8 path")
}

pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Only existing, local inputs may be reached through a manifest or an MCP request.
pub fn inside(root: &Path, name: &Path) -> Result<PathBuf> {
    resolve(root, name, true)
}

/// Targets and evidence identify a particular character, run or file. A link
/// to some other place in the checkout (especially .local) is not that file.
pub fn direct(root: &Path, name: &Path) -> Result<PathBuf> {
    resolve(root, name, false)
}

fn resolve(root: &Path, name: &Path, allow_internal_links: bool) -> Result<PathBuf> {
    ensure!(
        !name.as_os_str().is_empty()
            && name
                .components()
                .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
        "expected a relative path without parent components: {}",
        name.display()
    );
    let path = root.join(name);
    let real = path
        .canonicalize()
        .with_context(|| name.display().to_string())?;
    let base = root.canonicalize()?;
    ensure!(
        real.starts_with(&base),
        "path outside the allowed directory: {}",
        name.display()
    );
    ensure!(
        allow_internal_links || real == base.join(name),
        "redirected path: {}",
        name.display()
    );
    Ok(path)
}

pub fn output_dir(root: &Path, parts: &[&str]) -> Result<PathBuf> {
    let mut dir = root.to_owned();
    for part in std::iter::once("out").chain(parts.iter().copied()) {
        let name = Path::new(slug(part)?);
        let path = dir.join(name);
        if let Err(e) = fs::create_dir(&path)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        dir = direct(&dir, name)?;
        ensure!(dir.is_dir(), "expected a directory at {}", dir.display());
    }
    Ok(dir)
}

pub fn output(root: &Path, parts: &[&str]) -> Result<PathBuf> {
    let dir = output_dir(root, parts)?;
    let run = dir.join(&uuid::Uuid::new_v4().simple().to_string()[..12]);
    fs::create_dir(&run)?;
    Ok(run)
}

/// The lock directory is also understood by earlier Hitshop installations.
pub struct Exclusive(PathBuf);

impl Exclusive {
    pub fn acquire(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let path = root.join(".hitshop-lock");
        match fs::create_dir(&path) {
            Ok(()) => Ok(Self(path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(Blocked(format!(
                "Busy: {}. Check for a running job before removing a stale lock.",
                path.display()
            ))
            .into()),
            Err(e) => Err(e.into()),
        }
    }
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_lock_blocks_and_releases() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        {
            let _guard = Exclusive::acquire(root).unwrap();
            assert!(Exclusive::acquire(root).err().unwrap().is::<Blocked>());
        }
        let _again = Exclusive::acquire(root).unwrap();
    }

    #[test]
    fn slug_and_path_constraints() {
        for invalid in [
            "",
            "..",
            "/tmp",
            "a/b",
            "-opt",
            "UPPER",
            "a.b",
            "a b",
            "a\\b",
            &"a".repeat(49),
        ] {
            assert!(slug(invalid).is_err(), "{invalid}");
        }
        assert!(slug(&"a".repeat(48)).is_ok());
        assert_eq!(slug("my-rig_3").unwrap(), "my-rig_3");
    }
}
