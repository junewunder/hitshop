//! Live requests always start with a new directory. There is no fallback from
//! missing editor evidence to the character's recorded trace.
pub mod play;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use image::RgbImage;
use serde_json::{Value, json};

use crate::cases::{self, Case};
use crate::files::{Blocked, direct, output, read, read_json, relative, slug, stem, write};
use crate::host::{self, Config, Editor};
use crate::images::{Comparison, Effect, visibility};
use crate::workspace::{Hashes, Target, Workspace};

fn validate_observer(observe: &Value) -> Result<()> {
    let players = observe["players"]
        .as_array()
        .context("name one to three distinct players")?;
    let mut unique = BTreeSet::new();
    ensure!(
        (1..=3).contains(&players.len())
            && players.iter().all(|p| p
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && unique.insert(s))),
        "name one to three distinct players"
    );
    ensure!(
        observe["build"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty()),
        "set an observation build ID"
    );
    ensure!(
        observe.get("lead").is_none_or(|v| v.as_u64().is_some()),
        "expected nonnegative lead ticks"
    );
    Ok(())
}

pub fn capture(ws: &Workspace, path: &Path, stills: &play::Stills) -> Result<Value> {
    let (name, path) = Target::Case.resolve(&ws.root, path)?;
    let cfg = Config::load(&ws.root)?;
    let observe = ws.get(&name)?.observe.as_ref();
    let case = Case::load(&path)?;
    stills.validate(case.frames)?;
    ensure!(
        stills.frames.is_empty() || cfg.runtime.is_empty() && !case.players.is_empty(),
        "native stills require a Workshop input case and the built-in runner"
    );
    let mut playback = None;
    if cfg.runtime.is_empty() && !case.players.is_empty() {
        playback = Some(play::plan(ws, &name, &case, &cfg)?);
    } else if cfg.runtime.is_empty() {
        let Some(observer) = observe.filter(|_| cfg.kit.is_some()) else {
            return Err(Blocked(
                "Configure runtime in .local/config.toml to record fresh samples".into(),
            )
            .into());
        };
        validate_observer(observer)?;
    }
    let action = stem(&path)?;
    let inputs = ws.sources(&name)?;
    let folder = output(&ws.root, &[&name, action])?;
    write(
        &folder.join("request.json"),
        &json!({"character":name,"move":action,"case":case.raw,
        "inputs":inputs,"observe":observe,"play":playback,"stills":stills}),
    )?;
    if cfg.runtime.is_empty() {
        let mode = if playback.is_some() {
            Editor::Play
        } else {
            Editor::Observe
        };
        host::editor(&ws.root, &folder, mode)?;
    } else {
        let _lock = cfg.lock(&ws.root)?;
        let mut command = cfg.runtime.clone();
        command.push(crate::files::text(&folder)?.into());
        host::run(&ws.root, &command, &folder, "runtime")?;
    }
    finish_capture(ws, &name, &path, &folder, &inputs)
}

fn finish_capture(
    ws: &Workspace,
    name: &str,
    path: &Path,
    folder: &Path,
    inputs: &Hashes,
) -> Result<Value> {
    host::check_error(folder)?;
    let provenance: Value = read_json(&folder.join("capture.json"))?;
    for field in ["build", "adapter"] {
        ensure!(
            provenance[field]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty()),
            "capture requires build and adapter IDs"
        );
    }
    let trace_path = folder.join("trace.json");
    ensure!(trace_path.is_file(), "capture requires trace.json");
    let request: Value = read_json(&folder.join("request.json"))?;
    let play = &request["play"];
    if !play.is_null() {
        ensure!(
            provenance["adapter"] == "workshop-cpu"
                && provenance["build"] == play["build"]
                && provenance["origin"] == play["origin"]
                && provenance["frames"] == request["case"]["frames"]
                && provenance["stills"] == request["stills"]
                && provenance["players"] == request["case"]["players"],
            "playback receipt does not match the request"
        );
        let origin = play["origin"].as_u64().context("missing playback origin")?;
        let rows: Vec<Value> = read_json(&trace_path)?;
        ensure!(
            provenance["frames"] == rows.len(),
            "incomplete playback trace"
        );
        for (i, row) in rows.iter().enumerate() {
            ensure!(
                row["frame"] == i + 1 && row["sim_tick"].as_u64() == origin.checked_add(i as u64),
                "playback skipped or repeated a simulation tick at frame {}",
                i + 1
            );
        }
    }
    let mut result = cases::replay(path, Some(&trace_path))?;
    let action = stem(path)?;
    result["character"] = json!(name);
    result["move"] = json!(action);
    result["mode"] = json!("live");
    result["capture"] = provenance;
    result["inputs"] = json!(inputs);
    result["folder"] = json!(relative(&ws.root, folder));
    if ws.sources(name)? != *inputs {
        result["status"] = json!("stale");
        result["reason"] = json!("Character inputs changed during capture");
    } else if !play.is_null()
        && *play != play::plan(ws, name, &Case::load(path)?, &Config::load(&ws.root)?)?
    {
        result["status"] = json!("stale");
        result["reason"] = json!("Installed character or playback inputs changed during capture");
    }
    let reference = ws
        .root
        .join("characters")
        .join(name)
        .join("references")
        .join(action);
    let images = folder.join("images");
    if !play.is_null()
        && let Some(options) = request.get("stills")
    {
        let stills: play::Stills = serde_json::from_value(options.clone())?;
        if !stills.frames.is_empty() {
            let rows: Vec<Value> = read_json(&trace_path)?;
            stills.validate(rows.len().try_into()?)?;
            let dir = crate::images::evidence(folder, "stills", "")?;
            let title = request["case"]["title"].as_str().unwrap_or(action);
            crate::images::highlight(folder, &dir, title, &rows, &stills.frames, false)?;
            result["strip"] = json!(relative(&ws.root, &folder.join("strip.png")));
        }
    }
    if images.is_dir() && reference.is_dir() {
        let layer = folder.join("isolated");
        let trace: Vec<Value> = read_json(&trace_path)?;
        Comparison {
            title: &format!("{name} / {action}"),
            trace: &trace,
            verdict: Some(&result),
            layer: layer.is_dir().then_some(layer.as_path()),
            single: false,
        }
        .render(&reference, &images, folder)?;
    }
    write(&folder.join("result.json"), &result)?;
    Ok(result)
}

pub fn isolate(ws: &Workspace, path: &Path) -> Result<Value> {
    let (name, path) = Target::Effect.resolve(&ws.root, path)?;
    let action = stem(&path)?;
    let rule: Effect = read(&path)?;
    ensure!(
        rule.host.get("kind").is_none(),
        "kind is reserved for editor requests"
    );
    let (first, last) = rule.range()?;
    let field = |key: &str| {
        rule.host
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    };
    let (system, mesh, animation) = (field("system"), field("mesh"), field("animation"));
    let folder = output(&ws.root, &[&name, action])?;
    if system && rule.host.get("gpu") != Some(&Value::Bool(true)) {
        return Err(Blocked("Specify system and confirm gpu = true for GPU Niagara".into()).into());
    }
    ensure!(
        (system && !mesh && !animation) || (!system && mesh && animation),
        "Choose a GPU system or a mesh and animation"
    );
    ensure!(last <= 600, "invalid preview range");
    ensure!(
        rule.host
            .get("width_cm")
            .is_none_or(|v| v.as_f64().is_some_and(|n| n > 0.)),
        "width_cm must be positive"
    );
    let mut request = serde_json::to_value(&rule)?;
    request["first_frame"] = json!(first);
    request["last_frame"] = json!(last);
    write(&folder.join("request.json"), &request)?;
    host::editor(&ws.root, &folder, Editor::Isolate)?;
    finish_effect(&ws.root, &folder, &name, action, &rule)
}

pub fn gamma(value: f32) -> u8 {
    (255. * f64::from(value).clamp(0., 1.).powf(1. / 2.2)).round_ties_even() as u8
}

fn decode_pixels(folder: &Path) -> Result<()> {
    let images = folder.join("images");
    fs::create_dir_all(&images)?;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let pixels = match path.extension().and_then(|s| s.to_str()) {
            // Before the Rust port the host wrote gamma-encoded RGB bytes.
            Some("rgb") => fs::read(&path)?,
            Some("f32") => {
                let raw = fs::read(&path)?;
                ensure!(
                    raw.len() == 256 * 256 * 3 * 4,
                    "invalid float readback: {}",
                    path.display()
                );
                raw.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| gamma(f32::from_le_bytes(*c)))
                    .collect()
            }
            _ => continue,
        };
        ensure!(
            pixels.len() == 256 * 256 * 3,
            "invalid RGB readback: {}",
            path.display()
        );
        RgbImage::from_raw(256, 256, pixels)
            .context("invalid RGB readback")?
            .save(images.join(format!("{}.png", stem(&path)?)))?;
    }
    Ok(())
}

pub fn finish_effect(
    root: &Path,
    folder: &Path,
    name: &str,
    action: &str,
    rule: &Effect,
) -> Result<Value> {
    let shots = folder.join("images");
    let receipt = folder.join("isolate.json");
    if receipt.is_file() {
        decode_pixels(folder)?;
    }
    let mut result = visibility(&shots, rule)?;
    if receipt.is_file() {
        let evidence: Value = read_json(&receipt)?;
        if result["status"] == "fail" && result["peak"] == 0 {
            let active = evidence["active"]
                .as_object()
                .is_some_and(|map| map.values().any(|v| v == true));
            result["reason"] = json!(if active {
                "active but dark"
            } else {
                "no active component"
            });
        }
        result["capture"] = evidence;
    }
    let counts = result["counts"]
        .as_object()
        .context("missing frame counts")?;
    let trace: Vec<_> = counts
        .iter()
        .map(|(frame, value)| Ok(json!({"frame":frame.parse::<u32>()?,"lit_pixels":value})))
        .collect::<Result<_>>()?;
    Comparison {
        title: &format!("{name} / {action}"),
        trace: &trace,
        verdict: Some(&result),
        layer: None,
        single: true,
    }
    .render(&shots, &shots, folder)?;
    result["folder"] = json!(relative(root, folder));
    Ok(result)
}

pub fn finish(ws: &Workspace, dir: &Path) -> Result<Value> {
    let path = ws.root.join(dir);
    let rel = path
        .strip_prefix(&ws.root)
        .context("choose an out/ character run folder")?;
    let parts: Vec<_> = rel.iter().filter_map(|c| c.to_str()).collect();
    ensure!(
        parts.len() == 4 && parts[0] == "out",
        "choose an out/ character run folder"
    );
    let folder = direct(&ws.root, rel)?;
    let (name, action) = (slug(parts[1])?, slug(parts[2])?);
    host::check_error(&folder)?;
    let request: Value = read_json(&folder.join("request.json"))?;
    if request["kind"] == "pose" {
        crate::pose::finish(ws, &folder, name, action, &request)
    } else if request.get("case").is_some() {
        ensure!(
            request["character"] == name && request["move"] == action,
            "request does not match run folder"
        );
        let (_, path) = Target::Case.resolve(&ws.root, &Target::Case.path(name, action))?;
        finish_capture(
            ws,
            name,
            &path,
            &folder,
            &serde_json::from_value(request["inputs"].clone())?,
        )
    } else {
        ensure!(
            folder.join("isolate.json").is_file(),
            "wait for isolate.json before finishing"
        );
        finish_effect(
            &ws.root,
            &folder,
            name,
            action,
            &serde_json::from_value(request)?,
        )
    }
}
