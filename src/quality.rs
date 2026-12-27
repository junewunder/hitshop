//! Roster budgets, timing samples and validation of Unreal asset snapshots.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use unicode_casefold::UnicodeCaseFold;

use crate::files::{digest, inside, output, read, read_json, relative, write};
use crate::host::{self, Editor};
use crate::workspace::{AttackRule, Workspace};

#[derive(Default, Deserialize)]
struct Limits {
    article_limit: Option<usize>,
    clip_warning: Option<u64>,
}

pub fn budget(ws: &Workspace) -> Result<Value> {
    let path = ws.root.join("limits.toml");
    let limits: Limits = if path.try_exists()? {
        read(&path)?
    } else {
        Limits::default()
    };
    let mut articles = BTreeMap::new();
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut missing = Vec::new();
    for (name, cfg) in &ws.roster {
        if let Some(names) = &cfg.articles {
            for article in names {
                let key: String = article.case_fold().collect();
                if let Some(other) = articles.insert(key, name) {
                    errors.push(format!("{name}: {article} also declared by {other}"));
                }
            }
        } else {
            missing.push(name);
        }
        if limits.clip_warning.is_some_and(|limit| cfg.clips > limit) {
            warnings.push(format!("{name}: {} declared clips", cfg.clips));
        }
    }
    if limits
        .article_limit
        .is_some_and(|limit| articles.len() > limit)
    {
        errors.push("Article name budget exceeded".into());
    }
    let status = if !errors.is_empty() {
        "fail"
    } else if !missing.is_empty() {
        "incomplete"
    } else {
        "pass"
    };
    Ok(
        json!({"status":status,"article_names":articles.len(),"missing":missing,"warnings":warnings,"errors":errors}),
    )
}

pub fn costs(path: &Path) -> Result<Value> {
    let scopes: BTreeMap<String, Vec<f64>> = read_json(path)?;
    ensure!(!scopes.is_empty(), "supply at least one timing scope");
    let mut result = json!({});
    for (key, mut samples) in scopes {
        let n = samples.len();
        ensure!(
            n >= 3 && samples.iter().all(|&x| x.is_finite() && x >= 0.),
            "supply at least three nonnegative milliseconds per scope"
        );
        samples.sort_by(f64::total_cmp);
        let median = samples[(n - 1) / 2].midpoint(samples[n / 2]);
        result[&key] = json!({"samples":n,"median_ms":median,"peak_ms":samples[n-1]});
    }
    Ok(result)
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Asset {
    Error {
        error: String,
    },
    Hurtbox {
        bodies: Vec<Body>,
    },
    Attack {
        windows: Vec<Window>,
        clips: BTreeMap<String, Clip>,
    },
}

#[derive(Deserialize)]
pub struct Body {
    bone: String,
    shapes: Vec<String>,
}

#[derive(Deserialize)]
pub struct Window {
    key: String,
    length: i64,
    cancels: Vec<String>,
}

#[derive(Deserialize)]
pub struct Clip {
    frames: i64,
    seconds: f64,
}

pub fn validate(
    rows: &BTreeMap<String, Asset>,
    spec: &BTreeMap<String, AttackRule>,
) -> Result<Value> {
    let mut issues = Vec::new();
    let mut names = BTreeSet::new();
    for (path, asset) in rows {
        let name = path.rsplit('/').next().unwrap_or(path);
        names.insert(name);
        match asset {
            Asset::Error { error } => issues.push(format!("{name}: {error}")),
            Asset::Hurtbox { bodies } => {
                if bodies.is_empty() {
                    issues.push(format!("{name}: no bodies"));
                }
                for b in bodies {
                    if b.shapes != ["SphylElems"] {
                        issues.push(format!("{name}: {} needs capsule shapes", b.bone));
                    }
                }
            }
            Asset::Attack { windows, clips } => {
                for (slot, clip) in clips {
                    if clip.seconds <= 0. || (clip.frames as f64 / clip.seconds - 60.).abs() > 0.01
                    {
                        issues.push(format!("{name}: {slot} expected 60 Hz"));
                    }
                }
                if windows.is_empty() {
                    issues.push(format!("{name}: no attack windows"));
                }
                for w in windows {
                    if w.length < 0 {
                        issues.push(format!("{name}: negative length in {}", w.key));
                    }
                }
                let Some(rule) = spec.get(name) else {
                    continue;
                };
                let by_key: BTreeMap<_, _> = windows.iter().map(|w| (&w.key, w.length)).collect();
                let route: Vec<_> = match &rule.route {
                    Some(keys) => keys.iter().collect(),
                    None => windows
                        .iter()
                        .filter(|w| !w.cancels.iter().any(|c| c == "STRONG_RELEASED"))
                        .map(|w| &w.key)
                        .collect(),
                };
                if by_key.len() != windows.len() || route.iter().any(|k| !by_key.contains_key(k)) {
                    issues.push(format!("{name}: missing or ambiguous window"));
                    continue;
                }
                let total = route
                    .into_iter()
                    .try_fold(0i64, |sum, key| sum.checked_add(by_key[key]))
                    .context("route too long")?;
                if total != rule.frames {
                    issues.push(format!(
                        "{name}: route plays {total} frames, expected {}",
                        rule.frames
                    ));
                }
                for (slot, &last) in &rule.last_frame {
                    if clips.get(slot).is_none_or(|c| c.frames < last) {
                        issues.push(format!("{name}: {slot} cannot reach {last}"));
                    }
                }
            }
        }
    }
    for name in spec.keys() {
        if !names.contains(name.as_str()) {
            issues.push(format!("{name}: missing asset"));
        }
    }
    let status = if rows.is_empty() {
        "untested"
    } else if !issues.is_empty() {
        "fail"
    } else {
        "pass"
    };
    Ok(json!({"status":status,"assets":rows.len(),"issues":issues}))
}

// Unreal exposes physics bodies through its text export. Keep the host bridge
// responsible only for the export, so saved readbacks can be checked offline.
fn physics(source: &str) -> Value {
    let mut bodies = Vec::new();
    let mut stack = Vec::new();
    for line in source.lines().map(str::trim) {
        if line.starts_with("Begin Object") {
            stack.push(json!({"shapes":[]}));
        } else if line.starts_with("End Object") {
            if let Some(obj) = stack.pop()
                && obj.get("bone").is_some()
            {
                bodies.push(obj);
            }
        } else if let Some(top) = stack.last_mut() {
            if let Some(name) = line.strip_prefix("BoneName=") {
                top["bone"] = json!(name.trim_matches('"'));
            } else if let Some(geometry) = line.strip_prefix("AggGeom=") {
                let shapes: BTreeSet<_> = geometry
                    .match_indices("Elems=(")
                    .map(|(i, _)| {
                        let prefix = &geometry[..i + 5];
                        prefix
                            .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
                            .next()
                            .unwrap_or("")
                    })
                    .collect();
                top["shapes"] = json!(shapes);
            }
        }
    }
    json!({"bodies":bodies})
}

pub fn assets(ws: &Workspace, name: &str, saved: Option<&Path>) -> Result<Value> {
    let config = ws.get(name)?;
    let folder = output(&ws.root, &[name, "validation"])?;
    let path = if let Some(saved) = saved {
        saved.to_owned()
    } else {
        let id = config.workshop_id().context("Set mod in character.toml")?;
        write(&folder.join("request.json"), &json!({"mod":id}))?;
        let mut rows = host::editor(&ws.root, &folder, Editor::Assets)?;
        let mut raw = Vec::new();
        for row in rows
            .as_object_mut()
            .context("invalid asset snapshot")?
            .values_mut()
        {
            if let Some(name) = row["physics"].as_str() {
                let path = inside(&folder, Path::new(name))?;
                ensure!(
                    path.extension().is_some_and(|s| s == "t3d"),
                    "invalid physics export"
                );
                *row = physics(&String::from_utf8_lossy(&fs::read(&path)?));
                raw.push(path);
            }
        }
        let path = folder.join("assets.json");
        write(&path, &rows)?;
        for file in raw {
            fs::remove_file(file)?;
        }
        path
    };
    let mut result = validate(&read_json(&path)?, &config.attacks)?;
    result["evidence"] = json!(digest(&path)?);
    write(&folder.join("report.json"), &result)?;
    result["folder"] = json!(relative(&ws.root, &folder));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_shape_lists_and_missing_geometry() {
        let data = physics(
            "Begin Object\n Begin Object\n BoneName=\"arm\"\n AggGeom=(SphylElems=((X=1)),BoxElems=((Z=2)))\n End Object\n BoneName=base\nEnd Object",
        );
        assert_eq!(
            data["bodies"],
            json!([{"bone":"arm","shapes":["BoxElems","SphylElems"]},{"bone":"base","shapes":[]}])
        );
    }
}
