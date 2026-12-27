use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use walkdir::WalkDir;

use crate::cli::Decision;
use crate::files::{digest, read, read_json, relative, write};

pub fn review(report: &Path, decision: Decision, note: &str) -> Result<Value> {
    ensure!(
        report.file_name().is_some_and(|n| n == "report.json") && report.is_file(),
        "choose report.json"
    );
    let folder = report
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stamp = folder.join("review.json");
    let mut hashes = BTreeMap::new();
    for entry in WalkDir::new(folder) {
        let entry = entry?;
        let path = entry.path();
        if path != stamp && path.is_file() {
            hashes.insert(relative(folder, path), digest(path)?);
        }
    }
    let status = match decision {
        Decision::Status => {
            if !stamp.try_exists()? {
                return Ok(json!({"status":"awaiting review"}));
            }
            let old: Value = read_json(&stamp)?;
            return Ok(if old["evidence"] == json!(hashes) {
                old
            } else {
                json!({"status":"stale"})
            });
        }
        Decision::Approve => "approve",
        Decision::Reject => "reject",
    };
    let result = json!({"status":status,"evidence":hashes,"note":note});
    write(&stamp, &result)?;
    Ok(result)
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .context("cannot run git")?;
    ensure!(
        out.status.success(),
        "git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8(out.stdout)?)
}

fn weakened(old: &Value, new: &Value) -> Result<Vec<String>> {
    let mut reasons = Vec::new();
    for section in ["at", "expect"] {
        let before = old[section]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let after = new[section]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if after.len() < before.len() {
            reasons.push(format!("fewer {section} rows"));
        }
        for (a, b) in before.iter().zip(after) {
            if b["tol"].as_f64().unwrap_or(0.) > a["tol"].as_f64().unwrap_or(0.) {
                reasons.push(format!("wider tolerance at {}", b["frame"]));
            }
            for field in a.as_object().context("invalid assertion row")?.keys() {
                if field != "note" && field != "tol" && b.get(field).is_none() {
                    reasons.push(format!("removed {field} at {}", a["frame"]));
                }
                if let Some(choices) = b[field].as_array()
                    && choices.iter().any(|choice| {
                        a[field]
                            .as_array()
                            .map_or(&a[field] != choice, |old| !old.contains(choice))
                    })
                {
                    reasons.push(format!("added {field} alternative at {}", b["frame"]));
                }
            }
        }
    }
    let pending = |v: &Value| {
        !matches!(&v["pending"], Value::Null | Value::Bool(false)) && v["pending"] != ""
    };
    if pending(new) && !pending(old) {
        reasons.push("marked pending".into());
    }
    Ok(reasons)
}

pub fn changes(root: &Path, base: &str) -> Result<Value> {
    ensure!(!base.starts_with('-'), "expected a commit or branch");
    let commit = git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ],
    )?
    .trim()
    .to_string();
    let scope = [
        "characters",
        "shared",
        "tests",
        "src",
        "bridges",
        "Cargo.toml",
        "Cargo.lock",
        "limits.toml",
        "Hitshop.html",
    ];
    let mut paths = BTreeSet::new();
    for mut args in [
        vec!["diff", "--name-only", "--no-renames", "-z", &commit, "--"],
        vec!["ls-files", "--others", "--exclude-standard", "-z", "--"],
    ] {
        args.extend(scope);
        paths.extend(git(root, &args)?.split_terminator('\0').map(String::from));
    }
    let mut changes = Vec::new();
    for path in paths {
        let current = root.join(&path);
        let row = if !current.exists() {
            json!({"path":path,"change":"removed"})
        } else if path.contains("/cases/") && path.ends_with(".toml") {
            let exists = !git(
                root,
                &["ls-tree", "-z", "--name-only", &commit, "--", &path],
            )?
            .is_empty();
            let old = if exists {
                toml::from_str(&git(root, &["show", &format!("{commit}:{path}")])?)?
            } else {
                json!({})
            };
            let new = read(&current)?;
            json!({"path":path,"change":if exists {"case edited"} else {"case added"},"review":weakened(&old,&new)?})
        } else {
            let evidence = [
                "/references/",
                "/captures/",
                "/traces/",
                "/effects/",
                "/layers/",
                "/readbacks/",
            ]
            .iter()
            .any(|s| path.contains(s));
            json!({"path":path,"change":if evidence{"evidence"}else{"source"}})
        };
        changes.push(row);
    }
    Ok(json!({"base":commit,"changes":changes}))
}
