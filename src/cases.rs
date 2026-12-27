//! One-based 60 Hz case contracts. A span replaces its predecessor, a checkpoint is additive.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::files::{direct, hash, read_json, stem};

const FIELDS: &[&str] = &[
    "state",
    "attack",
    "window",
    "window_frame",
    "state_frame",
    "hit",
    "hitbox_count",
    "reach_cm",
    "position_error_cm",
    "rotation_error_deg",
    "grounded",
    "x",
    "z",
    "vx",
    "vz",
    "damage",
    "shield",
    "hitpause",
    "hitstun",
    "facing",
    "clip",
    "clip_frame",
    "pose",
    "mesh_turn",
    "item_held",
    "item_forward",
    "item_up",
    "sim_tick",
    "alpha",
    "capture",
    "article",
    "sound",
    "effect",
    "flash",
    "hurtbox",
    "grab",
    "ledge",
    "reflected",
    "collision",
    "input",
    "held",
    "visible",
    "scale",
    "bone",
    "lifetime",
];

fn one() -> u32 {
    1
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub frame: u32,
    #[serde(default = "one")]
    pub player: u32,
    #[serde(default = "one")]
    pub hold: u32,
    #[serde(default)]
    pub buttons: Vec<String>,
    pub stick: Option<[f64; 2]>,
}

#[derive(Debug, Deserialize)]
struct Assertion {
    frame: u32,
    #[serde(default)]
    tol: f64,
    #[serde(rename = "note")]
    _note: Option<String>,
    #[serde(flatten)]
    fields: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
pub struct Case {
    pub frames: u32,
    #[serde(default)]
    pub players: Vec<String>,
    #[serde(default)]
    pub input: Vec<Input>,
    #[serde(default)]
    expect: Vec<Assertion>,
    #[serde(default)]
    at: Vec<Assertion>,
    #[serde(skip)]
    pub raw: Value,
}

impl Case {
    pub fn parse(raw: Value) -> Result<Self> {
        let keys = [
            "title",
            "frames",
            "fps",
            "input",
            "expect",
            "at",
            "pending",
            "rationale",
            "facing",
            "seed",
            "players",
        ];
        for key in raw.as_object().context("expected a case table")?.keys() {
            ensure!(keys.contains(&key.as_str()), "unknown case key {key}");
        }
        ensure!(
            raw.get("fps").is_none_or(|x| x.as_f64() == Some(60.)),
            "use 60 Hz samples"
        );
        let mut case: Case = serde_json::from_value(raw.clone())?;
        ensure!(
            (1..=36_000).contains(&case.frames),
            "frames must be 1..36000"
        );
        ensure!(
            !case.expect.is_empty() || !case.at.is_empty(),
            "no assertions"
        );
        if raw.get("players").is_some() {
            ensure!(
                (1..=3).contains(&case.players.len()) && !case.input.is_empty(),
                "playback requires one to three players and at least one input"
            );
            for player in &case.players {
                crate::files::slug(player)?;
            }
        }
        let mut previous = 0;
        for row in &case.input {
            let f = row.frame;
            ensure!(
                (1..=case.frames).contains(&f) && f >= previous,
                "input: invalid frame {f}"
            );
            ensure!(
                (1..=case.frames - f + 1).contains(&row.hold),
                "invalid hold"
            );
            ensure!((1..=3).contains(&row.player), "invalid controller");
            ensure!(
                case.players.is_empty() || row.player as usize <= case.players.len(),
                "no player for controller {}",
                row.player
            );
            ensure!(
                row.stick
                    .is_none_or(|pair| pair.iter().all(|v| v.abs() <= 1.)),
                "invalid stick"
            );
            previous = f;
        }
        for (section, rows) in [("expect", &case.expect), ("at", &case.at)] {
            let mut previous = 0;
            for row in rows {
                let f = row.frame;
                ensure!(
                    (1..=case.frames).contains(&f) && f >= previous,
                    "{section}: invalid frame {f}"
                );
                ensure!(
                    section != "expect" || f > previous,
                    "use the next span to end an expectation"
                );
                ensure!(row.tol.is_finite() && row.tol >= 0., "invalid tolerance");
                ensure!(!row.fields.is_empty(), "empty assertion at frame {f}");
                for (key, val) in &row.fields {
                    let field = key
                        .strip_prefix("p2.")
                        .or_else(|| key.strip_prefix("p3."))
                        .unwrap_or(key);
                    ensure!(FIELDS.contains(&field), "unknown field {key}");
                    let alternatives = matches!(field, "state" | "attack")
                        && val.as_array().is_some_and(|names| {
                            !names.is_empty() && names.iter().all(Value::is_string)
                        });
                    ensure!(
                        val.is_boolean() || val.is_string() || val.is_number() || alternatives,
                        "invalid value for {key}"
                    );
                }
                previous = f;
            }
        }
        case.raw = raw;
        Ok(case)
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::from_bytes(&fs::read(path).with_context(|| path.display().to_string())?)
            .with_context(|| path.display().to_string())
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let doc: toml::Value = toml::from_str(std::str::from_utf8(bytes)?)?;
        let raw = serde_json::to_value(doc)?;
        // TOML has no null. A null here is a non-finite float converted by serde_json.
        ensure!(!has_null(&raw), "non-finite case value");
        Self::parse(raw)
    }

    pub fn judge(&self, trace: &[Value]) -> Result<Value> {
        let seen = samples(trace)?;
        ensure!(
            seen.keys().all(|&f| (1..=self.frames).contains(&f)),
            "out of range sample"
        );
        let missing: Vec<_> = (1..=self.frames)
            .filter(|f| !seen.contains_key(f))
            .collect();
        let mut failures = Vec::new();
        for (i, row) in self.expect.iter().chain(&self.at).enumerate() {
            let end = if i < self.expect.len() {
                self.expect
                    .get(i + 1)
                    .map_or(self.frames, |next| next.frame - 1)
            } else {
                row.frame
            };
            for (&frame, sample) in seen.range(row.frame..=end) {
                for (field, expected) in &row.fields {
                    let observed = &sample[field];
                    if !matches_value(expected, observed, row.tol) {
                        failures.push(json!({"frame":frame, "field":field, "expected":expected, "observed":observed}));
                    }
                }
            }
        }
        failures.sort_by_key(|failure| failure["frame"].as_u64());
        let mut context = Vec::new();
        if let Some(first) = failures.first().and_then(|v| v["frame"].as_u64()) {
            let f = first as u32;
            context.extend(seen.range(f - 1..=f + 1).map(|(_, row)| *row));
        }
        let pending = !matches!(&self.raw["pending"], Value::Null | Value::Bool(false))
            && self.raw["pending"] != "";
        let status = if pending {
            "pending"
        } else if !missing.is_empty() {
            "blocked"
        } else if !failures.is_empty() {
            "fail"
        } else {
            "pass"
        };
        Ok(json!({"status":status, "missing":missing, "failures":failures, "context":context}))
    }
}

fn has_null(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Array(a) => a.iter().any(has_null),
        Value::Object(m) => m.values().any(has_null),
        _ => false,
    }
}

fn matches_value(expected: &Value, observed: &Value, tolerance: f64) -> bool {
    if let Some(names) = expected.as_array() {
        return names.contains(observed);
    }
    match (expected.as_f64(), observed.as_f64()) {
        (Some(a), Some(b)) => {
            if let (Some(i), Some(j)) = (expected.as_i64(), observed.as_i64()) {
                i.abs_diff(j) as f64 <= tolerance
            } else {
                (a - b).abs() <= tolerance
            }
        }
        _ => expected == observed,
    }
}

pub fn samples(trace: &[Value]) -> Result<BTreeMap<u32, &Value>> {
    let mut seen = BTreeMap::new();
    for row in trace {
        let frame = row["frame"]
            .as_u64()
            .context("expected an object with an integer frame per sample")?;
        let f = u32::try_from(frame).context("out of range sample")?;
        ensure!(
            seen.insert(f, row).is_none(),
            "duplicate sample at frame {f}"
        );
    }
    Ok(seen)
}

pub fn trace_path(case: &Path) -> Result<PathBuf> {
    let character = case
        .parent()
        .and_then(Path::parent)
        .context("expected a character case")?;
    let trace = Path::new("traces").join(format!("{}.json", stem(case)?));
    for path in [&trace, &trace.with_extension("meta.json")] {
        if character.join(path).try_exists()? {
            direct(character, path)?;
        }
    }
    Ok(character.join(trace))
}

pub fn replay(path: &Path, trace: Option<&Path>) -> Result<Value> {
    let bytes = fs::read(path).with_context(|| path.display().to_string())?;
    let case = Case::from_bytes(&bytes).with_context(|| path.display().to_string())?;
    let trace = match trace {
        Some(t) => t.to_owned(),
        None => trace_path(path)?,
    };
    if !trace.try_exists()? {
        return Ok(json!({"status":"untested", "reason":format!("Missing {}",trace.display())}));
    }
    let recorded = fs::read(&trace)?;
    let rows: Vec<Value> =
        serde_json::from_slice(&recorded).with_context(|| trace.display().to_string())?;
    let mut result = case.judge(&rows)?;
    result["case"] = json!(hash(&bytes));
    result["trace"] = json!(hash(&recorded));
    result["mode"] = json!("recorded");
    let meta = trace.with_extension("meta.json");
    if meta.is_file() {
        let info: Value = read_json(&meta)?;
        if info["case"] != result["case"] || info["trace"] != result["trace"] {
            result["status"] = json!("stale");
            result["reason"] = json!("The case or trace changed since recording");
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
