use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use walkdir::WalkDir;

use crate::files::{digest, direct, inside, read, relative, slug, stem, text};

pub type Hashes = BTreeMap<String, String>;

#[derive(Debug, Deserialize)]
pub struct AttackRule {
    pub frames: i64,
    pub route: Option<Vec<String>>,
    #[serde(default)]
    pub last_frame: BTreeMap<String, i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Character {
    pub id: String,
    #[serde(rename = "mod")]
    mod_id: Option<Value>,
    pub shared: Vec<PathBuf>,
    pub depends: Vec<String>,
    pub rig: Option<PathBuf>,
    pub manual_build: bool,
    pub articles: Option<Vec<String>>,
    pub clips: u64,
    pub observe: Option<Value>,
    pub play: Option<crate::runtime::play::Player>,
    pub attacks: BTreeMap<String, AttackRule>,
    pub poses: BTreeMap<String, crate::pose::Setup>,
}

impl Character {
    pub fn workshop_id(&self) -> Option<String> {
        self.mod_id.as_ref().map(|id| {
            id.as_str()
                .map(String::from)
                .unwrap_or_else(|| id.to_string())
        })
    }

    fn roots(&self) -> impl Iterator<Item = PathBuf> + '_ {
        std::iter::once(Path::new("characters").join(&self.id)).chain(
            self.shared
                .iter()
                .map(|name| Path::new("shared").join(name)),
        )
    }
}

pub struct Workspace {
    pub root: PathBuf,
    pub roster: BTreeMap<String, Character>,
}

#[derive(Clone, Copy)]
pub enum Target {
    Manifest,
    Case,
    Effect,
}

impl Target {
    pub fn path(self, name: &str, item: &str) -> PathBuf {
        let dir = Path::new("characters").join(name);
        match self {
            Self::Manifest => dir.join("character.toml"),
            Self::Case => dir.join("cases").join(format!("{item}.toml")),
            Self::Effect => dir.join("effects").join(format!("{item}.toml")),
        }
    }

    pub fn resolve(self, root: &Path, path: &Path) -> Result<(String, PathBuf)> {
        let path = root.join(path);
        let rel = path
            .strip_prefix(root)
            .context("expected a character target inside this workspace")?;
        let name = slug(
            rel.iter()
                .nth(1)
                .and_then(|s| s.to_str())
                .context("wrong target")?,
        )?;
        let expected = self.path(name, slug(stem(rel)?)?);
        ensure!(rel == expected, "wrong target: {}", rel.display());
        let manifest = direct(root, &Self::Manifest.path(name, ""))?;
        ensure!(manifest.is_file(), "unknown character {name}");
        let target = direct(root, &expected)?;
        ensure!(target.is_file(), "missing {}", rel.display());
        Ok((name.to_string(), target))
    }
}

impl Workspace {
    pub fn load(root: &Path) -> Result<Self> {
        let mut roster = BTreeMap::new();
        let mut mods = BTreeSet::new();
        let dir = root.join("characters");
        if dir.is_dir() {
            for item in fs::read_dir(dir)? {
                let path = item?.path();
                if !path.join("character.toml").is_file() {
                    continue;
                }
                let name = slug(text(Path::new(path.file_name().context("missing ID")?))?)?;
                let manifest = direct(root, &Target::Manifest.path(name, ""))?;
                let cfg: Character = read(&manifest)?;
                ensure!(
                    cfg.id == name,
                    "{}: ID must match directory",
                    manifest.display()
                );
                if let Some(id) = cfg.workshop_id() {
                    ensure!(
                        !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()) && mods.insert(id),
                        "{name}: duplicate or invalid mod ID"
                    );
                }
                if let Some(rig) = &cfg.rig {
                    ensure!(cfg.shared.contains(rig), "{name}: include rig in shared");
                }
                for source in &cfg.shared {
                    let shared = direct(root, Path::new("shared"))?;
                    inside(&shared, source).with_context(|| {
                        format!("{name}: missing or invalid shared/{}", source.display())
                    })?;
                }
                roster.insert(name.to_string(), cfg);
            }
        }
        ensure!(!roster.is_empty(), "No characters. Run hitshop new NAME");
        for (name, cfg) in &roster {
            for dep in &cfg.depends {
                ensure!(roster.contains_key(dep), "{name}: missing opponent {dep}");
            }
        }
        Ok(Self {
            root: root.to_owned(),
            roster,
        })
    }

    pub fn get(&self, name: &str) -> Result<&Character> {
        self.roster
            .get(slug(name)?)
            .with_context(|| format!("unknown character {name}"))
    }

    pub fn cases(&self, name: &str) -> Result<Vec<String>> {
        self.get(name)?;
        let dir = self.root.join("characters").join(name).join("cases");
        let mut moves = Vec::new();
        if dir.is_dir() {
            for file in fs::read_dir(dir)? {
                let path = file?.path();
                if path.extension().is_some_and(|ext| ext == "toml") {
                    Target::Case.resolve(&self.root, &path)?;
                    moves.push(slug(stem(&path)?)?.to_owned());
                }
            }
        }
        moves.sort();
        Ok(moves)
    }

    pub fn list(&self) -> Result<BTreeMap<String, Vec<String>>> {
        self.roster
            .keys()
            .map(|name| Ok((name.clone(), self.cases(name)?)))
            .collect()
    }

    fn inputs(&self, name: &str) -> Result<BTreeSet<PathBuf>> {
        let mut todo = vec![name];
        let mut seen = BTreeSet::new();
        let mut inputs = BTreeSet::new();
        while let Some(id) = todo.pop() {
            if seen.insert(id) {
                let cfg = self.get(id)?;
                inputs.extend(cfg.roots());
                todo.extend(cfg.depends.iter().map(String::as_str));
            }
        }
        Ok(inputs)
    }

    pub fn sources(&self, name: &str) -> Result<Hashes> {
        let mut inputs = Hashes::new();
        for dir in self.inputs(name)? {
            let base = self.root.join(&dir);
            for entry in WalkDir::new(&base).follow_links(true) {
                let file = entry?;
                let path = file.path();
                if file.path_is_symlink() && path != base {
                    // Check links to directories before walking their contents.
                    inside(&base, path.strip_prefix(&base)?)?;
                }
                if !file.file_type().is_file() {
                    continue;
                }
                if let Some((_, suffix)) = text(path)?.rsplit_once(".blend")
                    && !suffix.is_empty()
                    && suffix.bytes().all(|c| c.is_ascii_digit())
                {
                    continue;
                }
                inputs.insert(relative(&self.root, path), digest(path)?);
            }
        }
        Ok(inputs)
    }

    pub fn affected(&self, paths: &[PathBuf]) -> Result<Vec<String>> {
        let mut chosen = BTreeSet::new();
        for path in paths {
            let path = path.strip_prefix(&self.root).unwrap_or(path);
            let mut matched = false;
            for name in self.roster.keys() {
                if self
                    .inputs(name)?
                    .iter()
                    .any(|root| path.starts_with(root) || root.starts_with(path))
                {
                    matched = true;
                    chosen.insert(name.clone());
                }
            }
            if !matched {
                return Ok(self.roster.keys().cloned().collect());
            }
        }
        Ok(chosen.into_iter().collect())
    }
}

pub fn scaffold(root: &Path, name: &str) -> Result<Value> {
    let parent = root.join("characters");
    fs::create_dir_all(&parent)?;
    let dir = parent.join(slug(name)?);
    fs::create_dir(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    for subdir in [
        "cases",
        "effects",
        "traces",
        "assets",
        "lua",
        "references",
        "captures",
        "layers",
        "readbacks",
    ] {
        fs::create_dir(dir.join(subdir))?;
    }
    fs::write(
        dir.join("character.toml"),
        format!("id = \"{name}\"\nshared = []\narticles = []\n"),
    )?;
    Ok(json!({"status":"created", "folder":relative(root,&dir)}))
}
